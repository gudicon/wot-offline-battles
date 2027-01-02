#!/usr/bin/env python3
"""Capture the original #1513 TrackChassis side-speed arithmetic only.

Fenced read-only x86 instructions project five physical wheel spins onto the
core axle, multiply by the selected radius and average. No game, allocator,
contact/physics simulation, native Python conversion or animator is executed.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import HEAP, STACK, NativeSolver
from inspect_client import inspect_client

INTERVAL = (0xf897b0, 0xf89865)
CHASSIS, MODE, MODES, AXIS, WHEELS = [HEAP + offset for offset in (0, 0x1000, 0x2000, 0x3000, 0x4000)]


class NativeTrackScroll(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [INTERVAL])
        import pefile
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        anchors = {
            INTERVAL[0]: '558bec56578bf9',
            0xf89805: 'f30f107060',
            0xf89820: 'f30f1040fc',
            0xf8983d: '0568090000',
            0xf8985c: 'f30f5ed0',
            # Reviewed after-pass publication and native property getters.
            0xf89440: 'e86b030000',
            0xf89445: 'd99f28010000',
            0xf8944f: 'e85c030000',
            0xf89455: 'd99f2c010000',
            0xf509f7: 'f30f108028010000',
            0xf50e27: 'f30f10802c010000',
            0x174b960: b'leftTrackScroll\0'.hex(),
            0x174b970: b'rightTrackScroll\0'.hex(),
        }
        for address, expected in anchors.items():
            data = bytes.fromhex(expected)
            if image.get_data(address - 0x400000, len(data)) != data:
                raise ValueError('track-scroll anchor mismatch: %x' % address)

    def speeds(self, axis, angular_velocities, radius):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000))
        def word(address, value):
            u.mem_write(address, struct.pack('<I', value))
        def values(address, value):
            u.mem_write(address, struct.pack('<%df' % len(value), *value))
        word(CHASSIS + 0x94, AXIS)
        word(CHASSIS + 0xa4, WHEELS)
        word(CHASSIS + 0xa8, WHEELS + 5 * 0x968)
        word(CHASSIS + 0xc4, MODES)
        word(MODES, MODE)
        values(MODE + 0x60, [radius])
        values(AXIS, axis)
        for index, velocity in enumerate(angular_velocities):
            values(WHEELS + index * 0x4b4 + 0x12c, velocity)
        result = []
        for side in range(2):
            u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
            u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
            u.reg_write(r.UC_X86_REG_ECX, CHASSIS)
            word(STACK - 0xfc, side)
            u.emu_start(*INTERVAL, count=256)
            if u.reg_read(r.UC_X86_REG_EIP) != INTERVAL[1]:
                raise ValueError('track-scroll instruction budget exhausted')
            result.append(struct.unpack('<I', u.mem_read(STACK - 0xfc, 4))[0])
        return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    kernel = NativeTrackScroll(args.client)
    rng = random.Random(1513)
    cases = []
    for index in range(256):
        row = dict(axis=[1., 0., 0.] if index < 4 else [rng.uniform(-1., 1.) for _ in range(3)],
                   angular_velocities=[[rng.uniform(-50., 50.) for _ in range(3)] for _ in range(10)],
                   radius=rng.uniform(0.1, 1.5))
        cases.append(dict(**row, result_bits=kernel.speeds(**row)))
    args.output.write_text(json.dumps(dict(format='wot-track-scroll-v1', cases=cases), allow_nan=False),
                           encoding='utf-8')
    print('Captured %d original track-scroll cases' % len(cases))


if __name__ == '__main__':
    main()
