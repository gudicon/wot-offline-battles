#!/usr/bin/env python3
"""Export #1513 material_kinds._init's explicit XML inputs for Rust.

This is material identity metadata, not complete chassis ground coefficients or
evidence of the effective native ground-map override. Output stays local.
"""
import argparse
import base64
import json
from pathlib import Path
import zipfile

from inspect_client import inspect_client
from packed_xml import TYPE_COMPRESSED_STRING, TYPE_ELEMENT, TYPE_INTEGER, TYPE_STRING, read_packed_xml

MEMBER = 'system/data/material_kinds.xml'


def records(payload):
    root = read_packed_xml(payload)
    result = []
    for _, entry in root.children:
        if entry.value_type != TYPE_ELEMENT:
            raise ValueError('material kind must be a section')
        fields = {}
        for name, value in entry.value.children:
            if name not in (b'id', b'desc', b'ground_strength', b'effect_material'):
                continue
            if name in fields:
                raise ValueError('ambiguous material kind field')
            fields[name] = value
        row = {}
        for source, destination in [(b'id', 'id'), (b'desc', 'name'),
                                    (b'ground_strength', 'ground_strength'),
                                    (b'effect_material', 'effect_material')]:
            value = fields.get(source)
            if value is None:
                # Original readInt('id', -1), readString(key) boundaries.
                row[destination] = -1 if source == b'id' else ''
            elif source == b'id':
                if value.value_type != TYPE_INTEGER or not -(2**31) <= value.value < 2**31:
                    raise ValueError('material ID must be an int32 resource')
                row[destination] = value.value
            else:
                if value.value_type == TYPE_COMPRESSED_STRING:
                    # Packed XML type 5 stores decoded base64 bytes, including
                    # ordinary words such as firm, soft and sand.
                    row[destination] = base64.b64encode(value.value).decode('ascii')
                elif value.value_type == TYPE_STRING:
                    row[destination] = value.value.decode('utf-8')
                else:
                    raise ValueError('material name/category must be a string resource')
        result.append(row)
    return result


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args()
    inspect_client(args.client)
    # This reviewed stock resource is in misc.pkg. Do not silently pick a
    # different package or an installed mod with another precedence policy.
    with zipfile.ZipFile(args.client / 'res/packages/misc.pkg') as archive:
        rows = records(archive.read(MEMBER))
    asset = dict(format='wot-material-kinds-v1', client_build='wot-0.9.22.0.1-cn-1513',
                 source=dict(package='misc.pkg', member=MEMBER), records=rows)
    args.output.write_text(json.dumps(asset, ensure_ascii=False, indent=2), encoding='utf-8')
    print('Exported %d material-kind records; no native map override inferred' % len(rows))


if __name__ == '__main__':
    main()
