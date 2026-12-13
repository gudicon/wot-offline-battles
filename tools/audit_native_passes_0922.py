#!/usr/bin/env python3
"""Audit callback-free one/two-body pass ordering and native solver-step selection.

Runs original client bytes only in bounded x86 emulation. Prepared coefficients,
seeded buffers and explicit owner counts are synthetic inputs. No game process,
allocator, D3DX or vehicle callback executes. Other row buckets stay empty.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

HEADER=(0xf57dc0,0xf57e20)
SOLVE=(0xf73c20,0xf768a0)
OWNER=HEAP+0x100
WORLD=OWNER+0x18
ACCUMULATORS=HEAP+0x1000
CONSTRAINTS=HEAP+0x7000


class NativePasses(NativeSolver):
    def __init__(self,client,extra_ranges=()):
        super().__init__(client/'WorldOfTanks.exe',[HEADER,SOLVE,*extra_ranges])
        import pefile,unicorn
        p=pefile.PE(str(client/'WorldOfTanks.exe'))
        for address,value in [(HEADER[0],'558bec83ec08'),(SOLVE[0],'538bdc83ec08'),
            (0xf74b54,'ff10'),(0x14b24f4,'17b7d138')]:
            if p.get_data(address-0x400000,len(bytes.fromhex(value)))!=bytes.fromhex(value):
                raise ValueError('solver phase anchor mismatch: %x'%address)
        self.boundary=None
        self.constraint_base=CONSTRAINTS
        def observe(uc,address,size,_):
            if address==0xf74b3c:
                self.boundary=dict(main_bits=[self.words(self.body(i)+0xe0,6) for i in range(self.body_count)],
                    impulse_bits=[self.words(self.constraint_base+i*0x90+0x4c,1)[0] for i in range(self.row_count)])
        self.uc.hook_add(unicorn.UC_HOOK_CODE,observe)

    def body(self,index):return HEAP+0x2000+index*0x300
    def write(self,address,values,kind='f'):self.uc.mem_write(address,struct.pack('<%d%s'%(len(values),kind),*values))
    def words(self,address,count):return list(struct.unpack('<%dI'%count,self.uc.mem_read(address,count*4)))
    def word(self,address,value):self.write(address,[value],'I')
    def run(self,interval):
        self.uc.emu_start(*interval,count=100000)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP)!=interval[1]:raise ValueError('pass instruction budget exhausted')

    def settings(self,dt,first,total):
        self.uc.mem_write(HEAP,bytes(0x1000))
        self.uc.reg_write(self.reg.UC_X86_REG_MXCSR,0x1f80)
        self.uc.reg_write(self.reg.UC_X86_REG_FPCW,0x027f)
        self.write(STACK+4,[dt]);self.word(OWNER+0x10c,first);self.word(OWNER+0xe0,total)
        self.uc.reg_write(self.reg.UC_X86_REG_ESP,STACK)
        self.uc.reg_write(self.reg.UC_X86_REG_ECX,OWNER)
        self.run(HEADER)
        return dict(dt_bits=self.words(WORLD+0x20,1)[0],inverse_dt_bits=self.words(WORLD+0x24,1)[0],
            first=self.words(WORLD+0x28,1)[0],second=self.words(WORLD+0x2c,1)[0])

    def solve(self,case):
        self.uc.mem_write(HEAP,bytes(0x10000))
        settings=self.settings(case['requested_dt'],case['first'],case['total'])
        surfaces=case.get('surfaces',[])
        self.body_count=len(case['accumulators']);self.row_count=len(surfaces)+len(case['rows']);self.boundary=None
        for i,(main,split,buffers) in enumerate(zip(case['accumulators'],case['split_accumulators'],case['buffers'])):
            self.write(ACCUMULATORS+i*100,main)
            self.write(ACCUMULATORS+i*100+0x20,split)
            self.word(ACCUMULATORS+i*100+0x40,self.body(i))
            self.write(self.body(i)+0xc8,buffers)
        self.word(WORLD+0xac,ACCUMULATORS);self.word(WORLD+0xb0,self.body_count)
        self.word(WORLD+0xb8,CONSTRAINTS);self.word(WORLD+0xbc,self.row_count)
        buckets={0x40:list(enumerate(surfaces)),0x58:[],0xa0:[]}
        for i,row in enumerate(case['rows']):
            buckets[0x58 if row['limits'] is not None else 0xa0].append((i+len(surfaces),row))
        for bucket,items in buckets.items():
            pointer=HEAP+{0x40:0x4000,0x58:0x5000,0xa0:0x6000}[bucket]
            self.word(WORLD+bucket,pointer);self.word(WORLD+bucket+4,len(items))
            for j,(index,row) in enumerate(items):
                address=pointer+j*0x9c
                if bucket==0x40:
                    self.write(address,row['velocity_coefficients']+[row['rhs'],row['feedback']])
                    self.write(address+0x30,row['impulse_response']+[0.,0.])
                    self.write(address+0x60,[row['lower'],row['upper']])
                    self.write(address+0x88,[row['impulse']])
                    self.write(address+0x90,[row['body'],0,index],'I')
                else:
                    self.write(address,row['velocity_coefficients']+row['impulse_response'])
                    if row['limits'] is not None:self.write(address+0x60,row['limits'])
                    self.write(address+0x80,[row['rhs'],row['feedback'],row['impulse']])
                    self.write(address+0x90,[row['body_a'],row['body_b'],index],'I')
                self.write(CONSTRAINTS+index*0x90+0x4c,[row['impulse']])
        self.uc.reg_write(self.reg.UC_X86_REG_ESP,STACK)
        self.uc.reg_write(self.reg.UC_X86_REG_ECX,WORLD)
        self.run(SOLVE)
        impulses=[0]*self.row_count
        for bucket,items in buckets.items():
            pointer=HEAP+{0x40:0x4000,0x58:0x5000,0xa0:0x6000}[bucket]
            for j,(index,_) in enumerate(items):impulses[index]=self.words(pointer+j*0x9c+0x88,1)[0]
        caches=[self.words(CONSTRAINTS+i*0x90+0x4c,1)[0] for i in range(self.row_count)]
        if impulses!=caches:raise ValueError('final row cache publication mismatch')
        return dict(settings=settings,boundary=self.boundary,impulse_bits=impulses,
            accumulator_bits=[self.words(ACCUMULATORS+i*100,6) for i in range(self.body_count)],
            buffer_bits=[self.words(self.body(i)+0xc8,18) for i in range(self.body_count)])


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args();inspect_client(args.client)
    kernel=NativePasses(args.client);rng=random.Random(1513);cases=[]
    for i in range(256):
        count=2+i%4;first=i%4;rows=[]
        for _ in range(1+i%7):
            a,b=rng.sample(range(count),2)
            rows.append(dict(body_a=a,body_b=b,
                velocity_coefficients=[rng.uniform(-.1,.1) for _ in range(12)],
                impulse_response=[rng.uniform(-.1,.1) for _ in range(12)],
                rhs=rng.uniform(-1,1),feedback=rng.uniform(0,.8),impulse=rng.uniform(-1,1),
                limits=None if rng.randrange(2) else [-rng.uniform(0,1),rng.uniform(0,1)]))
        case=dict(requested_dt=[0.,.00001,.02,.033333333][i%4],first=first,total=first+i%6,
            rows=rows,accumulators=[[rng.uniform(-1,1) for _ in range(6)] for _ in range(count)],
            split_accumulators=[[rng.uniform(-1,1) for _ in range(6)] for _ in range(count)],
            buffers=[[rng.uniform(-1,1) for _ in range(18)] for _ in range(count)])
        cases.append(dict(input=case,**kernel.solve(case)))
    for i in range(256):
        case=json.loads(json.dumps(cases[i]['input']))
        case['surfaces']=[dict(body=rng.randrange(len(case['accumulators'])),
            velocity_coefficients=[rng.uniform(-.1,.1) for _ in range(6)],
            impulse_response=[rng.uniform(-.1,.1) for _ in range(6)],
            rhs=rng.uniform(-1,1),feedback=rng.uniform(0,.8),impulse=rng.uniform(-1,1),
            lower=-rng.uniform(0,1),upper=rng.uniform(0,1)) for _ in range(1+i%5)]
        if i%8==0:case['rows']=[]
        cases.append(dict(input=case,**kernel.solve(case)))
    case=dict(requested_dt=.02,first=1,total=3,rows=[],surfaces=[],
        accumulators=[[1.]*6],split_accumulators=[[2.]*6],buffers=[[3.]*18])
    cases.append(dict(input=case,**kernel.solve(case)))
    headers=[]
    for dt in [-1.,-0.,0.,1e-12,*[struct.unpack('<f',struct.pack('<I',0x38d1b717+v))[0] for v in [-1,0,1]],.01,1.,1000.]:
        for first,total in [(0,0),(0,1),(1,1),(4,10)]:
            headers.append(dict(requested_dt=dt,first=first,total=total,result=kernel.settings(dt,first,total)))
    args.output.write_text(json.dumps(dict(format='wot-passes-reference-v1',cases=cases,headers=headers),allow_nan=False),encoding='utf-8')
    print('Captured %d callback-free one/two-body batches and %d owner headers'%(len(cases),len(headers)))


if __name__=='__main__':main()
