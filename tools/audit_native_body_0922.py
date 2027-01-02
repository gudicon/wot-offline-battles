#!/usr/bin/env python3
"""Replay #1513 body arithmetic with an explicit supplied torque response.

The D3DX vector-transform call is excluded and receives the supplied float32
return vector. This proves arithmetic around that boundary, not D3DX dispatch,
orientation integration or native world scheduling. Never launches the game.
"""
import argparse
import copy
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

REG_START, REG_CALL, REG_RESUME, REG_END = 0xf711a0,0xf712eb,0xf712f0,0xf71359
MOTION_START, MOTION_CALL, MOTION_RESUME, MOTION_CHECK = 0xf70040,0xf70123,0xf70128,0xf702cd
POSITION_START, POSITION_END = 0xf70377,0xf703c5


def f32(value):return struct.unpack('<f',struct.pack('<f',value))[0]
def bits(value):return struct.unpack('<I',struct.pack('<f',value))[0]


class NativeBody(NativeSolver):
    def __init__(self, executable):
        super().__init__(executable,[(REG_START,REG_CALL),(REG_RESUME,REG_END),
            (MOTION_START,MOTION_CALL),(MOTION_RESUME,MOTION_CHECK),(POSITION_START,POSITION_END)])
        import pefile
        p = pefile.PE(str(executable))
        for address,expected in [(REG_START,'558bec5153'),(MOTION_START,'f30f104704'),
                                 (REG_CALL,'e816292500'),(MOTION_CALL,'e8de3a2500')]:
            if p.get_data(address-0x400000,len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('body arithmetic anchor mismatch: %x'%address)
        for address,value in [(0x151e588,1e10),(0x14bf328,10000.)]:
            if p.get_data(address-0x400000,4) != struct.pack('<f',value):
                raise ValueError('native body motion guard mismatch')
        if p.get_data(0x11c3c06-0x400000,6) != bytes.fromhex('ff254c214901'):
            raise ValueError('torque transform thunk mismatch')
        imports = [(entry.dll,item.name) for entry in p.DIRECTORY_ENTRY_IMPORT
                   for item in entry.imports if item.address==0x149214c]
        if imports != [(b'd3dx9_43.dll',b'D3DXVec3TransformNormal')]:
            raise ValueError('torque transform import mismatch')

    def word(self,address,value):self.uc.mem_write(address,struct.pack('<I',value))
    def values(self,address,values):self.uc.mem_write(address,struct.pack('<%df'%len(values),*values))
    def run(self,start,end):
        self.uc.emu_start(start,end,count=1000)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != end:
            raise ValueError('body arithmetic instruction budget exhausted')

    def seed(self, sample, dt):
        u,r = self.uc,self.reg
        u.mem_write(HEAP,bytes(0x8000))
        for register in [r.UC_X86_REG_EAX,r.UC_X86_REG_EBX,r.UC_X86_REG_ECX,
                         r.UC_X86_REG_EDX,r.UC_X86_REG_ESI,r.UC_X86_REG_EDI]:u.reg_write(register,0)
        for register in [r.UC_X86_REG_XMM0,r.UC_X86_REG_XMM1,r.UC_X86_REG_XMM2,
                         r.UC_X86_REG_XMM3,r.UC_X86_REG_XMM4,r.UC_X86_REG_XMM5,
                         r.UC_X86_REG_XMM6,r.UC_X86_REG_XMM7]:u.reg_write(register,0)
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80)
        body = HEAP+0x1000
        self.values(body+4,[sample['inverse_mass']])
        self.values(body+0x170,sample['center'])
        self.values(body+0x11c,sample['linear_velocity'])
        self.values(body+0x110,sample['angular_velocity'])
        self.values(body+0xc8,sample['force'])
        for i,column in enumerate(sample['inverse_inertia']):self.values(body+0x88+i*16,column)
        self.word(body+0x1c4,0xffffffff)
        self.values(HEAP+0x4000+0x24,[f32(1./f32(dt))])

    def supply_transform(self, response):
        # Explicit stdcall D3DXVec3TransformNormal return boundary: output pointer
        # is argument 1 and RET 12 consumes three arguments. No DLL code runs.
        u,r = self.uc,self.reg
        sp = u.reg_read(r.UC_X86_REG_ESP)
        output = struct.unpack('<I',u.mem_read(sp,4))[0]
        if not HEAP<=output<HEAP+0x8000 and not 0x50000000<=output<0x50010000:
            raise ValueError('unexpected torque-response output pointer')
        self.values(output,response)
        u.reg_write(r.UC_X86_REG_EAX,output)
        u.reg_write(r.UC_X86_REG_ESP,sp+12)

    def registration(self, sample, dt):
        self.seed(sample,dt)
        u,r = self.uc,self.reg
        body,world,buffer = HEAP+0x1000,HEAP+0x4000,HEAP+0x3000
        self.word(world+0xac,buffer)
        self.word(world+0xb4,1)
        self.word(STACK+4,body)
        u.reg_write(r.UC_X86_REG_ESP,STACK)
        u.reg_write(r.UC_X86_REG_ECX,world)
        self.run(REG_START,REG_CALL)
        self.supply_transform(sample['torque_response'])
        self.run(REG_RESUME,REG_END)
        result = list(struct.unpack('<6I',u.mem_read(buffer+0x44,24)))
        result.extend(struct.unpack('<6I',u.mem_read(buffer,24)))
        # An already-registered body skips all numeric reads and buffer resets.
        before = bytes(u.mem_read(buffer,100))
        self.values(body+0xc8,[float('nan')]*3)
        u.reg_write(r.UC_X86_REG_ESP,STACK)
        u.reg_write(r.UC_X86_REG_ECX,world)
        self.run(REG_START,REG_END)
        if bytes(u.mem_read(buffer,100)) != before:
            raise ValueError('duplicate native registration changed the snapshot')
        return result

    def motion(self, sample, dt, correction, split):
        self.seed(sample,dt)
        u,r = self.uc,self.reg
        body = HEAP+0x1000
        self.values(body+0xe0,correction)
        self.values(body+0xf8,split)
        self.values(STACK-0x68,[dt])
        u.reg_write(r.UC_X86_REG_EDI,body)
        u.reg_write(r.UC_X86_REG_EBP,STACK)
        u.reg_write(r.UC_X86_REG_ESP,STACK-0x100)
        u.reg_write(r.UC_X86_REG_XMM7,bits(dt))
        self.run(MOTION_START,MOTION_CALL)
        self.supply_transform(sample['torque_response'])
        self.run(MOTION_RESUME,MOTION_CHECK)
        admitted = bool((u.reg_read(r.UC_X86_REG_EAX)&0xff) and (u.reg_read(r.UC_X86_REG_ECX)&0xff))
        if not admitted:return None
        self.run(POSITION_START,POSITION_END)
        result = []
        for offset in [0x11c,0x110,0x128,0x134]:result.extend(struct.unpack('<3I',u.mem_read(body+offset,12)))
        result.extend(struct.unpack('<3I',u.mem_read(STACK-0x1c,12)))
        return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    kernel = NativeBody(args.client/'WorldOfTanks.exe')
    rng = random.Random(1513)
    registrations,motions = [],[]
    for _ in range(512):
        sample = dict(center=[rng.uniform(-100,100) for _ in range(3)],
            inverse_mass=rng.uniform(0,2),inverse_inertia=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]],
            linear_velocity=[rng.uniform(-10,10) for _ in range(3)],
            angular_velocity=[rng.uniform(-10,10) for _ in range(3)],
            force=[rng.uniform(-100,100) for _ in range(3)],torque_response=[rng.uniform(-50,50) for _ in range(3)])
        row = dict(sample=sample,dt=rng.uniform(.001,.1))
        registrations.append(dict(**row,result_bits=kernel.registration(**row)))
        row.update(correction=[rng.uniform(-20,20) for _ in range(6)],split=[rng.uniform(-10,10) for _ in range(6)])
        motions.append(dict(**row,result_bits=kernel.motion(**row)))
    for angular,value in [(False,100000.),(False,99999.),(True,10000.),(True,9999.)]:
        sample = copy.deepcopy(registrations[0]['sample'])
        for key in ['linear_velocity','angular_velocity','force','torque_response']:sample[key]=[0.]*3
        sample['angular_velocity' if angular else 'linear_velocity'][0]=value
        row = dict(sample=sample,dt=.05,correction=[0.]*6,split=[0.]*6)
        motions.append(dict(**row,result_bits=kernel.motion(**row)))
    args.output.write_text(json.dumps(dict(format='wot-body-arithmetic-reference-v1',
        transform_boundary='supplied_torque_response',registrations=registrations,motions=motions),allow_nan=False),encoding='utf-8')
    print('Audited %d registrations and %d motion predictions'%(len(registrations),len(motions)))


if __name__=='__main__':main()
