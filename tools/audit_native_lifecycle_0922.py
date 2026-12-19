#!/usr/bin/env python3
"""Audit accepted body steps, force clearing and three-slot native history.

Original game instructions run only in fenced x86 emulation. D3DX calls go to
the reviewed owned system-math helper. No game process is launched. Native
failure-reset behavior and whole-world phase scheduling are outside this audit.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_d3dx_math_0922 import Oracle, floats
from audit_native_frame_0922 import NativeFrame, INERTIA
from audit_native_solver_0922 import HEAP, STACK
from inspect_client import inspect_client

BODY=HEAP+0x1000
STEP=(0xf70010,0xf705af)
CLEAR=(0xf4e330,0xf4e3a8)
SAVE=(0xf70780,0xf70828)
REWIND=(0xf70670,0xf7076e)


class NativeLifecycle(NativeFrame):
    def __init__(self,client,oracle):
        super().__init__(client/'WorldOfTanks.exe',oracle,[STEP,CLEAR,SAVE,REWIND],{0x11c3c06:0})
        import pefile
        p=pefile.PE(str(client/'WorldOfTanks.exe'))
        for address,value in [(STEP[0],'558bec83ec7c'),(CLEAR[0],'c781d000000000000000'),
            (SAVE[0],'568bf133d2'),(REWIND[0],'558bec5157'),(0x11c3c06,'ff254c214901')]:
            if p.get_data(address-0x400000,len(bytes.fromhex(value)))!=bytes.fromhex(value):
                raise ValueError('lifecycle instruction anchor mismatch: %x'%address)
        imports=[(entry.dll,item.name) for entry in p.DIRECTORY_ENTRY_IMPORT
            for item in entry.imports if item.address==0x149214c]
        if imports!=[(b'd3dx9_43.dll',b'D3DXVec3TransformNormal')]:
            raise ValueError('lifecycle torque import mismatch')

    def call(self,interval,argument=None):
        u,r=self.uc,self.reg
        self.word(STACK,0)
        if argument is not None:self.word(STACK+4,argument)
        u.reg_write(r.UC_X86_REG_ECX,BODY)
        u.reg_write(r.UC_X86_REG_EDI,BODY)
        u.reg_write(r.UC_X86_REG_ESP,STACK)
        self.run(interval)

    def tensor(self):
        u,r=self.uc,self.reg
        self.word(STACK-4,BODY)
        u.reg_write(r.UC_X86_REG_EBP,STACK)
        u.reg_write(r.UC_X86_REG_ESP,STACK-0x100)
        u.reg_write(r.UC_X86_REG_EDI,BODY)
        self.run(INERTIA)

    def seed(self,initial):
        self.uc.mem_write(HEAP,bytes(0x8000))
        self.uc.reg_write(self.reg.UC_X86_REG_MXCSR,0x1f80)
        self.values(BODY+4,[initial['inverse_mass']])
        self.matrix(BODY+0x140,initial['basis'],initial['center'])
        self.matrix(BODY+0x48,initial['local_inverse_inertia'])
        self.values(BODY+0x11c,initial['linear_velocity'])
        self.values(BODY+0x110,initial['angular_velocity'])
        self.word(BODY+0x1d8,initial['normalization_count'])
        self.uc.mem_write(BODY+0x1dc,bytes([int(initial['record_history'])]))
        # The native constructor seeds all three slots with the current state.
        for slot in range(3):
            self.matrix(BODY+0x1e0+slot*64,initial['basis'],initial['center'])
            self.values(BODY+0x2c4+slot*12,initial['linear_velocity'])
            self.values(BODY+0x2a0+slot*12,initial['angular_velocity'])
        self.tensor()

    def result(self):
        values=[]
        def words(offset,count):values.extend(struct.unpack('<%dI'%count,self.uc.mem_read(BODY+offset,count*4)))
        for offset in [0x140,0x150,0x160,0x170,0x88,0x98,0xa8,0x11c,0x110]:words(offset,3)
        words(0xc8,18)
        words(0x1c0,1)
        if self.uc.mem_read(BODY+0x1dc,1)!=b'\0':
            for slot in range(3):
                for row in range(4):words(0x1e0+slot*64+row*16,3)
                words(0x2c4+slot*12,3);words(0x2a0+slot*12,3)
        counter=struct.unpack('<I',self.uc.mem_read(BODY+0x1d8,4))[0]
        next_slot=struct.unpack('<I',self.uc.mem_read(BODY+0x2e8,4))[0]
        return dict(result_bits=values,normalization_count=counter,next_slot=next_slot)

    def action(self,action):
        if action['kind']=='step':
            self.values(BODY+0xc8,action['buffers'])
            self.call(STEP,struct.unpack('<I',struct.pack('<f',action['dt']))[0])
            if self.uc.reg_read(self.reg.UC_X86_REG_EAX)&255!=1:
                raise ValueError('expected an accepted native body step')
            self.tensor()
        elif action['kind']=='clear':
            self.values(BODY+0xc8,action['buffers'])
            self.call(CLEAR)
        else:
            self.call(REWIND,action['steps'])
        return self.result()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client',type=Path,required=True)
    parser.add_argument('--helper',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args();inspect_client(args.client)
    rng=random.Random(1513);cases=[]
    with Oracle(args.helper) as oracle:
        kernel=NativeLifecycle(args.client,oracle)
        for i in range(64):
            quaternion=oracle.call(2,[rng.uniform(-1,1) for _ in range(3)]+[rng.uniform(-3,3)])
            matrix=floats(oracle.call(3,floats(quaternion)))
            initial=dict(basis=[matrix[j*4:j*4+3] for j in range(3)],
                center=[rng.uniform(-100,100) for _ in range(3)],
                local_inverse_inertia=[[rng.uniform(.1,2),0.,0.],[0.,rng.uniform(.1,2),0.],[0.,0.,rng.uniform(.1,2)]],
                inverse_mass=rng.uniform(.01,2),linear_velocity=[rng.uniform(-3,3) for _ in range(3)],
                angular_velocity=[rng.uniform(-1,1) for _ in range(3)],
                normalization_count=[0,1,199,200][i%4],record_history=i%8!=0)
            kernel.seed(initial);actions=[]
            for j in range(8):
                action=dict(kind='step',dt=rng.uniform(.001,.02),buffers=[rng.uniform(-2,2) for _ in range(18)])
                actions.append(dict(action=action,**kernel.action(action)))
                if j in [1,3,5,7]:
                    action=dict(kind='rewind',steps=[0,1,2,3,4,0xffffffff][(i+j)%6])
                    actions.append(dict(action=action,**kernel.action(action)))
                if j in [2,6]:
                    action=dict(kind='clear',buffers=[rng.uniform(-2,2) for _ in range(18)])
                    actions.append(dict(action=action,**kernel.action(action)))
            cases.append(dict(initial=initial,actions=actions))
        profile=oracle.profile
    args.output.write_text(json.dumps(dict(format='wot-lifecycle-profile-reference-v1',profile=profile,cases=cases),allow_nan=False),encoding='utf-8')
    print('Captured %d body sequences, %d transitions'%(len(cases),sum(len(c['actions']) for c in cases)))


if __name__=='__main__':main()
