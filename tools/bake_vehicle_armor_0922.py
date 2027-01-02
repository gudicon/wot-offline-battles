#!/usr/bin/env python3
"""Export one selected vehicle's collision armour for the Rust target.

Contains the authored client collision triangles with their material kinds, the
#1513 material table of each component, mounting positions, default health and
the module/crew data of the damage laws: device health, crew roles, track zones
and the working adapter's decoded interior surfaces. Equipment, siege modes and
native callbacks are not exported. Output is client data: keep it under an
ignored directory.
"""
import argparse
import base64
import json
from pathlib import Path
import re
import sys
from types import SimpleNamespace
import zipfile

from bake_collision_0922 import bsp_records, valid_triangle
from bake_vehicle_blacklist_0922 import NATIONS
from bake_vehicle_geometry_0922 import Resources, vector
from bake_vehicles_0922 import (Reader, entries, number, resource_float, scalar,
                                section, turret_positions)
from bw_primitives_geometry import _material_names, _sections
from packed_xml import (TYPE_BOOLEAN, TYPE_COMPRESSED_STRING, TYPE_ELEMENT,
                        TYPE_STRING, read_packed_xml)

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'src/res/scripts/client'))
from gui.mods.offline_lan_0922 import (  # noqa: E402
    device_damage, internal_hit_layouts, internal_mesh, track_damage)

CLIENT_BUILD = 'wot-0.9.22.0.1-cn-1513'
# common/vehicle.xml fields consumed by the armour laws, with their wire names.
FLAGS = dict(useHitAngle='use_hit_angle', mayRicochet='may_ricochet',
             collideOnceOnly='collide_once_only',
             checkCaliberForRichet='check_caliber_for_ricochet',
             checkCaliberForHitAngleNorm='check_caliber_for_hit_angle_norm')

# #1513 _readChassis: drivingWheelsSizes are the two named radii times this.
DRIVING_WHEEL_SCALE = 2.2


def text(value):
    """One string; the packer stores base64-shaped words as raw bytes."""
    if value.value_type == TYPE_COMPRESSED_STRING:
        return base64.b64encode(value.value).decode('ascii')
    return value.value.decode('ascii').strip()


def crew_roles(crew):
    """Each crewman's own role first, then the other roles he covers."""
    return tuple((name,) + tuple(text(value).split()) for name, value in entries(crew))


def word(element, name):
    values = [v for k, v in element.children if k == name.encode('ascii')]
    if len(values) != 1:
        raise ValueError('missing or ambiguous word: ' + name)
    return text(values[0])


def has(element, name):
    return any(k == name.encode('ascii') for k, _ in element.children)


def flag(element, name):
    values = [v for k, v in element.children if k == name.encode('ascii')]
    if len(values) != 1:
        raise ValueError('missing or ambiguous flag: ' + name)
    if values[0].value_type == TYPE_BOOLEAN:
        return values[0].value
    if values[0].value_type in (TYPE_STRING, TYPE_COMPRESSED_STRING):
        # Four letters, such as "True", are a base64 word to the packer.
        value = text(values[0]).lower()
    else:
        value = scalar(element, name)
    if value not in (0, 1, 'true', 'false'):
        raise ValueError('invalid flag: ' + name)
    return value in (1, 'true')


def material_kind_ids(root):
    """system/data/material_kinds.xml description -> id."""
    result = {}
    for name, value in entries(root):
        if name != 'kind' or value.value_type != TYPE_ELEMENT:
            continue
        identity = int(scalar(value.value, 'id'))
        description = word(value.value, 'desc')
        if result.setdefault(description, identity) != identity:
            raise ValueError('ambiguous material kind: ' + description)
    return result


def component_materials(component, defaults, kinds):
    """_readArmor: declared kinds only, common defaults plus local overrides."""
    result = {}
    for name, value in entries(section(component, 'armor')):
        if name not in kinds:
            raise ValueError('unknown armour material: ' + name)
        source = section(defaults, name)
        declared = value.value.value if value.value_type == TYPE_ELEMENT else value
        local = value.value if value.value_type == TYPE_ELEMENT else None
        armor = declared.value
        armor = float(armor.decode('ascii') if isinstance(armor, bytes) else armor)
        if not 0. <= armor < 10000.:
            raise ValueError('invalid armour thickness: ' + name)
        row = dict(armor=armor)
        owner = local if local is not None and has(local, 'vehicleDamageFactor') else source
        row['vehicle_damage_factor'] = resource_float(owner, 'vehicleDamageFactor')
        for key, wire in FLAGS.items():
            row[wire] = flag(local if local is not None and has(local, key) else source, key)
        if has(source, 'extra'):
            row['critical'] = material_critical(local, source, armor)
        result[str(kinds[name])] = row
    if not result:
        raise ValueError('component declares no armour')
    return result


