#!/usr/bin/env python3
"""Execute isolated #1513 spring arithmetic in read-only x86 emulation.

No game launch, allocation, contact solver or native callback is executed.
Anchor geometry starts after the caller's native transform. No transform or
collision query is substituted by this audit.
"""
import argparse
import json
from pathlib import Path
import random
import struct
from inspect_client import inspect_client

HEAP = 0x40000000
STACK = 0x50008000
EXIT = 0x60000000
STATIC = 0xf82200
TERMS = 0xf87cf1
TERMS_END = 0xf87dc0
LOAD = (0xf8554c, 0xf85591)
WEIGHTS = (0xf837f0, 0xf8382e)
INVERSE = (0xf87f95, 0xf87fa4)
SHARE = (0xf87ff8, 0xf88007)
MASS = (0xf8802e, 0xf8805e)
COMPRESSION = (0xf87c1f, TERMS)


def f32(value):
    return struct.unpack('<f', struct.pack('<f', value))[0]


def bits(value):
    return struct.unpack('<I', struct.pack('<f', value))[0]


class NativeSpring:
    def __init__(self, executable):
        import pefile
        import unicorn
        from unicorn import x86_const as reg
        self.reg = reg
        pe = pefile.PE(str(executable))
        base = pe.OPTIONAL_HEADER.ImageBase
        if pe.FILE_HEADER.Machine != 0x14c or base != 0x400000:
            raise ValueError('unsupported spring image')
        read=lambda va,n:pe.get_data(va-base,n)
        anchors={
            STATIC:'558bec8b81c40000008b91c0000000',
            0xf82237:'0f2f0500254b01',
            TERMS:'0f2fe87613',
            0xf87d9d:'f30f5ed0',
            0xf87dac:'f30f115330',
            0xf87dbb:'f30f115b34',
            0xf824b9:'681cd87401',
            0xf82524:'683c744d01',
            LOAD[0]:'8b8f38060000',
            0xf8557e:'f30f5c4068',
            WEIGHTS[0]:'558bec5183c140',
            INVERSE[0]:'f30f100d60e24a01',
            SHARE[0]:'f30f10449040',
            MASS[0]:'8b819c010000',
            COMPRESSION[0]:'8b8ec0000000',
            0xf87ced:'f30f5ce9',
        }
        for va,expected in anchors.items():
            if read(va,len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('spring anchor mismatch: %x'%va)
        if struct.unpack('<I',read(0x174dd08+4,4))[0] != 0xf87e90:
            raise ValueError('TrackChassis vtable mismatch')
        for va,value in [(0x14aee28,4.),(0x14ae8e4,.5),(0x14ae260,1.),(0x14b2500,f32(.01))]:
            if read(va,4) != struct.pack('<f',value):
                raise ValueError('spring arithmetic constant mismatch')
        self.uc=unicorn.Uc(unicorn.UC_ARCH_X86,unicorn.UC_MODE_32)
        size=(pe.OPTIONAL_HEADER.SizeOfImage+4095)&~4095
        self.uc.mem_map(base,size)
        self.uc.mem_write(base,pe.get_memory_mapped_image())
        self.uc.mem_protect(base,size,unicorn.UC_PROT_READ|unicorn.UC_PROT_EXEC)
        self.uc.mem_map(HEAP,0x10000,unicorn.UC_PROT_READ|unicorn.UC_PROT_WRITE)
        self.uc.mem_map(0x50000000,0x10000,unicorn.UC_PROT_READ|unicorn.UC_PROT_WRITE)
        self.uc.mem_map(EXIT,0x1000)
        self.uc.mem_write(EXIT,b'\xd9\x1d'+struct.pack('<I',HEAP+0x9000)+b'\xf4')
        self.uc.mem_protect(EXIT,0x1000,unicorn.UC_PROT_READ|unicorn.UC_PROT_EXEC)
        allowed=[(STATIC,0xf82296),(TERMS,TERMS_END),(EXIT,EXIT+7),
                 LOAD,WEIGHTS,INVERSE,SHARE,MASS,COMPRESSION]
        def fence(uc,va,size,_):
            if not any(a<=va and va+size<=b for a,b in allowed):
                raise ValueError('spring code escaped reviewed interval: %x'%va)
        self.uc.hook_add(unicorn.UC_HOOK_CODE,fence)

    def word(self,va,value):
        self.uc.mem_write(va,struct.pack('<I',value))

    def scalar(self,va,value):
        self.uc.mem_write(va,struct.pack('<f',value))

    def run(self, interval, budget=200):
        self.uc.emu_start(*interval, count=budget)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != interval[1]:
            raise ValueError('spring arithmetic instruction budget exhausted')

    def setup(self,k0,k1,factor,damping):
        r=self.reg
        u=self.uc
        u.mem_write(HEAP,bytes(0xa000))
        for register in [r.UC_X86_REG_EAX,r.UC_X86_REG_EBX,r.UC_X86_REG_ECX,
                         r.UC_X86_REG_EDX,r.UC_X86_REG_ESI,r.UC_X86_REG_EDI]:
            u.reg_write(register,0)
        for register in [r.UC_X86_REG_XMM0,r.UC_X86_REG_XMM1,r.UC_X86_REG_XMM2,
                         r.UC_X86_REG_XMM3,r.UC_X86_REG_XMM4,r.UC_X86_REG_XMM5,
                         r.UC_X86_REG_XMM6,r.UC_X86_REG_XMM7]:
            u.reg_write(register,0)
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80)
        u.reg_write(r.UC_X86_REG_FPCW,0x37f)
        u.reg_write(r.UC_X86_REG_FPSW,0)
        u.reg_write(r.UC_X86_REG_FPTAG,0xffff)
        self.word(HEAP+0xc4,HEAP+0x1000)
        self.word(HEAP+0x1000,HEAP+0x2000)
        self.scalar(HEAP+0x2000+0x7c,k0)
        self.scalar(HEAP+0x2000+0x80,k1)
        self.scalar(HEAP+0x2000+0x84,damping)
        self.scalar(HEAP+0x2000+0x2c,factor)
        u.reg_write(r.UC_X86_REG_ESP,STACK)
        u.reg_write(r.UC_X86_REG_EBP,STACK+0x1000)

    def static(self,k0,k1,factor,load_scale,load_share):
        self.setup(k0,k1,factor,0)
        self.scalar(HEAP+0x64,load_scale)
        self.word(STACK,EXIT)
        self.word(STACK+4,0)
        self.scalar(STACK+8,load_share)
        self.uc.reg_write(self.reg.UC_X86_REG_ECX,HEAP)
        self.uc.emu_start(STATIC,EXIT+7,count=200)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != EXIT+7:
            raise ValueError('static spring instruction budget exhausted')
        return struct.unpack('<I',self.uc.mem_read(HEAP+0x9000,4))[0]

    def terms(self,k0,k1,factor,damping,compression,dt):
        self.setup(k0,k1,factor,damping)
        r=self.reg
        u=self.uc
        self.word(HEAP+4,HEAP+0x5000)
        self.scalar(HEAP+0x5000+0x20,dt)
        self.scalar(HEAP+0x3000+4,factor)
        for register,value in [(r.UC_X86_REG_EAX,HEAP+0x2000),
                               (r.UC_X86_REG_EBX,HEAP+0x4000),
                               (r.UC_X86_REG_ESI,HEAP),(r.UC_X86_REG_EDI,HEAP+0x3000)]:
            u.reg_write(register,value)
        u.reg_write(r.UC_X86_REG_XMM5,bits(compression))
        u.emu_start(TERMS,TERMS_END,count=150)
        if u.reg_read(r.UC_X86_REG_EIP) != TERMS_END:
            raise ValueError('spring terms instruction budget exhausted')
        return list(struct.unpack('<2I',u.mem_read(HEAP+0x4000+0x30,8)))

    def load(self, full_mass_tonnes, gravity, chassis_mass_fraction, chassis_mass_tonnes):
        self.setup(1,1,1,0)
        r=self.reg
        u=self.uc
        self.word(HEAP+0x6000+0x1b8,HEAP)
        self.word(HEAP+0x6000+0x63c,HEAP+0x7000)
        self.word(HEAP+0x7000,HEAP+0x8000)
        self.scalar(HEAP+0x8000,gravity)
        self.scalar(HEAP+0x8004,full_mass_tonnes)
        self.scalar(HEAP+0x2000+0x68,chassis_mass_fraction)
        u.reg_write(r.UC_X86_REG_EDI,HEAP+0x6000)
        self.run(LOAD)
        load_bits=struct.unpack('<I',u.mem_read(HEAP+0x64,4))[0]
        self.word(HEAP+0x2000+0x19c,5)
        self.scalar(HEAP+0x2000+0x64,chassis_mass_tonnes)
        u.reg_write(r.UC_X86_REG_ECX,HEAP+0x2000)
        self.run(MASS)
        return [load_bits,u.reg_read(r.UC_X86_REG_XMM1)&0xffffffff]

    def shares(self, weights):
        self.setup(1,1,1,0)
        r=self.reg
        u=self.uc
        for i,value in enumerate(weights):
            self.scalar(HEAP+0x2000+0x40+i*4,value)
        self.word(STACK,EXIT)
        u.reg_write(r.UC_X86_REG_ECX,HEAP+0x2000)
        self.run((WEIGHTS[0],EXIT+7))
        total=struct.unpack('<f',u.mem_read(HEAP+0x9000,4))[0]
        u.reg_write(r.UC_X86_REG_EBP,STACK+0x1000)
        self.scalar(STACK+0x1000-0x24,total)
        self.run(INVERSE)
        output=[]
        for i in range(5):
            u.reg_write(r.UC_X86_REG_EAX,HEAP+0x2000)
            u.reg_write(r.UC_X86_REG_EDX,i)
            self.run(SHARE)
            address=u.reg_read(r.UC_X86_REG_ESP)
            output.append(struct.unpack('<I',u.mem_read(address,4))[0])
        return output

    def compression(self, mount_axis, reference_axis, axis_factor, penetration,
                    clearance, radius, rest_compression, anchor, wheel_point, axis):
        self.setup(1,1,1,0)
        r=self.reg
        u=self.uc
        settings=HEAP+0x2000
        wheel=HEAP+0x3000
        output=HEAP+0x4000
        for offset,value in [(0x1b8,reference_axis),(0x74,penetration),
                             (0x6c,clearance),(0x60,radius)]:
            self.scalar(settings+offset,value)
        for offset,value in [(0x340,mount_axis),(0x3bc,axis_factor),(8,rest_compression)]:
            self.scalar(wheel+offset,value)
        for i in range(3):
            self.scalar(STACK+0x1000-0x78+i*4,anchor[i])
            self.scalar(wheel+0x18c+i*4,wheel_point[i])
            self.scalar(HEAP+0x5000+i*4,axis[i])
        self.word(STACK+0x1000+0x10,HEAP+0x5000)
        for register,value in [(r.UC_X86_REG_ESI,HEAP),(r.UC_X86_REG_EDI,wheel),
                               (r.UC_X86_REG_EBX,output)]:
            u.reg_write(register,value)
        self.run(COMPRESSION)
        offset_bits=struct.unpack('<I',u.mem_read(output+0x2c,4))[0]
        return [offset_bits,u.reg_read(r.UC_X86_REG_XMM5)&0xffffffff]


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args()
    inspect_client(args.client)
    kernel=NativeSpring(args.client/'WorldOfTanks.exe')
    static=[]
    terms=[]
    rng=random.Random(1513)
    threshold=bits(.01)
    for k1 in [0.,-1.,*[struct.unpack('<f',struct.pack('<I',i))[0] for i in [threshold-1,threshold,threshold+1]],1.,3.]:
        for load in [0.,1e-8,.1,1.,100.]:
            for factor in [.25,1.,2.]:
                row=dict(k0=1.,k1=k1,factor=factor,load_scale=9.81,load_share=load)
                static.append(dict(**row,result_bits=kernel.static(**row)))
    for _ in range(512):
        row=dict(k0=rng.uniform(.01,20),k1=rng.uniform(0,5),factor=rng.uniform(.1,3),load_scale=rng.uniform(.1,100),load_share=rng.uniform(0,10))
        static.append(dict(**row,result_bits=kernel.static(**row)))
        row=dict(k0=row['k0'],k1=row['k1'],factor=row['factor'],damping=rng.uniform(.01,2),compression=rng.uniform(-2,2),dt=rng.uniform(.0001,.1))
        terms.append(dict(**row,result_bits=kernel.terms(**row)))
    for compression in [-1.,0.,1e-8,.1,1.]:
        for dt in [0.,1/30,1/60,.1]:
            row=dict(k0=1.,k1=1.,factor=1.,damping=.2,compression=compression,dt=dt)
            terms.append(dict(**row,result_bits=kernel.terms(**row)))
    loads=[]
    shares=[]
    compression=[]
    for _ in range(512):
        row=dict(full_mass_tonnes=rng.uniform(.5,200),gravity=rng.uniform(0,20),
                 chassis_mass_fraction=rng.uniform(0,1),chassis_mass_tonnes=rng.uniform(.1,50))
        loads.append(dict(**row,result_bits=kernel.load(**row)))
        row=dict(weights=[rng.uniform(0,5) for _ in range(5)])
        shares.append(dict(**row,result_bits=kernel.shares(**row)))
        row=dict(mount_axis=rng.uniform(-5,5),reference_axis=rng.uniform(-2,2),
                 axis_factor=rng.uniform(-1,1),penetration=rng.uniform(0,.1),
                 clearance=rng.uniform(.1,2),radius=rng.uniform(.1,1),
                 rest_compression=rng.uniform(0,2),
                 anchor=[rng.uniform(-100,100) for _ in range(3)],
                 wheel_point=[rng.uniform(-100,100) for _ in range(3)],
                 axis=[rng.uniform(-1,1) for _ in range(3)])
        compression.append(dict(**row,result_bits=kernel.compression(**row)))
    args.output.write_text(json.dumps(dict(format='wot-native-spring-reference-v2',
        static=static,terms=terms,loads=loads,shares=shares,compression=compression),
        allow_nan=False),encoding='utf-8')
    print('Executed %d static and %d constraint-term native spring cases'%(len(static),len(terms)))
    print('Executed %d load/mass, %d share and %d compression cases'%(
        len(loads),len(shares),len(compression)))


if __name__=='__main__':
    main()
