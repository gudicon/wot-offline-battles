#!/usr/bin/env python3
"""Capture fenced #1513 Anchor admission and Anchor/Rail row descriptors.

Stops before registration, allocation, callbacks or solving. The virtual idle
predicate is an explicit input; no game process is launched.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

ANCHOR = (0xf96f46, 0xf97085)
RAIL = (0xf977d3, 0xf97911)
PREDICATE = 0xf96f84


class HelperRows(NativeSolver):
    def __init__(self, client, extra_ranges=()):
        import pefile
        pe = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in {ANCHOR[0]: '8b4e08', RAIL[0]: '80ba1006000000'}.items():
            if pe.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('helper preparation anchor mismatch: %x' % address)
        super().__init__(client / 'WorldOfTanks.exe',
                         [(ANCHOR[0], ANCHOR[1] + 5), (RAIL[0], RAIL[1] + 5), *extra_ranges])
        import unicorn

        def predicate(uc, address, size, unused):
            if address == 0xf96f82:
                uc.reg_write(self.reg.UC_X86_REG_EAX, self.idle)
                uc.reg_write(self.reg.UC_X86_REG_EIP, PREDICATE)
            if address in (ANCHOR[1], RAIL[1]):
                uc.emu_stop()
        self.uc.hook_add(unicorn.UC_HOOK_CODE, predicate)

    def words(self, address, values):
        self.uc.mem_write(address, struct.pack('<%dI' % len(values), *values))

    def floats(self, address, values):
        self.uc.mem_write(address, struct.pack('<%df' % len(values), *values))

    def capture(self, case):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
        helper, vehicle, engine, chassis, modes, mode, cmodes, cmode = [
            HEAP + x for x in [0x1000, 0x2000, 0x3000, 0x4000,
                              0x5000, 0x6000, 0x7000, 0x8000]]
        self.words(helper + 8, [vehicle])
        self.words(vehicle, [HEAP + 0x9000, case['core_mode'], 0, case['requested']])
        self.words(vehicle + 0x1c0, [engine])
        self.words(vehicle + 0x1b8, [chassis])
        u.mem_write(engine + 0x308, bytes([case['motor_enabled']]))
        self.floats(engine + 0x310, [case['power_factor']])
        self.floats(vehicle + 0x2e4, case['velocity'])
        self.floats(vehicle + 0x308, case['basis'][0])
        self.floats(vehicle + 0x318, case['basis'][1])
        self.floats(vehicle + 0x328, case['basis'][2])
        self.floats(vehicle + 0x620, case['com'])
        self.floats(helper + 0x20, [case['cache']])
        u.reg_write(r.UC_X86_REG_ESI, helper)
        self.idle = case['idle_predicate']
        u.emu_start(ANCHOR[0], 0xf9709e, count=1000)
        end = u.reg_read(r.UC_X86_REG_EIP)
        if end not in (ANCHOR[1], 0xf9709e):
            raise ValueError('unexpected Anchor stop: %x' % end)
        descriptor = lambda: dict(
            axis_bits=list(struct.unpack('<3I', u.mem_read(STACK - 0x64, 12))),
            anchor_bits=list(struct.unpack('<3I', u.mem_read(STACK - 0x54, 12))),
            cache_bits=struct.unpack('<I', u.mem_read(STACK - 0x14, 4))[0],
            kind=u.mem_read(STACK - 0x24, 1)[0])
        anchor = descriptor() if end == ANCHOR[1] else None
        self.words(chassis + 0xc0, [0, cmodes])
        self.words(cmodes, [cmode])
        self.words(vehicle + 0x638, [0, modes])
        self.words(modes, [mode])
        self.floats(cmode + 0x6c, [case['clearance']])
        self.floats(cmode + 0x74, [case['penetration']])
        self.floats(mode + 0x48, [case['offset']])
        self.floats(helper + 0x14, [case['cache']])
        u.mem_write(vehicle + 0x610, bytes([case['flag_610']]))
        u.reg_write(r.UC_X86_REG_EDX, vehicle)
        u.reg_write(r.UC_X86_REG_EDI, helper)
        u.reg_write(r.UC_X86_REG_EBX, helper + 4)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
        u.emu_start(*RAIL, count=1000)
        if u.reg_read(r.UC_X86_REG_EIP) != RAIL[1]:
            raise ValueError('unexpected Rail stop')
        return dict(anchor=anchor, rail=descriptor())


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('--client', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    inspect_client(args.client)
    native = HelperRows(args.client)
    rng = random.Random(1513)
    cases = []
    for index in range(384):
        speed = [0., 0.0001, -0.0001, 0.00010001, -2., 20.][index % 6]
        case = dict(core_mode=rng.randrange(3), requested=rng.randrange(16),
                    motor_enabled=bool(rng.getrandbits(1)),
                    power_factor=[0., .0009999, .001, .2][index % 4],
                    idle_predicate=bool(rng.getrandbits(1)),
                    velocity=[rng.uniform(-10, 10), rng.uniform(-10, 10), speed],
                    basis=[[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                    com=[rng.uniform(-100, 100) for _ in range(3)],
                    cache=rng.uniform(-5, 5), flag_610=bool(index & 4),
                    clearance=rng.uniform(.1, 2), penetration=rng.uniform(0, .2),
                    offset=rng.uniform(-1, 1))
        if index >= 192:
            case['basis'] = [[rng.uniform(-1, 1) for _ in range(3)] for _ in range(3)]
        cases.append(dict(input=case, **native.capture(case)))
    args.output.write_text(json.dumps(dict(format='wot-helper-rows-v1', cases=cases), indent=2), encoding='utf-8')
    print('Captured %d original helper row cases' % len(cases))


if __name__ == '__main__':
    main()
