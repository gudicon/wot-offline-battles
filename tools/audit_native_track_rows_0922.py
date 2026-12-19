#!/usr/bin/env python3
"""Capture #1513 ordinary contact row-producer arguments, before preparation.

Bounded emulation runs original TrackChassis normal/tangent producer branches.
Row preparation, cache handles and report-vector allocation are intercepted at
their call boundaries; normalization uses the owned system D3DX helper. This
does not execute a world or establish terrain/provider/material parity.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_d3dx_math_0922 import Oracle
from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

START, END = 0xf881a0, 0xf8868f
CHASSIS, TRACK, MODE, MODES, WORLD, GROUPS, OUTPUT = [HEAP + n for n in (0x100,0x1000,0x2000,0x3000,0x4000,0x5000,0x6000)]


class NativeRows(NativeSolver):
    def __init__(self, client, oracle):
        super().__init__(client / 'WorldOfTanks.exe', [(START, END),(0xf87a00,0xf87bea)])
        import unicorn
        self.oracle = oracle
        self.rows = []
        def hook(uc, address, size, _):
            esp = uc.reg_read(self.reg.UC_X86_REG_ESP)
            if address in (0xf88358,0xf8835f,0xf88611,0xf8866a,0xf88671,0xf87b4f,0xf87bb5,0xf87bbc):
                pointer, error, unused = self.words(esp,3)
                d = dict(axis_bits=self.words(pointer,3), anchor_a_bits=self.words(pointer+0x10,3),
                         anchor_b_bits=self.words(pointer+0x20,3), body_a=self.words(pointer+0x30,1)[0],
                         body_b=self.words(pointer+0x34,1)[0], limits_bits=self.words(pointer+0x38,2),
                         kind=self.words(pointer+0x44,1)[0], correction_bits=self.words(pointer+0x48,2),
                         cache_bits=self.words(pointer+0x50,1)[0], softness_bits=self.words(pointer+0x54,1)[0],
                         error_bits=error, pair=address in (0xf8835f,0xf88671,0xf87bbc))
                self.rows.append(d)
                self.write(OUTPUT+0x40,[len(self.rows)-1],'I')
                uc.reg_write(self.reg.UC_X86_REG_EAX,OUTPUT)
                self.skip(address,12)
            elif address in (0xf88371,0xf8868a,0xf87bd2): self.skip(address,8)
            elif address == 0xf88397: self.skip(address,4)
            elif address == 0xf87bdf: self.skip(address,0)
            elif address == 0xf88420:
                dst,src=self.words(esp,2)
                output=self.oracle.call(1,self.floats(src,3))
                self.write(dst,output,'I')
                self.skip(address,8)
        self.uc.hook_add(unicorn.UC_HOOK_CODE,hook)

    def skip(self, address, count):
        u,r=self.uc,self.reg
        u.reg_write(r.UC_X86_REG_ESP,u.reg_read(r.UC_X86_REG_ESP)+count)
        u.reg_write(r.UC_X86_REG_EIP,address+5)

    def write(self,addr,values,kind='f'):
        self.uc.mem_write(addr,struct.pack('<%d%s'%(len(values),kind),*values))

    def words(self,addr,count): return list(struct.unpack('<%dI'%count,self.uc.mem_read(addr,count*4)))
    def floats(self,addr,count): return list(struct.unpack('<%df'%count,self.uc.mem_read(addr,count*4)))

    def evaluate(self, case):
        u,r=self.uc,self.reg
        u.mem_write(HEAP,bytes(0x10000))
        u.mem_write(STACK-0x1000,bytes(0x2000))
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80)
        u.reg_write(r.UC_X86_REG_ECX,CHASSIS)
        u.reg_write(r.UC_X86_REG_ESP,STACK)
        self.write(STACK,[0,TRACK],'I')
        self.write(CHASSIS+4,[WORLD],'I')
        self.write(CHASSIS+0xc0,[0,MODES],'I')
        self.write(MODES,[MODE],'I')
        self.write(WORLD+0x10,[GROUPS],'I')
        self.write(TRACK+0x3b4,[0],'I')
        u.mem_write(TRACK+0x3c8,b'\1')
        self.write(TRACK+0x3cc,case['point_a'])
        self.write(TRACK+0x3d8,case['point_b'])
        self.write(TRACK+0x3e4,case['normal'])
        self.write(TRACK+0x15c,case['forward'])
        self.write(TRACK+0x430,[case['caches'][0]])
        self.write(TRACK+0x448,[case['caches'][2]])
        self.write(TRACK+0x43c,[case['caches'][1]])
        self.write(TRACK+0x3f4,[HEAP+0x7000 if case['pair'] else 0],'I')
        self.write(MODE+0x70,[case['factor'],case['deadzone']])
        u.mem_write(MODE+0x78,bytes([int(case['split'])]))
        u.mem_write(MODE+0x98,bytes([int(case['track_axis'])]))
        self.rows=[]
        u.emu_start(START,END,count=1000)
        if u.reg_read(r.UC_X86_REG_EIP)!=END: raise ValueError('contact row producer instruction budget exhausted')
        if len(self.rows)!=3: raise ValueError('ordinary producer must emit exactly three rows')
        # Replace private body pointers with stable caller body indices.
        for row in self.rows:
            row['body_a']=0 if row['body_a']==TRACK+0x1c else row['body_a']
            row['body_b']=1 if row['body_b']==HEAP+0x7000 else row['body_b']
        return self.rows


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client',type=Path,required=True)
    p.add_argument('--helper',type=Path,required=True)
    p.add_argument('--output',type=Path,required=True)
    args=p.parse_args()
    inspect_client(args.client)
    rng=random.Random(1513)
    cases=[]
    with Oracle(args.helper) as oracle:
        native=NativeRows(args.client,oracle)
        for i in range(128):
            c=dict(point_a=[rng.uniform(-10,10) for _ in range(3)], point_b=[rng.uniform(-10,10) for _ in range(3)],
                   normal=[rng.uniform(-1,1) for _ in range(3)], forward=[rng.uniform(-1,1) for _ in range(3)],
                   factor=rng.uniform(0,1),deadzone=rng.uniform(0,.05),split=bool(i%2),track_axis=bool((i//2)%2),
                   pair=bool((i//4)%2),caches=[rng.uniform(-5,5) for _ in range(3)])
            cases.append(dict(**c,rows=native.evaluate(c)))
    args.output.write_text(json.dumps(dict(format='wot-track-row-producer-v1',cases=cases),indent=2),encoding='utf-8')
    print('Audited %d original contact row-producer cases'%len(cases))


if __name__=='__main__':main()
