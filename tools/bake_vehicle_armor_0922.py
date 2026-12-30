#!/usr/bin/env python3
"""Export one selected vehicle's collision armour for the Rust target.

Contains the authored client collision triangles with their material kinds, the
#1513 material table of each component, mounting positions and default health.
Equipment, crew, siege modes, internal modules and native callbacks are not
exported. Output is client data: keep it under an ignored directory.
"""
import argparse
import json
from pathlib import Path
import re
import zipfile

from bake_collision_0922 import bsp_records, valid_triangle
from bake_vehicle_blacklist_0922 import NATIONS
from bake_vehicle_geometry_0922 import Resources, vector
from bake_vehicles_0922 import Reader, entries, number, resource_float, scalar, section
from bw_primitives_geometry import _material_names, _sections
from packed_xml import TYPE_BOOLEAN, TYPE_ELEMENT, read_packed_xml

CLIENT_BUILD = 'wot-0.9.22.0.1-cn-1513'
# common/vehicle.xml fields consumed by the armour laws, with their wire names.
FLAGS = dict(useHitAngle='use_hit_angle', mayRicochet='may_ricochet',
             collideOnceOnly='collide_once_only',
             checkCaliberForRichet='check_caliber_for_ricochet',
             checkCaliberForHitAngleNorm='check_caliber_for_hit_angle_norm')


def has(element, name):
    return any(k == name.encode('ascii') for k, _ in element.children)


def flag(element, name):
    values = [v for k, v in element.children if k == name.encode('ascii')]
    if len(values) != 1:
        raise ValueError('missing or ambiguous flag: ' + name)
    if values[0].value_type == TYPE_BOOLEAN:
        return values[0].value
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
        description, = [v.value for k, v in value.value.children if k == b'desc']
        if not isinstance(description, bytes) or not description.isascii():
            continue  # Localised scenery kinds are never vehicle armour names.
        description = description.decode('ascii')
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
        result[str(kinds[name])] = row
    if not result:
        raise ValueError('component declares no armour')
    return result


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
        raise ValueError('empty collision model: ' + model)
    points = [v for row in triangles for v in row['vertices']]
    return dict(triangles=triangles,
                bounds=[[min(p[i] for p in points) for i in range(3)],
                        [max(p[i] for p in points) for i in range(3)]])


def export(archive, resources, defaults, kinds, vehicle, chassis, turret, gun):
    nation, separator, name = vehicle.partition(':')
    if not separator or nation not in NATIONS or not re.fullmatch(r'[A-Za-z0-9_-]+', name):
        raise ValueError('invalid vehicle resource identity')
    reader = Reader(archive, nation)
    root = reader.load(name + '.xml')
    hull = section(root, 'hull')
    positions = section(hull, 'turretPositions')
    if len(positions.children) != 1:
        raise ValueError('armour export requires one turret position')
    selected_chassis = dict(reader.components(section(root, 'chassis'), 'chassis'))[chassis]
    selected_turret = dict(reader.components(section(root, 'turrets0'), 'turrets'))[turret]
    # Shared gun data omits vehicle-local armour and collision, so read the
    # turret's own gun section exactly as _readGunLocals does.
    selected_gun = section(selected_turret, 'guns/' + gun)
    components = {}
    for family, component in (('chassis', selected_chassis), ('hull', hull),
                              ('turret', selected_turret), ('gun', selected_gun)):
        model = scalar(section(component, 'hitTester'), 'collisionModelClient')
        components[family] = dict(collision_shape(resources, model, kinds),
                                  materials=component_materials(component, defaults, kinds))
    return dict(
        format='wot-vehicle-armor-v1', client_build=CLIENT_BUILD,
        selection=dict(vehicle=vehicle, chassis=chassis, turret=turret, gun=gun),
        max_health=int(number(hull, 'maxHealth')) + int(number(selected_turret, 'maxHealth')),
        mounts=dict(hull_position=vector(selected_chassis, 'hullPosition', 3),
                    turret_positions=[vector(positions, 'turret', 3)],
                    gun_position=vector(selected_turret, 'gunPosition', 3)),
        components=components)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    for name in ('vehicle', 'chassis', 'turret', 'gun'):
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
                            args.vehicle, args.chassis, args.turret, args.gun)
    finally:
        resources.close()
    args.output.write_text(json.dumps(result, separators=(',', ':')) + '\n', encoding='utf-8')


if __name__ == '__main__':
    main()
