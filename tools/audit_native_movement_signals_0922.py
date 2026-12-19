#!/usr/bin/env python3
"""Audit #1513 common Vehicle/Tank movement-signal decoding without a game.

Runs 0xf85a30..0xf85b93 in bounded read-only-image x86 emulation with private
core/motor/mode state. Does not execute engine force production or gameplay.
"""
import argparse
import json
from pathlib import Path
import struct

from audit_native_solver_0922 import NativeSolver,HEAP,STACK
from inspect_client import inspect_client

START,END=0xf85a30,0xf85b96
CORE,MOTOR,MODE,MODES=[HEAP+n for n in (0,0x2000,0x3000,0x4000)]


class NativeSignals(NativeSolver):
    def __init__(self,client):super().__init__(client/'WorldOfTanks.exe',[(START,END)])
    def write(self,addr,values,kind='f'):self.uc.mem_write(addr,struct.pack('<%d%s'%(len(values),kind),*values))
    def word(self,addr):return struct.unpack('<I',self.uc.mem_read(addr,4))[0]
    def evaluate(self,c):
        u,r=self.uc,self.reg
        u.mem_write(HEAP,bytes(0x10000));u.mem_write(STACK-0x100,bytes(0x200))
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80)
        u.reg_write(r.UC_X86_REG_ESP,STACK);u.reg_write(r.UC_X86_REG_ECX,CORE)
        self.write(STACK,[END,c['requested']],'I')
        self.write(CORE+4,[c['core_mode']],'I');self.write(CORE+0xc,[c['previous']],'I')
        self.write(CORE+8,[c['turn_time']]);self.write(CORE+0x1c0,[MOTOR],'I')
        self.write(MOTOR+0x32c,[0,MODES],'I');self.write(MODES,[MODE],'I')
        self.write(MOTOR+0x114,[c['engine_speed']]);self.write(MODE+8,[c['idle_speed']])
        u.emu_start(START,END,count=300)
        if u.reg_read(r.UC_X86_REG_EIP)!=END:raise ValueError('movement decoder instruction budget exhausted')
        return dict(bytes=list(u.mem_read(CORE+0x14,13)),turn_time_bits=self.word(CORE+8),engine_speed_bits=self.word(MOTOR+0x114))


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client',type=Path,required=True);p.add_argument('--output',type=Path,required=True)
    args=p.parse_args();inspect_client(args.client);native=NativeSignals(args.client)
    cases=[]
    for previous in range(16):
        for requested in range(16):
            for core_mode in (0,1,2,0xffffffff):
                for engine_speed in (3.,10.,15.):
                    c=dict(previous=previous,requested=requested,core_mode=core_mode,turn_time=.25,engine_speed=engine_speed,idle_speed=10.)
                    cases.append(dict(**c,**native.evaluate(c)))
    args.output.write_text(json.dumps(dict(format='wot-movement-signals-v1',cases=cases),indent=2),encoding='utf-8')
    print('Audited %d movement-signal transitions'%len(cases))


if __name__=='__main__':main()
