#!/usr/bin/env python3
"""Audit type-2 preparation using reviewed D3DX and host-RCPPS boundaries.

Reuses the fenced type-0/type-1 preparation harnesses with correction kind 2
and preallocated split buckets. No game, allocator or registration startup runs.
"""
import argparse
import copy
import json
from pathlib import Path
import random
import struct
import subprocess

from audit_d3dx_math_0922 import Oracle
from audit_native_solver_0922 import HEAP
from audit_native_row_prepare_0922 import NativePreparation, START as PAIR_START
from audit_native_surface_prepare_0922 import NativeSurfacePreparation, INPUT, ROW, END, SWEEP
from inspect_client import inspect_client


class SplitSurfacePreparation(NativeSurfacePreparation):
    def write(self, address, values, kind='f'):
        if address == INPUT + 0x44:
            values = [2]
        super().write(address, values, kind)
        if address == HEAP + 0x40:
            super().write(HEAP + 0x4c, values, kind)

    def run(self, start, end):
        if (start, end) == SWEEP:
            return  # This audit captures preparation only, before any sweep.
        super().run(start, end)
        if end == END:
            self.split_fields = self.words(ROW + 0x70, 2) + self.words(ROW + 0x8c, 1)


class SplitPairPreparation(NativePreparation):
    def __init__(self, executable):
        super().__init__(executable)
        import unicorn
        def select_type_2(uc, address, size, unused):
            if address == PAIR_START:
                uc.mem_write(HEAP + 0x6000 + 0x44, struct.pack('<I', 2))
        self.uc.hook_add(unicorn.UC_HOOK_CODE, select_type_2)

    def split_fields(self):
        return list(struct.unpack('<2I', self.uc.mem_read(ROW + 0x70, 8))) + list(
            struct.unpack('<I', self.uc.mem_read(ROW + 0x8c, 4)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--helper', type=Path, required=True)
    parser.add_argument('--reciprocal-helper', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    rng = random.Random(21513)
    inputs = []
    for count in [1, 2]:
        for i in range(128):
            bodies = []
            for _ in range(count):
                off = [rng.uniform(-.01, .01) for _ in range(3)]
                bodies.append(dict(center=[rng.uniform(-10, 10) for _ in range(3)],
                                   inverse_mass=rng.uniform(.01, 2),
                                   inverse_inertia=[[rng.uniform(.1, 2), off[0], off[1]],
                                                    [off[0], rng.uniform(.1, 2), off[2]],
                                                    [off[1], off[2], rng.uniform(.1, 2)]],
                                   free_motion=[rng.uniform(-5, 5) for _ in range(6)]))
            correction = [rng.uniform(0, 1), -.01, rng.uniform(-1, 1)]
            if i % 16 == 0:
                correction = [.5, -1., -1.]  # Strict deadzone equality.
            inputs.append(dict(bodies=bodies, axis=[rng.uniform(-1, 1) for _ in range(3)],
                               anchor_a=[rng.uniform(-10, 10) for _ in range(3)],
                               anchor_b=[rng.uniform(-10, 10) for _ in range(3)],
                               inverse_dt=rng.uniform(10, 100), softness=rng.uniform(0, 2),
                               cached_impulse=rng.uniform(-1, 1), correction=correction,
                               limits=[-1., 2.], accumulators=[rng.uniform(-1, 1) for _ in range(count * 6)]))
    surface_inputs, pair_inputs = inputs[:128], inputs[128:]
    for count, group in [(1, surface_inputs), (2, pair_inputs)]:
        for edge in range(11):
            input_ = copy.deepcopy(group[0])
            input_.update(axis=[0., 1., 0.], anchor_a=[0.] * 3, anchor_b=[0.] * 3,
                          softness=0., inverse_dt=30., cached_impulse=.5,
                          correction=[.5, -1., -2.], accumulators=[0.] * (count * 6))
            for body in input_['bodies']:
                body.update(center=[0.] * 3, free_motion=[0.] * 6, inverse_mass=1.)
            if edge == 0:
                input_['axis'] = [0.] * 3
            elif edge < 4:
                threshold = struct.unpack('<f', struct.pack('<I', 0x38d1b717 + edge - 2))[0]
                for body in input_['bodies']:
                    body['inverse_mass'] = threshold / count
            elif edge < 6:
                for body in input_['bodies']:
                    body['inverse_mass'] = -1. if edge == 4 else 0.
            elif edge < 9:
                input_['correction'][2] = [-1., -1.000001, 1.000001][edge - 6]
            elif edge == 9:
                input_['inverse_dt'] = 1e-6
            else:
                input_['correction'] = None
            group.append(input_)
    cases = []
    with Oracle(args.helper) as oracle:
        surface = SplitSurfacePreparation(args.client, oracle)
        for input_ in surface_inputs:
            case = dict(properties=input_['bodies'][0], axis=input_['axis'], anchor=input_['anchor_a'],
                        inverse_dt=input_['inverse_dt'], softness=input_['softness'],
                        cached_impulse=input_['cached_impulse'], correction=input_['correction'],
                        lower=input_['limits'][0], upper=input_['limits'][1], accumulator=input_['accumulators'])
            result = surface.prepare(case)['prepared_bits']
            rhs, feedback, impulse = surface.split_fields
            if feedback != result[13] or impulse != 0:
                raise ValueError('unexpected one-body split preparation fields')
            cases.append(dict(input=input_, result_bits=result + [rhs, impulse]))
        profile, version = oracle.profile, oracle.version
    pair = SplitPairPreparation(args.client / 'WorldOfTanks.exe')
    diagonals = [pair.begin(**input_) for input_ in pair_inputs]
    output = subprocess.run([str(args.reciprocal_helper.resolve())],
                            input=''.join('%d\n' % word for values in diagonals for word in values),
                            text=True, capture_output=True, check=True, timeout=30,
                            creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0))
    samples = [int(value) for value in output.stdout.splitlines()]
    if len(samples) != len(diagonals) * 4 or any(v < 0 or v > 0xffffffff for v in samples):
        raise ValueError('invalid reciprocal helper output')
    for i, input_ in enumerate(pair_inputs):
        if pair.begin(**input_) != diagonals[i]:
            raise ValueError('nondeterministic type-2 preparation prefix')
        reciprocal = samples[i * 4:i * 4 + 4]
        result = pair.finish(reciprocal)
        rhs, feedback, impulse = pair.split_fields()
        if feedback != result[25] or impulse != 0:
            raise ValueError('unexpected two-body split preparation fields')
        cases.append(dict(input=input_, diagonal_bits=diagonals[i], reciprocal_bits=reciprocal,
                          result_bits=result + [rhs, impulse]))
    args.output.write_text(json.dumps(dict(format='wot-split-prepare-reference-v1', math_profile=profile,
                                         math_version=version, reciprocal_provider='host_native_rcpps',
                                         cases=cases), allow_nan=False), encoding='utf-8')
    print('Captured %d type-2 preparations with explicit math boundaries' % len(cases))


if __name__ == '__main__':
    main()
