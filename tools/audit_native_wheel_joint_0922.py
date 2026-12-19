#!/usr/bin/env python3
"""Capture sliding-joint descriptors from bounded original #1513 instructions.

Preparation and cookie-check calls are intercepted; no game or allocator runs.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

START, END = 0xf71360, 0xf716ca
INPUT, HANDLES, OUTPUT = HEAP + 0x1000, HEAP + 0x2000, HEAP + 0x3000


class NativeJoint(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [(START, END)])
        for address, expected in [(START, '558bec83ec74a170'),
                                  (0xf714c8, 'e8a3120000eb05e8'),
                                  (0xf715a6, '0f2fd00f869e0000'),
                                  (0xf7164d, 'f30f104e440f2fca')]:
            if bytes(self.uc.mem_read(address, 8)) != bytes.fromhex(expected):
                raise ValueError('sliding joint anchor mismatch: %x' % address)
        import unicorn
        self.rows = []

        def hook(uc, address, size, _):
            if address in (0xf714c8, 0xf714cf, 0xf7154b, 0xf71552,
                           0xf7160d, 0xf7162d, 0xf716a1, 0xf716a8):
                sp = uc.reg_read(self.reg.UC_X86_REG_ESP)
                pointer, error, unused = self.words(sp, 3)
                self.rows.append(dict(
                    axis=self.words(pointer, 3), anchor_a=self.words(pointer + 0x10, 3),
                    anchor_b=self.words(pointer + 0x20, 3),
                    limits=self.words(pointer + 0x38, 2), kind=self.words(pointer + 0x44, 1)[0],
                    correction=self.words(pointer + 0x48, 2), cache=self.words(pointer + 0x50, 1)[0],
                    softness=self.words(pointer + 0x54, 1)[0], row_type=self.words(pointer + 0x5c, 1)[0],
                    error=error))
                self.write(OUTPUT + 0x40, [len(self.rows) - 1], 'I')
                uc.reg_write(self.reg.UC_X86_REG_EAX, OUTPUT)
                uc.reg_write(self.reg.UC_X86_REG_ESP, sp + 12)
                uc.reg_write(self.reg.UC_X86_REG_EIP, address + 5)
            elif address in (0xf71622, 0xf71642, 0xf716bf):
                uc.reg_write(self.reg.UC_X86_REG_EIP, address + 5)
        self.uc.hook_add(unicorn.UC_HOOK_CODE, hook)

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))

    def words(self, address, count):
        return list(struct.unpack('<%dI' % count, self.uc.mem_read(address, count * 4)))

    def evaluate(self, case):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000))
        u.mem_write(STACK - 0x1000, bytes(0x2000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        u.reg_write(r.UC_X86_REG_ECX, HEAP)
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        self.write(STACK, [END, HANDLES, INPUT], 'I')
        self.write(INPUT, [HEAP + 0x4000, HEAP + 0x5000], 'I')
        self.write(INPUT + 8, case['mount'] + case['wheel'] + case['slide_axis'] +
                   case['transverse_axes'][0] + case['transverse_axes'][1] +
                   [case['lower_travel'], case['upper_travel'], 0.])
        self.write(INPUT + 0x50, [1], 'I')
        self.write(INPUT + 0x54, [case['correction_factor'], case['transverse_deadzone'],
                   *case['caches'][:2], case['limit_deadzone'], case['caches'][2]])
        self.rows = []
        u.emu_start(START, END, count=600)
        if u.reg_read(r.UC_X86_REG_EIP) != END:
            raise ValueError('joint producer instruction budget exhausted')
        return self.rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    native = NativeJoint(args.client)
    rng = random.Random(1513)
    cases = []
    vector = lambda: [rng.uniform(-2, 2) for _ in range(3)]
    for i in range(192):
        case = dict(mount=vector(), wheel=vector(), slide_axis=vector(),
                    transverse_axes=[vector(), vector()], lower_travel=-0.25,
                    upper_travel=0.5, correction_factor=0.9, transverse_deadzone=0.,
                    limit_deadzone=0.02, caches=vector())
        if i < 6:
            case.update(mount=[0., 0., 0.], wheel=[0., [-0.5, -0.25, 0., 0.5, 0.75, 1.][i], 0.],
                        slide_axis=[0., 1., 0.], transverse_axes=[[1., 0., 0.], [0., 0., 1.]])
        cases.append(dict(input=case, rows=native.evaluate(case)))
    args.output.write_text(json.dumps(dict(format='wot-wheel-joint-v1', cases=cases), indent=2))
    print('Captured %d native sliding-joint cases' % len(cases))


if __name__ == '__main__':
    main()
