#!/usr/bin/env python2
"""Audit exact #1513 mode scalar/configuration code with native geometry supplied.

No game module is imported and no Math.Vector3 fake is provided. Two reviewed
geometry blocks in configurePhysicsMode are explicitly skipped; their native
outputs are preseeded. All other executed opcodes are original CPython bytecode.
updatePhysicsCfg and applyRotationAndPowerFactors execute without modification.
Run inspect_client.py first with Python 3.
"""
from __future__ import print_function
import argparse
import copy
import dis
import json
import marshal
import os
import random
import struct
import sys
import types
import zipfile

from audit_client_abi import _instructions
from bake_physics_0922 import extract
from audit_mode_assembly_0922 import functions as mode_functions


class Object(object):
    def __init__(self,**values):self.__dict__.update(values)


def reviewed_functions(code):
    expected={
        'updatePhysicsCfg':set(('type','xphysics','update','engine','name','get','setdefault','chassis','copy','EFFECT_MATERIAL_INDEXES_BY_NAMES','dict','iteritems','None')),
        'configurePhysicsMode':set(('physics','WEIGHT_SCALE','max','min','type','name','chassis','hitTester','bbox','hasSiegeMode','useHullZ','hull','Math','Vector3','tuple','turret','hullPosition','turretPositions','y','get','applyRotationAndPowerFactors','hullAimingParams')),
        'applyRotationAndPowerFactors':set(('LOG_CURRENT_EXCEPTION',)),
    }
    allowed=set(('LOAD_FAST','LOAD_ATTR','LOAD_CONST','BINARY_SUBSCR','LOAD_GLOBAL','STORE_SUBSCR',
        'BINARY_MULTIPLY','BINARY_DIVIDE','BINARY_SUBTRACT','BINARY_ADD','STORE_FAST','LOAD_DEREF',
        'CALL_FUNCTION','COMPARE_OP','POP_JUMP_IF_FALSE','POP_JUMP_IF_TRUE','JUMP_FORWARD','JUMP_ABSOLUTE',
        'BUILD_TUPLE','UNPACK_SEQUENCE','INPLACE_ADD','DUP_TOP','ROT_TWO','STORE_ATTR','LOAD_CLOSURE',
        'MAKE_CLOSURE','GET_ITER','POP_TOP','UNARY_NEGATIVE','JUMP_IF_TRUE_OR_POP','UNARY_NOT',
        'DELETE_SUBSCR','RETURN_VALUE','SETUP_EXCEPT','POP_BLOCK','END_FINALLY','BUILD_MAP',
        'STORE_DEREF','FOR_ITER','BUILD_LIST','YIELD_VALUE'))
    result={}
    for name,names in expected.items():
        found=[v for v in code.co_consts if isinstance(v,types.CodeType) and v.co_name==name]
        if len(found)!=1 or set(found[0].co_names)!=names:raise ValueError('unreviewed mode globals: '+name)
        function=found[0]
        if any(row['opname'] not in allowed for row in _instructions(function)):
            raise ValueError('unreviewed mode opcode: '+name)
        for nested in [v for v in function.co_consts if isinstance(v,types.CodeType)]:
            if nested.co_name!='<genexpr>' or any(row['opname'] not in allowed for row in _instructions(nested)):
                raise ValueError('unreviewed mode nested code')
        result[name]=function
    original=result['configurePhysicsMode']
    if len(original.co_code)!=1890 or original.co_code[692:695]!='\x7c\x01\x00' or original.co_code[952:955]!='\x7c\x0c\x00':
        raise ValueError('geometry boundary changed')
    bytecode=original.co_code
    # Do not construct fake vectors or execute native-dependent operators.
    for start,end in [(692,864),(952,1166)]:
        jump=chr(dis.opmap['JUMP_ABSOLUTE'])+struct.pack('<H',end)
        bytecode=bytecode[:start]+jump+chr(dis.opmap['NOP'])*(end-start-3)+bytecode[end:]
    result['configurePhysicsMode']=types.CodeType(original.co_argcount,original.co_nlocals,
        original.co_stacksize,original.co_flags,bytecode,original.co_consts,original.co_names,
        original.co_varnames,original.co_filename,original.co_name,original.co_firstlineno,
        original.co_lnotab,original.co_freevars,original.co_cellvars)
    return result


