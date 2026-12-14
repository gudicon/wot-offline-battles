#!/usr/bin/env python3
"""Hybrid #1513 row-preparation audit with host RCPPS samples.

Unicorn rounds RCPPS like division and cannot prove the native approximation.
Only that instruction is replaced with samples from the explicitly supplied
Rust host-instruction helper. All other reviewed instructions use original PE
bytes. No game, allocator or registration initialization is executed.
"""
import argparse
import copy
import json
from pathlib import Path
import random
import struct
import subprocess

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

START = 0xf71ed0
RECIPROCAL = 0xf722ac
RESUME = 0xf722af
END = 0xf72389


class NativePreparation(NativeSolver):
    def __init__(self, executable, mixed=False):
        self.mixed = mixed
        self.start, self.reciprocal, self.resume, self.end = (
            (0xf71af0, 0xf71e67, 0xf71e6a, 0xf71eb7) if mixed
            else (START, RECIPROCAL, RESUME, END))
        super().__init__(executable,[(self.start,self.end),(0xf711a0,0xf711ba),(0xf71355,0xf7135c)])
        import pefile
        p = pefile.PE(str(executable))
        for address,expected in [(self.start,'538bdc83ec08'),(self.reciprocal,'0f53c1'),
                                 (0xf711b4,'0f859b010000')]:
            if p.get_data(address-0x400000,len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('row-preparation anchor mismatch: %x'%address)
        if p.get_data(0x174d150-0x400000,16) != struct.pack('<4f',*[.0001]*4):
            raise ValueError('row-preparation diagonal threshold mismatch')

    def begin(self, bodies, axis, anchor_a, anchor_b, inverse_dt, softness,
              cached_impulse, correction, limits, accumulators, coefficients=None):
        u,r = self.uc,self.reg
        u.mem_write(HEAP,bytes(0x9000))
        def word(address,value):u.mem_write(address,struct.pack('<I',value))
        def scalars(address,values):u.mem_write(address,struct.pack('<%df'%len(values),*values))
        buffer,row,descriptor,input_ = HEAP+0x3000,HEAP+0x4000,HEAP+0x5000,HEAP+0x6000
        word(HEAP+0xac,buffer)
        word(HEAP+0xb8,descriptor)
        word(HEAP+0xc0,1)
        scalars(HEAP+0x24,[inverse_dt])
        for offset in [0x58,0x64,0x88,0xa0]:
            word(HEAP+offset,row)
            word(HEAP+offset+8,1)
        for i,body in enumerate(bodies):
            address = HEAP+0x1000+i*0x1000
            word(address+0x1c4,i)
            scalars(address+4,[body['inverse_mass']])
            for j,column in enumerate(body['inverse_inertia']):
                scalars(address+0x88+j*16,column)
            scalars(address+0x170,body['center'])
            scalars(buffer+i*100+0x44,body['free_motion'])
            scalars(buffer+i*100,accumulators[i*6:i*6+6])
        scalars(input_,axis)
        scalars(input_+0x10,anchor_a)
        scalars(input_+0x20,anchor_b)
        if self.mixed:
            if coefficients is None or len(coefficients) != 12:
                raise ValueError('mixed preparation requires twelve native coefficients')
            scalars(input_, coefficients)
        elif coefficients is not None:
            raise ValueError('point preparation does not consume mixed coefficients')
        word(input_+0x30,HEAP+0x1000)
        word(input_+0x34,HEAP+0x2000)
        scalars(input_+0x38,limits if limits is not None else [-3.4028234663852886e38,3.4028234663852886e38])
        word(input_+0x44,1 if correction is not None else 0)
        if correction is not None:
            scalars(input_+0x48,correction[:2])
        scalars(input_+0x50,[cached_impulse,softness])
        word(input_+0x5c,2 if limits is None else 0)
        word(STACK,0)
        word(STACK+4,input_)
        scalars(STACK+8,[0. if correction is None else correction[2]])
        word(STACK+12,0xffffffff)
        u.reg_write(r.UC_X86_REG_ESP,STACK)
        u.reg_write(r.UC_X86_REG_ECX,HEAP)
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80)
        u.emu_start(self.start,self.reciprocal,count=1000)
        if u.reg_read(r.UC_X86_REG_EIP) != self.reciprocal:
            raise ValueError('preparation prefix instruction budget exhausted')
        return list(struct.unpack('<4I',u.reg_read(r.UC_X86_REG_XMM1).to_bytes(16,'little')))

    def finish(self, reciprocal_bits):
        u,r = self.uc,self.reg
        u.reg_write(r.UC_X86_REG_XMM0,int.from_bytes(struct.pack('<4I',*reciprocal_bits),'little'))
        u.emu_start(self.resume,self.end,count=300)
        if u.reg_read(r.UC_X86_REG_EIP) != self.end:
            raise ValueError('preparation suffix instruction budget exhausted')
        row,buffer = HEAP+0x4000,HEAP+0x3000
        result = list(struct.unpack('<24I',u.mem_read(row,96)))
        result.extend(struct.unpack('<3I',u.mem_read(row+0x80,12)))
        for i in range(2):
            result.extend(struct.unpack('<6I',u.mem_read(buffer+i*100,24)))
        return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client',type=Path,required=True)
    parser.add_argument('--reciprocal-helper',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    kernel = NativePreparation(args.client/'WorldOfTanks.exe')
    rng = random.Random(1513)
    cases = []
    diagonals = []
    for i in range(512):
        bodies = []
        for _ in range(2):
            # Symmetric tensors, with modest nonzero off-diagonal entries.
            off = [rng.uniform(-.01,.01) for _ in range(3)]
            bodies.append(dict(center=[rng.uniform(-10,10) for _ in range(3)],
                inverse_mass=rng.uniform(.01,2),
                inverse_inertia=[[rng.uniform(.1,2),off[0],off[1]],
                    [off[0],rng.uniform(.1,2),off[2]],[off[1],off[2],rng.uniform(.1,2)]],
                free_motion=[rng.uniform(-5,5) for _ in range(6)]))
        row = dict(bodies=bodies,axis=[rng.uniform(-1,1) for _ in range(3)],
            anchor_a=[rng.uniform(-10,10) for _ in range(3)],
            anchor_b=[rng.uniform(-10,10) for _ in range(3)],inverse_dt=rng.uniform(10,100),
            softness=rng.uniform(0,2),cached_impulse=rng.uniform(-1,1),
            correction=None if i%2 else [rng.uniform(0,1),.01,rng.uniform(-1,1)],
            limits=None if i%3 else [-1.,2.],accumulators=[rng.uniform(-1,1) for _ in range(12)])
        values = kernel.begin(**row)
        cases.append(dict(input=row,diagonal_bits=values))
        diagonals.extend(values)
    half_threshold = struct.unpack('<I',struct.pack('<f',.00005))[0]
    for edge in range(5):
        row = copy.deepcopy(cases[0]['input'])
        row.update(axis=[0.,0.,0.] if edge==0 else [0.,1.,0.],
            anchor_a=[0.]*3,anchor_b=[0.]*3,softness=0.,cached_impulse=0.,
            accumulators=[0.]*12,limits=None,
            correction=[.5,1.,-1.] if edge==4 else None)
        for body in row['bodies']:
            body.update(center=[0.]*3,free_motion=[0.]*6,
                inverse_mass=struct.unpack('<f',struct.pack('<I',half_threshold+edge-2))[0]
                    if 1<=edge<=3 else 1.)
        values = kernel.begin(**row)
        cases.append(dict(input=row,diagonal_bits=values))
        diagonals.extend(values)
    text = ''.join('%d\n'%value for value in diagonals)
    output = subprocess.run([str(args.reciprocal_helper.resolve())],input=text,
        text=True,capture_output=True,check=True,timeout=30,
        creationflags=getattr(subprocess,'CREATE_NO_WINDOW',0))
    samples = [int(value) for value in output.stdout.splitlines()]
    if len(samples) != len(diagonals) or any(value<0 or value>0xffffffff for value in samples):
        raise ValueError('invalid reciprocal helper result')
    for i,case in enumerate(cases):
        if kernel.begin(**case['input']) != case['diagonal_bits']:
            raise ValueError('nondeterministic preparation prefix')
        case['reciprocal_bits'] = samples[i*4:i*4+4]
        case['result_bits'] = kernel.finish(case['reciprocal_bits'])
    args.output.write_text(json.dumps(dict(format='wot-hybrid-row-prepare-reference-v1',
        reciprocal_provider='host_native_rcpps',cases=cases),allow_nan=False),encoding='utf-8')
    print('Audited %d row preparations with host RCPPS injection'%len(cases))


if __name__ == '__main__':
    main()
