#!/usr/bin/env python3
"""Replay #1513 accepted frame updates with the explicit system-D3DX oracle.

Game instructions run only in bounded x86 emulation. Selected D3DX math calls
run in the owned x86 helper, never in the game or the Rust server. This is an
installed-profile composition audit, not stock-game loader/phase acceptance.
"""
import argparse
import json
from pathlib import Path
import random
import struct
import copy

from audit_d3dx_math_0922 import Oracle,floats
from audit_native_solver_0922 import NativeSolver,HEAP,STACK
from inspect_client import inspect_client

MAGNITUDE=(0xf70248,0xf702b1)
FRAME=(0xf70377,0xf7056b)
INERTIA=(0xf6ffc7,0xf6fffa)
MULTIPLY=(0xf705c0,0xf70661)
INVERSE=(0x11bb940,0x11bba2b)
THUNKS={0x11c3c54:2,0x11c3bd6:3,0x11c3bbe:1}
MEMSET=0x13dac1d


class NativeFrame(NativeSolver):
    def __init__(self,executable,oracle,extra_ranges=(),extra_thunks=None):
        thunks=dict(THUNKS)
        if extra_thunks:thunks.update(extra_thunks)
        ranges=[MAGNITUDE,FRAME,INERTIA,MULTIPLY,INVERSE,(MEMSET,MEMSET+6)]+list(extra_ranges)
        ranges.extend((address,address+6) for address in thunks)
        super().__init__(executable,ranges)
        self.oracle=oracle
        import pefile,unicorn
        p=pefile.PE(str(executable))
        for address,value in [(0x11c3c54,'ff257c214901'),(0x11c3bd6,'ff251c214901'),
                              (0x11c3bbe,'ff2554214901'),(0xf705c0,'558bec8b4510'),(MEMSET,'ff25fc1a4901')]:
            if p.get_data(address-0x400000,len(bytes.fromhex(value)))!=bytes.fromhex(value):
                raise ValueError('frame kernel anchor mismatch: %x'%address)
        def external(uc,address,size,_):
            if address not in thunks and address!=MEMSET:return
            r=self.reg;sp=uc.reg_read(r.UC_X86_REG_ESP)
            args=struct.unpack('<4I',uc.mem_read(sp,16));return_ip=args[0]
            if address==MEMSET:
                output,value,count=args[1:]
                if value!=0 or count!=64:raise ValueError('unexpected frame scratch initialization')
                self.write(output,bytes(count));argc=0
            else:
                op=thunks[address];output=args[1]
                if op==0:values=self.read_floats(args[2],3)+self.read_floats(args[3],16);argc=3
                elif op==1:values=self.read_floats(args[2],3);argc=2
                elif op==2:values=self.read_floats(args[2],3)+floats([args[3]]);argc=3
                else:values=self.read_floats(args[2],4);argc=2
                result=self.oracle.call(op,values)
                self.write(output,struct.pack('<%dI'%len(result),*result))
            uc.reg_write(r.UC_X86_REG_EAX,output)
            uc.reg_write(r.UC_X86_REG_ESP,sp+4+argc*4)
            uc.reg_write(r.UC_X86_REG_EIP,return_ip)
        self.uc.hook_add(unicorn.UC_HOOK_CODE,external)

    def write(self,address,data):
        end=address+len(data)
        if not (HEAP<=address<=end<=HEAP+0x10000 or 0x50000000<=address<=end<=0x50010000):
            raise ValueError('frame output escaped private scratch')
        self.uc.mem_write(address,data)

    def read_floats(self,address,count):return list(struct.unpack('<%df'%count,self.uc.mem_read(address,count*4)))
    def values(self,address,values):self.write(address,struct.pack('<%df'%len(values),*values))
    def word(self,address,value):self.write(address,struct.pack('<I',value))
    def matrix(self,address,rows,center=None):
        for i,row in enumerate(rows):self.values(address+i*16,row+[0.])
        self.values(address+48,([0.]*3 if center is None else center)+[1.])
    def run(self,interval):
        self.uc.emu_start(*interval,count=2000)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP)!=interval[1]:raise ValueError('frame instruction budget exhausted')

    def advance(self,basis,center,local_inverse_inertia,normalization_count,angular_velocity,linear_velocity,dt,torque):
        u,r=self.uc,self.reg;body=HEAP+0x1000
        u.mem_write(HEAP,bytes(0x8000))
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80)
        self.matrix(body+0x140,basis,center)
        self.matrix(body+0x48,local_inverse_inertia)
        self.word(body+0x1d8,normalization_count)
        self.values(STACK-0x68,[dt]);self.values(STACK-0x64,[angular_velocity[0]])
        self.values(STACK-0x60,[linear_velocity[0]])
        for register,value in [(r.UC_X86_REG_XMM3,linear_velocity[1]),(r.UC_X86_REG_XMM4,dt),
            (r.UC_X86_REG_XMM5,linear_velocity[2]),(r.UC_X86_REG_XMM6,angular_velocity[1]),(r.UC_X86_REG_XMM7,angular_velocity[2])]:
            u.reg_write(register,struct.unpack('<I',struct.pack('<f',value))[0])
        u.reg_write(r.UC_X86_REG_EDI,body);u.reg_write(r.UC_X86_REG_EBP,STACK)
        u.reg_write(r.UC_X86_REG_ESP,STACK-0x100)
        self.run(MAGNITUDE)
        self.run(FRAME)
        self.word(STACK-4,body)
        u.reg_write(r.UC_X86_REG_EDI,body);u.reg_write(r.UC_X86_REG_ESP,STACK-0x100)
        self.run(INERTIA)
        values=[]
        for i in range(3):values.extend(struct.unpack('<3I',u.mem_read(body+0x140+i*16,12)))
        values.extend(struct.unpack('<3I',u.mem_read(body+0x170,12)))
        for i in range(3):values.extend(struct.unpack('<3I',u.mem_read(body+0x88+i*16,12)))
        values.extend(self.oracle.call(0,torque+self.read_floats(body+0x88,16)))
        count=struct.unpack('<I',u.mem_read(body+0x1d8,4))[0]
        return dict(result_bits=values,normalization_count=count)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client',type=Path,required=True)
    parser.add_argument('--helper',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args();inspect_client(args.client)
    cases=[];rng=random.Random(1513)
    with Oracle(args.helper) as oracle:
        kernel=NativeFrame(args.client/'WorldOfTanks.exe',oracle)
        for i in range(512):
            axis=[rng.uniform(-1,1) for _ in range(3)]
            quaternion=oracle.call(2,axis+[rng.uniform(-3,3)])
            matrix=floats(oracle.call(3,floats(quaternion)))
            row=dict(basis=[matrix[j*4:j*4+3] for j in range(3)],
                center=[rng.uniform(-100,100) for _ in range(3)],
                local_inverse_inertia=[[rng.uniform(.1,2),0.,0.],[0.,rng.uniform(.1,2),0.],[0.,0.,rng.uniform(.1,2)]],
                normalization_count=[0,1,199,200][i%4],angular_velocity=[rng.uniform(-5,5) for _ in range(3)],
                linear_velocity=[rng.uniform(-10,10) for _ in range(3)],dt=rng.uniform(.001,.1),torque=[rng.uniform(-100,100) for _ in range(3)])
            if i%16==0:row['angular_velocity']=[0.,0.,0.]
            cases.append(dict(input=row,**kernel.advance(**row)))
        threshold=struct.unpack('<I',struct.pack('<f',1e-6))[0]
        for offset in [-1,0,1]:
            row=copy.deepcopy(cases[0]['input']);row['normalization_count']=1
            row['angular_velocity']=[struct.unpack('<f',struct.pack('<I',threshold+offset))[0],0.,0.]
            cases.append(dict(input=row,**kernel.advance(**row)))
        for count in [0,1,0xffffffff]:
            row=copy.deepcopy(cases[0]['input']);row['normalization_count']=count
            row['angular_velocity']=[0.,0.,0.];row['basis'][0][0]+=0.001
            cases.append(dict(input=row,**kernel.advance(**row)))
        profile=oracle.profile
    args.output.write_text(json.dumps(dict(format='wot-frame-profile-reference-v1',profile=profile,cases=cases),allow_nan=False),encoding='utf-8')
    print('Captured %d accepted frame updates with explicit system-D3DX profile'%len(cases))


if __name__=='__main__':main()
