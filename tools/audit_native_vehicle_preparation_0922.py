#!/usr/bin/env python3
"""Fenced original #1513 COM aggregation and release-timer arithmetic.

No game, allocator, parent callbacks, helpers or solver are executed.
"""
import argparse
import json
from pathlib import Path
import random
import struct
from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

COM = (0xf858a1, 0xf85975)
TIMERS = (0xf8969e, 0xf89701)


class Preparation(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [COM, TIMERS])
        import pefile
        pe = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in {
            COM[0]: 'f30f10ab38030000',
            0xf85948: 'f30f5e4004',
            TIMERS[0]: 'f30f108620010000',
        }.items():
            if pe.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('preparation anchor mismatch: %x' % address)

    def values(self, address, values):
        self.uc.mem_write(address, struct.pack('<%df' % len(values), *values))

    def word(self, address, value):
        self.uc.mem_write(address, struct.pack('<I', value))

    def capture(self, case):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
        chassis, modes, mode, wheels, owner = [HEAP + x for x in [0x1000, 0x2000, 0x3000, 0x4000, 0x8000]]
        self.values(HEAP + 0x338, case['core_center'])
        self.values(HEAP + 0x1c8, [case['core_mass']])
        self.word(HEAP + 0x1b8, chassis)
        self.word(chassis + 0xa4, wheels)
        self.word(chassis + 0xa8, wheels + 10 * 0x4b4)
        self.word(HEAP + 0x63c, modes)
        self.word(modes, mode)
        self.values(mode + 4, [case['full_mass']])
        for index in range(10):
            wheel = wheels + index * 0x4b4
            self.values(wheel + 0x1c, [case['wheel_masses'][index]])
            self.values(wheel + 0x18c, case['wheel_centers'][index])
        u.reg_write(r.UC_X86_REG_EBX, HEAP)
        u.emu_start(*COM, count=1000)
        if u.reg_read(r.UC_X86_REG_EIP) != COM[1]:
            raise ValueError('COM instruction budget')
        com = struct.unpack('<3I', u.mem_read(HEAP + 0x620, 12))
        self.word(chassis + 4, owner)
        self.values(owner + 0x20, [case['dt']])
        self.values(chassis + 0x120, case['timers'])
        u.reg_write(r.UC_X86_REG_ESI, chassis)
        u.emu_start(*TIMERS, count=100)
        if u.reg_read(r.UC_X86_REG_EIP) != TIMERS[1]:
            raise ValueError('timer instruction budget')
        timers = struct.unpack('<2I', u.mem_read(chassis + 0x120, 8))
        return dict(com_bits=com, timer_bits=timers)


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('--client', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    inspect_client(args.client)
    native = Preparation(args.client)
    rng = random.Random(1513)
    cases = []
    for index in range(256):
        case = dict(core_center=[rng.uniform(-100, 100) for _ in range(3)],
                    core_mass=rng.uniform(1, 80), full_mass=rng.uniform(1, 100),
                    wheel_masses=[rng.uniform(.01, 3) for _ in range(10)],
                    wheel_centers=[[rng.uniform(-100, 100) for _ in range(3)] for _ in range(10)],
                    timers=[[0., -0.], [.01, .5], [-.1, 1.]][index % 3], dt=.02)
        cases.append(dict(input=case, **native.capture(case)))
    args.output.write_text(json.dumps(dict(format='wot-vehicle-preparation-v1', cases=cases), indent=2), encoding='utf-8')
    print('Captured %d original COM/timer cases' % len(cases))


if __name__ == '__main__':
    main()
