#!/usr/bin/env python3
"""Audit original #1513 Rail arithmetic and configured-material selection.

Mutable global reads (two floats and one material-map entry) are supplied at
their exact MOV boundaries; original code/math/lookup uses private configured
tables. The executable image remains read-only. No game process runs.
"""
import argparse
import copy
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver,HEAP,STACK
from inspect_client import inspect_client

RAIL=(0xf983e0,0xf9860d)
MATERIAL=(0xf96860,0xf968ca)
MAP=(0xf600d0,0xf600eb)
STOP=HEAP+0xf000
RAIL_RANGES=[RAIL,MATERIAL,MAP,(0xf91030,0xf91035)]


def install_runtime_reads(kernel,state):
    """Supply only the reviewed mutable-global MOV loads, never image writes."""
    import unicorn
    def supplied(uc,address,size,_):
        case=state()
        if address in (0xf983fe,0xf98406):
            field,register,resume=('blend_end',kernel.reg.UC_X86_REG_XMM2,0xf98406) if address==0xf983fe else ('blend_start',kernel.reg.UC_X86_REG_XMM3,0xf9840e)
            uc.reg_write(register,struct.unpack('<I',struct.pack('<f',case[field]))[0])
            uc.reg_write(kernel.reg.UC_X86_REG_EIP,resume)
        elif address==0xf600dd:
            if uc.reg_read(kernel.reg.UC_X86_REG_EAX)!=case['material_id']:raise ValueError('unexpected Rail material ID')
            uc.reg_write(kernel.reg.UC_X86_REG_EAX,case['mapped_index']&0xffffffff)
            uc.reg_write(kernel.reg.UC_X86_REG_EIP,0xf600e4)
    kernel.uc.hook_add(unicorn.UC_HOOK_CODE,supplied)


