#!/usr/bin/env python3
"""Audit prepared type-2 one/two-body rows in fenced #1513 x86 emulation.

No game process, preparation, callbacks, allocation or world scheduling runs.
Both channels use private main/split accumulators; executable memory is read-only.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

SURFACE = (0xf73fc0, 0xf740dd)
PAIR = (0xf74112, 0xf742d6)


class NativeSplit(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [SURFACE, PAIR])
        import pefile
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in [(SURFACE[0], '6b8a8000000064'),
                                  (PAIR[0], '6b560464'),
                                  (0xf7424a, 'f30f1066e0'),
                                  (0xf74273, '0fc6c455')]:
            if image.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('split row anchor mismatch: %x' % address)

    def solve(self, case):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x9000))
        u.mem_write(STACK - 0x100, bytes(0x100))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        row, bodies = HEAP + 0x1000, HEAP + 0x3000
        def write(address, values, kind='f'):
            u.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))
        def words(address, count):
            return list(struct.unpack('<%dI' % count, u.mem_read(address, count * 4)))
        count = len(case['main_accumulators'])
        write(HEAP + 0xac, [bodies], 'I')
        if count == 1:
            write(row, case['velocity_coefficients'] + [case['rhs'], case['feedback']])
            write(row + 0x30, case['impulse_response'] + [0., 0.])
        else:
            write(row, case['velocity_coefficients'])
            write(row + 0x30, case['impulse_response'])
            write(row + 0x80, [case['rhs'], case['feedback']])
        write(row + 0x60, [case['lower'], case['upper']])
        write(row + 0x70, [case['split_rhs'], case['split_feedback']])
        write(row + 0x88, [case['impulse'], case['split_impulse']])
        write(row + 0x90, [0, 1], 'I')
        for i, (main, split) in enumerate(zip(case['main_accumulators'], case['split_accumulators'])):
            write(bodies + i * 100, main)
            write(bodies + i * 100 + 0x20, split)
        results = []
        interval = SURFACE if count == 1 else PAIR
        for _ in range(4):
            u.reg_write(r.UC_X86_REG_EDI, HEAP)
            u.reg_write(r.UC_X86_REG_ESI, row + 0x90)
            u.reg_write(r.UC_X86_REG_EDX, row + 0x10)
            u.reg_write(r.UC_X86_REG_EBP, STACK)
            u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
            u.reg_write(r.UC_X86_REG_XMM6, int.from_bytes(struct.pack('<4f', 1., 1., 1., 1.), 'little'))
            write(STACK - 0x10, [1.] * 4)
            u.emu_start(*interval, count=500)
            if u.reg_read(r.UC_X86_REG_EIP) != interval[1]:
                raise ValueError('split row instruction budget exhausted')
            result = []
            for offset in [0, 0x20]:
                for i in range(count):
                    result.extend(words(bodies + i * 100 + offset, 6))
            result.extend(words(row + 0x88, 2))
            results.append(result)
        return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    kernel = NativeSplit(args.client)
    rng = random.Random(1513)
    cases = []
    for count in [1, 2]:
        for i in range(512):
            case = dict(main_accumulators=[[rng.uniform(-2, 2) for _ in range(6)] for _ in range(count)],
                        split_accumulators=[[rng.uniform(-2, 2) for _ in range(6)] for _ in range(count)],
                        velocity_coefficients=[rng.uniform(-.2, .2) for _ in range(count * 6)],
                        impulse_response=[rng.uniform(-.2, .2) for _ in range(count * 6)],
                        rhs=rng.uniform(-2, 2), feedback=rng.uniform(0, 1), impulse=rng.uniform(-1, 1),
                        split_rhs=rng.uniform(-2, 2), split_feedback=rng.uniform(0, 1),
                        split_impulse=rng.uniform(-1, 1), lower=-1., upper=2.)
            cases.append(dict(**case, result_bits=kernel.solve(case)))
    for feedback in [0., .5, 7.]:
        case = dict(main_accumulators=[[0.] * 6] * 2,
                    split_accumulators=[[1.] + [0.] * 5, [0.] * 6],
                    velocity_coefficients=[-1.] + [0.] * 11,
                    impulse_response=[1.] + [0.] * 11, rhs=0., feedback=0., impulse=0.,
                    split_rhs=2., split_feedback=feedback, split_impulse=1.5,
                    lower=-100., upper=100.)
        cases.append(dict(**case, result_bits=kernel.solve(case)))
    for count in [1, 2]:
        for lower, upper in [(-0., -0.), (0., -0.), (-0., 0.), (0., 0.)]:
            case = dict(main_accumulators=[[0.] * 6] * count,
                        split_accumulators=[[0.] * 6] * count,
                        velocity_coefficients=[0.] * (count * 6),
                        impulse_response=[0.] * (count * 6), rhs=0., feedback=0., impulse=0.,
                        split_rhs=0., split_feedback=.5, split_impulse=-0., lower=lower, upper=upper)
            cases.append(dict(**case, result_bits=kernel.solve(case)))
    args.output.write_text(json.dumps(dict(format='wot-split-reference-v1', cases=cases),
                                     allow_nan=False), encoding='utf-8')
    print('Captured %d prepared split rows, four sweeps each' % len(cases))


if __name__ == '__main__':
    main()
