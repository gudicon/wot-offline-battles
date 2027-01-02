#!/usr/bin/env python3
"""Compare full #1513 Tank control planning with explicit selected fields.

All arithmetic/control helpers execute original read-only-image instructions.
Only the selected ground-record lookup is supplied as an external input.
No game, allocator or world callbacks run.
"""
import argparse
import json
from pathlib import Path
import random
import struct
from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

START, END = 0xf8f6e0, 0xf8fd13
CORE, CHASSIS, ENGINE, EMODE, EMODES, CMODE, CMODES, VMODE, VMODES, CONTROLS, VTABLE, CURVEVT, POINTS, MATERIAL = [
    HEAP+i for i in (0,0x1000,0x2000,0x3000,0x3800,0x4000,0x4800,0x5000,0x5800,0x6000,0x7000,0x7800,0x8000,0x9000)]
SIGNALS = (0xf85a30, 0xf85b96)


class NativeControl(NativeSolver):
    def __init__(self, client):
        ranges = [(START,END),SIGNALS,(0xf91040,0xf910b1),(0xf913e0,0xf91442),
                  (0xf90fb0,0xf90fd1),(0xf91270,0xf91366),(0xf89870,0xf898c7),(0xf899a0,0xf899e5),
                  (0xf89470,0xf895da),(0xf7f220,0xf7f278),(0xf78b50,0xf78bdf),
                  (0xf85740,0xf857b0),(0x9e7430,0x9e7434),(0xf7f1c0,0xf7f220),
                  (0xf560d0,0xf56136)]
        super().__init__(client/'WorldOfTanks.exe',ranges)
        for address, expected in [(START,'558bec83ec18'),(0xf89870,'558bec8b81b4000000'),
                                  (0xf91040,'8bd1807a1a00'),(0xf7f220,'568bf18b962c030000'),
                                  (0xf91270,'558bec518bd1')]:
            if bytes(self.uc.mem_read(address,len(bytes.fromhex(expected)))) != bytes.fromhex(expected):
                raise ValueError('control planner anchor mismatch: %x'%address)
        import unicorn
        def hook(uc,address,size,_):
            if address in (0xf85777,0xf8fabd):
                uc.reg_write(self.reg.UC_X86_REG_EAX,MATERIAL)
                uc.reg_write(self.reg.UC_X86_REG_ESP,uc.reg_read(self.reg.UC_X86_REG_ESP)+8)
                uc.reg_write(self.reg.UC_X86_REG_EIP,address+5)
        self.uc.hook_add(unicorn.UC_HOOK_CODE,hook)

    def write(self,address,values,kind='f'):
        self.uc.mem_write(address,struct.pack('<%d%s'%(len(values),kind),*values))

    def words(self,address,count):
        return list(struct.unpack('<%dI'%count,self.uc.mem_read(address,count*4)))

    def evaluate(self,case):
        u,r=self.uc,self.reg
        u.mem_write(HEAP,bytes(0x10000))
        u.mem_write(STACK-0x1000,bytes(0x2000))
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80)
        u.reg_write(r.UC_X86_REG_FPCW,0x027f)
        m,s,c,motor=case['mode'],case['state'],case['input'],case['motor']
        self.write(CORE,[VTABLE],'I')
        self.write(VTABLE+0x34,[0xf91270],'I')
        self.write(CORE+4,[c['core_mode']],'I')
        self.write(CORE+0xc,[c['requested']],'I')
        self.write(CORE+0x24,[s['gear']],'I')
        self.write(CORE+0x1b8,[CHASSIS],'I')
        self.write(CORE+0x1c0,[ENGINE],'I')
        self.write(CORE+0x638,[0,VMODES],'I')
        self.write(CORE+0x61c,[c['vehicle_state']],'I')
        self.write(CORE+0x2e4,[c['forward_speed'],0.,0.])
        self.write(CORE+0x328,[1.,0.,0.])
        self.write(CORE+0x160,c['bounds'][0]+c['bounds'][1])
        self.write(VMODES,[VMODE],'I')
        u.mem_write(VMODE+0x38,bytes([int(m['counter_rotation'])]))
        self.write(VMODE+0x3c,[m['pivot_speed_threshold']])
        self.write(VMODE+0x40,[m['reverse_speed_threshold']])
        self.write(VMODE+0x4c,[m['turning_radius_factor']])
        self.write(CHASSIS+0xb4,[CONTROLS,CONTROLS+56],'I')
        self.write(CHASSIS+0xc0,[0,CMODES],'I')
        self.write(CHASSIS+0x18,[c['ground_factor']])
        self.write(CMODES,[CMODE],'I')
        self.write(CMODE+0x60,[m['wheel_radius']])
        self.write(CMODE+0x88,[m['neutral_brake'],m['moving_pivot_brake'],m['brake_release_time']])
        self.write(MATERIAL+0x24,[c['ground_value']])
        for i,side in enumerate(s['sides']):
            self.write(CONTROLS+i*28,[side['ratio'],side['torque_limit'],side['brake']])
            u.mem_write(CONTROLS+i*28+12,bytes([int(side['brake_flag'])]))
        u.mem_write(CHASSIS+0x11c,bytes(map(int,s['brake_latched'])))
        self.write(CHASSIS+0x120,s['release_timers'])
        self.write(ENGINE+0x32c,[0,EMODES],'I')
        self.write(EMODES,[EMODE],'I')
        self.write(EMODE+4,[m['idle_target_speed'],10.])
        self.write(EMODE+0x1c,[m['idle_choker'],m['turning_choker'],m['moving_pivot_choker'],m['engine_ratio']])
        self.write(EMODE+0x30,[CURVEVT,POINTS,POINTS+16],'I')
        self.write(CURVEVT,[0xf78b50],'I')
        self.write(POINTS,[-1000.,1.,1000.,4.])
        u.mem_write(ENGINE+0x308,bytes([int(motor['enabled'])]))
        self.write(ENGINE+0x30c,[s['throttle'],motor['power_factor']])
        self.write(ENGINE+0x2fc,[motor['total_torque'],motor['losses']])
        self.write(ENGINE+0x114,[c['motor_speed']])
        # Decode signals with the original common producer; equal old/new
        # flags avoid introducing an unrelated motor restart into this audit.
        self.write(STACK,[SIGNALS[1],c['requested']],'I')
        u.reg_write(r.UC_X86_REG_ECX,CORE)
        u.reg_write(r.UC_X86_REG_ESP,STACK)
        u.emu_start(*SIGNALS,count=400)
        self.write(STACK,[END,int(c['idle_only'])],'I')
        u.reg_write(r.UC_X86_REG_ECX,CORE)
        u.reg_write(r.UC_X86_REG_ESP,STACK)
        u.emu_start(START,END,count=3000)
        if u.reg_read(r.UC_X86_REG_EIP)!=END:raise ValueError('control planner instruction budget exhausted')
        return dict(gear=self.words(CORE+0x24,1)[0],throttle=self.words(ENGINE+0x30c,1)[0],
            side_bits=[self.words(CONTROLS+i*28,3) for i in range(2)],
            brake_latched=list(u.mem_read(CHASSIS+0x11c,2)),release_timers=self.words(CHASSIS+0x120,2),
            disabled=bool(motor['enabled']) and not bool(u.mem_read(ENGINE+0x308,1)[0]))


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client',type=Path,required=True)
    p.add_argument('--output',type=Path,required=True)
    args=p.parse_args();inspect_client(args.client);native=NativeControl(args.client)
    rng=random.Random(1513);cases=[]
    for i in range(1024):
        mode=dict(engine_ratio=rng.uniform(.1,3),idle_target_speed=30.,idle_choker=.15,
            turning_choker=.75,moving_pivot_choker=.4,neutral_brake=3.,moving_pivot_brake=7.,
            brake_release_time=.5,counter_rotation=bool(i&1),pivot_speed_threshold=.5,reverse_speed_threshold=.25,
            turning_radius_factor=2.,wheel_radius=.4)
        if i%2:
            mode.update(turning_choker=rng.uniform(.1,1.1),moving_pivot_choker=rng.uniform(.1,1.),
                neutral_brake=rng.uniform(0.,5.),moving_pivot_brake=rng.uniform(0.,10.),
                turning_radius_factor=rng.uniform(.1,4.),wheel_radius=rng.uniform(.2,1.))
        state=dict(gear=i%4,throttle=.6,sides=[dict(ratio=1.,torque_limit=9.,brake=2.,
            brake_flag=(i%43==0 or (i%17==0 and j==i%2))) for j in range(2)],
            brake_latched=[bool(i&4),bool(i&8)],release_timers=[0. if i%3 else .2,0. if i%5 else .3])
        inp=dict(requested=i%16,core_mode=(i//16)%3,vehicle_state=[0,1,2,3][(i//19)%4] if i%19==0 else 0,
            idle_only=i%23==0,forward_speed=[-.5,0.,.5,2.,-3.][i//48%5],
            motor_speed=[20.,30.,31.,50.][i%4],bounds=[[-1.,-2.,-3.],[1.,2.,3.]],ground_factor=.7,ground_value=.9)
        if i%31==0:inp['bounds']=[[2.,0.,0.],[1.,1.,1.]]
        if i%37==0:inp['requested']=[16,32,255,0x80000000][i%4]
        if i%2:inp.update(ground_factor=rng.uniform(.1,2.),ground_value=rng.uniform(.1,2.))
        motor=dict(enabled=i%13!=0,power_factor=[0.,.001,1.][(i//41)%3] if i%41==0 else 1.,
            total_torque=rng.uniform(10,100),losses=rng.uniform(.1,3))
        c=dict(mode=mode,state=state,input=inp,motor=motor)
        cases.append(dict(input=c,result=native.evaluate(c)))
    args.output.write_text(json.dumps(dict(format='wot-drive-control-v1',cases=cases),indent=2))
    print('Captured %d native control plans'%len(cases))


if __name__=='__main__':main()
