#!/usr/bin/env python2
"""Run original #1513 material_kinds._init against explicit section scalars.

No game module is imported. ResMgr/DataSection scalar access is replaced with
an explicit input adapter; all classification, guards, grouping and synthetic
water/default assignments execute original unmodified CPython 2.7 bytecode.
"""
from __future__ import print_function
import argparse
import json
import marshal
import os
import random
import sys
import types
import zipfile

from audit_client_abi import _instructions

EFFECTS = ('ground', 'stone', 'wood', 'metal', 'snow', 'sand', 'water')


class Section(object):
    def __init__(self, rows=None, row=None):
        self.rows, self.row = rows, row

    def values(self):
        return [Section(row=r) for r in self.rows]

    def readInt(self, name, default):
        if name != 'id':
            raise ValueError('unexpected integer access')
        return self.row.get('id', default)

    def readString(self, name):
        key = dict(desc='name', ground_strength='ground_strength', effect_material='effect_material')[name]
        return self.row.get(key, '').encode('utf-8')


class Resources(object):
    def openSection(self, path):
        if path != 'system/data/material_kinds.xml':
            raise ValueError('unexpected resource request')
        return Section(rows=self.rows)


def main():
    if sys.version_info[:2] != (2, 7):
        raise SystemExit('use CPython 2.7 for pinned bytecode')
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client', required=True)
    p.add_argument('--resource', required=True)
    p.add_argument('--output', required=True)
    args = p.parse_args()
    with open(os.path.join(args.client, 'version.xml'), 'rb') as f:
        if b'v.0.9.22.0.1 #1513' not in f.read():
            raise ValueError('unsupported client')
    with zipfile.ZipFile(os.path.join(args.client, 'res/packages/scripts.pkg')) as archive:
        payload = archive.read('scripts/common/material_kinds.pyc')
    if payload[:4] != b'\x03\xf3\x0d\x0a':
        raise ValueError('unsupported bytecode')
    module = marshal.loads(payload[8:])
    functions = [c for c in module.co_consts if isinstance(c, types.CodeType) and c.co_name == '_init']
    if len(functions) != 1 or EFFECTS not in module.co_consts or -100 not in module.co_consts:
        raise ValueError('material-kind schema changed')
    expected = set(('IDS_BY_NAMES', 'GROUND_STRENGTHS_BY_IDS', 'EFFECT_MATERIAL_INDEXES_BY_IDS',
        'EFFECT_MATERIAL_IDS_BY_NAMES', 'ResMgr', 'openSection', 'None', '_raiseWrongXml', 'set',
        'values', 'readInt', 'readString', 'add', 'intern', 'EFFECT_MATERIALS',
        'EFFECT_MATERIAL_INDEXES_BY_NAMES', 'get', 'append', 'WATER_MATERIAL_KIND'))
    if set(functions[0].co_names) != expected:
        raise ValueError('unreviewed initializer globals')
    allowed = set(('BUILD_MAP', 'STORE_GLOBAL', 'LOAD_CONST', 'BUILD_LIST', 'STORE_MAP',
        'STORE_FAST', 'LOAD_GLOBAL', 'LOAD_ATTR', 'LOAD_FAST', 'CALL_FUNCTION', 'COMPARE_OP',
        'POP_JUMP_IF_FALSE', 'POP_JUMP_IF_TRUE', 'POP_TOP', 'JUMP_FORWARD', 'SETUP_LOOP',
        'GET_ITER', 'FOR_ITER', 'UNARY_NOT', 'BUILD_TUPLE', 'BINARY_MODULO', 'STORE_SUBSCR',
        'BINARY_SUBSCR', 'JUMP_ABSOLUTE', 'POP_BLOCK', 'RETURN_VALUE'))
    if any(r['opname'] not in allowed for r in _instructions(functions[0])):
        raise ValueError('unreviewed initializer opcode')
    resources = Resources()
    def wrong_xml(path, reason):
        raise ValueError(reason)
    environment = dict(ResMgr=resources, EFFECT_MATERIALS=EFFECTS,
        EFFECT_MATERIAL_INDEXES_BY_NAMES=dict((n, i) for i, n in enumerate(EFFECTS)),
        WATER_MATERIAL_KIND=-100, _raiseWrongXml=wrong_xml, intern=intern, set=set)
    environment['None'] = None
    initialize = types.FunctionType(functions[0], environment)
    rng = random.Random(1513)
    cases = []
    for i in range(256):
        rows = [dict(id=j, name='material_%d' % j,
                     ground_strength=('', 'firm', 'medium', 'soft')[rng.randrange(4)],
                     effect_material=(('',) + EFFECTS)[rng.randrange(8)])
                for j in range(i % 17)]
        if i % 11 == 1:
            rows.append(dict(id=-1, name='negative'))
        elif i % 11 == 2:
            rows += [dict(id=8, name='duplicate_a'), dict(id=8, name='duplicate_b')]
        elif i % 11 == 3:
            rows += [dict(id=500, name='same'), dict(id=501, name='same')]
        elif i % 11 == 4:
            rows.append(dict(id=999, name=''))
        elif i % 11 == 5:
            rows.append(dict(id=999, name='bad_strength', ground_strength='hard'))
        elif i % 11 == 6:
            rows.append(dict(id=999, name='bad_effect', effect_material='default'))
        elif i % 11 == 7:
            rows.append(dict(id=999, name='water', ground_strength='soft', effect_material='water'))
        for row in rows:
            row.setdefault('ground_strength', '')
            row.setdefault('effect_material', '')
        resources.rows = rows
        try:
            initialize()
            result = dict(ids=environment['IDS_BY_NAMES'], strengths=environment['GROUND_STRENGTHS_BY_IDS'],
                effect_indexes=environment['EFFECT_MATERIAL_INDEXES_BY_IDS'],
                effect_ids=environment['EFFECT_MATERIAL_IDS_BY_NAMES'])
        except ValueError:
            result = None
        cases.append(dict(records=rows, result=result))
    with open(args.resource, 'rb') as f:
        asset = json.load(f)
    resources.rows = asset['records']
    initialize()
    result = dict(ids=environment['IDS_BY_NAMES'], strengths=environment['GROUND_STRENGTHS_BY_IDS'],
                  effect_indexes=environment['EFFECT_MATERIAL_INDEXES_BY_IDS'],
                  effect_ids=environment['EFFECT_MATERIAL_IDS_BY_NAMES'])
    cases.append(dict(records=resources.rows, result=result))
    with open(args.output, 'wb') as f:
        json.dump(dict(format='wot-material-kinds-reference-v1', cases=cases), f, sort_keys=True)
    print('Captured %d original material-kind initializer cases including %d installed rows' %
          (len(cases), len(resources.rows)))


if __name__ == '__main__':
    main()
