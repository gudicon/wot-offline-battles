#!/usr/bin/env python3
"""Capture original wheel-lock admission/descriptors after chassis initialization.

Stops before either row-preparation call. Global 0x2131b14 is seeded only in
private emulated memory. No game, allocator or native callback is executed.
"""
import argparse
import json
from pathlib import Path
import random

from audit_native_axle_rows_0922 import NativeAxle, INIT, CHASSIS, FRAME, CORE, WHEEL, MODES, MODE
from audit_native_solver_0922 import HEAP, STACK
from inspect_client import inspect_client

START, END = 0xf8738d, 0xf874eb
BRAKE, LOCK = 0xf8742f, 0xf874cc
CONTROLS = HEAP + 0x8000


class NativeLock(NativeAxle):
    def __init__(self, client):
        super().__init__(client, [(START, END)])
        import unicorn
        self.uc.hook_add(unicorn.UC_HOOK_CODE,
                         lambda u, a, size, _: u.emu_stop() if a in (BRAKE, LOCK) else None)
        if bytes(self.uc.mem_read(START, 6)) != bytes.fromhex('8b86b4000000'):
            raise ValueError('wheel lock instruction anchor mismatch')

    def evaluate(self, c):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000))
        u.mem_write(STACK - 0x1000, bytes(0x2000))
        self.write(CHASSIS + 0x90, [CORE, FRAME], 'I')
        self.write(CHASSIS + 0xc0, [0, MODES], 'I')
        self.write(MODES, [MODE], 'I')
        self.write(CHASSIS + 0xb4, [CONTROLS], 'I')
        for i, axis in enumerate([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]):
            self.write(FRAME + 16 * i, axis + [0.])
        self.write(WHEEL + 0x15c, c['axis'])
        self.write(WHEEL + 0x348, [c['side']], 'I')
        self.write(WHEEL + 0x49c, [c['cache']])
        u.mem_write(WHEEL + 0x3c8, bytes([int(c['contact'])]))
        for i, brake in enumerate(c['brakes']):
            self.write(CONTROLS + 28 * i + 8, [brake])
        for offset, flag in ((0x137, c['turning']), (0x139, c['low_forward_speed'])):
            u.mem_write(CHASSIS + offset, bytes([int(flag)]))
        u.mem_write(0x2131b14, bytes([int(c['force_lock'])]))
        u.reg_write(r.UC_X86_REG_ECX, CHASSIS)
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        u.emu_start(*INIT, count=200)
        if u.reg_read(r.UC_X86_REG_EIP) != INIT[1]:
            raise ValueError('wheel lock initialization budget exhausted')
        # f87352..f87355 publishes this local before entering the wheel loop.
        self.write(u.reg_read(r.UC_X86_REG_EBP) - 0x1b4, [CHASSIS + 4], 'I')
        u.reg_write(r.UC_X86_REG_EDI, WHEEL)
        u.emu_start(START, END, count=150)
        stop = u.reg_read(r.UC_X86_REG_EIP)
        if stop in (BRAKE, END):
            return None
        if stop != LOCK:
            raise ValueError('wheel lock instruction budget exhausted')
        pointer, error = self.words(u.reg_read(r.UC_X86_REG_ESP), 2)
        return dict(coefficients=self.words(pointer, 12), bounds=self.words(pointer + 0x38, 2),
                    kind=self.words(pointer + 0x44, 1)[0], cache=self.words(pointer + 0x50, 1)[0],
                    softness=self.words(pointer + 0x54, 1)[0], flags=self.words(pointer + 0x5c, 1)[0],
                    error=error, wheel=self.words(pointer + 0x30, 1)[0] == WHEEL + 0x1c,
                    other=self.words(pointer + 0x34, 1)[0])


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args()
    inspect_client(args.client)
    native = NativeLock(args.client)
    rng = random.Random(1513)
    cases = []
    for i in range(256):
        c = dict(axis=[rng.uniform(-1, 1) for _ in range(3)], cache=rng.uniform(-2, 2),
                 side=i % 2, brakes=[0., 0.], turning=bool(i & 2),
                 low_forward_speed=bool(i & 4), force_lock=bool(i & 8), contact=bool(i & 16))
        c['brakes'][c['side']] = [0., -0., -1., .1][(i // 32) % 4]
        c['brakes'][1 - c['side']] = 5.
        cases.append(dict(input=c, result=native.evaluate(c)))
    args.output.write_text(json.dumps(dict(format='wot-wheel-lock-v1', cases=cases), indent=2))
    print('Captured %d native wheel lock cases' % len(cases))


if __name__ == '__main__':
    main()