def install_rail_helper(kernel,helper,installation):
    import unicorn
    u=kernel.uc;scratch=0x44000000
    if not getattr(kernel,'_rail_scratch',False):
        u.mem_map(scratch,0x10000,unicorn.UC_PROT_READ|unicorn.UC_PROT_WRITE)
        install_runtime_reads(kernel,lambda:kernel._rail_state)
        kernel._rail_scratch=True
    kernel._rail_state=helper
    u.mem_write(scratch,bytes(0x10000))
    def write(address,values,kind='f'):
        u.mem_write(address,struct.pack('<%d%s'%(len(values),kind),*values))
    def words(address,count):return list(struct.unpack('<%dI'%count,u.mem_read(address,count*4)))
    owner=installation['owner'];chassis=words(owner+0x1b8,1)[0];world=words(chassis+4,1)[0]
    begin,end=words(owner+0x654,2)
    pointers=words(begin,(end-begin)//4) if end!=begin else []
    write(scratch,[scratch+0x9000,world,owner],'I');write(scratch+0x9008,[0xf91030],'I')
    write(scratch+0x10,[helper['helper_factor_10']]);write(scratch+0x18,[helper['constraint']],'I')
    write(owner+0x1ac,[world],'I');write(owner+4,[helper['vehicle_word_04']],'I')
    u.mem_write(owner+0x20,bytes([helper['vehicle_flag_20']]))
    u.mem_write(owner+0x610,bytes([helper['vehicle_flag_610']]))
    write(owner+0x31c,[helper['vehicle_scalar_31c']]);write(owner+0x2e4,helper['projection_vector'])
    write(owner+0x328,helper['projection_axis'])
    owner_mode=words(words(owner+0x63c,1)[0],1)[0];write(owner_mode+0x44,[helper['owner_mode_44']])
    mode=words(words(chassis+0xc4,1)[0],1)[0]
    write(chassis+0xc,[helper['category'],helper['material_id']],'I')
    write(mode+0x54,[scratch+0xa000,scratch+0xa000+len(helper['materials'])*0x78],'I')
    for i,record in enumerate(helper['materials']):
        for category,values in enumerate(record):write(scratch+0xa000+i*0x78+category*0x28,values)
    tracks,tracks_end=words(chassis+0xa4,2)
    if len(helper['track_values'])!=(tracks_end-tracks)//0x4b4:raise ValueError('composed Rail track-count mismatch')
    for i,value in enumerate(helper['track_values']):write(tracks+i*0x4b4+0x390,[value])
    control_begin,control_end=words(chassis+0xb4,2)
    if len(helper['control_bits'])!=(control_end-control_begin)//0x1c:raise ValueError('composed Rail control-count mismatch')
    for i,value in enumerate(helper['control_bits']):u.mem_write(control_begin+i*0x1c+0xd,bytes([value]))
    pointers.append(scratch);write(scratch+0x8000,pointers,'I')
    write(owner+0x654,[scratch+0x8000,scratch+0x8000+len(pointers)*4],'I')


class NativeRail(NativeSolver):
    def __init__(self,client):
        super().__init__(client/'WorldOfTanks.exe',[RAIL,MATERIAL,MAP])
        import pefile
        p=pefile.PE(str(client/'WorldOfTanks.exe'))
        for address,value in [(RAIL[0],'558bec83ec0c'),(0xf983fe,'f30f1015101b1302'),
            (0xf98406,'f30f101d38baa501'),(MATERIAL[0],'558bec5657'),
            (0xf600dd,'8b0485f8161302')]:
            if p.get_data(address-0x400000,len(bytes.fromhex(value)))!=bytes.fromhex(value):
                raise ValueError('Rail instruction anchor mismatch: %x'%address)
        self.state=None
        install_runtime_reads(self,lambda:self.state)

    def evaluate(self,case):
        u,r=self.uc,self.reg;self.state=case
        u.mem_write(HEAP,bytes(0x10000))
        def write(address,values,kind='f'):
            u.mem_write(address,struct.pack('<%d%s'%(len(values),kind),*values))
        actor,owner,chassis,descriptor,row,tracks=[HEAP+x for x in (0x1000,0x1800,0x2000,0x3000,0x4000,0x5000)]
        write(actor+4,[HEAP,owner],'I');write(actor+0x10,[case['helper_factor_10']]);write(actor+0x18,[0],'I')
        write(owner+0x1b8,[chassis],'I');write(owner+0x1ac,[HEAP],'I')
        write(owner+4,[case['vehicle_word_04']],'I')
        u.mem_write(owner+0x20,bytes([case['vehicle_flag_20']]))
        u.mem_write(owner+0x610,bytes([case['vehicle_flag_610']]))
        write(owner+0x31c,[case['vehicle_scalar_31c']]);write(owner+0x2e4,case['projection_vector'])
        write(owner+0x328,case['projection_axis'])
        write(owner+0x638,[0,HEAP+0x3900],'I');write(HEAP+0x3900,[HEAP+0x3800,0],'I')
        write(HEAP+0x3844,[case['owner_mode_44']])
        write(HEAP+0xb8,[descriptor],'I');write(descriptor+0x30,[HEAP+0x3500,0],'I')
        write(HEAP+0x3500,[row],'I');write(row+0x60,[-17.,19.])
        write(chassis+0xc,[case['category'],case['material_id']],'I')
        write(chassis+0xc0,[0,HEAP+0x3400],'I');write(HEAP+0x3400,[HEAP+0x3600,0],'I')
        write(HEAP+0x3654,[HEAP+0xa000,HEAP+0xa000+len(case['materials'])*0x78],'I')
        for i,record in enumerate(case['materials']):
            for category,values in enumerate(record):write(HEAP+0xa000+i*0x78+category*0x28,values)
        write(chassis+0xa4,[tracks,tracks+len(case['track_values'])*0x4b4],'I')
        for i,value in enumerate(case['track_values']):write(tracks+i*0x4b4+0x390,[value])
        write(chassis+0xb4,[HEAP+0x9400,HEAP+0x9400+len(case['control_bits'])*0x1c],'I')
        for i,value in enumerate(case['control_bits']):u.mem_write(HEAP+0x940d+i*0x1c,bytes([value]))
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80);u.reg_write(r.UC_X86_REG_FPCW,0x027f)
        write(STACK,[STOP],'I');u.reg_write(r.UC_X86_REG_ESP,STACK);u.reg_write(r.UC_X86_REG_ECX,actor)
        u.emu_start(RAIL[0],STOP,count=5000)
        if u.reg_read(r.UC_X86_REG_EIP)!=STOP:raise ValueError('Rail instruction budget exhausted')
        return list(struct.unpack('<2I',u.mem_read(row+0x60,8)))


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client',type=Path,required=True);parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args();inspect_client(args.client)
    kernel,rng,cases=NativeRail(args.client),random.Random(1513),[]
    for i in range(768):
        materials=[[[rng.uniform(0,1),rng.uniform(0,2),rng.uniform(2,4),rng.uniform(0,2),rng.uniform(0,2)]
                    for _ in range(3)] for _ in range(1+i%3)]
        case=dict(blend_start=.5,blend_end=[.5,1.,0.,2.][i%4],vehicle_scalar_31c=rng.uniform(-1,3),
            vehicle_word_04=0 if i%3 else i+1,vehicle_flag_20=bool(i&4),vehicle_flag_610=bool(i&8),
            projection_vector=[rng.uniform(-2,2) for _ in range(3)],projection_axis=[rng.uniform(-1,1) for _ in range(3)],
            owner_mode_44=rng.uniform(.01,3),helper_factor_10=rng.uniform(.01,3),
            control_bits=[True]*(i%4) if i%5 else [True,False],
            track_values=[rng.uniform(0,10) for _ in range(i%15)],
            mapped_index=(i%7)-2,material_id=300 if i%11==0 else i%256,category=i%5,materials=materials)
        cases.append(dict(input=case,limit_bits=kernel.evaluate(case)))
    threshold=struct.unpack('<I',struct.pack('<f',1e-8))[0]
    for edge in range(12):
        case=copy.deepcopy(cases[1]['input'])
        case.update(blend_start=0.,blend_end=1.,vehicle_scalar_31c=0.,vehicle_word_04=0,
            vehicle_flag_20=False,vehicle_flag_610=False,control_bits=[True],
            projection_vector=[0.,0.,0.],projection_axis=[1.,0.,0.],
            track_values=[1.,2.],material_id=0,mapped_index=0,category=3,
            materials=[[[0.,2.,0.,5.,7.]]*3])
        if edge<3:case['projection_vector'][0]=[-1.,0.,1.][edge]
        elif edge<6:
            case['materials'][0]=[[1.,2.,1.,5.,7.]]*3
            case['projection_vector'][0]=[0.,1.,2.][edge-3]
        elif edge<9:
            case['blend_end']=struct.unpack('<f',struct.pack('<I',threshold+edge-7))[0]
        else:
            case.update(control_bits=[False],materials=[],track_values=[])
        cases.append(dict(input=case,limit_bits=kernel.evaluate(case)))
    args.output.write_text(json.dumps(dict(format='wot-rail-reference-v1',cases=cases),allow_nan=False),encoding='utf-8')
    print('Captured %d original Rail callbacks with native material selection'%len(cases))


if __name__=='__main__':main()
