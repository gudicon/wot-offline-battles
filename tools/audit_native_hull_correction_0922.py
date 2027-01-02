#!/usr/bin/env python3
"""Fenced #1513 hull aim/correction, axis publication and angular acceleration.

Executes original f89de0/f86e00 over explicit scratch state. Material selection
supplies one reviewed record; original field load executes. System math runs
only in an owned helper. No game process, allocators or solver is executed.
"""
import argparse
import json
from pathlib import Path
import random
import struct
from audit_d3dx_math_0922 import Oracle, bits, floats
from audit_native_frame_0922 import NativeFrame
from audit_native_solver_0922 import HEAP, STACK
from inspect_client import inspect_client

UPDATE=(0xf89de0,0xf89f96)
AXIS=(0xf872b5,0xf87313)
ACCELERATION=(0xf8560b,0xf8566f)
COOKIE=0x13d809e
MATH={0x13dad01:7,0x13dad43:8}
FIELDS=[('reference_axis',0x1b8,0xf88797,0xf887b0,0x174dd38),
    ('speed',0x1a8,0xf887d8,0xf887f1,0x174dd4c),
    ('minimum',0x1a0,0xf88819,0xf88832,0x174dd5c),
    ('maximum',0x1a4,0xf8885a,0xf88873,0x174dd68),
    ('stiffness',0x1ac,0xf8889b,0xf888b4,0x174dd74),
    ('damping',0x1b0,0xf888dc,0xf888f5,0x174dd88),
    ('scale',0x1b4,0xf8891d,0xf88936,0x174dd9c)]


