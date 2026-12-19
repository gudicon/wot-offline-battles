#!/usr/bin/env python3
"""Audit accepted track-body motion plus its post-integration alignment.

Only fenced #1513 instructions run in x86 emulation; selected D3DX calls use
the existing owned math helper. No game process or world/contact producer runs.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_d3dx_math_0922 import Oracle, floats
from audit_native_frame_0922 import NativeFrame
from audit_native_lifecycle_0922 import NativeLifecycle, BODY, STEP, CLEAR, SAVE, REWIND
from audit_native_solver_0922 import HEAP, STACK
from inspect_client import inspect_client

ALIGN = (0xf8045d, 0xf80608)
TRACK = BODY - 0x1c
CHASSIS, CORE = HEAP + 0x6000, HEAP + 0x7000


class NativeTrackMotion(NativeLifecycle):
    def __init__(self, client, oracle):
        NativeFrame.__init__(self, client / 'WorldOfTanks.exe', oracle,
                             [STEP, CLEAR, SAVE, REWIND, ALIGN], {0x11c3c06: 0})
        import pefile
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in [(ALIGN[0], '8b4618'),
                                  (0xf804fa, '0f2f3d40baa501'),
                                  (0xf805ba, 'e80100ffff')]:
            if image.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('track update anchor mismatch: %x' % address)
        self.threshold = struct.unpack('<f', image.get_data(0x1a5ba40 - 0x400000, 4))[0]

    def update(self, initial, core_axis, dt, buffers):
        self.seed(initial)
        self.values(BODY + 0xc8, buffers)
        self.call(STEP, struct.unpack('<I', struct.pack('<f', dt))[0])
        if self.uc.reg_read(self.reg.UC_X86_REG_EAX) & 255 != 1:
            raise ValueError('track scenario requires accepted body motion')
        self.word(TRACK + 0x18, CHASSIS)
        self.word(CHASSIS + 0x60, CORE)
        self.values(CORE + 0x308, core_axis)
        self.word(STACK - 0x54, BODY)
        for register, value in [(self.reg.UC_X86_REG_EBP, STACK),
                                (self.reg.UC_X86_REG_ESP, STACK - 0x100),
                                (self.reg.UC_X86_REG_EDI, BODY),
                                (self.reg.UC_X86_REG_ESI, TRACK)]:
            self.uc.reg_write(register, value)
        self.run(ALIGN)
        return self.result()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--helper', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    rng = random.Random(1513)
    cases = []
    identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
    with Oracle(args.helper) as oracle:
        kernel = NativeTrackMotion(args.client, oracle)
        for i in range(256):
            quaternion = oracle.call(2, [rng.uniform(-1, 1) for _ in range(3)] + [rng.uniform(-3, 3)])
            matrix = floats(oracle.call(3, floats(quaternion)))
            initial = dict(
                basis=[matrix[j * 4:j * 4 + 3] for j in range(3)],
                center=[rng.uniform(-100, 100) for _ in range(3)],
                local_inverse_inertia=[[rng.uniform(.1, 2), 0., 0.],
                                       [0., rng.uniform(.1, 2), 0.],
                                       [0., 0., rng.uniform(.1, 2)]],
                inverse_mass=rng.uniform(.01, 2),
                linear_velocity=[rng.uniform(-3, 3) for _ in range(3)],
                angular_velocity=[rng.uniform(-1, 1) for _ in range(3)],
                normalization_count=[0, 1, 199, 200][i % 4], record_history=i % 8 != 0)
            core_axis = [rng.uniform(-1, 1) for _ in range(3)]
            if i < 8:
                initial.update(basis=identity, angular_velocity=[0., 0., 0.])
                core_axis = [[1., 0., 0.], [-1., 0., 0.], [0., 0., 0.],
                             [0., 1., 0.], [1., .00001, 0.], [1., .0001, 0.],
                             [1., .001, 0.], [-0., 0., -0.]][i]
            dt = rng.uniform(.001, .02)
            buffers = [rng.uniform(-2, 2) for _ in range(18)]
            if i < 8:
                buffers = [0.] * 18
            case = dict(initial=initial, core_axis=core_axis, dt=dt,
                        buffers=buffers, squared_threshold=kernel.threshold)
            cases.append(dict(**case, **kernel.update(initial, core_axis, dt, buffers)))
        profile = oracle.profile
    args.output.write_text(json.dumps(dict(format='wot-track-motion-profile-v1',
                                         profile=profile, cases=cases), allow_nan=False), encoding='utf-8')
    print('Captured %d accepted track-body updates and alignment tails' % len(cases))


if __name__ == '__main__':
    main()
