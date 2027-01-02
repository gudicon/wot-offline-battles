#!/usr/bin/env python3
"""Export default-mode bare-module drive data; never infer missing physics.

This is not an equipment/crew descriptor or a native dynamics implementation.
Reviewed readers, units and exclusions live in COMPATIBILITY_REVIEW.md.
"""
import argparse
import json
import math
from pathlib import Path
import struct
import zipfile

from bake_vehicle_blacklist_0922 import NATIONS, _vehicle_names
from inspect_client import inspect_client
from packed_xml import TYPE_BOOLEAN, TYPE_ELEMENT, TYPE_VECTOR, PackedElement, read_packed_xml


def section(element, path):
    for name in path.split('/'):
        matches = [v for k, v in element.children if k.decode('ascii') == name]
        if len(matches) != 1 or matches[0].value_type != TYPE_ELEMENT:
            raise ValueError('missing or ambiguous section: ' + path)
        element = matches[0].value
    return element


def turret_positions(hull):
    """The mounts which the client reads.

    Two vehicles carry this section twice, and a DataSection lookup returns the first.
    """
    matches = [v for k, v in hull.children if k == b'turretPositions']
    if not matches or matches[0].value_type != TYPE_ELEMENT:
        raise ValueError('missing section: turretPositions')
    return matches[0].value


def scalar(element, name):
    matches = [v for k, v in element.children if k.decode('ascii') == name]
    if len(matches) == 1 and matches[0].value_type == TYPE_BOOLEAN:
        raise ValueError('boolean numeric field: ' + name)
    if len(matches) != 1 or matches[0].value_type == TYPE_ELEMENT:
        raise ValueError('missing or ambiguous field: ' + name)
    value = matches[0].value
    if isinstance(value, bytes):
        value = value.decode('ascii')
    return value


def resource_float(element, name):
    matches = [v for k, v in element.children if k.decode('ascii') == name]
    if len(matches) == 1 and matches[0].value_type == TYPE_VECTOR:
        value, = struct.unpack('<f', matches[0].value)
    else:
        value = float(scalar(element, name))
    # DataSection.readFloat/readVector3 expose float32 resource values; unit
    # conversion afterwards is performed by the Python reader in binary64.
    value, = struct.unpack('<f', struct.pack('<f', value))
    if not math.isfinite(value):
        raise ValueError('nonfinite resource float: ' + name)
    return value


def number(element, name, allow_zero=False):
    value = resource_float(element, name)
    if not math.isfinite(value) or value < 0 or (value == 0 and not allow_zero):
        raise ValueError('invalid positive field: ' + name)
    return value


def flag(element, name):
    values = [v.value for k, v in element.children if k.decode('ascii') == name]
    if len(values) != 1 or type(values[0]) is not bool:
        raise ValueError('missing or ambiguous flag: ' + name)
    return values[0]


def vector3(element, name):
    values = [v for k, v in element.children if k.decode('ascii') == name]
    if len(values) != 1:
        raise ValueError('missing or ambiguous vector: ' + name)
    value = values[0]
    if value.value_type == TYPE_VECTOR:
        result = list(struct.unpack('<3f', value.value))
    else:
        result = [struct.unpack('<f', struct.pack('<f', float(v)))[0]
                  for v in scalar(element, name).split()]
    if len(result) != 3 or any(not math.isfinite(v) or v <= 0 for v in result):
        raise ValueError('invalid positive vector: ' + name)
    return result


def entries(element):
    for name, value in element.children:
        if b':' not in name:
            yield name.decode('ascii'), value