class Hull(NativeFrame):
    def __init__(self,client,oracle):
        super().__init__(client/'WorldOfTanks.exe',oracle,[UPDATE,AXIS,ACCELERATION,
            (0xf86e00,0xf86ff2),(0x9e7430,0x9e7434),(COOKIE,COOKIE+6),
            (0xf814ff,0xf8154c),(0xf9079c,0xf907ba),(0xf907c0,0xf907e8),
            (0xf86734,0xf867b9),(0xf7f2b2,0xf7f2f8),
            *((a,a+6) for a in MATH)])
        import pefile,unicorn
        pe=pefile.PE(str(client/'WorldOfTanks.exe'))
        imports={entry.address:entry.name for library in pe.DIRECTORY_ENTRY_IMPORT for entry in library.imports}
        for address,name in [(0x1491e00,b'__libm_sse2_tanf'),(0x1491e34,b'__libm_sse2_asinf')]:
            if imports.get(address)!=name:raise ValueError('hull math import mismatch')
        for key,offset,start,end,address in FIELDS:
            name=dict(reference_axis=b'correctionCenterZ',speed=b'correctionSpeed',
                minimum=b'pitchMin',maximum=b'pitchMax',stiffness=b'correctionStiffness',
                damping=b'correctionDamping',scale=b'correctionScale')[key]
            if pe.get_data(address-0x400000,len(name)+1)!=name+b'\0':raise ValueError('pitch reader key mismatch')
            block=pe.get_data(start-0x400000,end-start)
            if b'\xf3\x0f\x11\x86'+struct.pack('<I',offset) not in block:
                raise ValueError('pitch reader store mismatch')
        if pe.get_data(0xf84b44-0x400000,8)!=bytes.fromhex('f30f11868c000000'):
            raise ValueError('selected yaw push store mismatch')
        def external(u,address,size,_):
            r=self.reg
            if address==0xf86f28:
                u.reg_write(r.UC_X86_REG_EAX,HEAP+0x7000)
                u.reg_write(r.UC_X86_REG_ESP,u.reg_read(r.UC_X86_REG_ESP)+8)
                u.reg_write(r.UC_X86_REG_EIP,0xf86f2d)
            elif address==COOKIE or address in MATH:
                sp=u.reg_read(r.UC_X86_REG_ESP)
                if address in MATH:
                    argument=floats([u.reg_read(r.UC_X86_REG_XMM0)&0xffffffff])
                    result=self.oracle.call(MATH[address],argument)[0]
                    self.math_capture.append(dict(op=MATH[address],input_bits=bits(argument[0]),result_bits=result))
                    u.reg_write(r.UC_X86_REG_XMM0,result)
                return_ip=struct.unpack('<I',u.mem_read(sp,4))[0]
                u.reg_write(r.UC_X86_REG_ESP,sp+4);u.reg_write(r.UC_X86_REG_EIP,return_ip)
        self.uc.hook_add(unicorn.UC_HOOK_CODE,external)

    def construction(self):
        u,r=self.uc,self.reg;mode=HEAP+0x6000;vmode=HEAP+0x9000;wheel=HEAP+0xc000
        u.mem_write(HEAP,bytes(0x10000));u.reg_write(r.UC_X86_REG_EDI,mode)
        u.reg_write(r.UC_X86_REG_EBP,STACK);u.reg_write(r.UC_X86_REG_ESP,STACK-0x300)
        self.run((0xf814ff,0xf8154c));u.reg_write(r.UC_X86_REG_ECX,vmode)
        self.run((0xf9079c,0xf907ba));self.run((0xf907c0,0xf907e8))
        words=lambda a,n:list(struct.unpack('<%dI'%n,u.mem_read(a,n*4)))
        result=dict(joint_offset_bits=words(mode+0x18,5),load_weight_bits=words(mode+0x40,5),
            additional_bits=words(vmode+0xb8,7),wheel_offset_bits=[])
        for pair in range(5):
            references=[HEAP+0xb000+i*16 for i in range(12)]
            for i,pointer in enumerate(references):self.values(pointer,[float(i+1)])
            references[4]=mode+0x18+pair*4
            for i,pointer in enumerate(references):self.word(STACK+8+i*4,pointer)
            u.reg_write(r.UC_X86_REG_EBP,STACK);u.reg_write(r.UC_X86_REG_ESP,STACK-0x300)
            u.reg_write(r.UC_X86_REG_ECX,wheel);self.run((0xf86734,0xf867b9))
            sp=u.reg_read(r.UC_X86_REG_ESP)
            u.reg_write(r.UC_X86_REG_EBP,sp-8);u.reg_write(r.UC_X86_REG_ESI,wheel)
            self.run((0xf7f2b2,0xf7f2f8))
            result['wheel_offset_bits'].extend(words(wheel,1))
        return result

    def capture(self,c):
        u,r=self.uc,self.reg
        chassis,body,world,owner,modes,mode,vmodes,vmode=[HEAP+n for n in
            [0x1000,0x2000,0x3000,0x4000,0x5000,0x6000,0x8000,0x9000]]
        u.mem_write(HEAP,bytes(0x10000));self.math_capture=[]
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80);u.reg_write(r.UC_X86_REG_FPCW,0x027f)
        self.word(chassis+4,world);self.word(chassis+0x60,owner);self.word(chassis+0x90,body)
        self.word(chassis+0xc0,0);self.word(chassis+0xc4,modes);self.word(modes,mode)
        self.word(owner+0x638,0);self.word(owner+0x63c,vmodes);self.word(vmodes,vmode)
        for key,offset,*_ in FIELDS:self.values(mode+offset,[c['settings'][key]])
        self.values(vmode+0x8c,[c['settings']['yaw_push']])
        self.values(world+0x20,[c['dt']]);self.word(chassis+0xc,1)
        self.values(chassis+0x1c,[c['category_factor']]);self.values(HEAP+0x7024,[c['rotation_factor']])
        u.mem_write(chassis+0xb0,bytes([c['input']['correction_enabled']]))
        u.mem_write(chassis+0x110,bytes([c['input']['pitch_active'],c['input']['yaw_active']]))
        self.values(chassis+0x114,[c['state']['pitch_error'],c['state']['yaw_error']])
        self.values(chassis+0x130,[c['state']['correction']])
        self.values(owner+0x62c,c['state']['angular_acceleration'])
        self.values(body+0x110,c['angular_velocity'])
        self.matrix(body+0x140,c['basis']);self.matrix(body+0x180,[list(row) for row in zip(*c['basis'])])
        self.matrix(chassis+0xd0,c['input']['target'])
        self.word(STACK,UPDATE[1]);u.reg_write(r.UC_X86_REG_ECX,chassis)
        u.reg_write(r.UC_X86_REG_ESP,STACK);self.run(UPDATE)
        state=list(struct.unpack('<2I',u.mem_read(chassis+0x114,8)))
        state+=list(struct.unpack('<I',u.mem_read(chassis+0x130,4)))
        u.reg_write(r.UC_X86_REG_ESI,chassis);u.reg_write(r.UC_X86_REG_EBP,STACK)
        u.reg_write(r.UC_X86_REG_ESP,STACK-0x300);self.run(AXIS)
        axis=u.reg_read(r.UC_X86_REG_XMM0)&0xffffffff
        self.values(owner+0x2d8,c['after_velocity']);self.values(STACK-0x10,c['angular_velocity'])
        self.values(STACK-4,[c['dt']]);u.reg_write(r.UC_X86_REG_EDI,owner)
        self.run(ACCELERATION)
        acceleration=list(struct.unpack('<3I',u.mem_read(owner+0x62c,12)))
        return dict(state_bits=state,axis_bits=axis,acceleration_bits=acceleration,math=self.math_capture)


