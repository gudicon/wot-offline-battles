#!/usr/bin/env python3
"""Check loader box reduction and tuple radius against bounded #1513 code.

Does not execute the resource manager, allocators, Python bindings or game.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from bake_vehicle_model_bounds_0922 import bounding_radius, f32, loaded_bounds
from inspect_client import inspect_client

UNION = (0x97873f, 0x97886a)
RADIUS = (0xf44b12, 0xf44b66)


def bits(values):
    return list(struct.unpack('<%dI' % len(values), struct.pack('<%df' % len(values), *values)))


class NativeBounds(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [UNION, RADIUS])
        for address, anchor in [(UNION[0], '837d0800'), (RADIUS[0], 'f30f1045fc')]:
            if bytes(self.uc.mem_read(address, len(bytes.fromhex(anchor)))) != bytes.fromhex(anchor):
                raise ValueError('native model bounds anchor mismatch')

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))

    def run(self, interval):
        self.uc.reg_write(self.reg.UC_X86_REG_EBP, STACK)
        self.uc.reg_write(self.reg.UC_X86_REG_ESP, STACK - 0x1000)
        self.uc.reg_write(self.reg.UC_X86_REG_MXCSR, 0x1f80)
        self.uc.emu_start(*interval, count=150)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != interval[1]:
            raise ValueError('native bounds instruction budget exhausted')

    def evaluate(self, visual, bsp, cached):
        self.uc.mem_write(HEAP, bytes(0x1000))
        self.uc.mem_write(STACK - 0x1000, bytes(0x2000))
        self.write(HEAP + 0x200, visual[0])
        self.write(HEAP + 0x220, visual[1])
        self.write(HEAP + 0x408, [HEAP + 0x500], 'I')
        self.write(HEAP + 0x520, bsp[0] + bsp[1])
        for offset, value in [(8, 1), (-0x1d8, HEAP), (-0x1f0, HEAP + 0x220),
                              (-0x208, HEAP + 0x400)]:
            self.write(STACK + offset, [value], 'I')
        self.uc.mem_write(STACK - 0x1e6, bytes([int(not cached)]))
        self.uc.reg_write(self.reg.UC_X86_REG_EAX, HEAP + 0x200)
        self.run(UNION)
        box = list(struct.unpack('<6f', self.uc.mem_read(HEAP + 0x30, 24)))
        lo, hi = box[:3], box[3:]
        for offset, value in [(-4, lo[1]), (8, lo[0]), (-8, lo[2]),
                              (-0xc, hi[0]), (-0x10, hi[1]), (-0x14, hi[2])]:
            self.write(STACK + offset, [value])
        self.run(RADIUS)
        radius = self.uc.reg_read(self.reg.UC_X86_REG_XMM0) & 0xffffffff
        return bits(box) + [radius]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args()
    inspect_client(args.client)
    native = NativeBounds(args.client)
    rng = random.Random(1513)
    cases = []
    for i in range(256):
        def box():
            pairs = [sorted([f32(rng.uniform(-8, 8)), f32(rng.uniform(-8, 8))]) for _ in range(3)]
            return [[p[0] for p in pairs], [p[1] for p in pairs]]
        visual, bsp = box(), box()
        if i < 4:
            visual, bsp = [[-0., -2., -3.], [0., 4., 5.]], [[0., -1., -4.], [-0., 3., 6.]]
        cached = bool(i % 2)
        expected = native.evaluate(visual, bsp, cached)
        result = loaded_bounds(visual, bsp, bsp_cache_hit=cached)
        actual = bits(result[0] + result[1] + [bounding_radius(result)])
        if actual != expected:
            raise ValueError('native loader bounds differ at case %d: %r != %r' % (i, actual, expected))
        cases.append(dict(visual=visual, bsp=bsp, bsp_cache_hit=cached, bits=expected))
    args.output.write_text(json.dumps(dict(format='wot-model-bounds-audit-v1', cases=cases), indent=2))
    print('Verified %d native loader box/radius cases' % len(cases))


if __name__ == '__main__':
    main()
