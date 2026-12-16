#!/usr/bin/env python3
"""Capture the three original Engine RPM publication instruction blocks.

Python dictionary conversion and prior loss-curve construction are excluded.
The source float32 word is explicit; the game process is never launched.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

BLOCKS = [(0xf7eef3, 0xf7ef0e, 0), (0xf7ef34, 0xf7ef50, 4),
          (0xf7ef76, 0xf7ef92, 8)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    kernel = NativeSolver(args.client / 'WorldOfTanks.exe', [(a, b) for a, b, _ in BLOCKS])
    u, r = kernel.uc, kernel.reg
    rng = random.Random(1513)
    values = [0., -0., 150., 800., 1000., 1. / 3., 1234.56789, -100.]
    values += [rng.uniform(-1e6, 1e6) for _ in range(128)]
    cases = []
    for value in values:
        results = []
        for start, end, offset in BLOCKS:
            u.reg_write(r.UC_X86_REG_EBP, STACK)
            u.reg_write(r.UC_X86_REG_EBX, HEAP)
            u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
            u.mem_write(STACK - 0x14, struct.pack('<f', value))
            u.emu_start(start, end, count=20)
            if u.reg_read(r.UC_X86_REG_EIP) != end:
                raise ValueError('engine scalar publication escaped block')
            results.append(struct.unpack('<I', u.mem_read(HEAP + offset, 4))[0])
        cases.append(dict(input=value, result_bits=results))
    args.output.write_text(json.dumps(dict(cases=cases), indent=2) + '\n', encoding='utf-8')
    print('Captured %d original Engine RPM publications' % (len(cases) * 3))


if __name__ == '__main__':
    main()
