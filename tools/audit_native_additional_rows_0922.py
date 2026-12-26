#!/usr/bin/env python3
"""Fenced #1513 additional angular descriptors and spring scalar tails.

Allocation, registration, solving, mode copies and ray providers are excluded.
Spring input starts at the already transformed mount; normalize uses the owned
reviewed D3DX helper. Never launches the game.
"""
import argparse
import json
from pathlib import Path
import random
import struct
from audit_d3dx_math_0922 import Oracle
from audit_native_frame_0922 import NativeFrame
from audit_native_solver_0922 import HEAP, STACK
from inspect_client import inspect_client


class Rows(NativeFrame):
    def __init__(self, client, oracle):
        super().__init__(client / 'WorldOfTanks.exe', oracle,
            [(0xf8e5f0,0xf8ebc9),(0xf723a0,0xf723a1),(0xf78ac0,0xf78ac1),
             (0xf8ef4e,0xf8f634),(0xf803a0,0xf80421)])
        import unicorn
        def hook(u, address, size, unused):
            r=self.reg
            if address in (0xf8e84b,0xf8ea71):
                self.angles[address]=struct.unpack('<f',struct.pack('<I',
                    u.reg_read(r.UC_X86_REG_XMM1)&0xffffffff))[0]
            if address in (0xf723a0,0xf78ac0):
                sp=u.reg_read(r.UC_X86_REG_ESP)
                args=struct.unpack('<4I',u.mem_read(sp,16))
                if address==0xf723a0:
                    self.angular.append(list(struct.unpack('<24I',u.mem_read(args[1],96))))
                    u.reg_write(r.UC_X86_REG_EAX,HEAP+0xa000)
                u.reg_write(r.UC_X86_REG_ESP,sp+(16 if address==0xf723a0 else 12))
                u.reg_write(r.UC_X86_REG_EIP,args[0])
            if address==0xf8f21d:
                # Preserve point lanes interleaved with the excluded copy.
                for offset,register in [(0x380,r.UC_X86_REG_XMM1),(0x3a4,r.UC_X86_REG_XMM1),
                    (0x384,r.UC_X86_REG_XMM2),(0x3a0,r.UC_X86_REG_XMM2)]:
                    self.word(STACK-offset,u.reg_read(register)&0xffffffff)
                # Chassis mode copy excluded; reviewed effective scalar lanes.
                for offset,key in [(0x2bc,'penetration'),(0x2c4,'clearance'),
                    (0x2b0,'stiffness1'),(0x2b4,'stiffness0'),(0x2ac,'damping')]:
                    self.values(STACK-offset,[self.case['mount'][key]])
                u.reg_write(r.UC_X86_REG_EIP,0xf8f452)
        self.uc.hook_add(unicorn.UC_HOOK_CODE,hook)

    def capture(self,c):
        self.case=c
        u,r=self.uc,self.reg
        u.mem_write(HEAP,bytes(0x10000))
        u.mem_write(0x50000000,bytes(0x10000))
        helper,core,world,mode,modes,chassis,cmode,cmodes,wheel=[HEAP+x for x in
            [0x1000,0x2000,0x3000,0x4000,0x5000,0x6000,0x7000,0x8000,0x9000]]
        self.matrix(helper+0x140,c['helper_basis'],c['center'])
        self.matrix(core+0x308,c['core_basis'])
        self.values(core+0x2d8,c['angular_velocity'])
        self.word(helper+0x2ec,core)
        self.word(helper+0x3b0,world)
        self.word(core+0x638,0);self.word(core+0x63c,modes);self.word(modes,mode)
        cfg=c['settings']
        self.values(mode+0xc8,[cfg['max_pitch'],cfg['max_roll'],cfg['restitution']])
        self.values(mode+0xb8,[cfg['collision_extend']])
        self.values(world+0x20,[c['dt']])
        for i,cache in enumerate(c['caches']):self.values(helper+0x2f0+12*i,[cache])
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80)
        u.reg_write(r.UC_X86_REG_FPCW,0x027f)
        u.reg_write(r.UC_X86_REG_ECX,helper)
        u.reg_write(r.UC_X86_REG_ESP,STACK-0x500)
        self.angular=[]
        self.angles={}
        u.emu_start(0xf8e5f0,0xf8ebad,count=3000)
        if u.reg_read(r.UC_X86_REG_EIP)!=0xf8ebad:raise ValueError('angular budget')
        angular=self.angular
        # Start spring immediately after mount transform, before plane choice.
        self.word(core+0x1b8,chassis)
        self.word(chassis+0x94,core+0x308);self.word(chassis+0x60,core)
        self.word(wheel+0x18,chassis)
        self.values(wheel+0x14,[c['mount']['radius']])
        self.values(wheel+0x18c,c['wheel_center'])
        self.word(chassis+0xc0,0);self.word(chassis+0xc4,cmodes);self.word(cmodes,cmode)
        self.word(STACK-0x354,helper)
        self.word(STACK-0x388,helper+0x3b0)
        self.word(STACK-0x364,helper+0x338)
        up=c['helper_basis'][1]
        self.values(STACK-0x348,up);self.values(STACK-0x3c0,up)
        self.values(STACK-0x378,[up[2]])
        self.values(STACK-0x3b4,[-v for v in up])
        for off,v in zip([0x38c,0x390,0x368],up):self.values(STACK-off,[-v])
        self.values(STACK-0x3d0,c['anchor'])
        # Explicit provider plane, including proximity-only cases.
        u.mem_write(wheel+0x3f8,bytes([c['plane'] is not None]))
        if c['plane']:
            self.values(wheel+0x408,c['plane']['point']);self.values(wheel+0x414,c['plane']['normal'])
        self.values(wheel+4,[c['mount']['factor'],c['mount']['rest_compression']])
        self.values(STACK-0xa4,[cfg[k] for k in ['collision_extend','stiffness0','stiffness1','damping']])
        self.values(helper+0x338,[c['spring_cache']])
        u.reg_write(r.UC_X86_REG_EBP,STACK)
        u.reg_write(r.UC_X86_REG_ESP,STACK-0x600)
        u.reg_write(r.UC_X86_REG_ESI,helper);u.reg_write(r.UC_X86_REG_EDI,wheel)
        u.emu_start(0xf8ef4e,0xf8f62f,count=2500)
        if u.reg_read(r.UC_X86_REG_EIP)!=0xf8f62f:raise ValueError('spring budget')
        spring=list(struct.unpack('<24I',u.mem_read(STACK-0x7c,96)))
        error=struct.unpack('<I',u.mem_read(u.reg_read(r.UC_X86_REG_ESP)+4,4))[0]
        return dict(angular=angular,spring=spring,spring_error=error)