def main():
    p=argparse.ArgumentParser(__doc__)
    p.add_argument('--client',type=Path,required=True);p.add_argument('--helper',type=Path,required=True)
    p.add_argument('--output',type=Path,required=True);a=p.parse_args();inspect_client(a.client)
    rng=random.Random(1513);cases=[]
    with Oracle(a.helper) as oracle:
        kernel=Hull(a.client,oracle);construction=kernel.construction()
        def matrix():
            q=oracle.call(2,[rng.uniform(-1,1) for _ in range(3)]+[rng.uniform(-1,1)])
            m=floats(oracle.call(3,floats(q)))
            return [m[i*4:i*4+3] for i in range(3)]
        for i in range(512):
            c=dict(settings=dict(reference_axis=rng.uniform(-2,2),speed=rng.uniform(0,2),minimum=-.4,
                maximum=.5,stiffness=rng.uniform(.1,10),damping=rng.uniform(.01,2),scale=rng.uniform(.01,1),
                yaw_push=[0.,.001,.02,2.][i%4]),
                input=dict(pitch_active=bool(i&1),yaw_active=bool(i&2),correction_enabled=bool(i&4),target=matrix()),
                state=dict(pitch_error=rng.uniform(-1,1),yaw_error=rng.uniform(-1,1),
                    correction=[0.,1e-7,-.3,.4][i%4],angular_acceleration=[rng.uniform(-2,2) for _ in range(3)]),
                basis=matrix(),angular_velocity=[rng.uniform(-2,2) for _ in range(3)],
                after_velocity=[rng.uniform(-2,2) for _ in range(3)],dt=[.001,.02,.1][i%3],
                rotation_factor=rng.uniform(.01,2),category_factor=rng.uniform(.01,2))
            if i%32==7:c['settings'].update(minimum=.3,maximum=-.2)
            if i%32==15:c['settings']['speed']=-.1
            cases.append(dict(input=c,**kernel.capture(c)))
        profile=oracle.profile
    import os,pefile
    crt=pefile.PE(str(Path(os.environ['SystemRoot'])/'SysWOW64'/'ucrtbase.dll'));v=crt.VS_FIXEDFILEINFO[0]
    a.output.write_text(json.dumps(dict(format='wot-hull-aiming-v1',profile=profile,
        ucrt_version=[v.FileVersionMS>>16,v.FileVersionMS&65535,v.FileVersionLS>>16,v.FileVersionLS&65535],
        construction=construction,cases=cases),allow_nan=False),encoding='utf-8')
    print('Captured %d original hull aim/correction/axis/acceleration cases'%len(cases))


if __name__=='__main__':main()
