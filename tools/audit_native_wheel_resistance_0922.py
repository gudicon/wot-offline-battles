#!/usr/bin/env python3
"""Capture #1513 wheel resistance arithmetic in bounded private x86 emulation.

Runs contact admission and the original tail after grip/side-record copying.
Runtime globals are seeded only in the private emulator, never on disk or in
a game process. This does not audit the preceding grip producer or lock-row
construction, and does not establish effective stock global settings.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

ADMIT = (0xf89a1f, 0xf89a2d)
TAIL = (0xf89bb7, 0xf89dbd)
HANDLE = (0xf78b30, 0xf78b4e)
CHASSIS, WHEEL, MODES, MODE, OWNER, ROWS, HANDLES = [
    HEAP + i for i in (0, 0x1000, 0x2000, 0x2100, 0x3000, 0x4000, 0x5000)]


class NativeResistance(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe',
                         [ADMIT, TAIL, HANDLE, (0xf89dc5, 0xf89dcb)])
        import unicorn
        self.uc.hook_add(unicorn.UC_HOOK_CODE,
                         lambda u, a, size, _: u.emu_stop() if a == 0xf89dc5 else None)
        for address, expected in [(TAIL[0], 'f30f1045cc'),
                                  (ADMIT[0], '8a87c8030000')]:
            if bytes(self.uc.mem_read(address, len(bytes.fromhex(expected)))) != bytes.fromhex(expected):
                raise ValueError('wheel resistance anchor mismatch: %x' % address)

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))

    def evaluate(self, c, indirect):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000))
        u.mem_write(STACK - 0x1000, bytes(0x2000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        u.reg_write(r.UC_X86_REG_FPCW, 0x027f)
        self.write(0x2131b00, [c[k] for k in
            ('slope_threshold', 'slope_start', 'slope_end', 'slope_factor')])
        self.write(CHASSIS + 0x14, [c['ground_factor']])
        self.write(CHASSIS + 0x84, [c['rolling_friction']])
        self.write(CHASSIS + 0xc0, [0, MODES], 'I')
        self.write(MODES, [MODE], 'I')
        self.write(MODE + 0x60, [c['mode_factor']])
        self.write(WHEEL + 0x15c, c['axis'])
        self.write(WHEEL + 0x12c, c['angular_velocity'])
        self.write(WHEEL + 0xf0, c['initial_torque'])
        self.write(WHEEL + 0x3e4, c['contact_normal'])
        u.mem_write(WHEEL + 0x3c8, bytes([int(c['contact'])]))
        self.write(WHEEL + 0x430, [c['normal_cache']])
        self.write(WHEEL + 0x434, [0 if indirect else 0xffffffff, OWNER], 'I')
        self.write(OWNER + 0xb8, [HANDLES], 'I')
        self.write(HANDLES + 0x4c, [c['normal_cache']])
        self.write(WHEEL + 0x4a0, [0 if c['has_lock_row'] else 0xffffffff], 'I')
        self.write(CHASSIS + 4, [OWNER], 'I')
        # A real descriptor handle resolves to ROWS + index*0x9c.
        self.write(HANDLES + 0x30, [HEAP + 0x6000, 1], 'I')
        self.write(HEAP + 0x6000, [ROWS], 'I')
        self.write(ROWS + 0x9c + 0x60, [-7., 7.])
        self.write(STACK - 0x18, [c['core_up_y']])
        self.write(STACK - 0x34, [c['brake']])
        self.write(STACK - 0x3c, [c['ratio']])
        for reg, value in [(r.UC_X86_REG_EBP, STACK),
                           (r.UC_X86_REG_ESP, STACK - 0x100),
                           (r.UC_X86_REG_ESI, WHEEL), (r.UC_X86_REG_EDI, WHEEL)]:
            u.reg_write(reg, value)
        u.emu_start(*ADMIT, count=10)
        stop = u.reg_read(r.UC_X86_REG_EIP)
        if stop == ADMIT[1]:
            u.reg_write(r.UC_X86_REG_EDI, CHASSIS)
            u.emu_start(*TAIL, count=250)
            if u.reg_read(r.UC_X86_REG_EIP) != TAIL[1]:
                raise ValueError('wheel resistance instruction budget exhausted')
        elif stop != 0xf89dc5:
            raise ValueError('wheel resistance admission budget exhausted')
        words = lambda a, n: list(struct.unpack('<%dI' % n, u.mem_read(a, n * 4)))
        return dict(torque_bits=words(WHEEL + 0xf0, 3),
                    bounds_bits=words(ROWS + 0x9c + 0x60, 2))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args()
    inspect_client(args.client)
    native = NativeResistance(args.client)
    rng = random.Random(1513)
    cases = []
    vector = lambda: [rng.uniform(-1, 1) for _ in range(3)]
    for i in range(384):
        c = dict(contact=i % 11 != 0, ratio=[-2., 0., 2.][i % 3],
                 brake=[0., -1., 1.][(i // 3) % 3], axis=vector(), contact_normal=vector(),
                 angular_velocity=vector(), normal_cache=[-4., 0., 3.][(i // 9) % 3],
                 initial_torque=vector(),
                 ground_factor=rng.uniform(.001, .05), has_lock_row=bool(i & 1),
                 core_up_y=[0., 1., 2.][(i // 7) % 3],
                 rolling_friction=rng.uniform(-1, 3), mode_factor=rng.uniform(.1, 4),
                 slope_threshold=1., slope_start=-.2, slope_end=.4,
                 slope_factor=rng.uniform(.1, 5))
        if i < 24:
            c.update(contact=True, brake=0., axis=[1., 0., 0.],
                     angular_velocity=[[0., 0., 0.], [2., 0., 0.], [-2., 0., 0.]][i % 3],
                     normal_cache=3., rolling_friction=.7)
        cases.append(dict(input=c, indirect=bool(i & 2), **native.evaluate(c, bool(i & 2))))
    # A flat contact with the observed zero-span globals reaches 0/0 once
    # core up-Y becomes negative. Native MAXSS then selects +0, not NaN.
    for locked in (False, True):
        for factor in (0., 1., 2.):
            c = dict(contact=True, ratio=1., brake=0., axis=[1., 0., 0.],
                     contact_normal=[0., 1., 0.], angular_velocity=[2., 0., 0.],
                     normal_cache=3., initial_torque=[0., 0., 0.], ground_factor=.01,
                     has_lock_row=locked, core_up_y=-.01,
                     rolling_friction=.7, mode_factor=.4,
                     slope_threshold=0., slope_start=0., slope_end=0.,
                     slope_factor=factor)
            cases.append(dict(input=c, indirect=False, **native.evaluate(c, False)))
    args.output.write_text(json.dumps(dict(format='wot-wheel-resistance-v1', cases=cases), indent=2))
    print('Captured %d native wheel resistance cases' % len(cases))


if __name__ == '__main__':
    main()
