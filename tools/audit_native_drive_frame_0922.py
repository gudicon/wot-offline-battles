#!/usr/bin/env python3
"""Capture Tank pre-planner chassis flags, with explicit post-parent motion.

Runs f910e2..f91159, its complete f85820 turn predicate, then f895f3..f89699.
Does not execute the preceding Vehicle/Chassis parent preparation, COM aggregate,
timer updates, allocator or game. No native function is replaced by a hook.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

TANK, ENGINE, CHASSIS, CONTROLS, BODY, FRAME, MODES, MODE = [HEAP + i * 0x1000 for i in range(8)]
TANK_FLAGS = (0xf910e2, 0xf91159)
CHASSIS_FLAGS = (0xf895f3, 0xf89699)


class NativeFrame(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [TANK_FLAGS, CHASSIS_FLAGS, (0xf85820, 0xf85890)])
        for address, anchor in [(TANK_FLAGS[0], '8b87c0010000'),
                                (CHASSIS_FLAGS[0], '8a450c'), (0xf85820, '568bf133c9')]:
            if bytes(self.uc.mem_read(address, len(bytes.fromhex(anchor)))) != bytes.fromhex(anchor):
                raise ValueError('native drive frame anchor mismatch')

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))

    def run(self, interval):
        self.uc.emu_start(*interval, count=250)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != interval[1]:
            raise ValueError('native drive frame instruction budget exhausted')

    def evaluate(self, c):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x9000))
        u.mem_write(STACK - 0x1000, bytes(0x2000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        self.write(TANK + 4, [c['core_mode']], 'I')
        self.write(TANK + 0xc, [c['requested']], 'I')
        self.write(TANK + 0x1b8, [CHASSIS, 0, ENGINE], 'I')
        u.mem_write(ENGINE + 0x308, bytes([int(c['motor_enabled'])]))
        self.write(CHASSIS + 0xb4, [CONTROLS, CONTROLS + 56], 'I')
        for i, flag in enumerate(c['side_brakes']):
            u.mem_write(CONTROLS + i * 28 + 12, bytes([int(flag)]))
        self.write(TANK + 0x2d8, c['angular_velocity'])
        self.write(TANK + 0x318, c['up'])
        u.reg_write(r.UC_X86_REG_EDI, TANK)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x800)
        self.run(TANK_FLAGS)
        arguments = bytes(u.mem_read(u.reg_read(r.UC_X86_REG_ESP), 12))
        self.write(CHASSIS + 0x60, [TANK], 'I')
        self.write(CHASSIS + 0x90, [BODY, FRAME], 'I')
        self.write(TANK + 0x638, [0, MODES], 'I')
        self.write(MODES, [MODE], 'I')
        self.write(MODE + 0x40, [c['reverse_speed_threshold']])
        self.write(BODY + 0x11c, c['linear_velocity'])
        self.write(FRAME + 0x20, c['forward'])
        u.mem_write(STACK + 0xc, arguments)
        self.write(STACK - 4, [CHASSIS], 'I')
        u.reg_write(r.UC_X86_REG_EDI, CHASSIS)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        self.run(CHASSIS_FLAGS)
        return [bool(v) for v in u.mem_read(CHASSIS + 0x134, 6)]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args()
    inspect_client(args.client)
    native = NativeFrame(args.client)
    rng = random.Random(1513)
    cases = []
    for i in range(1024):
        vec = lambda: [rng.uniform(-3, 3) for _ in range(3)]
        c = dict(requested=[*range(16), 16, 255, 0x80000000][i % 19],
            core_mode=(i // 19) % 2, motor_enabled=bool(i & 32),
            side_brakes=[bool(i & 64), bool(i & 128)],
            reverse_speed_threshold=rng.uniform(0, 2), angular_velocity=vec(), up=vec(),
            linear_velocity=vec(), forward=vec())
        if i < 64:
            c.update(angular_velocity=[0., [-1., 0., 1., -0.][i % 4], 0.], up=[0., 1., 0.],
                     forward=[0., 0., 1.], linear_velocity=[0., 0., [0., 1., 1.000001, -1.][i % 4]],
                     reverse_speed_threshold=.5)
        cases.append(dict(input=c, flags=native.evaluate(c)))
    args.output.write_text(json.dumps(dict(format='wot-drive-frame-v1', cases=cases), indent=2))
    print('Captured %d native Tank pre-step flag cases' % len(cases))


if __name__ == '__main__':
    main()
