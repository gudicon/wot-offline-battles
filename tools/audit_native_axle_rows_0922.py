#!/usr/bin/env python3
"""Capture native axle descriptors after the original chassis initialization.

Runs fenced instruction fragments only, stopping before preparation and before
the unrelated chassis pow call. No original callback or game process runs.
"""
import argparse
import json
from pathlib import Path
import random
import struct
from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

CHASSIS, FRAME, CORE, WHEEL, MODES, MODE = [HEAP + i for i in (0, 0x1000, 0x2000, 0x3000, 0x4000, 0x5000)]
INIT = (0xf87000, 0xf8730e)
FIRST = (0xf877d4, 0xf8788b)
SECOND = (0xf878a9, 0xf8797b)


class NativeAxle(NativeSolver):
    def __init__(self, client, extra_ranges=()):
        super().__init__(client / 'WorldOfTanks.exe', [INIT, FIRST, SECOND, *extra_ranges])
        for address, expected in [(INIT[0], '558bec81ec30020000'),
                                  (FIRST[0], '8b8554feffff'), (SECOND[0], '8b8548feffff')]:
            if bytes(self.uc.mem_read(address, len(bytes.fromhex(expected)))) != bytes.fromhex(expected):
                raise ValueError('axle fragment anchor mismatch: %x' % address)

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))

    def words(self, address, count):
        return list(struct.unpack('<%dI' % count, self.uc.mem_read(address, 4 * count)))

    def evaluate(self, case):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000))
        u.mem_write(STACK - 0x1000, bytes(0x2000))
        self.write(CHASSIS + 0x90, [CORE, FRAME], 'I')
        self.write(CHASSIS + 0xc0, [0, MODES], 'I')
        self.write(MODES, [MODE], 'I')
        for i, axis in enumerate(case['core_basis']):
            self.write(FRAME + i * 16, axis + [0.])
        self.write(WHEEL + 0x15c, case['wheel_axis'])
        self.write(WHEEL + 0x484, [case['caches'][0]])
        self.write(WHEEL + 0x490, [case['caches'][1]])
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        u.reg_write(r.UC_X86_REG_ECX, CHASSIS)
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        u.emu_start(*INIT, count=200)
        if u.reg_read(r.UC_X86_REG_EIP) != INIT[1]:
            raise ValueError('axle initialization budget exhausted')
        stack = u.reg_read(r.UC_X86_REG_ESP)
        result = []
        for interval in (FIRST, SECOND):
            u.reg_write(r.UC_X86_REG_EDI, WHEEL)
            u.reg_write(r.UC_X86_REG_ESP, stack)
            u.emu_start(*interval, count=160)
            if u.reg_read(r.UC_X86_REG_EIP) != interval[1]:
                raise ValueError('axle fragment budget exhausted')
            pointer, error = self.words(u.reg_read(r.UC_X86_REG_ESP), 2)
            result.append(dict(coefficients=self.words(pointer, 12),
                limits=self.words(pointer + 0x38, 2), kind=self.words(pointer + 0x44, 1)[0],
                correction=self.words(pointer + 0x48, 2), cache=self.words(pointer + 0x50, 1)[0],
                softness=self.words(pointer + 0x54, 1)[0], flags=self.words(pointer + 0x5c, 1)[0], error=error))
        return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    native = NativeAxle(args.client)
    rng = random.Random(1513)
    cases = []
    for i in range(256):
        case = dict(core_basis=[[rng.uniform(-1, 1) for _ in range(3)] for _ in range(3)],
                    wheel_axis=[rng.uniform(-1, 1) for _ in range(3)], caches=[rng.uniform(-2, 2) for _ in range(2)])
        if i < 4:
            case.update(core_basis=[[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                        wheel_axis=[[1., 0., 0.], [-1., 0., 0.], [0., 1., 0.], [0., 0., -1.]][i])
        cases.append(dict(input=case, rows=native.evaluate(case)))
    args.output.write_text(json.dumps(dict(format='wot-axle-rows-v1', cases=cases), indent=2))
    print('Captured %d original axle descriptor pairs' % len(cases))


if __name__ == '__main__':
    main()
