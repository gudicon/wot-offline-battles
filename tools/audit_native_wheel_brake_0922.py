#!/usr/bin/env python3
"""Capture native wheel brake rows after original chassis initialization."""
import argparse
import json
from pathlib import Path
import random
from audit_native_axle_rows_0922 import NativeAxle, INIT, CHASSIS, FRAME, CORE, WHEEL, MODES, MODE
from audit_native_solver_0922 import HEAP, STACK
from inspect_client import inspect_client

START, END, PREPARE = 0xf8738d, 0xf87452, 0xf8742f
CONTROLS = HEAP + 0x8000


class NativeBrake(NativeAxle):
    def __init__(self,client):
        super().__init__(client,[(START,END)])
        if bytes(self.uc.mem_read(START,6)) != bytes.fromhex('8b86b4000000'):
            raise ValueError('wheel brake anchor mismatch')
        import unicorn
        self.uc.hook_add(unicorn.UC_HOOK_CODE,
            lambda uc,address,size,context: uc.emu_stop() if address == PREPARE else None)

    def evaluate(self,case):
        u,r=self.uc,self.reg
        u.mem_write(HEAP,bytes(0x10000));u.mem_write(STACK-0x1000,bytes(0x2000))
        self.write(CHASSIS+0x90,[CORE,FRAME],'I')
        self.write(CHASSIS+0xc0,[0,MODES],'I');self.write(MODES,[MODE],'I')
        self.write(CHASSIS+0xb4,[CONTROLS],'I')
        for i,axis in enumerate([[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]):self.write(FRAME+16*i,axis+[0.])
        self.write(WHEEL+0x15c,case['axis']);self.write(WHEEL+0x348,[case['side']],'I')
        self.write(WHEEL+0x4a8,[case['cache']])
        self.write(CONTROLS+8,[case['brakes'][0]]);self.write(CONTROLS+0x24,[case['brakes'][1]])
        u.reg_write(r.UC_X86_REG_ECX,CHASSIS);u.reg_write(r.UC_X86_REG_ESP,STACK)
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80)
        u.emu_start(*INIT,count=200)
        if u.reg_read(r.UC_X86_REG_EIP)!=INIT[1]:raise ValueError('brake initialization budget exhausted')
        u.reg_write(r.UC_X86_REG_EDI,WHEEL)
        u.emu_start(START,END,count=120)
        address=u.reg_read(r.UC_X86_REG_EIP)
        if address==END:return None
        if address!=PREPARE:raise ValueError('wheel brake instruction budget exhausted')
        pointer,error=self.words(u.reg_read(r.UC_X86_REG_ESP),2)
        return dict(coefficients=self.words(pointer,12),bounds=self.words(pointer+0x38,2),
            kind=self.words(pointer+0x44,1)[0],cache=self.words(pointer+0x50,1)[0],
            softness=self.words(pointer+0x54,1)[0],flags=self.words(pointer+0x5c,1)[0],error=error,
            core=self.words(pointer+0x30,1)[0]==CORE,wheel=self.words(pointer+0x34,1)[0]==WHEEL+0x1c)


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--client',type=Path,required=True)
    p.add_argument('--output',type=Path,required=True);args=p.parse_args();inspect_client(args.client)
    native=NativeBrake(args.client);rng=random.Random(1513);cases=[]
    for i in range(128):
        c=dict(axis=[rng.uniform(-1,1) for _ in range(3)],cache=rng.uniform(-2,2),side=i%2,
               brakes=[[0.,-1.,.1,5.,3.4028234663852886e38][i%5],rng.uniform(0,10)])
        cases.append(dict(input=c,result=native.evaluate(c)))
    args.output.write_text(json.dumps(dict(format='wot-wheel-brake-v1',cases=cases),indent=2))
    print('Captured %d native wheel brake cases'%len(cases))


if __name__=='__main__':main()
