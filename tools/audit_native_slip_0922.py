#!/usr/bin/env python3
"""Capture complete native contact-velocity/ellipse/blend/boost grip scales."""
import argparse
import json
from pathlib import Path
import random
from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client
import struct

START,END=0xf88e90,0xf8908e
CHASSIS,WHEEL,MODE,MODES,CONTROLS,OUTPUT=[HEAP+i for i in (0,0x1000,0x2000,0x2800,0x3000,0x4000)]


class NativeSlip(NativeSolver):
    def __init__(self,client):
        super().__init__(client/'WorldOfTanks.exe',[(START,END),(0xf967a0,0xf96851)])
        for address,expected in [(START,'558bec83ec08'),(0xf967a0,'558becf30f105d0c')]:
            if bytes(self.uc.mem_read(address,len(bytes.fromhex(expected))))!=bytes.fromhex(expected):
                raise ValueError('slip scale anchor mismatch: %x'%address)
        if bytes(self.uc.mem_read(0x14b2500,4))!=struct.pack('<f',.01):
            raise ValueError('slip threshold mismatch')

    def write(self,address,values,kind='f'):
        self.uc.mem_write(address,struct.pack('<%d%s'%(len(values),kind),*values))

    def evaluate(self,c):
        u,r=self.uc,self.reg
        u.mem_write(HEAP,bytes(0x10000));u.mem_write(STACK-0x1000,bytes(0x2000))
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80)
        self.write(CHASSIS+0x7c,[c['lateral_base'],c['longitudinal_base']])
        self.write(CHASSIS+0x88,[c['lateral_boost']])
        self.write(CHASSIS+0xb4,[CONTROLS,CONTROLS+56],'I')
        self.write(CHASSIS+0xc0,[0,MODES],'I');self.write(MODES,[MODE],'I')
        self.write(MODE+0x94,[c['lateral_blend']])
        for offset,flag in zip((0x135,0x138),c['owner_boost_flags']):u.mem_write(CHASSIS+offset,bytes([int(flag)]))
        for i,flag in enumerate(c['side_slip_flags']):u.mem_write(CONTROLS+i*28+13,bytes([int(flag)]))
        self.write(WHEEL+0x12c,c['angular_velocity']+c['linear_velocity'])
        self.write(WHEEL+0x18c,c['center']);self.write(WHEEL+0x3cc,c['point'])
        self.write(WHEEL+0x374,c['tangent_374']+c['tangent_380'])
        self.write(WHEEL+0x3ac,[c['material_scales'][1],c['material_scales'][0]])
        self.write(STACK,[END,WHEEL,int(c['fixed']),OUTPUT,OUTPUT+4],'I')
        u.reg_write(r.UC_X86_REG_ECX,CHASSIS);u.reg_write(r.UC_X86_REG_ESP,STACK)
        u.emu_start(START,END,count=500)
        if u.reg_read(r.UC_X86_REG_EIP)!=END:raise ValueError('slip instruction budget exhausted')
        return list(struct.unpack('<2I',u.mem_read(OUTPUT,8)))


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--client',type=Path,required=True)
    p.add_argument('--output',type=Path,required=True);args=p.parse_args();inspect_client(args.client)
    native=NativeSlip(args.client);rng=random.Random(1513);cases=[]
    vector=lambda:[rng.uniform(-3,3) for _ in range(3)]
    for i in range(384):
        c=dict(fixed=bool(i%2),lateral_base=rng.uniform(.1,3),longitudinal_base=rng.uniform(.1,3),
            lateral_blend=rng.uniform(0,1),lateral_boost=rng.uniform(0,2),
            owner_boost_flags=[bool(i&2),bool(i&4)],side_slip_flags=[bool(i&8),bool(i&16)],
            material_scales=[rng.uniform(.1,2),rng.uniform(.1,2)],
            center=vector(),point=vector(),angular_velocity=vector(),linear_velocity=vector(),
            tangent_374=vector(),tangent_380=vector())
        if i<6:c.update(fixed=False,angular_velocity=[0.]*3,linear_velocity=[[0.,0.,0.],[.005,0.,0.],
            [.01,0.,0.],[.010001,0.,0.],[0.,1.,0.],[1.,0.,0.]][i],tangent_374=[0.,0.,1.],tangent_380=[1.,0.,0.])
        cases.append(dict(input=c,bits=native.evaluate(c)))
    args.output.write_text(json.dumps(dict(format='wot-slip-scales-v1',cases=cases),indent=2))
    print('Captured %d native slip scale cases'%len(cases))


if __name__=='__main__':main()
