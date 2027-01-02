#!/usr/bin/env python3
"""Audit track contact ray preparation and projection in bounded x86 emulation.

The shipped immutable #1513 instruction intervals execute over private scratch
objects. The collision-provider call, collision traversal, normal policy,
allocators, callbacks and game process do not run. Mount and final normal are
explicit boundary inputs. This is not a full contact-acquisition parity claim.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

PREFIX = (0xf7fbe5, 0xf7fd9d)
PROJECT = (0xf800ba, 0xf802d3)
WHEEL, FRAME, OWNER, CORE, MODE, MODES = [HEAP + n for n in (0, 0x1000, 0x2000, 0x3000, 0x4000, 0x5000)]


class NativeContact(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [PREFIX, PROJECT])

    def write(self, addr, values, kind='f'):
        self.uc.mem_write(addr, struct.pack('<%d%s' % (len(values), kind), *values))

    def words(self, addr, count):
        return list(struct.unpack('<%dI' % count, self.uc.mem_read(addr, count * 4)))

    def init(self):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000))
        u.mem_write(STACK - 0x400, bytes(0x800))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x200)
        u.reg_write(r.UC_X86_REG_EDI, WHEEL)
        u.reg_write(r.UC_X86_REG_ESI, FRAME)

    def run(self, interval):
        self.uc.emu_start(*interval, count=300)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != interval[1]:
            raise ValueError('track contact instruction budget exhausted')

    def evaluate(self, center, mount, up, radius, extension, normal, distance_fraction):
        self.init()
        self.write(WHEEL + 0x18c, center)
        self.write(WHEEL + 0x14, [radius])
        self.write(WHEEL + 0x18, [OWNER], 'I')
        self.write(WHEEL + 0x364, [-1.])
        self.write(OWNER + 0x60, [CORE], 'I')
        self.write(CORE + 0x638, [0, MODES], 'I')
        self.write(MODES, [MODE], 'I')
        self.write(MODE + 0xb8, [extension])
        self.write(FRAME + 0x10, up)
        self.write(STACK - 0x70, mount)
        self.run(PREFIX)
        out = dict(start_bits=self.words(STACK - 0x2c, 3),
                   direction_bits=self.words(STACK - 0x20, 3),
                   nominal_end_bits=[self.words(STACK - o, 1)[0] for o in (0x50, 0x54, 0x3c)],
                   nominal_distance_bits=self.words(STACK - 0x30, 1)[0],
                   query_distance_bits=self.words(STACK - 0x14, 1)[0])
        nominal = struct.unpack('<f', struct.pack('<I', out['nominal_distance_bits']))[0]
        distance = struct.unpack('<f', struct.pack('<f', nominal * distance_fraction))[0]
        out['distance'] = distance
        # Final normal and scalar hit distance are explicit provider/policy output.
        self.write(STACK - 0x10, normal)
        self.write(STACK - 0x40, [distance])
        self.write(STACK - 0x5c, [0], 'I')
        self.uc.reg_write(self.reg.UC_X86_REG_ESI, 2)
        self.run(PROJECT)
        active = self.uc.mem_read(WHEEL + 0x3c8, 1) != b'\0'
        out['active'] = active
        if active:
            out['contact_bits'] = self.words(WHEEL + 0x3cc, 9)
        return out


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    native = NativeContact(args.client)
    rng = random.Random(1513)
    cases = []
    for i in range(256):
        # Inputs already lie in the native frame; include nonunit basis rows and
        # nonunit blended normals so neither path can silently normalize them.
        up = [rng.uniform(-0.4, 0.4), rng.uniform(0.5, 1.2), rng.uniform(-0.4, 0.4)]
        case = dict(center=[rng.uniform(-100, 100) for _ in range(3)],
                    mount=[rng.uniform(-100, 100) for _ in range(3)], up=up,
                    radius=rng.uniform(0.1, 2), extension=rng.uniform(0, 0.5),
                    normal=[-up[0], up[1], -up[2]], distance_fraction=(i % 8) / 8.)
        result = native.evaluate(**case)
        cases.append(dict(**case, **result))
    args.output.write_text(json.dumps(dict(format='wot-track-contact-reference-v1', cases=cases), indent=2), encoding='utf-8')
    print('Audited %d native track ray/projection cases' % len(cases))


if __name__ == '__main__':
    main()
