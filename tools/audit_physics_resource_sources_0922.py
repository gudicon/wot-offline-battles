#!/usr/bin/env python3
"""Locate literal physics resource keys in pinned stock package data.

This is a byte-level candidate search, not effective runtime configuration.
It neither launches the game nor infers absent coefficients from defaults.
"""
import argparse
import json
from pathlib import Path
import zipfile

from inspect_client import inspect_client


GROUND_FIELDS = (
    'dirtCumulationRate', 'dirtReleaseRate', 'dirtSideVelocity', 'maxDirt',
    'hbComSideFriction', 'sideFriction', 'fwdFriction', 'rollingFriction',
    'hbSideFrictionAddition', 'rotationFactor',
)
RUNTIME_KEYS = (
    'SLOPE_ROLL_RES_HULL_TILT_COSINE_SLACK', 'SLOPE_ROLL_RES_ARG_ONE',
    'SLOPE_ROLL_RES_ARG_MAX', 'SLOPE_ROLL_RES_VAL_MAX',
)
SUFFIXES = ('.xml', '.json', '.settings', '.cfg')


def scan(client):
    inspect_client(client)
    keys = {name: name.encode('ascii') for name in GROUND_FIELDS + RUNTIME_KEYS}
    counts = dict.fromkeys(keys, 0)
    hits = []
    members = 0
    packages = sorted((client / 'res' / 'packages').glob('*.pkg'))
    for package in packages:
        with zipfile.ZipFile(package) as archive:
            for entry in archive.infolist():
                if not entry.filename.lower().endswith(SUFFIXES):
                    continue
                members += 1
                data = archive.read(entry)
                found = {name: data.count(token) for name, token in keys.items()
                         if token in data}
                if found:
                    hits.append(dict(package=package.name, member=entry.filename,
                                     literal_counts=found))
                    for name, count in found.items():
                        counts[name] += count
    return dict(format='wot-physics-resource-source-audit-v1',
                client_build='wot-0.9.22.0.1-cn-1513',
                scope='stock_package_literal_candidates',
                suffixes=list(SUFFIXES), package_count=len(packages),
                member_count=members, literal_counts=counts, candidates=hits)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    result = scan(args.client)
    args.output.write_text(json.dumps(result, indent=2) + '\n', encoding='utf-8')
    print('Scanned %d packages / %d resource members; %d candidate members' % (
        result['package_count'], result['member_count'], len(result['candidates'])))


if __name__ == '__main__':
    main()
