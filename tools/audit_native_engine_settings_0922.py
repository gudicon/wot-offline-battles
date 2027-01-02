#!/usr/bin/env python3
"""Capture original Engine reader loss-curve and RPM publication blocks.

Python dictionary/tuple conversion is excluded: source float32 words are
explicit. The std::vector append at 0x8a2210 is replaced by a fixed-capacity
store of the same eight bytes; every curve comparison and product executes
original instructions. The game process is never launched.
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
LOSSES = (0xf7ed31, 0xf7eda8)
CLEAR = (0xf78ae0, 0xf78af5)
APPEND = (0xf789b0, 0xf78a15)
PUSH = 0x8a2210
# Inline mode constructor immediates and the torque-curve argument minimum.
CONSTRUCTED = dict(constructed_minimum_bits=0xf90bbb + 2,
                   constructed_target_bits=0xf90bcf + 3,
                   curve_speed_minimum_bits=0x174d678)
STORE = HEAP + 0x1000


def bits(value):
    return struct.unpack('<I', struct.pack('<f', value))[0]


def loss_case(kernel, words):
    """Run 0xf7ed31..0xf7eda8 for mode +0/+0xc and the two narrowed losses."""
    u, r = kernel.uc, kernel.reg
    u.mem_write(HEAP, bytes(0x2000))
    u.mem_write(HEAP, struct.pack('<I', words[0]))
    u.mem_write(HEAP + 0xc, struct.pack('<I', words[1]))
    # A stale stored point proves that the original clear runs first.
    u.mem_write(HEAP + 0x34, struct.pack('<3I', STORE, STORE + 8, STORE + 0x100))
    u.mem_write(STORE, struct.pack('<2f', 7., 9.))
    u.mem_write(STACK - 0x18, struct.pack('<2I', words[2], words[3]))
    u.reg_write(r.UC_X86_REG_EBP, STACK)
    u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
    u.reg_write(r.UC_X86_REG_EBX, HEAP)
    u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
    address = LOSSES[0]
    for _ in range(4):
        u.emu_start(address, LOSSES[1], count=200)
        address = u.reg_read(r.UC_X86_REG_EIP)
        if address == LOSSES[1]:
            break
        if address != PUSH:
            raise ValueError('loss curve construction escaped: %x' % address)
        esp = u.reg_read(r.UC_X86_REG_ESP)
        address, source = struct.unpack('<2I', u.mem_read(esp, 8))
        vector = u.reg_read(r.UC_X86_REG_ECX)
        end = struct.unpack('<I', u.mem_read(vector + 4, 4))[0]
        u.mem_write(end, bytes(u.mem_read(source, 8)))
        u.mem_write(vector + 4, struct.pack('<I', end + 8))
        u.reg_write(r.UC_X86_REG_ESP, esp + 8)
    else:
        raise ValueError('loss curve construction did not finish')
    begin, end = struct.unpack('<2I', u.mem_read(HEAP + 0x34, 8))
    if begin != STORE:
        raise ValueError('loss curve storage moved')
    return list(struct.unpack('<%dI' % ((end - begin) // 4), u.mem_read(begin, end - begin)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    kernel = NativeSolver(args.client / 'WorldOfTanks.exe',
                          [(a, b) for a, b, _ in BLOCKS] +
                          [LOSSES, CLEAR, APPEND, (PUSH, PUSH + 1)])
    u, r = kernel.uc, kernel.reg
    import unicorn
    u.hook_add(unicorn.UC_HOOK_CODE, lambda uc, *_: uc.emu_stop(), begin=PUSH, end=PUSH)
    constants = {name: struct.unpack('<I', u.mem_read(address, 4))[0]
                 for name, address in CONSTRUCTED.items()}
    rng = random.Random(1513)
    minimum, target = constants['constructed_minimum_bits'], constants['constructed_target_bits']
    inputs = [[minimum, target, bits(a), bits(b)] for a, b in
              [(0.5, 0.8), (0., 0.), (-0., 0.), (1. / 3., 1e-5), (-2., 4.)]]
    # Explicit mode words exercise the original duplicate-point predicate.
    inputs += [[bits(a), bits(b), bits(c), bits(d)] for a, b, c, d in [
        (10., 10., 0.5, 0.5), (0., 0., 0., 0.), (10., 10.00005, 0.5, 0.50005),
        (10., 10.0001, 0.5, 0.5), (10., 10., 0.5, 0.5001), (0., 3e-5, 1e-5, 1e-5),
        (-5., -5., 2., 2.), (0., 0., 1e-5, 1e-5), (0., 0., 3e-5, 3e-5)]]
    inputs += [[minimum, target, bits(rng.uniform(-10, 10)), bits(rng.uniform(-10, 10))]
               for _ in range(64)]
    inputs += [[bits(base), bits(base + rng.uniform(-2e-4, 2e-4)), bits(loss),
                bits(loss + rng.uniform(-2e-4, 2e-4))]
               for base, loss in [(rng.uniform(-1, 1), rng.uniform(-1, 1)) for _ in range(128)]]
    loss_cases = [dict(input_bits=words, point_bits=loss_case(kernel, words))
                  for words in inputs]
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
    args.output.write_text(json.dumps(dict(constants, cases=cases, loss_cases=loss_cases),
                                      indent=2) + '\n', encoding='utf-8')
    print('Captured %d original Engine RPM publications and %d loss curves' %
          (len(cases) * 3, len(loss_cases)))


if __name__ == '__main__':
    main()
