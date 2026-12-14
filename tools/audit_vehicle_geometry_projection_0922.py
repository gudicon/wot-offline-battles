#!/usr/bin/env python3
"""Evaluate the two original geometry bytecode blocks against native vector ops.

The bytecode is decoded by CPython 2.7. The bounded evaluator executes only
692..864/952..1166 from configurePhysicsMode. Vector addition/multiplication
run read-only #1513 x86 intervals; construction and y stores use the reviewed
native double-to-float suffix. No native Python objects, loaders, game process,
or descriptor/equipment data are fabricated. Bounds are explicit audit inputs,
not evidence of native loader padding or game configuration availability.
"""
from __future__ import print_function
import json
import sys


def original_instructions(client):
    import marshal
    import os
    import types
    import zipfile
    from audit_client_abi import _instructions
    with zipfile.ZipFile(os.path.join(client, 'res/packages/scripts.pkg')) as archive:
        payload = archive.read('scripts/common/physics_shared.pyc')
    if payload[:4] != b'\x03\xf3\x0d\x0a':
        raise ValueError('unsupported geometry bytecode')
    root = marshal.loads(payload[8:])
    code, = [c for c in root.co_consts if isinstance(c, types.CodeType)
             and c.co_name == 'configurePhysicsMode']
    if len(code.co_code) != 1890:
        raise ValueError('geometry function changed')
    result = [r for r in _instructions(code)
              if 692 <= r['offset'] < 864 or 952 <= r['offset'] < 1166]
    print(json.dumps(result))


if sys.version_info[:2] == (2, 7):
    if len(sys.argv) != 3 or sys.argv[1] != '--bytecode':
        raise SystemExit('CPython 2.7 is used only to decode the supplied bytecode')
    original_instructions(sys.argv[2])
    raise SystemExit(0)

import argparse
from pathlib import Path
import random
import struct
import subprocess
from types import SimpleNamespace

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from audit_native_physics_runtime_0922 import NativeRuntime
from inspect_client import inspect_client

ADD = (0x695983, 0x6959b4)
SCALE = (0x69821b, 0x69824d)


class VectorKernels(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [ADD, SCALE])
        import pefile
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in [(ADD[0], 'f30f1045e4'), (SCALE[0], 'f30f104dc8')]:
            if image.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('native vector anchor mismatch')
        # Exact tp_name/number slots establish that these are Math.Vector3
        # arithmetic, not another vector class or a detached helper.
        name, = struct.unpack('<I', image.get_data(0x1a0bad4 - 0x400000, 4))
        if image.get_data(name - 0x400000, 13) != b'Math.Vector3\0':
            raise ValueError('native Vector3 type changed')
        table, = struct.unpack('<I', image.get_data(0x1a0baf8 - 0x400000, 4))
        if struct.unpack('<3I', image.get_data(table - 0x400000, 12)) != (0x695940, 0x69a180, 0x6980e0):
            raise ValueError('native Vector3 number slots changed')

    def run(self, interval):
        self.uc.reg_write(self.reg.UC_X86_REG_EBP, STACK)
        self.uc.reg_write(self.reg.UC_X86_REG_ESP, STACK - 0x100)
        self.uc.reg_write(self.reg.UC_X86_REG_MXCSR, 0x1f80)
        self.uc.emu_start(*interval, count=100)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != interval[1]:
            raise ValueError('native vector instruction budget exhausted')

    def add(self, a, b):
        self.uc.mem_write(STACK - 0x1c, struct.pack('<3f', *a))
        self.uc.mem_write(STACK - 0x10, struct.pack('<3f', *b))
        self.run(ADD)
        return struct.unpack('<3f', self.uc.mem_read(STACK - 0x28, 12))

    def scale(self, a, scalar):
        self.uc.mem_write(HEAP, struct.pack('<3f', *a))
        self.uc.mem_write(STACK - 0x38, struct.pack('<f', scalar))
        self.uc.reg_write(self.reg.UC_X86_REG_EAX, HEAP)
        self.run(SCALE)
        return struct.unpack('<3f', self.uc.mem_read(STACK - 0x10, 12))


