#!/usr/bin/env python3
"""Capture original Vehicle/Engine and wheel cache publication/reset.

Runs 0xf84000..0xf8403f, 0xf7f99b..0xf7fa34 and actual 0xf78b00.
Private scratch descriptors supply published row values. No game is launched.
"""
import argparse
import json
from pathlib import Path
import random
import struct
from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

VEHICLE = (0xf84000, 0xf8403f)
WHEELS = (0xf7f99b, 0xf7fa34)
TANK, ENGINE, WHEEL, DRIVES, WORLD, RECORDS = [HEAP + i * 0x1000 for i in range(6)]
OFFSETS = (0x430, 0x478, 0x454, 0x460, 0x46c, 0x484, 0x490, 0x49c, 0x4a8, 0x43c, 0x448)


class NativePublication(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [VEHICLE, WHEELS, (0xf78b00, 0xf78b2f)])
        if bytes(self.uc.mem_read(0xf78b00, 6)) != bytes.fromhex('8b510483faff'):
            raise ValueError('cache publication anchor mismatch')

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))

    def seed(self, address, c, index):
        self.write(address, [c['old']])
        self.write(address + 4, [index if c['present'] else 0xffffffff, WORLD], 'I')
        self.write(RECORDS + index * 0x90 + 0x4c, [c['published']])

    def evaluate(self, c):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000)); u.mem_write(STACK - 0x1000, bytes(0x2000))
        self.write(WORLD + 0xb8, [RECORDS], 'I')
        drives = c['vehicle'][:-2]
        self.write(TANK + 0x648, [DRIVES, DRIVES + len(drives) * 12], 'I')
        self.write(TANK + 0x1c0, [ENGINE], 'I')
        addresses = [DRIVES + 12 * i for i in range(len(drives))] + [ENGINE + 0x320, ENGINE + 0x314]
        for i, (address, item) in enumerate(zip(addresses, c['vehicle'])):
            self.seed(address, item, i)
        wheel_addresses = [WHEEL + offset for offset in OFFSETS]
        for i, (address, item) in enumerate(zip(wheel_addresses, c['wheel']), len(addresses)):
            self.seed(address, item, i)
        u.reg_write(r.UC_X86_REG_ECX, TANK); u.reg_write(r.UC_X86_REG_ESP, STACK)
        u.emu_start(*VEHICLE, count=500)
        if u.reg_read(r.UC_X86_REG_EIP) != VEHICLE[1]:
            raise ValueError('vehicle cache publication budget exhausted')
        u.reg_write(r.UC_X86_REG_EDI, WHEEL)
        u.reg_write(r.UC_X86_REG_EBP, STACK); u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
        u.emu_start(*WHEELS, count=500)
        if u.reg_read(r.UC_X86_REG_EIP) != WHEELS[1]:
            raise ValueError('wheel cache publication budget exhausted')
        read = lambda a: list(struct.unpack('<2I', u.mem_read(a, 8)))
        return dict(vehicle=[read(a) for a in addresses], wheel=[read(a) for a in wheel_addresses])


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args(); inspect_client(args.client)
    native, rng, cases = NativePublication(args.client), random.Random(1513), []
    for i in range(128):
        def item(j):
            return dict(present=bool((i + j) & 3), old=rng.uniform(-10, 10),
                        published=-0. if j % 7 == 0 else rng.uniform(-2, 2))
        c = dict(vehicle=[item(j) for j in range(i % 11 + 2)], wheel=[item(j + 2) for j in range(11)])
        cases.append(dict(input=c, result=native.evaluate(c)))
    args.output.write_text(json.dumps(dict(format='wot-cache-publication-v1', cases=cases), indent=2))
    print('Captured %d native cache publication cases' % len(cases))


if __name__ == '__main__':
    main()
