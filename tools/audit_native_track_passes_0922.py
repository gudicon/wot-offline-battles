#!/usr/bin/env python3
"""Compose the original seven-bucket executor and Vehicle/TrackChassis callback.

Uses private prepared constraints/mode/contact inputs, fenced read-only-image
x86 emulation and an empty Vehicle helper list. Never launches the game.
"""
import argparse
import copy
import json
from pathlib import Path

from audit_native_callbacks_0922 import CALLBACK_RANGES, NativeCallbacks
from audit_native_constraints_0922 import NativeConstraints
from audit_native_helpers_0922 import HELPER_RANGES
from audit_native_gimlet_0922 import GIMLET_RANGES
from inspect_client import inspect_client


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--constraints', type=Path, required=True)
    parser.add_argument('--callbacks', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--with-anchors',action='store_true')
    parser.add_argument('--gimlets',type=Path)
    args = parser.parse_args()
    inspect_client(args.client)
    validation = NativeCallbacks(args.client)
    del validation
    kernel = NativeConstraints(args.client, [*CALLBACK_RANGES,*HELPER_RANGES,*GIMLET_RANGES])
    constraints = json.loads(args.constraints.read_text(encoding='utf-8'))
    callbacks = json.loads(args.callbacks.read_text(encoding='utf-8'))
    gimlets=json.loads(args.gimlets.read_text(encoding='utf-8')) if args.gimlets else None
    if gimlets is not None and gimlets['format']!='wot-gimlet-reference-v1':raise ValueError('unexpected Gimlet corpus format')
    if constraints['format'] != 'wot-constraints-reference-v1' or callbacks['format'] != 'wot-track-callback-reference-v1':
        raise ValueError('unexpected native input corpus format')
    cases = []
    for i, callback in enumerate(callbacks['cases']):
        base = constraints['cases'][(i % 48) * 8 + 1]['input']
        case = copy.deepcopy(base)
        first = i % 4
        case['first'], case['total'] = first, first + 2 + i % 5
        track = copy.deepcopy(callback['input'])
        del track['caches']
        eligible = [j for j, row in enumerate(case['rows']) if row['kind'] in
                    ('surface', 'pair', 'split_surface', 'split_pair')]
        track['groups'] = [[eligible[0], eligible[2], eligible[0]], [eligible[1], eligible[3]], []]
        for j, item in enumerate(track['tracks']):
            item['longitudinal_constraint'], item['lateral_constraint'] = eligible[j * 2:j * 2 + 2]
            if item['impulse_constraint'] is not None:
                item['impulse_constraint'] = eligible[j]
        case['track_callback'] = track
        if args.with_anchors:
            track['anchors']=[dict(active=i%7!=0,constraint=eligible[0] if i%11 else None,
                factor=0.5+(i%5),gain=0.2+(i%3),offset=0.1,cap=1.5)]
        if gimlets is not None:
            helper=copy.deepcopy(gimlets['cases'][i]['input'])
            helper['constraint']=eligible[2] if helper['bound'] else None
            helper['track_factors']=helper['track_factors'][:len(track['tracks'])]
            helper['control_bits']=[all(helper['control_bits'])]*2
            track['gimlets']=[helper]
        cases.append(dict(input=case, **kernel.solve(case)))
    args.output.write_text(json.dumps(dict(format='wot-track-passes-reference-v1', cases=cases),
                                     allow_nan=False), encoding='utf-8')
    print('Captured %d original executor/Vehicle/TrackChassis batches' % len(cases))


if __name__ == '__main__':
    main()
