#!/usr/bin/env python3
"""Replay the exact #1513 Gimlet callback with private native state.

Original bytes only, bounded read-only-image x86 emulation; no game process,
resource inference, allocator or unreviewed virtual call executes.
"""
import argparse
import copy
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver,HEAP,STACK
from inspect_client import inspect_client

GIMLET=(0xf98100,0xf983d8)
INTERPOLATE=(0xf979a0,0xf97a26)
PROJECTION=(0xf97940,0xf97969)
AVERAGE=(0xf82ac0,0xf82b2c)
SIDE_SUM=(0xf82de0,0xf82eaf)
STOP=HEAP+0xf000
GIMLET_RANGES=[GIMLET,INTERPOLATE,PROJECTION,AVERAGE,SIDE_SUM,(0xf91020,0xf91028)]


def install_gimlet_helpers(kernel,helpers,installation):
    """Attach actual Gimlet thunks after existing Anchor helpers."""
    import unicorn
    u=kernel.uc;scratch=0x43000000
    if not getattr(kernel,'_gimlet_scratch',False):
        u.mem_map(scratch,0x10000,unicorn.UC_PROT_READ|unicorn.UC_PROT_WRITE)
        kernel._gimlet_scratch=True
    u.mem_write(scratch,bytes(0x10000))
    def write(address,values,kind='f'):
        u.mem_write(address,struct.pack('<%d%s'%(len(values),kind),*values))
    def words(address,count):return list(struct.unpack('<%dI'%count,u.mem_read(address,count*4)))
    owner=installation['owner'];chassis=words(owner+0x1b8,1)[0]
    begin,end=words(owner+0x654,2)
    pointers=words(begin,(end-begin)//4) if end!=begin else []
    world=words(chassis+4,1)[0]
    owner_mode=words(words(owner+0x63c,1)[0],1)[0]
    chassis_mode=words(words(chassis+0xc4,1)[0],1)[0]
    tracks,tracks_end=words(chassis+0xa4,2)
    track_count=(tracks_end-tracks)//0x4b4
    write(scratch+0x9008,[0xf91020],'I')
    for index,helper in enumerate(helpers):
        actor=scratch+index*0x100;pointers.append(actor)
        write(actor,[scratch+0x9000,world,owner],'I');write(actor+0x18,helper['coefficients'])
        write(actor+0x50,[0xffffffff if helper['constraint'] is None else helper['constraint']],'I')
        for offset,value in zip([0x1c,0x15,0x16,0x610,0x730],helper['vehicle_flags']):u.mem_write(owner+offset,bytes([value]))
        write(owner+4,[helper['vehicle_word_04']],'I');write(owner+8,[helper['vehicle_scalar_08']])
        write(owner+0x2e4,helper['projection_vector']);write(owner+0x328,helper['projection_axis'])
        write(owner_mode+0x3c,[helper['owner_mode_3c']])
        u.mem_write(chassis+0x111,bytes([helper['chassis_flag_111']]))
        write(chassis+0x118,[helper['chassis_scalar_118']]);write(chassis_mode+0x1bc,[helper['chassis_mode_1bc']])
        write(chassis_mode+0x1cc,[helper['chassis_mode_1cc']])
        if len(helper['track_factors'])!=track_count:raise ValueError('composed Gimlet track-count mismatch')
        for i,value in enumerate(helper['track_factors']):write(tracks+i*0x4b4+0x3b0,[value])
        control_begin,control_end=words(chassis+0xb4,2)
        if len(helper['control_bits'])!=(control_end-control_begin)//0x1c:raise ValueError('composed Gimlet control-count mismatch')
        for i,value in enumerate(helper['control_bits']):u.mem_write(control_begin+i*0x1c+0xd,bytes([value]))
    write(scratch+0x8000,pointers,'I');write(owner+0x654,[scratch+0x8000,scratch+0x8000+len(pointers)*4],'I')


class NativeGimlet(NativeSolver):
    def __init__(self,client):
        super().__init__(client/'WorldOfTanks.exe',[GIMLET,INTERPOLATE,PROJECTION,AVERAGE,SIDE_SUM])
        import pefile,unicorn
        p=pefile.PE(str(client/'WorldOfTanks.exe'))
        for address,value in [(GIMLET[0],'558bec83ec10'),(INTERPOLATE[0],'558becf30f106510'),
                              (PROJECTION[0],'d981e8020000'),(AVERAGE[0],'558bec518b91a4000000')]:
            if p.get_data(address-0x400000,len(bytes.fromhex(value)))!=bytes.fromhex(value):
                raise ValueError('Gimlet anchor mismatch: %x'%address)
        for address,value in [(0x14ae8f0,-1.),(0x14ae8e4,.5),(0x14d6300,1e-8)]:
            if p.get_data(address-0x400000,4)!=struct.pack('<f',value):
                raise ValueError('Gimlet constant mismatch')
        self.interpolations=[]
        def observe(uc,address,size,_):
            if address==INTERPOLATE[0]:
                sp=uc.reg_read(self.reg.UC_X86_REG_ESP)
                self.interpolations.append(list(struct.unpack('<5f',uc.mem_read(sp+4,20))))
        self.uc.hook_add(unicorn.UC_HOOK_CODE,observe)

    def evaluate(self,case):
        u,r=self.uc,self.reg
        u.mem_write(HEAP,bytes(0x10000))
        def write(address,values,kind='f'):
            u.mem_write(address,struct.pack('<%d%s'%(len(values),kind),*values))
        actor,owner,chassis,descriptor,row,tracks=[HEAP+x for x in (0x1000,0x1800,0x2000,0x3000,0x4000,0x5000)]
        write(actor+4,[HEAP,owner],'I');write(owner+0x1b8,[chassis],'I')
        write(actor+0x18,case['coefficients'])
        write(actor+0x50,[0 if case['bound'] else 0xffffffff],'I')
        write(HEAP+0xb8,[descriptor],'I');write(descriptor+0x30,[HEAP+0x3500,0],'I')
        write(HEAP+0x3500,[row],'I');write(row+0x60,[-17.,19.])
        for offset,value in zip([0x1c,0x15,0x16,0x610,0x730],case['vehicle_flags']):
            u.mem_write(owner+offset,bytes([value]))
        write(owner+4,[case['vehicle_word_04']],'I')
        write(owner+8,[case['vehicle_scalar_08']])
        write(owner+0x2e4,case['projection_vector']);write(owner+0x328,case['projection_axis'])
        write(owner+0x638,[0,HEAP+0x3900],'I');write(HEAP+0x3900,[HEAP+0x3800,0],'I')
        write(HEAP+0x383c,[case['owner_mode_3c']])
        u.mem_write(chassis+0x111,bytes([case['chassis_flag_111']]))
        write(chassis+0x118,[case['chassis_scalar_118']])
        write(chassis+0xc0,[0,HEAP+0x3400],'I');write(HEAP+0x3400,[HEAP+0x3600,0],'I')
        write(HEAP+0x37cc,[case['chassis_mode_1cc']]);write(HEAP+0x37bc,[case['chassis_mode_1bc']])
        write(chassis+0xa4,[tracks,tracks+len(case['loads'])*0x4b4],'I')
        for i,(load,factor) in enumerate(zip(case['loads'],case['track_factors'])):
            write(tracks+i*0x4b4+0x3a0,[load]);write(tracks+i*0x4b4+0x3b0,[factor])
        write(chassis+0xb4,[HEAP+0x9400,HEAP+0x9400+len(case['control_bits'])*0x1c],'I')
        for i,value in enumerate(case['control_bits']):u.mem_write(HEAP+0x940d+i*0x1c,bytes([value]))
        self.interpolations=[]
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80);u.reg_write(r.UC_X86_REG_FPCW,0x027f)
        write(STACK,[STOP,1],'I')
        u.reg_write(r.UC_X86_REG_ESP,STACK);u.reg_write(r.UC_X86_REG_ECX,actor)
        u.emu_start(GIMLET[0],STOP,count=5000)
        if u.reg_read(r.UC_X86_REG_EIP)!=STOP:raise ValueError('Gimlet instruction budget exhausted')
        return dict(limit_bits=list(struct.unpack('<2I',u.mem_read(row+0x60,8))),
                    interpolations=self.interpolations)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client',type=Path,required=True);parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args();inspect_client(args.client)
    kernel,rng,cases=NativeGimlet(args.client),random.Random(1513),[]
    for i in range(768):
        count=2+i%13
        case=dict(bound=i%17!=0,coefficients=[rng.uniform(.01,4) for _ in range(13)],
            vehicle_flags=[bool(i&1),bool(i&2),bool(i&4),bool(i&8),bool(i&16)],
            vehicle_word_04=0 if i%3 else i+1,vehicle_scalar_08=rng.uniform(-1,8),
            projection_vector=[rng.uniform(-2,2) for _ in range(3)],projection_axis=[rng.uniform(-1,1) for _ in range(3)],
            owner_mode_3c=rng.uniform(.1,4),chassis_flag_111=bool(i&32),chassis_scalar_118=rng.uniform(-1,1),
            chassis_mode_1cc=.5,chassis_mode_1bc=rng.uniform(.1,4),
            loads=[rng.uniform(0,100) for _ in range(count)],track_factors=[rng.uniform(.1,2) for _ in range(count)],
            control_bits=[True]*(i%4) if i%5 else [True,False])
        cases.append(dict(input=case,**kernel.evaluate(case)))
    seed=next(c['input'] for c in cases if c['interpolations'])
    threshold=struct.unpack('<I',struct.pack('<f',1e-8))[0]
    for edge in range(12):
        case=copy.deepcopy(seed)
        case.update(vehicle_flags=[bool(edge&1),bool(edge&2),True,False,False],
            vehicle_word_04=0,chassis_flag_111=False,loads=[1e-10,1e-10],
            track_factors=[1.,1.],control_bits=[True,True],vehicle_scalar_08=.5,
            owner_mode_3c=1.,projection_vector=[.25,0.,0.],projection_axis=[1.,0.,0.])
        c=case['coefficients']
        c[3:]=[1.,-1.,0.,0.,2.,4.,3.,5.,1.,0.]
        if edge<3:
            c[6]=struct.unpack('<f',struct.pack('<I',threshold+edge-1))[0]
            c[9]=c[10]=struct.unpack('<f',struct.pack('<I',0x7f7fffff))[0]
            c[11]=c[12]=0.
        elif edge<6:
            c[5]=1.;c[6]=-2.;c[3]=2.;c[4]=-3.
        elif edge<9:
            c[6]=0.;c[4]=0.;c[11]=c[12]=1.
        else:
            case.update(bound=False,loads=[],track_factors=[])
        cases.append(dict(input=case,**kernel.evaluate(case)))
    args.output.write_text(json.dumps(dict(format='wot-gimlet-reference-v1',cases=cases),allow_nan=False),encoding='utf-8')
    print('Captured %d original Gimlet callbacks; %d interpolating cases'%
          (len(cases),sum(bool(c['interpolations']) for c in cases)))


if __name__=='__main__':main()
