#!/usr/bin/env python3
"""Fenced f86d00 contact scaling with explicit installed D3DX/UCRT helpers.

Executes original class aggregation, angle and scalar publication. Stops before
f87000 row construction. Effective globals are injected after native loads;
image stays read-only. No game process or game DLL is loaded.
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

PRODUCER = (0xf86d00, 0xf86de6)
COOKIE = 0x13d809e
ACOS = 0x13dad3d


class Roller(NativeFrame):
    def __init__(self, client, oracle):
        super().__init__(client/'WorldOfTanks.exe', oracle, [PRODUCER,
            (0xf83830,0xf8393f),(0xf802f0,0xf80322),
            (0x11bb100,0x11bb1a0),(COOKIE,COOKIE+6),(ACOS,ACOS+6)])
        import unicorn, pefile
        pe=pefile.PE(str(client/'WorldOfTanks.exe'))
        for address,value in [(PRODUCER[0],'558bec83ec30'),(ACOS,'ff25041e4901')]:
            if pe.get_data(address-0x400000,len(bytes.fromhex(value)))!=bytes.fromhex(value):
                raise ValueError('roller anchor mismatch: %x'%address)
        imports={entry.address:entry.name for library in pe.DIRECTORY_ENTRY_IMPORT for entry in library.imports}
        if imports.get(0x1491e04)!=b'__libm_sse2_acosf':
            raise ValueError('unreviewed vector-angle CRT import')
        for address,name,site,global_address in [
                (0x174c864,b'ROLLER_FRICTION_GAIN_MIN',0xf60674,0x1a5b9f0),
                (0x174c880,b'ROLLER_FRICTION_GAIN_MAX',0xf60695,0x1a5b9f4),
                (0x174c89c,b'ROLLER_FRICTION_ANGLE_MIN',0xf606b6,0x1a5b9f8),
                (0x174c8b8,b'ROLLER_FRICTION_ANGLE_MAX',0xf606d7,0x1a5b9fc)]:
            if pe.get_data(address-0x400000,len(name)+1)!=name+b'\0' or pe.get_data(site-0x400000,5)!=b'\x68'+struct.pack('<I',global_address):
                raise ValueError('roller parameter setter anchor mismatch')
        def intercept(u,address,size,_):
            r=self.reg
            # Register replacements immediately after the original global load.
            for ip,register,key in [(0xf86d5f,r.UC_X86_REG_XMM4,'angle_min_degrees'),
                    (0xf86d67,r.UC_X86_REG_XMM3,'angle_max_degrees'),
                    (0xf86db3,r.UC_X86_REG_XMM1,'gain_min'),
                    (0xf86dbe,r.UC_X86_REG_XMM2,'gain_max')]:
                if address==ip:u.reg_write(register,bits(self.settings[key]))
            if address not in [COOKIE,ACOS]:return
            sp=u.reg_read(r.UC_X86_REG_ESP)
            if address==ACOS:
                argument=floats([u.reg_read(r.UC_X86_REG_XMM0)&0xffffffff])
                result=self.oracle.call(6,argument)[0]
                self.acos_capture=dict(input_bits=bits(argument[0]),result_bits=result)
                u.reg_write(r.UC_X86_REG_XMM0,result)
            return_ip=struct.unpack('<I',u.mem_read(sp,4))[0]
            u.reg_write(r.UC_X86_REG_ESP,sp+4);u.reg_write(r.UC_X86_REG_EIP,return_ip)
        self.uc.hook_add(unicorn.UC_HOOK_CODE,intercept)

    def capture(self,c):
        u,r=self.uc,self.reg;owner=HEAP+0x1000;wheels=HEAP+0x2000;frame=HEAP+0x6000
        u.mem_write(HEAP,bytes(0x10000));self.settings=c['settings']
        self.word(owner+0xa4,wheels);self.word(owner+0xa8,wheels+10*0x4b4)
        self.word(owner+0x94,frame);self.values(frame+0x10,c['core_up'])
        for i,contact in enumerate(c['contacts']):
            wheel=wheels+i*0x4b4
            if contact is not None:
                self.word(wheel+0x3c8,1);self.word(wheel+0x3f0,contact['kind'])
                self.values(wheel+0x3e4,contact['normal'])
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80);u.reg_write(r.UC_X86_REG_FPCW,0x027f)
        u.reg_write(r.UC_X86_REG_ECX,owner);u.reg_write(r.UC_X86_REG_ESP,STACK)
        self.run(PRODUCER)
        return list(struct.unpack('<2I',u.mem_read(owner+0x48,8)))


def main():
    p=argparse.ArgumentParser(__doc__)
    p.add_argument('--client',type=Path,required=True);p.add_argument('--helper',type=Path,required=True)
    p.add_argument('--output',type=Path,required=True);a=p.parse_args();inspect_client(a.client)
    rng=random.Random(1513);cases=[]
    with Oracle(a.helper) as oracle:
        kernel=Roller(a.client,oracle)
        for i in range(384):
            settings=dict(gain_min=.05,gain_max=.25,angle_min_degrees=20.,angle_max_degrees=45.)
            if i%4==1:settings.update(gain_min=.8,gain_max=.1,angle_min_degrees=60.,angle_max_degrees=10.)
            if i%4==2:settings.update(angle_min_degrees=0.,angle_max_degrees=0.)
            if i%4==3:settings.update(angle_min_degrees=-30.,angle_max_degrees=180.)
            contacts=[None if rng.randrange(4)==0 else dict(kind=rng.randint(1,3),
                normal=[rng.uniform(-1,1) for _ in range(3)]) for _ in range(10)]
            if i%16==0:contacts=[dict(kind=1,normal=[0.,1.,0.])]*10
            if i%16==1:contacts=[dict(kind=2,normal=[0.,1.,0.])]*10
            if i%16==2:contacts=[dict(kind=1,normal=[0.,0.,0.]),dict(kind=2,normal=[0.,1.,0.])]+[None]*8
            c=dict(settings=settings,contacts=contacts,core_up=[rng.uniform(-1,1) for _ in range(3)])
            if 4<=i<10:
                c['core_up']=[0.,1.,0.]
                normal=[[0.,1.,0.],[0.,.8660254,.5],[0.,-1.,0.],
                    [0.,0.,0.],[1.,0.,0.],[0.,.70710677,.70710677]][i-4]
                c['contacts']=[dict(kind=1,normal=normal),dict(kind=2,normal=[0.,1.,0.])]+[None]*8
                if i==4:settings.update(angle_min_degrees=0.,angle_max_degrees=0.)
            result=kernel.capture(c)
            cases.append(dict(input=c,result_bits=result,acos=kernel.acos_capture))
        arguments=[0.,-0.,1.,-1.,floats([0x3f7fffff])[0],floats([0xbf7fffff])[0]]
        arguments += [floats([rng.randrange(0x3f800001) | (rng.randrange(2)<<31)])[0] for _ in range(8192)]
        arguments += [floats([bits(rng.uniform(-1,1))])[0] for _ in range(8192)]
        acos_cases=[dict(input_bits=bits(value),result_bits=row[0]) for value,row in
            zip(arguments,oracle.batch([(6,[value]) for value in arguments]))]
        profile=oracle.profile
    import os,pefile
    crt=pefile.PE(str(Path(os.environ['SystemRoot'])/'SysWOW64'/'ucrtbase.dll'))
    version=crt.VS_FIXEDFILEINFO[0]
    a.output.write_text(json.dumps(dict(format='wot-roller-friction-v1',profile=profile,
        ucrt_version=[version.FileVersionMS>>16,version.FileVersionMS&65535,version.FileVersionLS>>16,version.FileVersionLS&65535],
        cases=cases,acos_cases=acos_cases),allow_nan=False),encoding='utf-8')
    print('Captured %d original contact-class bound publications'%len(cases))


if __name__=='__main__':main()
