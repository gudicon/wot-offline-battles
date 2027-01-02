#!/usr/bin/env python2
"""Run the exact #1513 bare-module mass composer, without importing the game.

CPython 2.7.18 is an audit tool only. Module field extraction, equipment,
crew, native physics and resource availability are outside this mass audit.
"""
from __future__ import print_function
import argparse
import copy
import json
import marshal
import os
import types
import zipfile


class Object(object):
    def __init__(self, **values):
        self.__dict__.update(values)


def find(code, path):
    for name in path:
        matches = [c for c in code.co_consts
                   if isinstance(c, types.CodeType) and c.co_name == name]
        if len(matches) != 1:
            raise ValueError('missing or ambiguous client code: ' + name)
        code = matches[0]
    return code


def cases(vehicles, compose):
    for name, record in sorted(vehicles.items()):
        if record['status'] != 'available':
            continue
        data = record['data']
        base = dict(vehicle=name, chassis=data['chassis'][0]['name'],
                    engine=data['engines'][0]['name'],
                    fuel_tank=data['fuel_tanks'][0]['name'],
                    radio=data['radios'][0]['name'],
                    turrets=[dict(turret=s[0]['name'], gun=s[0]['guns'][0]['name'])
                             for s in data['turrets']])
        selections = [base]
        for singular, plural in [('chassis', 'chassis'), ('engine', 'engines'),
                                 ('fuel_tank', 'fuel_tanks'), ('radio', 'radios')]:
            for component in data[plural][1:]:
                selection = copy.deepcopy(base)
                selection[singular] = component['name']
                selections.append(selection)
        for i, slot in enumerate(data['turrets']):
            for turret in slot:
                for gun in turret['guns']:
                    selection = copy.deepcopy(base)
                    selection['turrets'][i] = dict(turret=turret['name'], gun=gun['name'])
                    selections.append(selection)

        def selected(rows, key):
            return next(row for row in rows if row['name'] == key)

        for selection in selections:
            chassis = selected(data['chassis'], selection['chassis'])
            mounted = Object(hull=Object(weight=data['hull_mass_kg']),
                             chassis=Object(weight=chassis['mass_kg'], maxLoad=chassis['max_load_kg']),
                             optionalDevices=[], turrets=[])
            for field, family in [('engine', 'engines'), ('fuelTank', 'fuel_tanks'), ('radio', 'radios')]:
                key = 'fuel_tank' if field == 'fuelTank' else field
                setattr(mounted, field, Object(weight=selected(data[family], selection[key])['mass_kg']))
            for slot, choice in zip(data['turrets'], selection['turrets']):
                turret = selected(slot, choice['turret'])
                gun = selected(turret['guns'], choice['gun'])
                mounted.turrets.append((Object(weight=turret['mass_kg']), Object(weight=gun['mass_kg'])))
            mass, max_load = compose(mounted)
            yield dict(selection=selection, mass_kg=mass, max_load_kg=max_load)


def main():
    if tuple(__import__('sys').version_info[:2]) != (2, 7):
        raise SystemExit('use CPython 2.7 for the pinned bytecode')
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', required=True)
    parser.add_argument('--catalogue', required=True)
    parser.add_argument('--output', required=True)
    args = parser.parse_args()
    with open(os.path.join(args.client, 'version.xml'), 'rb') as version:
        if b'v.0.9.22.0.1 #1513' not in version.read():
            raise ValueError('unsupported client build')
    with zipfile.ZipFile(os.path.join(args.client, 'res/packages/scripts.pkg')) as archive:
        payload = archive.read('scripts/common/items/vehicles.pyc')
    if payload[:4] != b'\x03\xf3\x0d\x0a':
        raise ValueError('unsupported bytecode format')
    code = find(marshal.loads(payload[8:]), ['VehicleDescriptor', '__computeWeight'])
    if code.co_argcount != 1 or set(code.co_names) != set([
            'chassis', 'maxLoad', 'hull', 'weight', 'engine', 'fuelTank', 'radio',
            'turrets', 'optionalDevices', 'None', 'weightOnVehicle']):
        raise ValueError('mass composer contract changed')
    compose = types.FunctionType(code, {'__builtins__': {}}, 'compose_bare_mass')
    with open(args.catalogue, 'rb') as source:
        catalogue = json.load(source)
    if catalogue['client_build'] != 'wot-0.9.22.0.1-cn-1513':
        raise ValueError('unsupported catalogue build')
    rows = list(cases(catalogue['vehicles'], compose))
    with open(args.output, 'wb') as output:
        json.dump(dict(format='wot-bare-mass-reference-v1', cases=rows), output, allow_nan=False)
    print('Executed #1513 mass composer for %d module selections' % len(rows))


if __name__ == '__main__':
    main()
