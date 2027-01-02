#!/usr/bin/env python3
"""Execute reviewed Vehicle helper arithmetic in fenced #1513 x86 emulation."""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver,HEAP,STACK
from inspect_client import inspect_client

ANCHOR=(0xf98060,0xf980fb)
SIDE_SUM=(0xf82de0,0xf82eaf)
HELPER_RANGES=[(ANCHOR[0],0xf98100),SIDE_SUM,(0xf91010,0xf91015)]


def install_anchor_helpers(kernel,anchors,world,installation):
    """Attach actual Anchor virtual thunks after the Vehicle's chassis call."""
    import unicorn
    u=kernel.uc
    scratch=0x42000000
    if not getattr(kernel,'_anchor_scratch',False):
        u.mem_map(scratch,0x10000,unicorn.UC_PROT_READ|unicorn.UC_PROT_WRITE)
        kernel._anchor_scratch=True
    u.mem_write(scratch,bytes(0x10000))
    def write(address,values,kind='f'):
        u.mem_write(address,struct.pack('<%d%s'%(len(values),kind),*values))
    pointers=[]
    write(scratch+0x9008,[0xf91010],'I')
    for index,anchor in enumerate(anchors):
        actor=scratch+index*0x100
        pointers.append(actor)
        write(actor,[scratch+0x9000,world,installation['owner']],'I')
        write(actor+0xc,[anchor['gain'],anchor['offset'],anchor['cap'],anchor['factor']])
        u.mem_write(actor+0x1c,bytes([anchor['active']]))
        write(actor+0x24,[0xffffffff if anchor['constraint'] is None else anchor['constraint']],'I')
    write(scratch+0x8000,pointers,'I')
    write(installation['owner']+0x654,[scratch+0x8000,scratch+0x8000+len(pointers)*4],'I')


class NativeHelpers(NativeSolver):
    def __init__(self,client):
        super().__init__(client/'WorldOfTanks.exe',[ANCHOR,SIDE_SUM])
        import pefile
        p=pefile.PE(str(client/'WorldOfTanks.exe'))
        for address,value in [(ANCHOR[0],'558bec5157'),(SIDE_SUM[0],'558bec515356')]:
            if p.get_data(address-0x400000,len(bytes.fromhex(value)))!=bytes.fromhex(value):
                raise ValueError('helper anchor mismatch: %x'%address)

    def evaluate(self,case):
        u,r=self.uc,self.reg
        u.mem_write(HEAP,bytes(0x10000))
        def write(address,values,kind='f'):
            u.mem_write(address,struct.pack('<%d%s'%(len(values),kind),*values))
        actor,owner,chassis,descriptor,row,tracks=[HEAP+x for x in (0x1000,0x1800,0x2000,0x3000,0x4000,0x5000)]
        write(actor+4,[HEAP,owner],'I');write(owner+0x1b8,[chassis],'I')
        write(actor+0xc,[case['gain'],case['offset'],case['cap'],case['factor']])
        u.mem_write(actor+0x1c,bytes([case['active']]))
        write(actor+0x24,[0 if case['bound'] else 0xffffffff],'I')
        write(HEAP+0xb8,[descriptor],'I');write(descriptor+0x30,[HEAP+0x3500,0],'I')
        write(HEAP+0x3500,[row],'I');write(row+0x60,[-17.,19.])
        write(chassis+0xa4,[tracks,tracks+len(case['loads'])*0x4b4],'I')
        for i,value in enumerate(case['loads']):write(tracks+i*0x4b4+0x3a0,[value])
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80)
        u.reg_write(r.UC_X86_REG_FPCW,0x027f)
        u.reg_write(r.UC_X86_REG_ESP,STACK);u.reg_write(r.UC_X86_REG_ECX,actor)
        u.emu_start(*ANCHOR,count=3000)
        if u.reg_read(r.UC_X86_REG_EIP)!=ANCHOR[1]:raise ValueError('helper instruction budget exhausted')
        return list(struct.unpack('<2I',u.mem_read(row+0x60,8)))


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client',type=Path,required=True);parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args();inspect_client(args.client)
    kernel,rng,cases=NativeHelpers(args.client),random.Random(1513),[]
    for i in range(512):
        case=dict(active=i%7!=0,bound=i%11!=0,factor=rng.uniform(0,3),gain=rng.uniform(0,3),
            offset=rng.uniform(0,2),cap=rng.uniform(0,4),loads=[rng.uniform(0,100) for _ in range(i%15)])
        cases.append(dict(input=case,limit_bits=kernel.evaluate(case)))
    args.output.write_text(json.dumps(dict(format='wot-helpers-reference-v1',anchors=cases),allow_nan=False),encoding='utf-8')
    print('Captured %d original Anchor callbacks'%len(cases))


if __name__=='__main__':main()
