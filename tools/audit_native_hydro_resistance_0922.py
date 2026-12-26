#!/usr/bin/env python3
"""Fenced original Vehicle hydro-resistance descriptor production.

Only registration is intercepted; original gates, normalization, area and bound
arithmetic execute from a read-only #1513 image. No game/allocator/solver runs.
"""
import argparse,json,random,struct
from pathlib import Path
from audit_native_solver_0922 import NativeSolver,HEAP,STACK
from inspect_client import inspect_client

BLOCK=(0xf84090,0xf84327)
REGISTRATION={0xf72770:'linear',0xf723a0:'angular'}

class Hydro(NativeSolver):
    def __init__(self,client):
        super().__init__(client/'WorldOfTanks.exe',[BLOCK,(0xf9182c,0xf9186a),*[(a,a+6) for a in REGISTRATION]])
        import unicorn,pefile
        pe=pefile.PE(str(client/'WorldOfTanks.exe'))
        for a,value in [(0xf840b6,'f30f108604060000'),(0xf8429c,'f30f598604060000'),
                (0xf842c9,'f30f59d0'),(0xf842d7,'f30f59d0')]:
            if pe.get_data(a-0x400000,len(bytes.fromhex(value)))!=bytes.fromhex(value):
                raise ValueError('hydro instruction anchor mismatch')
        for address,name in [(0x174a8c4,b'hydroResistanceFactor'),(0x174a8dc,b'hydroResistanceRotFactor')]:
            if pe.get_data(address-0x400000,len(name)+1)!=name+b'\0':raise ValueError('hydro setter name mismatch')
        def capture(u,address,size,_):
            if address==0xf9182c:
                self.order.append('minimum')
                u.reg_write(self.reg.UC_X86_REG_EIP,address+5);return
            if address==0xf9185b:
                r=self.reg;pointer=u.reg_read(r.UC_X86_REG_ECX)
                table=struct.unpack('<I',u.mem_read(pointer,4))[0]
                target=struct.unpack('<I',u.mem_read(table+0x10,4))[0]
                self.order.append({0xf96f30:'anchor',0xf974b0:'gimlet',0xf977b0:'rail',0xf970b0:'fake_gear_box'}[target])
                u.reg_write(r.UC_X86_REG_EIP,address+3);return
            if address not in REGISTRATION:return
            r=self.reg;sp=u.reg_read(r.UC_X86_REG_ESP)
            return_ip,pointer,group,report=struct.unpack('<4I',u.mem_read(sp,16))
            if (group,report)!=(0,0xffffffff):raise ValueError('unexpected hydro report identity')
            words=lambda offset,count:list(struct.unpack('<%dI'%count,u.mem_read(pointer+offset,count*4)))
            kind=REGISTRATION[address]
            row=dict(kind=kind,coefficient_bits=words(0,3 if kind=='linear' else 6),
                limit_bits=words(0x38,2),cache_bits=words(0x5c,1)[0])
            if kind=='linear':row['anchor_bits']=words(0x10,3)
            self.rows.append(row)
            u.reg_write(r.UC_X86_REG_EAX,HEAP+0x7000)
            u.reg_write(r.UC_X86_REG_ESP,sp+16);u.reg_write(r.UC_X86_REG_EIP,return_ip)
        self.uc.hook_add(unicorn.UC_HOOK_CODE,capture)

    def dispatch_order(self):
        u,r=self.uc,self.reg;owner=HEAP+0x1000;items=HEAP+0x5000
        u.mem_write(HEAP,bytes(0x10000));self.order=[]
        self.word(owner+0x654,items);self.word(owner+0x658,items+16)
        for i,table in enumerate([0x174de2c,0x174de44,0x174de5c,0x174de14]):
            pointer=HEAP+0x6000+i*0x100
            self.word(items+4*i,pointer);self.word(pointer,table)
        self.word(STACK-0x10,owner)
        u.reg_write(r.UC_X86_REG_EDI,owner);u.reg_write(r.UC_X86_REG_EBP,STACK)
        u.reg_write(r.UC_X86_REG_ESP,STACK-0x100)
        u.emu_start(0xf9182c,0xf9186a,count=300)
        if u.reg_read(r.UC_X86_REG_EIP)!=0xf9186a:raise ValueError('helper dispatch budget')
        return self.order

    def values(self,address,values):self.uc.mem_write(address,struct.pack('<%df'%len(values),*values))
    def word(self,address,value):self.uc.mem_write(address,struct.pack('<I',value))
    def capture(self,c):
        u,r=self.uc,self.reg;owner=HEAP+0x1000;mode=HEAP+0x3000;modes=HEAP+0x4000
        u.mem_write(HEAP,bytes(0x10000));self.rows=[]
        self.word(owner+0x1ac,HEAP+0x2000);self.word(owner+0x638,0);self.word(owner+0x63c,modes);self.word(modes,mode)
        self.values(mode+0x14,c['hull_size']);self.values(owner+0x604,[c['linear'],c['angular']])
        self.values(owner+0x620,c['center']);self.values(owner+0x2e4,c['linear_velocity'])
        self.values(owner+0x2d8,c['angular_velocity'])
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80);u.reg_write(r.UC_X86_REG_ECX,owner)
        u.reg_write(r.UC_X86_REG_ESP,STACK);u.emu_start(*BLOCK,count=1000)
        if u.reg_read(r.UC_X86_REG_EIP)!=BLOCK[1]:raise ValueError('hydro instruction budget')
        return self.rows

def main():
    p=argparse.ArgumentParser(__doc__);p.add_argument('--client',type=Path,required=True)
    p.add_argument('--output',type=Path,required=True);a=p.parse_args();inspect_client(a.client)
    kernel=Hydro(a.client);order=kernel.dispatch_order();rng=random.Random(1513);cases=[]
    threshold=struct.unpack('<I',struct.pack('<f',.0001))[0]
    for i in range(512):
        c=dict(linear=[0.,-1.,.001,1.,10.][i%5],angular=[0.,-1.,.001,1.,10.][i//5%5],
            hull_size=[rng.uniform(.1,10) for _ in range(3)],center=[rng.uniform(-10,10) for _ in range(3)],
            linear_velocity=[rng.uniform(-10,10) for _ in range(3)],angular_velocity=[rng.uniform(-3,3) for _ in range(3)])
        if i%8<3:c['linear_velocity']=[struct.unpack('<f',struct.pack('<I',threshold+(i%8)-1))[0],0.,0.]
        if i%8 in [3,4]:c['angular_velocity']=[0.,0.,0.]
        cases.append(dict(input=c,rows=kernel.capture(c)))
    a.output.write_text(json.dumps(dict(format='wot-hydro-resistance-v1',dispatch_order=order,cases=cases),allow_nan=False),encoding='utf-8')
    print('Captured %d original hydro-resistance row sets'%len(cases))

if __name__=='__main__':main()