def f32(value):return struct.unpack('<f',struct.pack('<f',value))[0]


def main():
    if sys.version_info[:2]!=(2,7):raise SystemExit('use CPython 2.7 for pinned bytecode')
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client',required=True);parser.add_argument('--output',required=True)
    args=parser.parse_args()
    with open(os.path.join(args.client,'version.xml'),'rb') as source:
        if b'v.0.9.22.0.1 #1513' not in source.read():raise ValueError('unsupported client build')
    with zipfile.ZipFile(os.path.join(args.client,'res/packages/scripts.pkg')) as archive:
        payload=archive.read('scripts/common/physics_shared.pyc')
    if payload[:4]!=b'\x03\xf3\x0d\x0a':raise ValueError('unsupported bytecode magic')
    code=marshal.loads(payload[8:]);reviewed=reviewed_functions(code);asset,_=extract(code)
    globals_={'__builtins__':{'max':max,'min':min,'tuple':tuple,'dict':dict},
        'max':max,'min':min,'tuple':tuple,'dict':dict,'None':None,
        'WEIGHT_SCALE':asset['constants']['WEIGHT_SCALE']}
    errors=[]
    globals_['LOG_CURRENT_EXCEPTION']=lambda:errors.append(True)
    globals_['applyRotationAndPowerFactors']=types.FunctionType(reviewed['applyRotationAndPowerFactors'],globals_)
    configure=types.FunctionType(reviewed['configurePhysicsMode'],globals_)
    update=types.FunctionType(reviewed['updatePhysicsCfg'],globals_)
    # Derive the forwarding set from original bytecode, independently of Rust.
    instructions=_instructions(reviewed['configurePhysicsMode'])
    forwarded=[]
    pattern=['LOAD_FAST','LOAD_CONST','BINARY_SUBSCR','LOAD_CONST','BINARY_SUBSCR',
             'LOAD_FAST','LOAD_CONST','STORE_SUBSCR']
    for offset in range(len(instructions)-7):
        rows=instructions[offset:offset+8]
        if ([row['opname'] for row in rows]==pattern and rows[1]['value']=='chassis'
                and rows[0]['value']==rows[5]['value']=='cfg'
                and rows[3]['value']==rows[6]['value']):
            forwarded.append(rows[3]['value'])
    if len(forwarded)!=27:raise ValueError('unreviewed chassis forwarding count')
    build_modes=mode_functions(code)
    rng=random.Random(1513);mode_cases=[];update_cases=[];factor_cases=[];composed_cases=[]
    for i in range(256):
        cfg=copy.deepcopy(asset['default_tank'])
        # These are explicit supplied selected-mode values, not resource defaults.
        for key in forwarded:
            previous=cfg['chassis'][key]
            if isinstance(previous,bool):
                supplied=bool(rng.randrange(2))
            elif isinstance(previous,(tuple,list)):
                supplied=[rng.uniform(.1,5) for _ in previous]
            elif isinstance(previous,(int,long,float)):
                supplied=rng.uniform(.1,5)
            else:raise ValueError('unreviewed forwarded value type: '+key)
            cfg['chassis'][key]=supplied
            # Deliberately disagree with the source so a missed copy is visible.
            cfg[key]=None
        cfg['engine'].update(smplFwMaxSpeed=rng.uniform(.1,80),smplBkMaxSpeed=rng.uniform(.1,30),
            powerFactor=rng.uniform(.1,3),rotationFactor=rng.uniform(-2,3))
        cfg['chassis'].update(wheelRadius=rng.uniform(.1,2),chassisMassFraction=rng.uniform(0,1),
            wheelSinkageResistFactor=rng.uniform(-1,2),angVelocityFactor=rng.uniform(-2,2),
            angVelocityFactor0=rng.uniform(.1,3))
        descriptor=dict(vehicle_name='sweden:S11_Strv_103B' if i%3==0 else 'ussr:R11_MS-1',
            weight_kg=rng.uniform(100,200000),has_siege_mode=i%2==0,
            hull_aiming=dict(pitch=dict(wheelCorrectionCenterZ=rng.uniform(-2,2),wheelsCorrectionSpeed=rng.uniform(0,2),
                wheelsCorrectionAngles=dict(pitchMin=rng.uniform(-1,0),pitchMax=rng.uniform(0,1)),isAvailable=i%4==0),
                yaw=dict(isAvailable=i%5==0)))
        geometry=dict(hull_size=[f32(rng.uniform(.5,8)) for _ in range(3)],
            hull_box_offset_z=f32(rng.uniform(-2,2)),turret_top_position=[f32(rng.uniform(-2,5)) for _ in range(3)],
            turret_top_width=rng.uniform(.1,4))
        gravity=rng.uniform(.1,3)
        input_=dict(configuration=copy.deepcopy(cfg),descriptor=descriptor,geometry=geometry,gravity_factor=gravity)
        cfg.update(hullSize=geometry['hull_size'],hullBoxOffsetZ=geometry['hull_box_offset_z'],
            turretTopPos=geometry['turret_top_position'],turretTopWidth=geometry['turret_top_width'])
        desc=Object(physics={'weight':descriptor['weight_kg']},hasSiegeMode=descriptor['has_siege_mode'],
            type=Object(name=descriptor['vehicle_name'],hullAimingParams=descriptor['hull_aiming']))
        configure(cfg,desc,gravity)
        if errors:raise ValueError('unexpected factor exception')
        mode_cases.append(dict(input=input_,result=cfg))
        if i<64:
            configuration=copy.deepcopy(input_['configuration'])
            configuration['modes']={'siegeMode':{'chassis':{'wheelRadius':rng.uniform(.1,2),
                'bodyHeight':rng.uniform(.5,2)},'engine':{'powerFactor':rng.uniform(.1,3)}}}
            if i%3==0:configuration['modes']['normal']={'engine':{'rotationFactor':rng.uniform(.1,3)}}
            expanded=build_modes(configuration)
            projections={}
            for name,mode in expanded['modes'].iteritems():
                projection=copy.deepcopy(geometry)
                projection['hull_size'][1]=f32(mode['chassis']['bodyHeight'])
                projections[name]=projection
                mode.update(hullSize=projection['hull_size'],hullBoxOffsetZ=projection['hull_box_offset_z'],
                    turretTopPos=projection['turret_top_position'],turretTopWidth=projection['turret_top_width'])
                configure(mode,desc,gravity)
            composed_cases.append(dict(input=dict(configuration=configuration,descriptor=descriptor,
                geometry=projections,gravity_factor=gravity),result=expanded))
        factor_input=copy.deepcopy(cfg)
        globals_['applyRotationAndPowerFactors'](factor_input)
        factor_cases.append(dict(input=cfg,result=factor_input))
        base=dict(engines={'motor':dict(powerFactor=rng.uniform(.1,2))},chassis={'tracks':dict(
            grounds={'hard':dict(friction=rng.uniform(.1,2),soft='overridden'),
                'medium':dict(friction=rng.uniform(.1,2)),'soft':dict(friction=rng.uniform(.1,2))})})
        if i%3==0:base['fakegearbox']={}
        if i%5==0:base['engines']={}
        if i%7==0:base['chassis']={}
        detailed=dict(previous=i)
        output_cfg=dict(engine={'old':1},chassis={'old':2})
        material_map={'hard':4,'medium':7}
        before=dict(base=copy.deepcopy(base),detailed=copy.deepcopy(detailed),configuration=copy.deepcopy(output_cfg),
            engine_name='motor',chassis_name='tracks',material_map=material_map)
        globals_['EFFECT_MATERIAL_INDEXES_BY_NAMES']=material_map
        desc=Object(type=Object(xphysics={'detailed':detailed}),engine=Object(name='motor'),chassis=Object(name='tracks'))
        update(base,desc,output_cfg)
        update_cases.append(dict(input=before,result=dict(detailed=detailed,configuration=output_cfg)))
    with open(args.output,'wb') as output:
        json.dump(dict(format='wot-vehicle-modes-reference-v1',geometry_blocks_skipped=[[692,864],[952,1166]],
            modes=mode_cases,updates=update_cases,factors=factor_cases,composed=composed_cases),output,allow_nan=False)
    print('Executed %d scalar modes, %d module updates, %d factor projections and %d composed mode sets'%
        (len(mode_cases),len(update_cases),len(factor_cases),len(composed_cases)))


if __name__=='__main__':main()
