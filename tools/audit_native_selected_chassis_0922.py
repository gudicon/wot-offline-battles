#!/usr/bin/env python3
"""Fenced selected callback reader stores and core/track gravity preparation.

Source float32 words replace Python dictionary conversion. Original store,
clear and force instructions execute; allocators/helpers/contacts/solver and
the game process are never run. Image bytes remain read-only.
"""
import argparse
import json
from pathlib import Path
import random
import struct
from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

LOAD=(0xf857e0,0xf857e3)
STORES=[(0xf84715,0xf84724,0),(0xf84748,0xf84758,4),
        (0xf826ad,0xf826c0,0x9c),(0xf82676,0xf82689,0xa0)]
DIVISOR=(0xf823b1,0xf823bb)
CORE=(0xf8598f,0xf859e6)
WHEELS=(0xf8971c,0xf8977c)
CLEAR=(0xf4e330,0xf4e3a9)


class Chassis(NativeSolver):
    def __init__(self,client):
        super().__init__(client/'WorldOfTanks.exe',[LOAD,DIVISOR,CORE,WHEELS,CLEAR,
            *[(a,b) for a,b,_ in STORES]])
        import pefile
        pe=pefile.PE(str(client/'WorldOfTanks.exe'))
        for address,expected in [(LOAD[0],'d94058'),(DIVISOR[0],'c7869c01000005000000'),
            (CORE[0],'8d8bc8010000'),(WHEELS[0],'f30f1000')]:
            if pe.get_data(address-0x400000,len(bytes.fromhex(expected)))!=bytes.fromhex(expected):
                raise ValueError('selected chassis anchor mismatch: %x'%address)
        for address,key in [(0x14b1fc0,b'gravity'),(0x174da84,b'fullMass'),
            (0x174d8a0,b'wheelDryFrictionFactor'),(0x174d884,b'wheelSinkageResistFactor')]:
            if pe.get_data(address-0x400000,len(key)+1)!=key+b'\0':
                raise ValueError('selected chassis reader key mismatch')

    def values(self,address,values):self.uc.mem_write(address,struct.pack('<%df'%len(values),*values))
    def word(self,address,value):self.uc.mem_write(address,struct.pack('<I',value))
    def words(self,address,count):return list(struct.unpack('<%dI'%count,self.uc.mem_read(address,count*4)))
    def run(self,interval):
        self.uc.emu_start(*interval,count=1000)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP)!=interval[1]:raise ValueError('chassis instruction budget')

    def capture(self,c):
        u,r=self.uc,self.reg
        u.mem_write(HEAP,bytes(0x10000))
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80)
        u.reg_write(r.UC_X86_REG_FPCW,0x027f)
        u.reg_write(r.UC_X86_REG_EBP,STACK);u.reg_write(r.UC_X86_REG_ESP,STACK-0x100)
        settings=HEAP+0x9000
        for key,(start,end,offset) in zip(['gravity','fullMass','wheelDryFrictionFactor','wheelSinkageResistFactor'],STORES):
            self.values(HEAP+0x58,[c[key]])
            u.reg_write(r.UC_X86_REG_EAX,HEAP)
            self.run(LOAD)
            u.reg_write(r.UC_X86_REG_ESI,settings)
            self.run((start,end))
        self.run(DIVISOR)
        fields=[self.words(settings+offset,1)[0] for offset in [0,4,0x9c,0xa0,0x19c]]
        owner,chassis,wheels=HEAP+0x1000,HEAP+0x3000,HEAP+0x4000
        self.values(owner+0x1c8,[c['core_mass']])
        self.values(settings,[c['gravity']])
        self.values(owner+0x290,[5.,6.,7.])
        self.values(STACK-4,[c['gravity']])
        u.reg_write(r.UC_X86_REG_EAX,settings);u.reg_write(r.UC_X86_REG_EBX,owner)
        self.run(CORE)
        forces=[self.words(owner+0x290,3)]
        self.word(chassis+0xa4,wheels);self.word(chassis+0xa8,wheels+10*0x4b4)
        for i,mass in enumerate(c['wheel_masses']):
            self.values(wheels+i*0x4b4+0x1c,[mass])
            self.values(wheels+i*0x4b4+0xe4,[8.,9.,10.])
        self.word(STACK+0xc,wheels)
        u.reg_write(r.UC_X86_REG_EAX,settings);u.reg_write(r.UC_X86_REG_ESI,chassis)
        u.reg_write(r.UC_X86_REG_EDI,wheels);u.reg_write(r.UC_X86_REG_ESP,STACK-0x100)
        self.run(WHEELS)
        forces.extend(self.words(wheels+i*0x4b4+0xe4,3) for i in range(10))
        return dict(field_bits=fields,force_bits=forces)


def main():
    p=argparse.ArgumentParser(__doc__)
    p.add_argument('--client',type=Path,required=True);p.add_argument('--output',type=Path,required=True)
    args=p.parse_args();inspect_client(args.client)
    kernel=Chassis(args.client);rng=random.Random(1513);cases=[]
    for i in range(256):
        c=dict(gravity=[0.,-0.,9.81,-9.81,1e-25,1e25][i%6],fullMass=rng.uniform(.1,100),
            wheelDryFrictionFactor=rng.uniform(0,3),wheelSinkageResistFactor=rng.uniform(0,3),
            core_mass=rng.uniform(.1,100),wheel_masses=[rng.uniform(.01,3) for _ in range(10)])
        cases.append(dict(input=c,**kernel.capture(c)))
    args.output.write_text(json.dumps(dict(format='wot-selected-chassis-v1',cases=cases)),encoding='utf-8')
    print('Captured %d original selected reader/gravity cases'%len(cases))


if __name__=='__main__':main()
