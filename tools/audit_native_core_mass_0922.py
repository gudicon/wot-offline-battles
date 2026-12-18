#!/usr/bin/env python3
"""Audit the core mass and inertia block of Vehicle mode application 0xf84370.

Original instructions 0xf8438a..0xf844e0 run from a read-only image, after the
leading virtual call and before Engine mode application. The D3DX scaling and
inverse calls use the same reviewed bridge as the Engine reset audit, so
results cover this installed D3DX/CPU profile. Mode fields and the stored
transposed basis are explicit inputs. No game process is launched.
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

BLOCK = (0xf8438a, 0xf844e0)
VEHICLE = HEAP + 0x1000
CHASSIS = HEAP + 0x3000
CHASSIS_MODE = HEAP + 0x3400
VEHICLE_MODE = HEAP + 0x3800
BODY = VEHICLE + 0x1c8


class NativeCoreMass(NativeReset):
    def __init__(self, client, oracle):
        super().__init__(client, oracle, [BLOCK])
        import pefile
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, value in [(BLOCK[0], '8b83b8010000'), (BLOCK[1], '8b8bc0010000'),
                               (0x150ea34, 'abaaaa3d')]:
            if image.get_data(address - 0x400000, len(bytes.fromhex(value))) != bytes.fromhex(value):
                raise ValueError('core mass anchor mismatch: %x' % address)

    def apply(self, full_mass, chassis_mass_fraction, inertia_factors, hull_size, basis):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x8000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        self.word(VEHICLE + 0x1b8, CHASSIS)
        self.word(CHASSIS + 0xc0, 1)
        self.word(CHASSIS + 0xc4, CHASSIS + 0x100)
        self.word(CHASSIS + 0x108, CHASSIS_MODE)
        self.values(CHASSIS_MODE + 0x68, [chassis_mass_fraction])
        self.word(VEHICLE + 0x638, 1)
        self.word(VEHICLE + 0x63c, CHASSIS + 0x200)
        self.word(CHASSIS + 0x208, VEHICLE_MODE)
        self.values(VEHICLE_MODE + 4, [full_mass] + inertia_factors + hull_size)
        self.values(BODY, [7., 9.])
        self.matrix(BODY + 0x48, [[3., 1., 2.], [1., 4., 5.], [2., 5., 6.]])
        self.matrix(BODY + 0x140, basis)
        self.matrix(BODY + 0x180, [[basis[j][i] for j in range(3)] for i in range(3)])
        u.reg_write(r.UC_X86_REG_EBX, VEHICLE)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
        self.run(BLOCK)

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
    narrow = lambda values: floats([bits(value) for value in values])
    cases = []
    with Oracle(args.helper) as oracle:
        kernel = NativeCoreMass(args.client, oracle)
        for index in range(256):
            axis = [rng.uniform(-1, 1) for _ in range(3)]
            matrix = floats(oracle.call(3, floats(oracle.call(2, axis + [rng.uniform(-3, 3)]))))
            row = dict(
                full_mass=narrow([rng.uniform(2., 200.)])[0],
                chassis_mass_fraction=narrow([[.3, .25, rng.uniform(0., .6)][index % 3]])[0],
                inertia_factors=narrow([1., 1., 1.8] if index % 4 == 0 else
                                       [rng.uniform(.5, 3.) for _ in range(3)]),
                hull_size=narrow([rng.uniform(1.5, 4.), rng.uniform(.8, 3.), rng.uniform(3., 10.)]),
                basis=[[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]] if index < 4 else
                [matrix[j * 4:j * 4 + 3] for j in range(3)])
            cases.append(dict(input=row, **kernel.apply(**row)))
        profile = oracle.profile
    args.output.write_text(json.dumps(dict(format='wot-core-mass-reference-v1', profile=profile,
                                           cases=cases), allow_nan=False), encoding='utf-8')
    print('Captured %d original core mass and inertia applications' % len(cases))


if __name__ == '__main__':
    main()
