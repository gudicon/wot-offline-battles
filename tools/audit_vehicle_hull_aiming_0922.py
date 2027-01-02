#!/usr/bin/env python2
"""Execute original hull-aiming reader over explicit narrowed DataSection inputs.

Does not import game modules. Source parsing and DataSection scalar conversion
are outside this bytecode audit; missing-field defaults and radians are native.
"""
from __future__ import print_function
import argparse
import json
import marshal
import math
import os
import types
import zipfile


def function(module, name, expected, globals_):
    rows = [c for c in module.co_consts if isinstance(c, types.CodeType) and c.co_name == name]
    if len(rows) != 1 or set(rows[0].co_names) != set(expected):
        raise ValueError('unreviewed reader: ' + name)
    return types.FunctionType(rows[0], globals_)


class Section(object):
    def __init__(self, source):
        self.source = source
        self.name = 'vehicle'

    def has_key(self, key):
        return key in self.source['sections'] or key in self.source['fields']

    def readBool(self, key):
        return self.source['fields'].get(key, False)

    def readFloat(self, key, default):
        return self.source['fields'].get(key, default)


class XML(object):
    pass


def wrong(*args):
    raise ValueError('original reader rejected field')


def main():
    p = argparse.ArgumentParser(__doc__)
    p.add_argument('--client', required=True)
    p.add_argument('--input', required=True)
    args = p.parse_args()
    with zipfile.ZipFile(os.path.join(args.client, 'res/packages/scripts.pkg')) as z:
        vehicle = marshal.loads(z.read('scripts/common/items/vehicles.pyc')[8:])
        xml = marshal.loads(z.read('scripts/common/items/_xml.pyc')[8:])
    helper = XML()
    globals_ = {'__builtins__': {}, 'None': None}
    globals_.update(raiseWrongSection=wrong)
    for name in ('readFloat', 'readPositiveFloat'):
        setattr(helper, name, function(xml, name,
            ('None', 'has_key', 'readFloat', 'raiseWrongSection', 'name'), globals_))
    read = function(vehicle, '_readHullAimingParams',
        ('has_key', 'readBool', '_xml', 'readFloat', 'radians', 'readPositiveFloat'),
        {'__builtins__': {}, '_xml': helper, 'radians': math.radians})
    with open(args.input) as f:
        resource = json.load(f)
    cases = resource.get('cases', [resource])
    for i, case in enumerate(cases):
        try:
            actual = read(None, Section(case['source']))
        except ValueError:
            if not case.get('rejected', False):
                raise
        else:
            if case.get('rejected', False) or actual != case['hull_aiming']:
                raise ValueError('original hull reader mismatch: %d' % i)
    print('Original hull-aiming reader matched %d cases' % len(cases))


if __name__ == '__main__':
    main()
