#!/usr/bin/env python3
"""Replay #1513 one-body preparation with the reviewed system-D3DX oracle.

Original instructions execute in bounded read-only-image x86 emulation. Only
the D3DX transform runs in the owned helper; registration is preseeded. No game,
allocator, contact generator or world scheduling executes.
"""
import argparse
import copy
import json
from pathlib import Path
import random
import struct

from audit_d3dx_math_0922 import Oracle
from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from audit_native_surface_0922 import SWEEP
from inspect_client import inspect_client

START, CALL, RESUME, END = 0xf72770, 0xf729a0, 0xf729a5, 0xf72c00
ROW, BUFFER, BODY, INPUT = [HEAP + offset for offset in (0x4000, 0x3000, 0x1000, 0x6000)]


class NativeSurfacePreparation(NativeSolver):
    def __init__(self, client, oracle, mixed=False):
        self.mixed = mixed
        self.start, self.call, self.resume, self.end = (
            (0xf723a0, 0xf72531, 0xf72536, 0xf7275a) if mixed
            else (START, CALL, RESUME, END))
        super().__init__(client / 'WorldOfTanks.exe',
                         [(self.start, self.call), (self.resume, self.end), (0xf711a0, 0xf711ba),
                          (0xf71355, 0xf7135c), SWEEP])
        self.oracle = oracle
        import pefile
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in [
            (self.start, '558bec51' if mixed else '558bec83ec08'),
            (self.call, 'e8d0162500' if mixed else 'e861122500'),
            (0xf726d4 if mixed else 0xf72ab9, 'f30f5ed1' if mixed else 'f30f5eda'),
            (0xf711b4, '0f859b010000'),
            (0x11c3c06, 'ff254c214901'),
            (SWEEP[0], '6b8a8000000064'), (0xf73cfe, 'f30f5fe1f30f5de0'),
        ]:
            if image.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('surface preparation anchor mismatch: %x' % address)
        imports = [(entry.dll, item.name) for entry in image.DIRECTORY_ENTRY_IMPORT
                   for item in entry.imports if item.address == 0x149214c]
        if imports != [(b'd3dx9_43.dll', b'D3DXVec3TransformNormal')]:
            raise ValueError('surface response import mismatch')
        for address, value in [(0x14b24f4, .0001), (0x14ae260, 1.)]:
            if image.get_data(address - 0x400000, 4) != struct.pack('<f', value):
                raise ValueError('surface preparation constant mismatch')

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))

    def words(self, address, count):
        return list(struct.unpack('<%dI' % count, self.uc.mem_read(address, count * 4)))

    def floats(self, address, count):
        return list(struct.unpack('<%df' % count, self.uc.mem_read(address, count * 4)))

    def run(self, start, end):
        self.uc.emu_start(start, end, count=2000)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != end:
            raise ValueError('surface preparation instruction budget exhausted')

    def prepare(self, case):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x9000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        self.write(HEAP + 0xac, [BUFFER], 'I')
        self.write(HEAP + 0xb8, [HEAP + 0x5000, 0, 1], 'I')
        self.write(HEAP + 0x40, [ROW, 0, 1], 'I')
        self.write(HEAP + 0x24, [case['inverse_dt']])
        self.write(BODY + 0x1c4, [0], 'I')  # Already registered, no callbacks.
        p = case['properties']
        self.write(BODY + 4, [p['inverse_mass']])
        self.write(BODY + 0x170, p['center'])
        for i, row in enumerate(p['inverse_inertia']):
            self.write(BODY + 0x88 + i * 16, row)
        self.write(BUFFER, case['accumulator'])
        self.write(BUFFER + 0x44, p['free_motion'])
        self.write(INPUT, case['axis'])
        self.write(INPUT + 0x10, case['anchor'])
        if self.mixed:
            self.write(INPUT, case['coefficients'])
        self.write(INPUT + 0x30, [BODY], 'I')
        self.write(INPUT + 0x38, [case['lower'], case['upper']])
        correction = case['correction']
        self.write(INPUT + 0x44, [0 if correction is None else 1], 'I')
        if correction is not None:
            self.write(INPUT + 0x48, correction[:2])
        self.write(INPUT + 0x50, [case['cached_impulse'], case['softness']])
        self.write(STACK, [0, INPUT], 'I')
        self.write(STACK + 8, [0. if correction is None else correction[2]])
        self.write(STACK + 12, [0xffffffff], 'I')
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        u.reg_write(r.UC_X86_REG_ECX, HEAP)
        self.run(self.start, self.call)
        sp = u.reg_read(r.UC_X86_REG_ESP)
        output, vector, matrix = self.words(sp, 3)
        if (output, vector, matrix) != (ROW + 0x3c, HEAP + 0x500c, BODY + 0x88):
            raise ValueError('unexpected surface response arguments')
        result = self.oracle.call(0, self.floats(vector, 3) + self.floats(matrix, 16))
        self.write(output, result, 'I')
        u.reg_write(r.UC_X86_REG_EAX, output)
        u.reg_write(r.UC_X86_REG_ESP, sp + 12)  # stdcall, call itself not executed.
        self.run(self.resume, self.end)
        prepared = self.words(ROW, 6) + self.words(ROW + 0x30, 6)
        prepared += self.words(ROW + 0x18, 2) + self.words(ROW + 0x88, 1)
        prepared += self.words(BUFFER, 6)
        sweeps = []
        for _ in range(4):
            u.reg_write(r.UC_X86_REG_EDI, HEAP)
            u.reg_write(r.UC_X86_REG_EDX, ROW + 0x10)
            u.reg_write(r.UC_X86_REG_EBP, STACK)
            u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
            u.reg_write(r.UC_X86_REG_XMM3, int.from_bytes(struct.pack('<4f', 1., 1., 1., 1.), 'little'))
            self.run(*SWEEP)
            sweeps.append(self.words(BUFFER, 6) + self.words(ROW + 0x88, 1))
        return dict(prepared_bits=prepared, sweep_bits=sweeps)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--helper', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    rng = random.Random(1513)
    inputs = []
    for i in range(512):
        off = [rng.uniform(-.01, .01) for _ in range(3)]
        p = dict(center=[rng.uniform(-10, 10) for _ in range(3)],
                 inverse_mass=rng.uniform(.01, 2),
                 inverse_inertia=[[rng.uniform(.1, 2), off[0], off[1]],
                                  [off[0], rng.uniform(.1, 2), off[2]],
                                  [off[1], off[2], rng.uniform(.1, 2)]],
                 free_motion=[rng.uniform(-5, 5) for _ in range(6)])
        inputs.append(dict(properties=p, axis=[rng.uniform(-1, 1) for _ in range(3)],
                           anchor=[rng.uniform(-10, 10) for _ in range(3)],
                           inverse_dt=rng.uniform(10, 100), softness=rng.uniform(0, 2),
                           cached_impulse=rng.uniform(-1, 1),
                           correction=None if i % 2 else [rng.uniform(0, 1), -.01, rng.uniform(-1, 1)],
                           lower=-1., upper=2., accumulator=[rng.uniform(-1, 1) for _ in range(6)]))
    for edge in range(10):
        case = copy.deepcopy(inputs[0])
        case.update(axis=[0., 1., 0.], anchor=[0.] * 3, softness=0.,
                    cached_impulse=.5, correction=None)
        case['properties'].update(center=[0.] * 3, free_motion=[0.] * 6)
        if edge < 3:
            case['properties']['inverse_mass'] = struct.unpack('<f', struct.pack('<I', 0x38d1b717 + edge - 1))[0]
        elif edge == 3:
            case['axis'] = [0.] * 3
        elif edge < 7:
            case['correction'] = [.5, -1., [-1., -1.000001, 1.000001][edge - 4]]
        else:
            case['properties']['inverse_mass'] = [-1., 0., 3.][edge - 7]
        inputs.append(case)
    with Oracle(args.helper) as oracle:
        kernel = NativeSurfacePreparation(args.client, oracle)
        cases = [dict(input=case, **kernel.prepare(case)) for case in inputs]
        profile, version = oracle.profile, oracle.version
    args.output.write_text(json.dumps(dict(format='wot-surface-prepare-reference-v1',
                                         math_profile=profile, math_version=version, cases=cases),
                                     allow_nan=False), encoding='utf-8')
    print('Captured %d one-body preparations and four sweeps each' % len(cases))


if __name__ == '__main__':
    main()
