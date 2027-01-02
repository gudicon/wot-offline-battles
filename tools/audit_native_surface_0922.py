#!/usr/bin/env python3
"""Audit prepared one-body bounded rows in fenced, read-only #1513 emulation.

No game process, contact preparation, callbacks or world scheduling executes.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

SWEEP = (0xf73ca0, 0xf73d33)


class NativeSurface(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [SWEEP])
        import pefile
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in [
            (SWEEP[0], bytes.fromhex('6b8a8000000064')),
            (0xf73cfe, bytes.fromhex('f30f5fe1f30f5de0')),
            (0x14b0590, struct.pack('<4f', 1., 1., 1., 1.)),
        ]:
            if image.get_data(address - 0x400000, len(expected)) != expected:
                raise ValueError('one-body row anchor mismatch: %x' % address)

    def solve(self, case, sweeps):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x4000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        row, body = HEAP + 0x1000, HEAP + 0x2000
        def write(address, values, kind='f'):
            u.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))
        write(HEAP + 0xac, [body], 'I')
        write(row, case['velocity_coefficients'] + [case['rhs'], case['feedback']])
        write(row + 0x30, case['impulse_response'] + [0., 0.])
        write(row + 0x60, [case['lower'], case['upper']])
        write(row + 0x88, [case['impulse']])
        write(row + 0x90, [0], 'I')
        # Poison body padding: only six physical lanes enter the projection.
        write(body, case['velocity'] + [37., -29.])
        results = []
        for _ in range(sweeps):
            u.reg_write(r.UC_X86_REG_EDI, HEAP)
            u.reg_write(r.UC_X86_REG_EDX, row + 0x10)
            u.reg_write(r.UC_X86_REG_EBP, STACK)
            u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
            u.reg_write(r.UC_X86_REG_XMM3, int.from_bytes(struct.pack('<4f', 1., 1., 1., 1.), 'little'))
            u.emu_start(*SWEEP, count=200)
            if u.reg_read(r.UC_X86_REG_EIP) != SWEEP[1]:
                raise ValueError('one-body row instruction budget exhausted')
            results.append(list(struct.unpack('<6I', u.mem_read(body, 24))) +
                           list(struct.unpack('<I', u.mem_read(row + 0x88, 4))))
        return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    kernel = NativeSurface(args.client)
    rng = random.Random(1513)
    cases = []
    for i in range(1024):
        case = dict(velocity=[rng.uniform(-10, 10) for _ in range(6)],
                    velocity_coefficients=[rng.uniform(-2, 2) for _ in range(6)],
                    impulse_response=[rng.uniform(-2, 2) for _ in range(6)],
                    feedback=rng.uniform(-1, 1), rhs=rng.uniform(-5, 5),
                    impulse=rng.uniform(-5, 5), lower=-1., upper=2.)
        cases.append(dict(**case, result_bits=kernel.solve(case, 4)))
    for lower, upper in [(-0., -0.), (0., -0.), (-0., 0.), (0., 0.)]:
        case = dict(velocity=[0.] * 6, velocity_coefficients=[0.] * 6,
                    impulse_response=[0.] * 6, feedback=1., rhs=0.,
                    impulse=0., lower=lower, upper=upper)
        cases.append(dict(**case, result_bits=kernel.solve(case, 4)))
    args.output.write_text(json.dumps(dict(format='wot-surface-reference-v1', cases=cases),
                                     allow_nan=False), encoding='utf-8')
    print('Captured %d one-body rows, four successive sweeps each' % len(cases))


if __name__ == '__main__':
    main()