class Reader:
    def __init__(self, archive, nation):
        self.archive = archive
        self.prefix = 'scripts/item_defs/vehicles/' + nation + '/'
        self.common = {}

    def load(self, path):
        return read_packed_xml(self.archive.read(self.prefix + path))

    def components(self, owner, family):
        for name, value in entries(owner):
            # _readInstallableComponents: a shared reference uses the cached
            # shared descriptor; local readers do not override these drive fields.
            shared = value.value.value.value if value.value_type == TYPE_ELEMENT else value.value
            if shared == b'shared':
                if family not in self.common:
                    root = self.load('components/' + family + '.xml')
                    self.common[family] = dict(entries(section(root, 'shared')))
                original = value
                value = self.common[family][name]
                if family == 'turrets' and original.value_type == TYPE_ELEMENT:
                    # _readTurretLocals may replace the shared turret's gun list.
                    local_guns = [(k, v) for k, v in original.value.children if k == b'guns']
                    if local_guns:
                        replacement = PackedElement(value.value.value,
                            [(k, v) for k, v in value.value.children if k != b'guns'] + local_guns)
                        value = type(value)(TYPE_ELEMENT, replacement)
            if value.value_type != TYPE_ELEMENT:
                raise ValueError('unresolved component: ' + name)
            yield name, value.value

    def masses(self, root, family):
        return [{'name': name, 'mass_kg': number(item, 'weight')}
                for name, item in self.components(section(root, family), family)]

    def client_physics(self, root):
        try:
            detailed = section(root, 'physics/detailed')
            engines = {name: resource_float(value.value, 'smplEnginePower')
                       for name, value in entries(section(detailed, 'engines'))}
            chassis = {}
            for name, value in entries(section(detailed, 'chassis')):
                grounds = {}
                for ground, data in entries(section(value.value, 'grounds')):
                    source = data.value
                    if any(k == b'medium' for k, _ in source.children):
                        source = section(source, 'medium')
                    grounds[ground] = resource_float(source, 'rollingFriction')
                chassis[name] = grounds
            return dict(status='available', engines=engines, chassis=chassis)
        except (KeyError, ValueError, OverflowError, struct.error, AttributeError) as error:
            return dict(status='unavailable', reason=str(error))

    def vehicle(self, name):
        root = self.load(name + '.xml')
        chassis = []
        for component, item in self.components(section(root, 'chassis'), 'chassis'):
            resistance = vector3(item, 'terrainResistance')
            if resistance != sorted(resistance):
                raise ValueError('terrain resistance must be ordered')
            chassis.append(dict(name=component, mass_kg=number(item, 'weight'),
                max_load_kg=number(item, 'maxLoad'),
                rotation_rad_s=math.radians(number(item, 'rotationSpeed')),
                rotation_is_around_center=flag(item, 'rotationIsAroundCenter'),
                terrain_resistance=resistance))
        engines = []
        for component, item in self.components(section(root, 'engines'), 'engines'):
            engines.append(dict(name=component, mass_kg=number(item, 'weight'),
                                power_w=number(item, 'power') * 735.5))
        turrets = []
        index = 0
        while any(k == ('turrets%d' % index).encode() for k, _ in root.children):
            slot = []
            for component, item in self.components(section(root, 'turrets%d' % index), 'turrets'):
                guns = [{'name': gun, 'mass_kg': number(data, 'weight')}
                        for gun, data in self.components(section(item, 'guns'), 'guns')]
                slot.append(dict(name=component, mass_kg=number(item, 'weight', allow_zero=True), guns=guns))
            turrets.append(slot)
            index += 1
        speeds = section(root, 'speedLimits')
        return dict(hull_mass_kg=number(section(root, 'hull'), 'weight'),
            client_physics=self.client_physics(root),
            # Exact component_constants.KMH_TO_MS, deliberately not 1/3.6.
            speed_m_s=[number(speeds, 'forward') * 0.27778,
                       number(speeds, 'backward') * 0.27778],
            chassis=chassis, engines=engines,
            fuel_tanks=self.masses(root, 'fuelTanks'), radios=self.masses(root, 'radios'),
            turrets=turrets)


def export(archive):
    vehicles = {}
    for nation in NATIONS:
        reader = Reader(archive, nation)
        for name in _vehicle_names(archive, nation):
            key = nation + ':' + name
            try:
                vehicles[key] = dict(status='available', data=reader.vehicle(name))
            except (KeyError, ValueError, OverflowError, struct.error) as error:
                # Advertised but absent/unsupported definitions are explicit records.
                vehicles[key] = dict(status='unavailable', reason=str(error))
    return dict(format='wot-bare-drive-prototype-v2',
                client_build='wot-0.9.22.0.1-cn-1513', vehicles=vehicles)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    with zipfile.ZipFile(args.client / 'res/packages/scripts.pkg') as archive:
        asset = export(archive)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(asset, sort_keys=True, allow_nan=False), encoding='utf-8')
    available = sum(v['status'] == 'available' for v in asset['vehicles'].values())
    print(json.dumps(dict(available=available, unavailable=len(asset['vehicles']) - available)))


if __name__ == '__main__':
    main()