def material_critical(local, source, armor):
    """The device or crewman behind one material and its shell damage channel."""
    def owner(key):
        return local if local is not None and has(local, key) else source
    kind = word(owner('damageKind'), 'damageKind')
    # _readArmor: 'auto' follows the thickness. 0 is armour damage, 1 devices.
    channel = {'armor': 0, 'device': 1, 'auto': 0 if armor else 1}[kind]
    return dict(extra=word(source, 'extra'), channel=channel,
                chances=[resource_float(owner(key), key) for key in (
                    'chanceToHitByProjectile', 'chanceToHitByExplosion')])


def device_health(element):
    return dict(max_health=int(number(element, 'maxHealth')),
                regen_health=int(number(element, 'maxRegenHealth')))


def track_zones(chassis):
    """Driving-wheel bounds and the middle-run divisor of the track law."""
    # A repeated field: DataSection.readString returns the first one.
    names, = {text(v) for k, v in chassis.children if k == b'drivingWheels'}
    names = names.split()
    radii = {}
    for kind, value in entries(section(chassis, 'wheels')):
        if kind == 'wheel':
            radii[scalar(value.value, 'name')] = resource_float(value.value, 'radius')
    if len(names) != 2:
        raise ValueError('chassis must name two driving wheels')
    bounds = track_damage.wheel_zone_bounds(dict(
        topRightCarryingPoint=vector(chassis, 'topRightCarryingPoint', 2),
        drivingWheelsSizes=[radii[name] * DRIVING_WHEEL_SCALE for name in names]))
    if bounds is None:
        raise ValueError('chassis has no track zones')
    return dict(front=bounds[0], rear=bounds[1],
                bulk_factor=resource_float(chassis, 'bulkHealthFactor'))


def interior(vehicle, roles, components, models, bounds):
    """Decoded surfaces of the exact installed components, as working code picks them."""
    layouts = internal_hit_layouts
    unused_key, compiled = layouts._compiled_profile(vehicle)
    profile = layouts._profile_record(compiled)
    decoded = profile is not None and profile['source_id'].startswith('decoded_collision_surfaces')
    if decoded and profile['crew_roles'] != roles:
        raise ValueError('decoded interior belongs to another crew')
    descriptor = SimpleNamespace(type=SimpleNamespace(crewRoles=roles), **{
        name: dict(models=dict(undamaged=models[name]), materials={
            kind: SimpleNamespace(extra=SimpleNamespace(name=row['critical']['extra']))
            for kind, row in component['materials'].items() if 'critical' in row})
        for name, component in components.items()})
    crew, errors = layouts.crew_entities(descriptor)
    if errors:
        raise ValueError('invalid crew roles')
    if not decoded:
        # critical_damage.py: a missing source must not fabricate a compartment
        # hit. Tracks, gun and the other outer devices keep their own contacts.
        print('No decoded interior for %s%s' % (
            vehicle, '' if profile is None else '; its retained reconstruction is not exported'))
        return [item['entity'] for item in crew], [], [], []
    found, unavailable, rejections = layouts._decoded_candidates(
        descriptor, profile, crew, bounds, layouts._official_geometry_bindings(descriptor, crew))
    zones = []
    for item in found:
        extra = item['entity'] + 'Health'
        vertices, triangles = internal_mesh.decode(item['mesh']['payload'])
        zones.append(dict(
            extra=extra, component=item['parent'],
            chances=[device_damage.fallback_chance(extra, blast) for blast in (False, True)],
            pieces=[dict(vertices=piece['vertices'], triangles=piece['triangles'],
                         orientations=piece['orientations'])
                    for piece in internal_mesh.prepare(vertices, triangles)]))
    return [item['entity'] for item in crew], zones, sorted(unavailable), rejections


def frame_bounds(resources, model):
    """The visual's declared box, which identifies one component's local frame."""
    visual = scalar(read_packed_xml(resources.read(model)), 'nodelessVisual')
    root = read_packed_xml(resources.read(visual + '.visual_processed'))
    box = section(root, 'boundingBox')
    return [vector(box, name, 3) for name in ('min', 'max')]


def collision_shape(resources, model, kinds):
    """Native-visible BSP triangles with material kinds instead of indices."""
    visual = scalar(read_packed_xml(resources.read(model)), 'nodelessVisual')
    parts = _sections(resources.read(visual + '.primitives_processed'))
    names = _material_names(parts['bsp2_materials'])
    root = read_packed_xml(resources.read(visual + '.visual_processed'))
    identifiers = {}
    for name, render_set in entries(root):
        if name != 'renderSet':
            continue
        for part, geometry in entries(render_set.value):
            if part != 'geometry':
                continue
            for group, value in entries(geometry.value):
                if group == 'primitiveGroup':
                    material = section(value.value, 'material')
                    identifier = scalar(material, 'identifier')
                    kind = int(scalar(material, 'materialKind'))
                    if identifiers.setdefault(identifier, kind) != kind:
                        raise ValueError('ambiguous collision material: ' + identifier)
    indices = [identifiers[name] for name in names]
    triangles = []
    for vertices, material in bsp_records(parts['bsp2']):
        if not valid_triangle(vertices):
            continue
        if material >= len(indices):
            raise ValueError('collision triangle names no material')
        triangles.append(dict(vertices=[list(v) for v in vertices], kind=indices[material]))
    if not triangles:
        return dict(triangles=[], bounds=None)
    points = [v for row in triangles for v in row['vertices']]
    return dict(triangles=triangles,
                bounds=[[min(p[i] for p in points) for i in range(3)],
                        [max(p[i] for p in points) for i in range(3)]])


