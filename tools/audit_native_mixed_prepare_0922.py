#!/usr/bin/env python3
"""Audit original #1513 mixed motor/wheel pair preparation, not a game run."""
import argparse
import json
from pathlib import Path
import random
import struct
import subprocess

from audit_native_row_prepare_0922 import NativePreparation
from audit_native_surface_prepare_0922 import NativeSurfacePreparation
from audit_d3dx_math_0922 import Oracle
from inspect_client import inspect_client


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', required=True, type=Path)
    parser.add_argument('--reciprocal-helper', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--helper', type=Path, help='also capture one-body mixed rows with owned D3DX helper')
    args = parser.parse_args()
    inspect_client(args.client)
    native = NativePreparation(args.client / 'WorldOfTanks.exe', mixed=True)
    rng = random.Random(1513)
    cases = []
    for index in range(256):
        bodies = []
        for _ in range(2):
            off = [rng.uniform(-.01, .01) for _ in range(3)]
            bodies.append(dict(center=[0.] * 3, inverse_mass=rng.uniform(.01, 2),
                inverse_inertia=[[rng.uniform(.1, 2),off[0],off[1]],
                                 [off[0],rng.uniform(.1, 2),off[2]],
                                 [off[1],off[2],rng.uniform(.1, 2)]],
                free_motion=[rng.uniform(-5, 5) for _ in range(6)]))
        coefficients = [rng.uniform(-1, 1) for _ in range(12)]
        if index % 4 == 0:
            coefficients[:3] = coefficients[6:9] = [0.] * 3
        if index == 0:
            coefficients = [0.] * 12
        data = dict(bodies=bodies, axis=[0.] * 3, anchor_a=[0.] * 3, anchor_b=[0.] * 3,
            coefficients=coefficients, inverse_dt=rng.uniform(10,100),
            softness=0. if index == 0 else rng.uniform(0,2),
            cached_impulse=rng.uniform(-1,1),
            correction=None if index % 2 else [.5, -.01, rng.uniform(-1,1)],
            limits=None if index % 3 else [-1.,2.],
            accumulators=[rng.uniform(-1,1) for _ in range(12)])
        cases.append(dict(input=data, diagonal_bits=native.begin(**data)))
    words = [word for case in cases for word in case['diagonal_bits']]
    result = subprocess.run([str(args.reciprocal_helper.resolve())],
        input=''.join('%d\n' % word for word in words), text=True,
        capture_output=True, check=True, timeout=30,
        creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0))
    samples = [int(value) for value in result.stdout.splitlines()]
    if len(samples) != len(words):
        raise ValueError('incomplete reciprocal oracle output')
    for index, case in enumerate(cases):
        if native.begin(**case['input']) != case['diagonal_bits']:
            raise ValueError('nonrepeatable mixed preparation')
        case['reciprocal_bits'] = samples[index*4:index*4+4]
        case['result_bits'] = native.finish(case['reciprocal_bits'])
    surfaces = []
    if args.helper:
        with Oracle(args.helper) as oracle:
            surface = NativeSurfacePreparation(args.client, oracle, mixed=True)
            for case in cases:
                data = case['input']
                value = dict(properties=data['bodies'][0], coefficients=data['coefficients'][:6],
                    axis=[0.]*3, anchor=[0.]*3, inverse_dt=data['inverse_dt'],
                    softness=data['softness'], cached_impulse=data['cached_impulse'],
                    correction=data['correction'], lower=-1., upper=2.,
                    accumulator=data['accumulators'][:6])
                surfaces.append(dict(input=value, **surface.prepare(value)))
    args.output.write_text(json.dumps(dict(format='wot-mixed-pair-reference-v1',
        reciprocal_provider='host_native_rcpps', cases=cases, surfaces=surfaces), allow_nan=False))
    print('Captured %d mixed linear/angular pair preparations' % len(cases))


if __name__ == '__main__':
    main()
