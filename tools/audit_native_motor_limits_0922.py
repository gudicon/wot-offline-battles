#!/usr/bin/env python3
"""Audit Tank engine phase call ordering and complete speed-limit selection.

Original bounded instructions execute both selected-mode helper functions.
Refresh/control/torque/row calls are recorded at their audited boundaries.
Parent preparation, chassis pose work, row preparation and integration are
outside this capture. No game process or native allocator is executed.
"""
import argparse
import json
from pathlib import Path
import random
import struct
from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

START, END = 0xf91565, 0xf91831
TANK, ENGINE, EMODES, EMODE, VMODES, VMODE, CHASSIS, CMODES, CMODE = [
    HEAP + i * 0x1000 for i in range(9)]


class NativeLimits(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [(START, END),
            (0xf9187d, 0xf9187e), (0xf857b0, 0xf85813), (0xf90fe0, 0xf91008)])
        import unicorn
        def calls(u, address, size, _):
            if address == 0xf9187d:
                u.emu_stop()
                return
            if address not in (0xf91576, 0xf91582, 0xf9158e, 0xf917ea, 0xf91821, 0xf9182c):
                return
            sp = u.reg_read(self.reg.UC_X86_REG_ESP)
            argc, width = 0, 5
            if address == 0xf91576:
                self.events.append(['refresh', self.words(sp, 1)[0]])
                argc = 1
            elif address == 0xf91582:
                self.events.append(['control', self.words(sp, 1)[0]])
                self.write(TANK + 0x24, [self.gear], 'I')
                argc, width = 1, 3
            elif address == 0xf9158e:
                self.events.append(['torque', self.words(sp, 1)[0]])
                argc = 1
            elif address in (0xf917ea, 0xf91821):
                self.events.append(['limit', *self.words(sp, 3)])
                argc = 3
            else:
                self.events.append(['minimum'])
            u.reg_write(self.reg.UC_X86_REG_ESP, sp + argc * 4)
            u.reg_write(self.reg.UC_X86_REG_EIP, address + width)
        self.uc.hook_add(unicorn.UC_HOOK_CODE, calls)
        for address, expected in [(START, '837f2403'), (0xf857b0, '558bec8b4508'),
                                   (0xf90fe0, '558bec8b4508')]:
            if bytes(self.uc.mem_read(address, len(bytes.fromhex(expected)))) != bytes.fromhex(expected):
                raise ValueError('motor phase anchor mismatch: %x' % address)

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))

    def words(self, address, count):
        return list(struct.unpack('<%dI' % count, self.uc.mem_read(address, count * 4)))

    def evaluate(self, c):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000))
        u.mem_write(STACK - 0x1000, bytes(0x2000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        u.reg_write(r.UC_X86_REG_FPCW, 0x027f)
        self.write(TANK + 0x1b8, [CHASSIS, 0, ENGINE], 'I')
        self.write(TANK + 0x638, [0, VMODES], 'I'); self.write(VMODES, [VMODE], 'I')
        self.write(ENGINE + 0x32c, [0, EMODES], 'I'); self.write(EMODES, [EMODE], 'I')
        self.write(CHASSIS + 0xc0, [0, CMODES], 'I'); self.write(CMODES, [CMODE], 'I')
        self.write(TANK + 0x24, [c['gear_before']], 'I')
        self.write(TANK + 0x10, [c['effective_signals']], 'I')
        u.mem_write(TANK + 0x1b, bytes([int(c['requested_forward']), int(c['requested_backward'])]))
        self.write(TANK + 0x2e4, c['linear_velocity']); self.write(TANK + 0x328, c['forward'])
        self.write(EMODE + 0xc, c['engine_targets']); self.write(EMODE + 0x28, [c['engine_field_28']])
        self.write(VMODE + 0x50, c['speed_limits'] + [c['hard_multiplier'], c['overspeed_gain']])
        self.write(VMODE, c['vehicle_factors'])
        for offset, value in zip((0x60, 0x68, 0xa4), c['chassis_factors']):
            self.write(CMODE + offset, [value])
        self.write(STACK + 8, [int(c['additional'])], 'I')
        self.gear, self.events = c['gear'], []
        for reg, value in ((r.UC_X86_REG_EDI, TANK), (r.UC_X86_REG_EBP, STACK),
                           (r.UC_X86_REG_ESP, STACK - 0x100)):
            u.reg_write(reg, value)
        u.emu_start(START, END, count=400)
        if u.reg_read(r.UC_X86_REG_EIP) not in (END, 0xf9187d):
            raise ValueError('motor phase instruction budget exhausted')
        return self.events


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args(); inspect_client(args.client)
    native, rng, cases = NativeLimits(args.client), random.Random(1513), []
    vec = lambda: [rng.uniform(-5, 5) for _ in range(3)]
    for i in range(768):
        c = dict(additional=i % 13 == 0, gear=i % 5, gear_before=(i // 5) % 4,
            effective_signals=(i // 20) % 16, requested_forward=bool(i & 2),
            requested_backward=bool(i & 4), linear_velocity=vec(), forward=vec(),
            engine_targets=[rng.uniform(10, 500) for _ in range(3)],
            speed_limits=[rng.uniform(.1, 10) for _ in range(3)],
            hard_multiplier=rng.uniform(.5, 2), overspeed_gain=rng.uniform(0, 2),
            vehicle_factors=[rng.uniform(.1, 2) for _ in range(2)],
            chassis_factors=[rng.uniform(.1, 2) for _ in range(3)], engine_field_28=rng.uniform(.1, 2))
        if i < 64:
            c.update(forward=[0., 0., 1.], linear_velocity=[0., 0., [0., 10., -10., 10.000001][i % 4]],
                     speed_limits=[10., 5., 3.])
        cases.append(dict(input=c, events=native.evaluate(c)))
    args.output.write_text(json.dumps(dict(format='wot-motor-limits-v1', cases=cases), indent=2))
    print('Captured %d native motor phase cases' % len(cases))


if __name__ == '__main__':
    main()
