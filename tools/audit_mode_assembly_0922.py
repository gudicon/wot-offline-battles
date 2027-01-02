#!/usr/bin/env python2
"""Audit JSON-shaped mode expansion using exact #1513 CPython 2.7 bytecode.

No client module is imported. Only the reviewed dictionary-copy/merge functions
execute with closed globals and plain JSON inputs. Descriptor/native mode
configuration remains outside this audit. Run inspect_client.py first.
"""
from __future__ import print_function
import argparse
import collections
import copy
import json
import marshal
import os
import random
import sys
import types
import zipfile

from audit_client_abi import _instructions
from bake_physics_0922 import extract


def functions(code):
    expected = {'__deepUpdate': set(('iteritems','isinstance','collections','Mapping','__deepUpdate','get')),
                '__buildConfigurations': set(('copy','deepcopy','get','None','iteritems','__deepUpdate'))}
    allowed = set(('BUILD_MAP','LOAD_GLOBAL','LOAD_ATTR','LOAD_FAST','CALL_FUNCTION','LOAD_CONST',
        'STORE_MAP','STORE_FAST','COMPARE_OP','POP_JUMP_IF_FALSE','BINARY_SUBSCR','DELETE_SUBSCR',
        'SETUP_LOOP','GET_ITER','FOR_ITER','UNPACK_SEQUENCE','STORE_SUBSCR','JUMP_ABSOLUTE',
        'POP_BLOCK','JUMP_FORWARD','RETURN_VALUE'))
    globals_ = {'__builtins__': {'isinstance': isinstance}, 'copy': copy,
                'collections': collections, 'None': None}
    for name, names in expected.items():
        matches = [v for v in code.co_consts if isinstance(v,types.CodeType) and v.co_name==name]
        if len(matches)!=1 or set(matches[0].co_names)!=names:
            raise ValueError('unreviewed mode assembly globals: '+name)
        function=matches[0]
        if function.co_freevars or any(isinstance(v,types.CodeType) for v in function.co_consts):
            raise ValueError('unreviewed mode assembly closure')
        if any(row['opname'] not in allowed for row in _instructions(function)):
            raise ValueError('unreviewed mode assembly opcode')
        globals_[name]=types.FunctionType(function,globals_,name)
    return globals_['__buildConfigurations']


def main():
    if sys.version_info[:2]!=(2,7):raise SystemExit('use CPython 2.7 for the pinned bytecode')
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client',required=True);parser.add_argument('--output',required=True)
    args=parser.parse_args()
    with open(os.path.join(args.client,'version.xml'),'rb') as source:
        if b'v.0.9.22.0.1 #1513' not in source.read():raise ValueError('unsupported client build')
    with zipfile.ZipFile(os.path.join(args.client,'res/packages/scripts.pkg')) as archive:
        payload=archive.read('scripts/common/physics_shared.pyc')
    if payload[:4]!=b'\x03\xf3\x0d\x0a':raise ValueError('unreviewed mode bytecode')
    code=marshal.loads(payload[8:]);build=functions(code)
    rng=random.Random(1513);inputs=[]
    for i in range(512):
        base=dict(vehicleType=i%4,engine=dict(power=rng.uniform(0,100),rates=[1,2,3]),
                  chassis=dict(spring=dict(stiffness=rng.uniform(0,100),damping=0.1)),value=i)
        if i%5:
            base['modes']={'siege':{'engine':{'power':rng.uniform(0,100)},'value':None},
                           'fast':{'engine':{'rates':[i]},'chassis':{'new':i}}}
            if i%7==0:base['modes']['normal']={'value':-i}
        inputs.append(base)
    inputs.extend([{},[],{'vehicleType':1,'modes':None},{'vehicleType':1,'modes':{}},
        {'vehicleType':1,'modes':3},{'vehicleType':1,'modes':{'bad':3}},
        {'vehicleType':1,'engine':3,'modes':{'siege':{'engine':{}}}},
        {'vehicleType':1,'engine':3,'modes':{'siege':{'engine':{'power':5}}}}])
    asset,_=extract(code)
    real=json.loads(json.dumps(asset['default_tank']))
    inputs.append(real)
    modified=copy.deepcopy(real)
    modified['modes']={'siege':{'chassis':{'stiffness0':123.5}},'travel':{'engine':{'smplEnginePower':42.}}}
    inputs.append(modified)
    cases=[]
    for value in inputs:
        before=copy.deepcopy(value)
        try:
            result=build(value);case=dict(input=before,result=result,failed=False)
        except (TypeError,AttributeError,KeyError):
            case=dict(input=before,result=None,failed=True)
        if value!=before:raise ValueError('mode builder unexpectedly mutated the input')
        cases.append(case)
    with open(args.output,'wb') as output:
        json.dump(dict(format='wot-mode-assembly-reference-v1',cases=cases),output,allow_nan=False)
    print('Executed %d original JSON-shaped mode expansions'%len(cases))


if __name__=='__main__':main()