def main():
    p=argparse.ArgumentParser(__doc__)
    p.add_argument('--client',required=True,type=Path)
    p.add_argument('--helper',required=True,type=Path)
    p.add_argument('--output',required=True,type=Path)
    args=p.parse_args();inspect_client(args.client)
    rng=random.Random(1513);cases=[]
    with Oracle(args.helper) as oracle:
        native=Rows(args.client,oracle)
        for i in range(512):
            # Arbitrary effective matrices also expose scalar operation grouping.
            basis=lambda:[[rng.uniform(-1,1) for _ in range(3)] for _ in range(3)]
            c=dict(helper_basis=basis(),core_basis=basis(),center=[0.,0.,0.],
                angular_velocity=[rng.uniform(-5,5) for _ in range(3)],
                caches=[rng.uniform(-2,2) for _ in range(3)],dt=rng.uniform(.001,.05),
                anchor=[rng.uniform(-3,3) for _ in range(3)],
                wheel_center=[rng.uniform(-3,3) for _ in range(3)],
                settings=dict(collision_extend=.2,stiffness0=.9,stiffness1=1.1,damping=.8,
                    max_pitch=[0.,.1,2.][i%3],max_roll=[0.,.1,2.][i%3],restitution=.8),
                mount=dict(penetration=.1,clearance=.4,rest_compression=.25,radius=.3,
                    stiffness0=120.,stiffness1=50.,factor=.8,damping=20.),
                plane=dict(point=[rng.uniform(-3,3) for _ in range(3)],
                    normal=[rng.uniform(-1,1) for _ in range(3)]),spring_cache=rng.uniform(-2,2))
            if i%4==0:c['plane']=None
            if i>=480:
                # Near-zero angular projections and exact threshold neighbors.
                c['helper_basis']=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]
                c['plane']=dict(point=[0.,0.,0.],normal=[0.,1.,0.])
                if i%4==0:c['core_basis']=[[0.,0.,0.] for _ in range(3)]
                native.capture(c)
                for key,address in [('max_pitch',0xf8e84b),('max_roll',0xf8ea71)]:
                    bits=struct.unpack('<I',struct.pack('<f',abs(native.angles[address])))[0]
                    bits=max(0,bits+[-1,0,1][i%3])
                    c['settings'][key]=struct.unpack('<f',struct.pack('<I',bits))[0]
            cases.append(dict(input=c,**native.capture(c)))
        profile=oracle.profile
    args.output.write_text(json.dumps(dict(format='wot-additional-rows-v1',profile=profile,
        cases=cases),allow_nan=False),encoding='utf-8')
    print('Captured %d original angular/spring descriptors'%len(cases))


if __name__=='__main__':main()
