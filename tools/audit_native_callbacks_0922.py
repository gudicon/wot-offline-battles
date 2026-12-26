#!/usr/bin/env python3
"""Audit original TrackChassis first-boundary callback in bounded x86 emulation.

All contact/mode/cache inputs are private synthetic state. The native image
stays read-only; no game, allocator, D3DX or unreviewed virtual component runs.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

REPORT=(0xf749f3,0xf74a78)
CALLBACK=(0xf89250,0xf893ea)
FACTORS=(0xf89090,0xf89247)
HANDLE=(0xf78b30,0xf78b4e)
COUNT=(0xf82aa0,0xf82ab6)
VEHICLE_CALLBACK=(0xf84e30,0xf84e76)
CALLBACK_RANGES=[REPORT,(CALLBACK[0],0xf893f0),FACTORS,HANDLE,COUNT,VEHICLE_CALLBACK]
CALLBACK_SCRATCH=0x41000000
CHASSIS,OWNER,CONSTRAINTS,ROWS,TRACKS,GROUPS,OWNER_MODE,CHASSIS_MODE=[HEAP+x for x in (0x1000,0x2000,0x3000,0x4000,0x5000,0x7000,0x8000,0x8400)]


def brake_selection(client):
    """Original side-selection branches with explicit effective global words.

    Only the two loaded SSE lanes are supplied at f89266. The image remains
    read-only; this does not claim those overrides were installed in the game.
    """
    import unicorn
    kernel=NativeSolver(client/'WorldOfTanks.exe',[(0xf89256,0xf89297)])
    u,r=kernel.uc,kernel.reg
    def inject(uc,address,size,unused):
        if address==0xf89266:
            for reg,value in [(r.UC_X86_REG_XMM1,kernel.braked),(r.UC_X86_REG_XMM0,kernel.released)]:
                uc.reg_write(reg,struct.unpack('<I',struct.pack('<f',value))[0])
    u.hook_add(unicorn.UC_HOOK_CODE,inject)
    rng=random.Random(1513);cases=[]
    for i in range(128):
        kernel.braked=rng.uniform(-4,4);kernel.released=rng.uniform(-4,4)
        if i<8:kernel.braked=-0.;kernel.released=0.
        flags=[bool(i&1),bool(i&2)]
        u.mem_write(HEAP,bytes(0x10000))
        u.mem_write(HEAP+0xb4,struct.pack('<I',HEAP+0x1000))
        for offset,flag in zip([0xc,0x28],flags):u.mem_write(HEAP+0x1000+offset,bytes([flag]))
        u.reg_write(r.UC_X86_REG_EBP,STACK);u.reg_write(r.UC_X86_REG_ESP,STACK-0x100)
        u.reg_write(r.UC_X86_REG_ECX,HEAP)
        u.emu_start(0xf89256,0xf89297,count=100)
        if u.reg_read(r.UC_X86_REG_EIP)!=0xf89297:raise ValueError('brake selection budget')
        cases.append(dict(braked=kernel.braked,released=kernel.released,flags=flags,
            result_bits=list(struct.unpack('<2I',u.mem_read(STACK-0x1c,8)))))
    return cases


def install_track_callback(kernel,case,world,constraint_base,constraint_addresses):
    """Install the original Vehicle wrapper with TrackChassis and no helpers.

    Caller must include CALLBACK_RANGES in its immutable-image instruction fence.
    Existing prepared rows/caches are retained. Per-constraint native descriptor
    handles point to those supplied rows; mode/contact/callback state is private.
    """
    import unicorn
    u=kernel.uc
    if not getattr(kernel,'_track_callback_scratch',False):
        u.mem_map(CALLBACK_SCRATCH,0x10000,unicorn.UC_PROT_READ|unicorn.UC_PROT_WRITE)
        kernel._track_callback_scratch=True
    u.mem_write(CALLBACK_SCRATCH,bytes(0x10000))
    def at(offset):return CALLBACK_SCRATCH+offset
    def write(address,values,kind='f'):
        u.mem_write(address,struct.pack('<%d%s'%(len(values),kind),*values))
    chassis,owner,tracks,groups,owner_mode,chassis_mode=[at(o) for o in (0x1000,0x2000,0x5000,0x7000,0x8000,0x8400)]
    write(world+0x10,[groups],'I');write(world+0x1c,[len(case['groups'])],'I')
    for i,group in enumerate(case['groups']):
        pointer=at(0x7400+i*0x100)
        write(pointer,group,'I');write(groups+i*0x14,[pointer,pointer+len(group)*4,0,world,0],'I')
    # Real Vehicle slot 0 wrapper dispatches TrackChassis slot +0x18, then an
    # explicitly empty helper list. It is not a substitute for missing helpers.
    write(owner,[at(0x9040)],'I');write(at(0x9040),[VEHICLE_CALLBACK[0]],'I')
    write(owner+0x1b8,[chassis],'I')
    write(at(0x9600),[owner],'I');write(world+0x34,[at(0x9600),at(0x9604),at(0x9604)],'I')
    write(chassis,[at(0x9000)],'I')
    write(at(0x9018),[CALLBACK[0]],'I');write(at(0x9020),[COUNT[0]],'I')
    write(chassis+4,[world],'I');write(chassis+0x60,[owner],'I')
    write(chassis+0x48,[case['bound_scale']])
    write(chassis+0xa4,[tracks,tracks+len(case['tracks'])*0x4b4],'I')
    write(chassis+0xb4,[at(0x9300),at(0x9338)],'I')
    write(chassis+0xc0,[0,at(0x9100)],'I');write(at(0x9100),[chassis_mode,0],'I')
    u.mem_write(chassis+0x134,bytes([case['paired_mode']]))
    write(owner+0x638,[0,at(0x9200)],'I');write(at(0x9200),[owner_mode,0],'I')
    write(owner_mode,[case['owner_mode_0'],case['owner_mode_4']])
    write(chassis_mode+0x19c,[case['load_divisor']],'I')
    write(chassis_mode+0x9c,[case['impulse_gain'],case['load_gain']])
    if case['any_brake']:u.mem_write(at(0x930c),b'\x01')
    for index,address in enumerate(constraint_addresses):
        pointer=at(0x9800+index*0xc)
        write(pointer,[address],'I');write(constraint_base+index*0x90+0x30,[pointer,0],'I')
    for i,track in enumerate(case['tracks']):
        address=tracks+i*0x4b4
        write(address+0x348,[track['factor_index']],'I')
        write(address+0x394,[track['longitudinal_scale'],track['lateral_scale']])
        write(address+0x38c,track.get('initial_friction',[0.,0.]))
        write(address+0x3b4,[track['report_group']],'I')
        u.mem_write(address+0x3c8,bytes([track['active']]))
        write(address+0x428,[track.get('longitudinal_constraint',i*2),track.get('lateral_constraint',i*2+1)],'I')
        write(address+0x430,[track['impulse_constant']])
        source=track['impulse_constraint']
        write(address+0x434,[0xffffffff if source is None else source,world],'I')
    return dict(tracks=tracks,groups=groups,owner=owner,track_count=len(case['tracks']),group_count=len(case['groups']))


def capture_track_callback(kernel,installation):
    return dict(load_bits=[kernel.words(installation['tracks']+i*0x4b4+0x3a0,1)[0] for i in range(installation['track_count'])],
        friction_bits=[kernel.words(installation['tracks']+i*0x4b4+0x38c,2) for i in range(installation['track_count'])],
        report_bits=[kernel.words(installation['groups']+i*0x14+0x10,1)[0] for i in range(installation['group_count'])])


class NativeCallbacks(NativeSolver):
    def __init__(self,client):
        super().__init__(client/'WorldOfTanks.exe',CALLBACK_RANGES)
        import pefile
        p=pefile.PE(str(client/'WorldOfTanks.exe'))
        for address,expected in [(REPORT[0],'33d28955cc'),(CALLBACK[0],'558bec83ec1c'),
            (FACTORS[0],'558bec83ec10'),(HANDLE[0],'8b510483faff'),(COUNT[0],'8b91c0000000'),
            (VEHICLE_CALLBACK[0],'5356578bf9'),(0x174de74,'304ef800'),(0x174deb4,'304ef800'),
            (0x174dd20,'5092f800'),(0x174dd28,'a02af800')]:
            if p.get_data(address-0x400000,len(bytes.fromhex(expected)))!=bytes.fromhex(expected):
                raise ValueError('callback anchor mismatch: %x'%address)
        self.globals=[struct.unpack('<f',p.get_data(a-0x400000,4))[0] for a in [0x1a5ba00,0x1a5ba04,0x1a5ba30]]
        if self.globals!=[1.,1.,3.]:raise ValueError('unreviewed callback image globals')

    def write(self,address,values,kind='f'):
        self.uc.mem_write(address,struct.pack('<%d%s'%(len(values),kind),*values))

    def words(self,address,count):
        return list(struct.unpack('<%dI'%count,self.uc.mem_read(address,count*4)))

    def run(self,interval):
        self.uc.emu_start(*interval,count=10000)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP)!=interval[1]:raise ValueError('callback instruction budget exhausted')

    def evaluate(self,case):
        u,r=self.uc,self.reg
        u.mem_write(HEAP,bytes(0x10000))
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80)
        u.reg_write(r.UC_X86_REG_FPCW,0x027f)
        self.write(HEAP+0xb8,[CONSTRAINTS],'I')
        self.write(HEAP+0x10,[GROUPS],'I');self.write(HEAP+0x1c,[len(case['groups'])],'I')
        for i,cache in enumerate(case['caches']):self.write(CONSTRAINTS+i*0x90+0x4c,[cache])
        for i,group in enumerate(case['groups']):
            pointer=HEAP+0x7400+i*0x100
            self.write(pointer,group,'I')
            self.write(GROUPS+i*0x14,[pointer,pointer+len(group)*4,0,HEAP,0],'I')
        u.reg_write(r.UC_X86_REG_EDI,HEAP);u.reg_write(r.UC_X86_REG_EBP,STACK)
        u.reg_write(r.UC_X86_REG_ESP,STACK-0x100)
        self.run(REPORT)
        # TrackChassis vtable slot 0x20 resolves the selected mode's u32 divisor.
        self.write(CHASSIS,[HEAP+0x9000],'I');self.write(HEAP+0x9020,[COUNT[0]],'I')
        self.write(CHASSIS+4,[HEAP],'I');self.write(CHASSIS+0x60,[OWNER],'I')
        self.write(CHASSIS+0x48,[case['bound_scale']])
        self.write(CHASSIS+0xa4,[TRACKS,TRACKS+len(case['tracks'])*0x4b4],'I')
        self.write(CHASSIS+0xb4,[HEAP+0x9300,HEAP+0x9338],'I')
        self.write(CHASSIS+0xc0,[0,HEAP+0x9100],'I');self.write(HEAP+0x9100,[CHASSIS_MODE,0],'I')
        u.mem_write(CHASSIS+0x134,bytes([case['paired_mode']]))
        self.write(OWNER+0x638,[0,HEAP+0x9200],'I');self.write(HEAP+0x9200,[OWNER_MODE,0],'I')
        self.write(OWNER_MODE,[case['owner_mode_0'],case['owner_mode_4']])
        self.write(CHASSIS_MODE+0x19c,[case['load_divisor']],'I')
        self.write(CHASSIS_MODE+0x9c,[case['impulse_gain'],case['load_gain']])
        if case['any_brake']:u.mem_write(HEAP+0x930c,b'\x01')
        for i,track in enumerate(case['tracks']):
            address=TRACKS+i*0x4b4
            self.write(address+0x348,[track['factor_index']],'I')
            self.write(address+0x394,[track['longitudinal_scale'],track['lateral_scale']])
            self.write(address+0x38c,track.get('initial_friction',[0.,0.]))
            self.write(address+0x3b4,[track['report_group']],'I')
            u.mem_write(address+0x3c8,bytes([track['active']]))
            self.write(address+0x428,[i*2,i*2+1],'I')
            source=track['impulse_constraint']
            self.write(address+0x430,[track['impulse_constant']])
            self.write(address+0x434,[0xffffffff if source is None else source,HEAP],'I')
            for j in [i*2,i*2+1]:
                self.write(CONSTRAINTS+j*0x90+0x30,[HEAP+0x9400,j],'I')
                self.write(HEAP+0x9400,[ROWS],'I')
                self.write(ROWS+j*0x9c+0x60,[-17.,19.])
        u.reg_write(r.UC_X86_REG_ESP,STACK)
        self.write(STACK,[0],'I');u.reg_write(r.UC_X86_REG_ECX,CHASSIS)
        self.run(CALLBACK)
        return dict(report_bits=[self.words(GROUPS+i*0x14+0x10,1)[0] for i in range(len(case['groups']))],
            friction_bits=[self.words(TRACKS+i*0x4b4+0x38c,2) for i in range(len(case['tracks']))],
            load_bits=[self.words(TRACKS+i*0x4b4+0x3a0,1)[0] for i in range(len(case['tracks']))],
            limit_bits=[self.words(ROWS+i*0x9c+0x60,2) for i in range(len(case['tracks'])*2)])


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client',type=Path,required=True);parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args();inspect_client(args.client)
    rng=random.Random(1513);kernel=NativeCallbacks(args.client);cases=[]
    for i in range(256):
        tracks=[dict(report_group=j,active=(i+j)%5!=0,impulse_constraint=None if i%3==0 else 4+j,
            impulse_constant=rng.uniform(-100,100),factor_index=j,
            longitudinal_scale=rng.uniform(.01,3),lateral_scale=rng.uniform(.01,3)) for j in range(2)]
        for j,track in enumerate(tracks):track['initial_friction']=[.125*(i+1),.25*(j+1)]
        case=dict(caches=[rng.uniform(-100,100) for _ in range(6)],groups=[[0,2,0],[1,3],[]],
            owner_mode_0=rng.uniform(1,80),owner_mode_4=rng.uniform(.1,2),load_divisor=[1,2,3,0xffffffff][i%4],
            impulse_cap_scale=3.,impulse_gain=rng.uniform(.1,2),load_gain=rng.uniform(.01,1),
            bound_scale=rng.uniform(.01,2),any_brake=i%3==0,paired_mode=i%2==0,brake_factors=[1.,1.],tracks=tracks)
        cases.append(dict(input=case,**kernel.evaluate(case)))
    args.output.write_text(json.dumps(dict(format='wot-track-callback-reference-v1',cases=cases,
        brake_selection=brake_selection(args.client)),allow_nan=False),encoding='utf-8')
    print('Captured %d native report-group/TrackChassis callbacks'%len(cases))


if __name__=='__main__':main()
