#!/usr/bin/env python2
"""Audit original configurePhysics resource/installed-module prefix, 0..246.

This stops before mode expansion, geometry and physics.configure. Explicit
synthetic resource dictionaries test selection/aliasing only; they do not
establish availability of retail per-vehicle server configuration.
"""
from __future__ import print_function
import argparse
import copy
import json
import marshal
import os
import random
import sys
import types
import zipfile

from audit_vehicle_modes_0922 import Object, reviewed_functions
from bake_physics_0922 import extract


def main():
    if sys.version_info[:2] != (2, 7):
        raise SystemExit('use CPython 2.7 for pinned bytecode')
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', required=True)
    parser.add_argument('--output', required=True)
    args = parser.parse_args()
    with zipfile.ZipFile(os.path.join(args.client, 'res/packages/scripts.pkg')) as archive:
        payload = archive.read('scripts/common/physics_shared.pyc')
    if payload[:4] != b'\x03\xf3\x0d\x0a':
        raise ValueError('unsupported selected-mode bytecode')
    root = marshal.loads(payload[8:])
    reviewed = reviewed_functions(root)
    original, = [c for c in root.co_consts if isinstance(c, types.CodeType)
                 and c.co_name == 'configurePhysics']
    if len(original.co_code) != 480 or original.co_code[246:249] != '\x74\x09\x00':
        raise ValueError('configurePhysics prefix changed')
    # The prefix finishes at the producer boundary, before __buildConfigurations.
    prefix = types.CodeType(original.co_argcount, original.co_nlocals,
        original.co_stacksize, original.co_flags, original.co_code[:246] + '\x7c\x04\x00\x53',
        original.co_consts, original.co_names, original.co_varnames, original.co_filename,
        original.co_name, original.co_firstlineno, original.co_lnotab,
        original.co_freevars, original.co_cellvars)
    asset, _ = extract(root)
    globals_ = dict(copy=copy, g_defaultTankXPhysicsCfg=asset['default_tank'],
                    EFFECT_MATERIAL_INDEXES_BY_NAMES={'hard': 4, 'medium': 7},
                    dict=dict, **{'None': None})
    globals_['updatePhysicsCfg'] = types.FunctionType(reviewed['updatePhysicsCfg'], globals_)
    configure = types.FunctionType(prefix, globals_)
    rng = random.Random(1513)
    cases = []
    for i in range(128):
        def modules(label):
            base = dict(engines={'motor': {'powerFactor': rng.uniform(.1, 3)}},
                        chassis={'tracks': {'bodyHeight': rng.uniform(.1, 5),
                            'grounds': {'soft': {'f': .1}, 'hard': {'f': rng.uniform(.1, 3)},
                                        'medium': {'f': rng.uniform(.1, 3)}}}})
            if i % 4 == 0:
                base['fakegearbox'] = {'label': label}
            detailed = {'previous': label}
            return dict(base=base, detailed=detailed, engine='motor', chassis='tracks')
        normal, siege = modules('normal'), modules('siege')
        siege['detailed'].update(siege['base'])
        current_detailed = {'fakegearbox': {'label': 'current'}} if i % 3 else None
        if i % 5 == 0:
            normal['base'] = None
        if i % 7 == 0:
            normal['base'] = {}
        has_siege = i % 2 == 0
        input_ = dict(default_configuration=copy.deepcopy(asset['default_tank']),
                      current_detailed=current_detailed, normal=copy.deepcopy(normal),
                      siege=copy.deepcopy(siege), has_siege_mode=has_siege,
                      material_map=globals_['EFFECT_MATERIAL_INDEXES_BY_NAMES'])
        def descriptor(value):
            return Object(type=Object(xphysics={'detailed': value['detailed']}),
                          engine=Object(name=value['engine']), chassis=Object(name=value['chassis']))
        normal_desc, siege_desc = descriptor(normal), descriptor(siege)
        wrapper = Object(hasSiegeMode=has_siege,
                         type=Object(xphysics={} if current_detailed is None else {'detailed': current_detailed}),
                         defaultVehicleDescr=normal_desc, siegeVehicleDescr=siege_desc)
        # Without siege the original prefix treats typeDesc as the normal owner.
        if not has_siege:
            wrapper.engine, wrapper.chassis = normal_desc.engine, normal_desc.chassis
            wrapper.type = normal_desc.type
            # The gearbox source is then necessarily that same descriptor.
            input_['current_detailed'] = copy.deepcopy(normal['detailed'])
        cfg = configure(None, normal['base'], wrapper, 1.)
        result = dict(configuration=cfg, normal_detailed=normal['detailed'],
                      siege_detailed=siege['detailed'] if has_siege and normal['base'] else None)
        cases.append(dict(input=input_, result=result))
    with open(args.output, 'wb') as target:
        json.dump(dict(format='wot-selected-mode-assembly-v1', cases=cases), target, allow_nan=False)
    print('Executed %d original installed-module selection prefixes' % len(cases))


if __name__ == '__main__':
    main()
