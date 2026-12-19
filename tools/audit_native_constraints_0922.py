#!/usr/bin/env python3
"""Replay all seven prepared #1513 solver buckets without game callbacks.

Only original executor bytes run in fenced read-only-image x86 emulation.
Rows, registered bodies and caches are explicit synthetic private inputs.
"""
import argparse
import json
from pathlib import Path
import random

from audit_native_passes_0922 import NativePasses, HEAP, STACK, WORLD, ACCUMULATORS, SOLVE
from inspect_client import inspect_client

BUCKETS = dict(surface=0x40, pair=0x58, unbounded=0xa0,
               split_surface=0x4c, split_pair=0x64, friction_surface=0x7c, friction_pair=0x88)
POINTERS = {kind: HEAP + 0x4000 + i * 0x1000 for i, kind in enumerate(BUCKETS)}


class NativeConstraints(NativePasses):
    def __init__(self, client, extra_ranges=()):
        super().__init__(client, extra_ranges)
        self.constraint_base = HEAP + 0xc000

    def solve(self, case):
        self.uc.mem_write(HEAP, bytes(0x10000))
        settings = self.settings(case['requested_dt'], case['first'], case['total'])
        self.body_count, self.row_count = len(case['main']), len(case['rows'])
        self.boundary = None
        for i, (main, split, buffers) in enumerate(zip(case['main'], case['split'], case['buffers'])):
            self.write(ACCUMULATORS + i * 100, main)
            self.write(ACCUMULATORS + i * 100 + 0x20, split)
            self.word(ACCUMULATORS + i * 100 + 0x40, self.body(i))
            self.write(self.body(i) + 0xc8, buffers)
        self.word(WORLD + 0xac, ACCUMULATORS)
        self.word(WORLD + 0xb0, self.body_count)
        self.word(WORLD + 0xb8, self.constraint_base)
        self.word(WORLD + 0xbc, self.row_count)
        counts = dict.fromkeys(BUCKETS, 0)
        addresses = []
        for index, row in enumerate(case['rows']):
            kind = row['kind']
            address = POINTERS[kind] + counts[kind] * 0x9c
            counts[kind] += 1
            addresses.append(address)
            surface = kind.endswith('surface') or kind == 'surface'
            if surface:
                self.write(address, row['coefficients'] + [row['rhs'], row['feedback']])
                self.write(address + 0x30, row['response'] + [0., 0.])
                self.write(address + 0x90, [row['body_a'], 0, index], 'I')
            else:
                self.write(address, row['coefficients'] + row['response'])
                self.write(address + 0x80, [row['rhs'], row['feedback']])
                self.write(address + 0x90, [row['body_a'], row['body_b'], index], 'I')
            self.write(address + 0x60, row['limits'])
            self.write(address + 0x88, [row['impulse'], row['split_impulse']])
            self.write(address + 0x70, [row['split_rhs'], row['split_feedback']])
            descriptor = self.constraint_base + index * 0x90
            self.write(descriptor + 0x4c, [row['impulse']])
            if kind.startswith('friction'):
                self.word(descriptor + 0x50, row['normal_constraint'])
                self.write(descriptor + 0x54, row['friction_coefficients'])
        for kind, offset in BUCKETS.items():
            self.word(WORLD + offset, POINTERS[kind])
            self.word(WORLD + offset + 4, counts[kind])
        installation = None
        if 'track_callback' in case:
            from audit_native_callbacks_0922 import install_track_callback
            installation = install_track_callback(self, case['track_callback'], WORLD,
                                                  self.constraint_base, addresses)
            if case['track_callback'].get('anchors'):
                from audit_native_helpers_0922 import install_anchor_helpers
                install_anchor_helpers(self,case['track_callback']['anchors'],WORLD,installation)
            if case['track_callback'].get('gimlets'):
                from audit_native_gimlet_0922 import install_gimlet_helpers
                install_gimlet_helpers(self,case['track_callback']['gimlets'],installation)
            if case['track_callback'].get('rail') is not None:
                from audit_native_rail_0922 import install_rail_helper
                install_rail_helper(self,case['track_callback']['rail'],installation)
        self.uc.reg_write(self.reg.UC_X86_REG_ESP, STACK)
        self.uc.reg_write(self.reg.UC_X86_REG_ECX, WORLD)
        self.run(SOLVE)
        impulses = [self.words(a + 0x88, 1)[0] for a in addresses]
        caches = [self.words(self.constraint_base + i * 0x90 + 0x4c, 1)[0] for i in range(self.row_count)]
        if impulses != caches:
            raise ValueError('constraint publication mismatch')
        result = dict(settings=settings, boundary=self.boundary, impulse_bits=impulses,
                    split_impulse_bits=[self.words(a + 0x8c, 1)[0] for a in addresses],
                    main_bits=[self.words(ACCUMULATORS + i * 100, 6) for i in range(self.body_count)],
                    split_bits=[self.words(ACCUMULATORS + i * 100 + 0x20, 6) for i in range(self.body_count)],
                    buffer_bits=[self.words(self.body(i) + 0xc8, 18) for i in range(self.body_count)])
        if installation is not None:
            from audit_native_callbacks_0922 import capture_track_callback
            result['track_state'] = capture_track_callback(self, installation)
        return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    kernel, rng, cases = NativeConstraints(args.client), random.Random(1513), []
    for i in range(384):
        count = 2 + i % 4
        kinds = list(BUCKETS) * (1 + i % 2)
        if i % 8 == 0:
            kinds = [list(BUCKETS)[i // 8 % 5]]
        rng.shuffle(kinds)
        normal_indices = [j for j, kind in enumerate(kinds) if not kind.startswith('friction')]
        rows = []
        for kind in kinds:
            a, b = rng.sample(range(count), 2)
            width = 6 if kind.endswith('surface') or kind == 'surface' else 12
            rows.append(dict(kind=kind, body_a=a, body_b=b,
                coefficients=[rng.uniform(-.1, .1) for _ in range(width)],
                response=[rng.uniform(-.1, .1) for _ in range(width)],
                rhs=rng.uniform(-1, 1), feedback=rng.uniform(0, .8), impulse=rng.uniform(-1, 1),
                limits=[-rng.uniform(0, 1), rng.uniform(0, 1)],
                split_rhs=rng.uniform(-1, 1), split_feedback=rng.uniform(-2, 2),
                split_impulse=rng.uniform(-1, 1) if kind.startswith('split') else 0.,
                normal_constraint=rng.choice(normal_indices),
                friction_coefficients=[rng.uniform(0, 1), rng.uniform(0, 1)]))
        first = i % 4
        case = dict(requested_dt=[0., .00001, .02, .033333333][i % 4], first=first, total=first + i % 6,
                    rows=rows, main=[[rng.uniform(-1, 1) for _ in range(6)] for _ in range(count)],
                    split=[[rng.uniform(-1, 1) for _ in range(6)] for _ in range(count)],
                    buffers=[[rng.uniform(-1, 1) for _ in range(18)] for _ in range(count)])
        cases.append(dict(input=case, **kernel.solve(case)))
    args.output.write_text(json.dumps(dict(format='wot-constraints-reference-v1', cases=cases),
                                     allow_nan=False), encoding='utf-8')
    print('Captured %d all-bucket callback-free constraint batches' % len(cases))


if __name__ == '__main__':
    main()
