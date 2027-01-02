#!/usr/bin/env python3
"""Export VehicleType._readHullAimingParams inputs from exact #1513 resources.

Defaults below belong to that reader, not a physical development model. Does
not import game modules, construct a vehicle or apply equipment/crew effects.
"""
import argparse
import json
import math
from pathlib import Path
import re
import zipfile
from bake_vehicle_blacklist_0922 import NATIONS, _vehicle_names
from bake_vehicles_0922 import Reader, resource_float
from packed_xml import TYPE_BOOLEAN, TYPE_ELEMENT, TYPE_INTEGER, TYPE_STRING

PREFIX = 'hull_aiming/pitch/'
FLOAT_FIELDS = ('wheelCorrectionCenterZ', 'wheelsCorrectionSpeed',
                'wheelsCorrectionAngles/pitchMin', 'wheelsCorrectionAngles/pitchMax')


def optional(root, path):
    names = path.split('/')
    for index, name in enumerate(names):
        matches = [value for key, value in root.children if key.decode('ascii') == name]
        if len(matches) > 1:
            raise ValueError('ambiguous descriptor field: ' + path)
        if not matches:
            return None
        value = matches[0]
        if index + 1 < len(names):
            if value.value_type != TYPE_ELEMENT:
                # A leaf DataSection exists but has no child with this path.
                return None
            root = value.value
    return value


def fields(root):
    sections = [path for path in ('hull_aiming', 'hull_aiming/pitch')
                if optional(root, path) is not None]
    values = {}
    path = PREFIX + 'isEnabled'
    value = optional(root, path)
    if value is not None:
        if value.value_type in (TYPE_BOOLEAN, TYPE_INTEGER) and value.value in (0, 1):
            values[path] = bool(value.value)
        elif value.value_type == TYPE_STRING and value.value.lower() in (b'true', b'false'):
            values[path] = value.value.lower() == b'true'
        else:
            raise ValueError('invalid descriptor boolean: ' + path)
    for name in FLOAT_FIELDS:
        path = PREFIX + name
        if optional(root, path) is not None:
            parent_path, key = path.rsplit('/', 1)
            parent = optional(root, parent_path)
            if parent.value_type != TYPE_ELEMENT:
                raise ValueError('invalid descriptor section: ' + parent_path)
            values[path] = resource_float(parent.value, key)
    return dict(sections=sections, fields=values)


def project(source):
    values = source['fields']
    def number(name, positive=False):
        path = PREFIX + name
        if path not in values:
            return 0.0
        value = values[path]
        if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
            raise ValueError('invalid hull-aiming scalar: ' + path)
        if (positive and value <= 0) or (not positive and value < -999999.):
            raise ValueError('rejected hull-aiming scalar: ' + path)
        return value
    return dict(pitch=dict(isAvailable=PREFIX[:-1] in source['sections'],
        isEnabled=values.get(PREFIX+'isEnabled', False),
        wheelCorrectionCenterZ=number('wheelCorrectionCenterZ'),
        wheelsCorrectionSpeed=math.radians(number('wheelsCorrectionSpeed', True)),
        wheelsCorrectionAngles=dict(pitchMin=math.radians(number('wheelsCorrectionAngles/pitchMin')),
                                   pitchMax=math.radians(number('wheelsCorrectionAngles/pitchMax')))),
        yaw=dict(isAvailable='hull_aiming' in source['sections']))


def export(archive, vehicle):
    identity = vehicle.split(':')
    if len(identity) != 2 or identity[0] not in NATIONS or not re.fullmatch(r'[A-Za-z0-9_-]+', identity[1]):
        raise ValueError('invalid vehicle identity')
    source = fields(Reader(archive, identity[0]).load(identity[1]+'.xml'))
    return dict(format='wot-vehicle-hull-aiming-v1', client_build='wot-0.9.22.0.1-cn-1513',
                vehicle=vehicle, source=source, hull_aiming=project(source))


def main():
    p = argparse.ArgumentParser(__doc__)
    p.add_argument('--client', type=Path, required=True)
    selection=p.add_mutually_exclusive_group(required=True)
    selection.add_argument('--vehicle')
    selection.add_argument('--all',action='store_true',help='export all advertised vehicle types for audit')
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args()
    from inspect_client import inspect_client
    inspect_client(args.client)
    with zipfile.ZipFile(args.client/'res/packages/scripts.pkg') as archive:
        if args.all:
            result=dict(format='wot-vehicle-hull-aiming-corpus-v1',client_build='wot-0.9.22.0.1-cn-1513',
                cases=[export(archive,nation+':'+name) for nation in NATIONS
                    for name in _vehicle_names(archive,nation)])
        else:
            result = export(archive, args.vehicle)
    args.output.write_text(json.dumps(result, indent=2)+'\n', encoding='utf-8')


if __name__ == '__main__':
    main()
