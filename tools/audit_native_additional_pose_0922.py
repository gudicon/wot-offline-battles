#!/usr/bin/env python3
"""Replay original additional-body pose prefix with the owned D3DX oracle.

Stops before additional row production. Native setters/history publication run
in fenced emulation; D3DX calls use the reviewed installed-system math profile.
No game process runs and no stock loader/phase acceptance is claimed.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_d3dx_math_0922 import Oracle, floats
from audit_native_frame_0922 import NativeFrame
from audit_native_lifecycle_0922 import NativeLifecycle, BODY, CLEAR
from audit_native_solver_0922 import HEAP, STACK
from inspect_client import inspect_client

POSE = (0xf8e085, 0xf8e34e)
SET_FRAME = (0xf80870, 0xf8096a)
COPY = (0xf91170, 0xf91263)


class AdditionalPose(NativeLifecycle):
    def __init__(self, client, oracle):
        NativeFrame.__init__(self, client / 'WorldOfTanks.exe', oracle,
            [POSE, SET_FRAME, COPY, (CLEAR[0],CLEAR[1]+1), (0xf6fb90,0xf6fba5),(0xf6fbf0,0xf6ff9e)])

    def copy(self,case):
        self.seed(case['initial'])
        self.values(BODY+0xc8,case['copy_buffers'])
        vehicle=HEAP+0x5000
        self.write(vehicle+0x1c8,bytes(self.uc.mem_read(BODY,0x2ec)))
        self.word(BODY+0x2ec,vehicle)
        self.uc.reg_write(self.reg.UC_X86_REG_ECX,BODY)
        self.uc.reg_write(self.reg.UC_X86_REG_ESP,STACK-0x100)
        self.run(COPY)
        return self.result()

    def capture(self, case):
        self.seed(case['initial'])
        u, r = self.uc, self.reg
        core, argument, world = HEAP + 0x5000, HEAP + 0x8000, HEAP + 0x9000
        self.matrix(core + 0x308, case['core_basis'], case['core_center'])
        self.word(STACK + 8, argument)
        self.word(argument, world)
        self.values(BODY + 0x1c0, [.03])
        self.word(BODY + 0x2ec, core)
        u.reg_write(r.UC_X86_REG_FPCW, 0x027f)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x180)
        u.reg_write(r.UC_X86_REG_EDI, BODY)
        u.reg_write(r.UC_X86_REG_ESI, core)
        self.run(POSE)
        return self.result()


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('--client', required=True, type=Path)
    parser.add_argument('--helper', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    inspect_client(args.client)
    rng, cases = random.Random(1513), []
    with Oracle(args.helper) as oracle:
        native = AdditionalPose(args.client, oracle)

        def basis():
            quaternion = oracle.call(2, [rng.uniform(-1, 1) for _ in range(3)] + [rng.uniform(-2, 2)])
            matrix = floats(oracle.call(3, floats(quaternion)))
            return [matrix[i:i+3] for i in [0, 4, 8]]

        for i in range(192):
            case = dict(initial=dict(basis=basis(), center=[-1., 2., 3.],
                local_inverse_inertia=[[1., 0., 0.], [0., 2., 0.], [0., 0., 3.]],
                inverse_mass=1., linear_velocity=[1., 2., 3.],
                angular_velocity=[rng.uniform(-1, 1) for _ in range(3)],
                normalization_count=i, record_history=bool(i & 1)),
                core_basis=basis(), core_center=[7., 8., 9.],
                copy_buffers=[rng.uniform(-2,2) for _ in range(18)])
            if i == 0:
                case['initial']['basis'] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
                case['core_basis'] = [[0., 1., 0.], [1., 0., 0.], [0., 1., 0.]]
            cases.append(dict(input=case, copy=native.copy(case), **native.capture(case)))
        output = dict(format='wot-additional-pose-v1', profile=oracle.profile, cases=cases)
    args.output.write_text(json.dumps(output), encoding='utf-8')
    print('Captured %d original additional pose/history prefixes' % len(cases))


if __name__ == '__main__':
    main()
