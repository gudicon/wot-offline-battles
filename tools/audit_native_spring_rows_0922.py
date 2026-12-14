#!/usr/bin/env python3
"""Audit the full #1513 spring producer up to its real two-body row call.

Original game code runs in fenced read-only x86 emulation. The affine mount
transform runs in an owned system-D3DX helper (op 4). No game, allocation or
contact-provider call executes. Generic two-body preparation is audited
separately; this captures its actual producer descriptor and scalar error.
"""
import argparse
import json
from pathlib import Path
import random
import struct
import subprocess

from audit_d3dx_math_0922 import Oracle, bits
from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

START, TRANSFORM, RESUME, END = 0xf87bf0, 0xf87c1a, 0xf87c1f, 0xf87e37
CHASSIS, WHEEL, FRAME, MODES, WORLD, MODE, CORE, OUTPUT, UP = [HEAP + x for x in (0, 0x1000, 0x2000, 0x3000, 0x4000, 0x5000, 0x6000, 0x7000, 0x8000)]


class PointOracle(Oracle):
    def __init__(self, helper):
        super().__init__(helper)
        result = subprocess.run([self.helper, '--transform-info'], text=True,
                                capture_output=True, check=True, timeout=30, creationflags=self.flags)
        if result.stdout.splitlines() != ['D3DXVec3Transform 3051b 1bd2a9']:
            raise ValueError('unreviewed affine D3DX dispatch')
        self.profile = self.profile + result.stdout.splitlines()

    def point(self, values):
        self.process.stdin.write('4 %s\n' % ' '.join(str(bits(v)) for v in values))
        self.process.stdin.flush()
        line = self.lines.get(timeout=10)
        if line is None:
            raise ValueError('affine oracle exited before reply')
        result = [int(value) for value in line.split()]
        if len(result) != 4 or any(value < 0 or value > 0xffffffff for value in result):
            raise ValueError('invalid affine oracle output')
        return result


class NativeSpringRows(NativeSolver):
    def __init__(self, client, oracle):
        super().__init__(client / 'WorldOfTanks.exe', [(START, END)])
        self.oracle = oracle
        import pefile
        import unicorn
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in [(START, '558bec83ec78'), (TRANSFORM, 'e8bdbf2300'),
                                  (END, 'e894a0feff')]:
            if image.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('spring producer anchor mismatch: %x' % address)
        imports = [(entry.dll, item.name) for entry in image.DIRECTORY_ENTRY_IMPORT
                   for item in entry.imports if item.address == 0x149216c]
        if imports != [(b'd3dx9_43.dll', b'D3DXVec3Transform')]:
            raise ValueError('spring affine transform import mismatch')

        def transform(uc, address, size, _):
            if address != TRANSFORM:
                return
            sp = uc.reg_read(self.reg.UC_X86_REG_ESP)
            output, vector, matrix = self.words(sp, 3)
            result = self.oracle.point(self.floats(vector, 3) + self.floats(matrix, 16))
            self.write(output, result, 'I')
            uc.reg_write(self.reg.UC_X86_REG_EAX, output)
            uc.reg_write(self.reg.UC_X86_REG_ESP, sp + 12)
            uc.reg_write(self.reg.UC_X86_REG_EIP, RESUME)
        self.uc.hook_add(unicorn.UC_HOOK_CODE, transform)

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))

    def words(self, address, count):
        return list(struct.unpack('<%dI' % count, self.uc.mem_read(address, count * 4)))

    def floats(self, address, count):
        return list(struct.unpack('<%df' % count, self.uc.mem_read(address, count * 4)))

    def evaluate(self, case):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        self.write(CHASSIS + 4, [WORLD], 'I')
        self.write(CHASSIS + 0xc4, [MODES], 'I')
        self.write(MODES, [MODE], 'I')
        self.write(WORLD + 0x20, [case['dt']])
        frame = case['frame']
        for j, row in enumerate(frame['basis']):
            self.write(FRAME + 16 * j, row + [0.])
        self.write(FRAME + 48, frame['center'] + [1.])
        self.write(UP, frame['basis'][1])
        mount = case['mount']
        self.write(WHEEL + 0x338, mount['local_mount'])
        self.write(WHEEL + 0x18c, case['wheel_center'])
        self.write(WHEEL + 0x478, [case['cached_impulse']])
        self.write(WHEEL + 4, [mount['factor'], mount['rest_compression']])
        self.write(WHEEL + 0x3bc, [mount['axis_factor']])
        for offset, key in [(0x1b8, 'reference_axis'), (0x74, 'penetration'),
                            (0x6c, 'clearance'), (0x60, 'radius'),
                            (0x7c, 'stiffness0'), (0x80, 'stiffness1'), (0x84, 'damping')]:
            self.write(MODE + offset, [mount[key]])
        self.write(OUTPUT, [CORE], 'I')
        self.write(OUTPUT + 0x20, [-v for v in frame['basis'][1]])
        self.write(STACK, [0, WHEEL, FRAME, UP, OUTPUT], 'I')
        u.reg_write(r.UC_X86_REG_ECX, CHASSIS)
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        u.emu_start(START, END, count=300)
        if u.reg_read(r.UC_X86_REG_EIP) != END:
            raise ValueError('spring producer instruction budget exhausted')
        sp = u.reg_read(r.UC_X86_REG_ESP)
        descriptor = self.words(sp, 1)[0]
        if self.words(descriptor + 0x30, 2) != [CORE, WHEEL + 0x1c]:
            raise ValueError('spring producer body dispatch mismatch')
        return dict(axis_bits=self.words(descriptor, 3), anchor_a_bits=self.words(descriptor + 0x10, 3),
                    anchor_b_bits=self.words(descriptor + 0x20, 3),
                    descriptor_bits=self.words(descriptor + 0x38, 10),
                    error_bits=self.words(sp + 4, 1)[0], offset_bits=self.words(OUTPUT + 0x2c, 1)[0],
                    terms_bits=self.words(OUTPUT + 0x30, 2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--helper', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    rng = random.Random(1513)
    cases = []
    with PointOracle(args.helper) as oracle:
        kernel = NativeSpringRows(args.client, oracle)
        for i in range(256):
            case = dict(frame=dict(basis=[[rng.uniform(-1, 1) for _ in range(3)] for _ in range(3)],
                                   center=[rng.uniform(-100, 100) for _ in range(3)]),
                        mount=dict(local_mount=[rng.uniform(-5, 5) for _ in range(3)],
                                   reference_axis=rng.uniform(-2, 2), axis_factor=rng.uniform(-1, 1),
                                   penetration=rng.uniform(0, .1), clearance=rng.uniform(.1, 2),
                                   radius=rng.uniform(.1, 1), rest_compression=rng.uniform(0, 2),
                                   stiffness0=rng.uniform(.1, 20), stiffness1=rng.uniform(0, 5),
                                   factor=rng.uniform(.1, 3), damping=rng.uniform(.1, 2)),
                        wheel_center=[rng.uniform(-100, 100) for _ in range(3)],
                        cached_impulse=rng.uniform(-2, 2), dt=rng.uniform(.001, .1))
            cases.append(dict(**case, **kernel.evaluate(case)))
        profile = oracle.profile
    args.output.write_text(json.dumps(dict(format='wot-spring-producer-reference-v1', profile=profile,
                                         cases=cases), allow_nan=False), encoding='utf-8')
    print('Captured %d spring producer descriptors with real affine transforms' % len(cases))


if __name__ == '__main__':
    main()
