#!/usr/bin/env python2
"""Export reviewed #1513 physics constants and scalar-helper references.

Run inspect_client.py with Python 3 before this CPython 2.7 audit tool. No
client modules are imported. The default dictionary uses a closed opcode
evaluator; only the reviewed pure scalar helpers execute as Python code.
"""
from __future__ import print_function
import argparse
import json
import math
import os
import types
import zipfile
import marshal

from audit_client_abi import _instructions, _module_constant_globals


REQUIRED = ('WEIGHT_SCALE', 'CLEARANCE', 'CLEARANCE_MIN', 'CLEARANCE_MAX',
            'SUSP_COMPRESSION_MIN_MASS', 'SUSP_COMPRESSION_MAX_MASS',
            'SUSP_COMPRESSION_MIN', 'SUSP_COMPRESSION_MAX',
            'CLEARANCE_TO_LENGTH_MIN', 'CLEARANCE_TO_LENGTH_MAX',
            'TRACK_LENGTH_MIN', 'TRACK_LENGTH_MAX', 'HARD_RATIO_MIN', 'HARD_RATIO_MAX')


def default_dictionary(code, globals_):
    rows = _instructions(code)
    ends = [i for i, row in enumerate(rows) if row['opname'] == 'STORE_NAME'
            and row['value'] == 'g_defaultTankXPhysicsCfg']
    if len(ends) != 1:
        raise ValueError('missing default physics dictionary')
    end = ends[0]
    starts = [i for i, row in enumerate(rows[:end]) if row['opname'] == 'BUILD_MAP'
              and row['argument'] == 43]
    if len(starts) != 1:
        raise ValueError('default physics initializer changed')
    stack = []
    for row in rows[starts[0]:end]:
        op, arg = row['opname'], row['argument']
        if op == 'BUILD_MAP':
            stack.append({})
        elif op == 'LOAD_CONST':
            value = row['value']
            if isinstance(value, types.CodeType):
                raise ValueError('executable constant in physics dictionary')
            stack.append(value)
        elif op == 'LOAD_NAME':
            stack.append(globals_[row['value']])
        elif op == 'STORE_MAP':
            key, value = stack.pop(), stack.pop()
            if key in stack[-1]:
                raise ValueError('duplicate physics key')
            stack[-1][key] = value
        elif op == 'BUILD_TUPLE':
            values = tuple(stack[-arg:]) if arg else ()
            if arg:
                del stack[-arg:]
            stack.append(values)
        elif op == 'CALL_FUNCTION' and arg == 1:
            value, function = stack.pop(), stack.pop()
            if function not in (globals_['_cosDeg'], globals_['_sinDeg']):
                raise ValueError('unreviewed physics initializer call')
            stack.append(function(value))
        else:
            raise ValueError('unreviewed physics initializer opcode: ' + op)
    if len(stack) != 1 or not isinstance(stack[0], dict):
        raise ValueError('invalid physics initializer stack')
    return stack[0]


def extract(code):
    globals_ = _module_constant_globals(code)
    globals_['__builtins__'] = {'max': max, 'min': min}
    globals_.update(max=max, min=min)
    globals_.update({'math': math, 'True': True, 'False': False})
    functions = {c.co_name: c for c in code.co_consts if isinstance(c, types.CodeType)}
    for name in ('_cosDeg', '_sinDeg', '_clamp', 'linearInterpolate', '_computeSuspCompression',
                 '_computeTrackLength', '_computeHardRatio'):
        allowed = {'LOAD_CONST', 'LOAD_FAST', 'LOAD_GLOBAL', 'LOAD_ATTR', 'STORE_FAST',
                   'BINARY_ADD', 'BINARY_SUBTRACT', 'BINARY_MULTIPLY', 'BINARY_DIVIDE',
                   'CALL_FUNCTION', 'RETURN_VALUE'}
        if any(row['opname'] not in allowed for row in _instructions(functions[name])):
            raise ValueError('unreviewed scalar helper opcode: ' + name)
        permitted = set(REQUIRED) | {'math', 'cos', 'sin', 'radians', 'max', 'min',
                                   '_clamp', 'linearInterpolate'}
        if set(functions[name].co_names) - permitted:
            raise ValueError('unreviewed scalar helper dependency: ' + name)
        globals_[name] = types.FunctionType(functions[name], globals_, name)
    constants = {key: globals_[key] for key in REQUIRED}
    default = default_dictionary(code, globals_)
    references = []
    for mass in (1.0, 4759.0, 30000.0, 45000.0, 60000.0, 150000.0):
        for length in (2.5, 5.0, 9.0):
            for ratio in (0.01, constants['CLEARANCE_TO_LENGTH_MIN'], 0.1,
                          constants['CLEARANCE_TO_LENGTH_MAX'], 0.5):
                clearance = length * ratio
                references.append(dict(mass_kg=mass, length=length, clearance=clearance,
                    compression=globals_['_computeSuspCompression'](mass * constants['WEIGHT_SCALE']),
                    track_length=globals_['_computeTrackLength'](clearance, length),
                    hard_ratio=globals_['_computeHardRatio'](clearance, length)))
    return dict(format='wot-physics-parameters-v1', client_build='wot-0.9.22.0.1-cn-1513',
                constants=constants, default_tank=default), references


def main():
    if tuple(__import__('sys').version_info[:2]) != (2, 7):
        raise SystemExit('use CPython 2.7 for the pinned bytecode')
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', required=True)
    parser.add_argument('--output', required=True)
    parser.add_argument('--references', required=True)
    args = parser.parse_args()
    with open(os.path.join(args.client, 'version.xml'), 'rb') as source:
        if b'v.0.9.22.0.1 #1513' not in source.read():
            raise ValueError('unsupported client build')
    with zipfile.ZipFile(os.path.join(args.client, 'res/packages/scripts.pkg')) as archive:
        payload = archive.read('scripts/common/physics_shared.pyc')
    if payload[:4] != b'\x03\xf3\x0d\x0a':
        raise ValueError('unsupported physics bytecode')
    asset, references = extract(marshal.loads(payload[8:]))
    with open(args.output, 'wb') as output:
        json.dump(asset, output, sort_keys=True, allow_nan=False)
    with open(args.references, 'wb') as output:
        json.dump(dict(format='wot-physics-helper-reference-v1', cases=references), output, allow_nan=False)
    print('Exported %d default sections and %d original scalar-helper cases' %
          (len(asset['default_tank']), len(references)))


if __name__ == '__main__':
    main()