def evaluate(rows, geometry, has_siege_mode, body_height, clearance, kernels, narrowing):
    def narrow(value):
        result = narrowing.narrow(value)
        if not result['finite']:
            raise ValueError('nonfinite geometry audit value')
        return struct.unpack('<f', struct.pack('<I', result['result_bits']))[0]

    class NativeVector:
        def __init__(self, values):
            self.values = [narrow(v) for v in values]
        def __getitem__(self, index):
            return self.values[index]
        def __add__(self, other):
            return NativeVector(kernels.add(self.values, other.values))
        def __mul__(self, scalar):
            return NativeVector(kernels.scale(self.values, narrow(scalar)))
        @property
        def y(self):
            return self.values[1]
        @y.setter
        def y(self, value):
            self.values[1] = narrow(value)

    def hit_tester(bounds):
        return SimpleNamespace(bbox=(NativeVector(bounds[0]), NativeVector(bounds[1]), 0.))
    descriptor = SimpleNamespace(
        hasSiegeMode=has_siege_mode,
        type=SimpleNamespace(useHullZ=geometry['use_hull_z']),
        chassis=SimpleNamespace(hitTester=hit_tester(geometry['chassis_bounds']),
                                hullPosition=NativeVector(geometry['hull_position'])),
        hull=SimpleNamespace(hitTester=hit_tester(geometry['hull_bounds']),
                             turretPositions=[NativeVector(geometry['turret_position'])]),
        turret=SimpleNamespace(hitTester=hit_tester(geometry['turret_bounds'])))
    cfg = dict(bodyHeight=body_height, clearance=clearance)
    locals_ = dict(cfg=cfg, typeDesc=descriptor)
    globals_ = dict(Math=SimpleNamespace(Vector3=NativeVector), max=max)
    instructions = {row['offset']: index for index, row in enumerate(rows)}
    stack = []
    index = 0
    visits = 0
    while index < len(rows):
        visits += 1
        if visits > 200:
            raise ValueError('geometry bytecode budget exhausted')
        row = rows[index]
        op, arg, val = row['opname'], row['argument'], row.get('value')
        index += 1
        if op == 'LOAD_FAST': stack.append(locals_[val])
        elif op == 'LOAD_GLOBAL': stack.append(globals_[val])
        elif op == 'LOAD_CONST': stack.append(val)
        elif op == 'LOAD_ATTR': stack.append(getattr(stack.pop(), val))
        elif op == 'STORE_FAST': locals_[val] = stack.pop()
        elif op == 'STORE_ATTR':
            obj, value = stack.pop(), stack.pop()
            setattr(obj, val, value)
        elif op == 'STORE_SUBSCR':
            key, obj, value = stack.pop(), stack.pop(), stack.pop()
            obj[key] = value
        elif op == 'BINARY_SUBSCR':
            key, obj = stack.pop(), stack.pop()
            stack.append(obj[key])
        elif op in ('BINARY_ADD', 'INPLACE_ADD', 'BINARY_SUBTRACT', 'BINARY_MULTIPLY'):
            b, a = stack.pop(), stack.pop()
            stack.append(a - b if op == 'BINARY_SUBTRACT' else a * b if op == 'BINARY_MULTIPLY' else a + b)
        elif op == 'UNPACK_SEQUENCE': stack.extend(reversed(stack.pop()))
        elif op == 'BUILD_TUPLE':
            values = tuple(stack[-arg:]); del stack[-arg:]; stack.append(values)
        elif op == 'CALL_FUNCTION':
            values = stack[-arg:]; del stack[-arg:]; stack.append(stack.pop()(*values))
        elif op == 'DUP_TOP': stack.append(stack[-1])
        elif op == 'ROT_TWO': stack[-2], stack[-1] = stack[-1], stack[-2]
        elif op == 'POP_JUMP_IF_FALSE':
            if not stack.pop(): index = instructions[arg]
        elif op == 'JUMP_FORWARD': index = instructions[row['offset'] + 3 + arg]
        else: raise ValueError('unreviewed geometry opcode: ' + op)
    if stack:
        raise ValueError('geometry bytecode left an unexpected stack')
    return dict(hull_size=cfg['hullSize'].values, hull_box_offset_z=cfg['hullBoxOffsetZ'],
                turret_top_position=cfg['turretTopPos'].values, turret_top_width=cfg['turretTopWidth'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--python27', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    result = subprocess.run([str(args.python27), '-B', __file__, '--bytecode', str(args.client)],
                            check=True, capture_output=True, text=True)
    rows = json.loads(result.stdout)
    kernels = VectorKernels(args.client)
    narrowing = NativeRuntime(args.client)
    rng = random.Random(1513)
    cases = []
    for i in range(512):
        geometry = {}
        for part in ('chassis', 'hull', 'turret'):
            low = [rng.uniform(-5, -0.01) for _ in range(3)]
            high = [rng.uniform(0.01, 5) for _ in range(3)]
            geometry[part + '_bounds'] = [low, high]
        geometry.update(hull_position=[rng.uniform(-3, 3) for _ in range(3)],
                        turret_position=[rng.uniform(-3, 3) for _ in range(3)], use_hull_z=i % 2 == 0)
        # Native descriptor fields are already float32, not arbitrary doubles.
        for key in geometry:
            if key == 'use_hull_z': continue
            value = geometry[key]
            if key.endswith('_bounds'):
                geometry[key] = [[struct.unpack('<f', struct.pack('<f', v))[0] for v in p] for p in value]
            else:
                geometry[key] = [struct.unpack('<f', struct.pack('<f', v))[0] for v in value]
        case = dict(geometry=geometry, has_siege_mode=i % 3 == 0,
                    body_height=rng.uniform(0.1, 5), clearance=rng.uniform(-0.5, 2))
        case['result'] = evaluate(rows, kernels=kernels, narrowing=narrowing, **case)
        cases.append(case)
    args.output.write_text(json.dumps(dict(format='wot-vehicle-geometry-projection-v1', cases=cases),
                                     allow_nan=False), encoding='utf-8')
    print('Audited %d geometry projections using original bytecode and native vector arithmetic' % len(cases))


if __name__ == '__main__':
    main()
