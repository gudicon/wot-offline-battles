#!/usr/bin/env python3
"""Audit #1513 per-wheel mass and the wheel constructor's tensor block.

Original 0xf8802e..0xf8805e divides the separately narrowed chassis mass;
0xf7f6e9..0xf7f7a4 publishes mass, constructs/inverts the tensor and refreshes
world inertia. D3DX calls use the existing owned system-math helper, retaining
its same-host profile. Poses and scalar mode fields are explicit inputs.
Allocators, placement, history initialization and the rest of chassis setup
are excluded. No game process is launched.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_d3dx_math_0922 import Oracle, bits, floats
from audit_native_engine_reset_0922 import NativeReset
from audit_native_solver_0922 import HEAP, STACK
from inspect_client import inspect_client

MASS = (0xf8802e, 0xf8805e)
TENSOR = (0xf7f6e9, 0xf7f7a4)
WHEEL = HEAP + 0x1000
BODY = WHEEL + 0x1c
MODE = HEAP + 0x3000


class NativeWheelMass(NativeReset):
    def __init__(self, client, oracle):
        super().__init__(client, oracle, [MASS, TENSOR])
        import pefile
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        anchors = {
            MASS[0]: '8b819c010000',
            TENSOR[0]: 'f30f10552c',
            0xf7f6fd: 'f30f594d30',
            0xf7f710: 'f30f595534',
            0x14b00a0: struct.pack('<f', 0.25).hex(),
            0x14ae8e4: struct.pack('<f', 0.5).hex(),
            0x174d7f0: b'wheelInertiaFactor\0'.hex(),
            0x174d804: b'wheelFwdInertiaFactor\0'.hex(),
            # Reader assignments and vector insertion preserve argument order.
            0xf82471: 'f30f1186a4000000',
            0xf824a8: 'f30f1186a8000000',
            0xf8244b: '68f0d77401',
            0xf82482: '6804d87401',
            0xf823b1: 'c7869c01000005000000',
            0xf8803f: '8d81a4000000',
            0xf88049: '8d81a8000000',
            0xf867b9: 'e8c28affff',
        }
        for address, expected in anchors.items():
            if image.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('wheel mass anchor mismatch: %x' % address)

    def apply(self, chassis_mass, radius, inertia_factor, forward_inertia_factor, basis):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x8000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
        self.word(MODE + 0x19c, 5)
        self.values(MODE + 0x64, [chassis_mass])
        u.reg_write(r.UC_X86_REG_ECX, MODE)
        self.run(MASS)
        mass_word = u.reg_read(r.UC_X86_REG_XMM1) & 0xffffffff
        self.word(STACK + 0x2c, mass_word)
        self.values(STACK + 0x30, [inertia_factor, forward_inertia_factor])
        self.values(WHEEL + 0x14, [radius])
        self.values(BODY, [7., 9.])
        self.matrix(BODY + 0x48, [[3., 1., 2.], [1., 4., 5.], [2., 5., 6.]])
        self.matrix(BODY + 0x140, basis)
        self.matrix(BODY + 0x180, [[basis[j][i] for j in range(3)] for i in range(3)])
        self.word(STACK - 0x54, WHEEL)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
        u.reg_write(r.UC_X86_REG_ESI, BODY)
        u.reg_write(r.UC_X86_REG_EDI, WHEEL)
        self.run(TENSOR)

        def words(offset, count):
            return list(struct.unpack('<%dI' % count, u.mem_read(BODY + offset, count * 4)))
        return dict(mass_bits=words(0, 2),
                    local_bits=[w for row in range(3) for w in words(0x48 + row * 16, 3)],
                    world_bits=[w for row in range(3) for w in words(0x88 + row * 16, 3)])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--helper', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    rng = random.Random(1513)
    narrow = lambda value: floats([bits(value)])[0]
    cases = []
    with Oracle(args.helper) as oracle:
        kernel = NativeWheelMass(args.client, oracle)
        for index in range(256):
            axis = [rng.uniform(-1, 1) for _ in range(3)]
            matrix = floats(oracle.call(3, floats(oracle.call(2, axis + [rng.uniform(-3, 3)]))))
            row = dict(
                chassis_mass=narrow([0.5, 1., rng.uniform(0.1, 80.)][index % 3]),
                radius=narrow(rng.uniform(0.1, 1.8)),
                inertia_factor=narrow([1.5, rng.uniform(0.2, 5.)][index % 2]),
                forward_inertia_factor=narrow([3., rng.uniform(0.2, 5.)][index % 2]),
                basis=[[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]] if index < 4 else
                [matrix[j * 4:j * 4 + 3] for j in range(3)])
            cases.append(dict(input=row, **kernel.apply(**row)))
        profile = oracle.profile
    args.output.write_text(json.dumps(dict(format='wot-wheel-mass-reference-v1',
                                           profile=profile, cases=cases), allow_nan=False),
                           encoding='utf-8')
    print('Captured %d original wheel mass and tensor applications' % len(cases))


if __name__ == '__main__':
    main()