def export(archive, resources, defaults, kinds, vehicle, chassis, turret, gun,
           engine, fuel_tank, radio, minimum_fire_damage):
    nation, separator, name = vehicle.partition(':')
    if not separator or nation not in NATIONS or not re.fullmatch(r'[A-Za-z0-9_-]+', name):
        raise ValueError('invalid vehicle resource identity')
    reader = Reader(archive, nation)
    root = reader.load(name + '.xml')
    hull = section(root, 'hull')
    positions = turret_positions(hull)
    if len(positions.children) != 1:
        raise ValueError('armour export requires one turret position')
    selected_chassis = dict(reader.components(section(root, 'chassis'), 'chassis'))[chassis]
    selected_turret = dict(reader.components(section(root, 'turrets0'), 'turrets'))[turret]
    # Shared gun data omits vehicle-local armour and collision, so read the
    # turret's own gun section exactly as _readGunLocals does.
    selected_gun = section(selected_turret, 'guns/' + gun)
    components, models, frames = {}, {}, {}
    for family, component in (('chassis', selected_chassis), ('hull', hull),
                              ('turret', selected_turret), ('gun', selected_gun)):
        model = scalar(section(component, 'hitTester'), 'collisionModelClient')
        frames[family] = frame_bounds(resources, model)
        models[family] = scalar(section(component, 'models'), 'undamaged')
        shape = collision_shape(resources, model, kinds)
        if not shape['triangles']:
            # A fixed turret can have no collision of its own; nothing hits it.
            if family != 'turret':
                raise ValueError('empty collision model: ' + model)
            shape['bounds'] = frames[family]
        components[family] = dict(shape,
                                  materials=component_materials(component, defaults, kinds))
    def installed(owner, family, name):
        return dict(reader.components(section(owner, family), family))[name]
    selected_engine = installed(root, 'engines', engine)
    tracks = device_health(selected_chassis)
    devices = dict(
        engineHealth=device_health(selected_engine),
        ammoBayHealth=device_health(section(hull, 'ammoBayHealth')),
        fuelTankHealth=device_health(installed(root, 'fuelTanks', fuel_tank)),
        radioHealth=device_health(installed(root, 'radios', radio)),
        leftTrackHealth=tracks, rightTrackHealth=tracks,
        gunHealth=device_health(installed(selected_turret, 'guns', gun)),
        turretRotatorHealth=device_health(section(selected_turret, 'turretRotatorHealth')),
        surveyingDeviceHealth=device_health(section(selected_turret, 'surveyingDeviceHealth')))
    roles = crew_roles(section(root, 'crew'))
    names, zones, unavailable, rejections = interior(
        vehicle, roles, components, models, frames)
    if unavailable:
        print('No decoded interior surface for %s: %s' % (', '.join(unavailable), rejections))
    return dict(
        format='wot-vehicle-armor-v2', client_build=CLIENT_BUILD,
        selection=dict(vehicle=vehicle, chassis=chassis, turret=turret, gun=gun,
                       engine=engine, fuel_tank=fuel_tank, radio=radio),
        max_health=int(number(hull, 'maxHealth')) + int(number(selected_turret, 'maxHealth')),
        mounts=dict(hull_position=vector(selected_chassis, 'hullPosition', 3),
                    turret_positions=[vector(positions, 'turret', 3)],
                    gun_position=vector(selected_turret, 'gunPosition', 3)),
        components=components,
        internals=dict(
            devices=devices, crew=[dict(name=name + 'Health', roles=row) for name, row in zip(names, roles)],
            fire_chance=resource_float(selected_engine, 'fireStartingChance'),
            minimum_fire_damage=minimum_fire_damage,
            tracks=track_zones(selected_chassis), zones=zones))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    for name in ('vehicle', 'chassis', 'turret', 'gun', 'engine', 'fuel-tank', 'radio'):
        parser.add_argument('--' + name, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    from inspect_client import inspect_client
    inspect_client(args.client)
    packages = args.client / 'res/packages'
    with zipfile.ZipFile(packages / 'misc.pkg') as misc:
        kinds = material_kind_ids(read_packed_xml(misc.read('system/data/material_kinds.xml')))
    resources = Resources(packages)
    try:
        with zipfile.ZipFile(packages / 'scripts.pkg') as archive:
            common = read_packed_xml(archive.read('scripts/item_defs/vehicles/common/vehicle.xml'))
            result = export(archive, resources, section(common, 'materials'), kinds,
                            args.vehicle, args.chassis, args.turret, args.gun,
                            args.engine, args.fuel_tank, args.radio,
                            number(section(common, 'miscParams'), 'minFireStartingDamage'))
    finally:
        resources.close()
    args.output.write_text(json.dumps(result, separators=(',', ':')) + '\n', encoding='utf-8')


if __name__ == '__main__':
    main()
