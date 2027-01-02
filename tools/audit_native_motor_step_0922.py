#!/usr/bin/env python3
"""Audit accepted motor-body motion and the original post-step engine tail."""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_frame_0922 import NativeFrame
from audit_native_lifecycle_0922 import NativeLifecycle, BODY, STEP, CLEAR, SAVE, REWIND
from audit_native_solver_0922 import HEAP, STACK
from audit_d3dx_math_0922 import Oracle
from inspect_client import inspect_client

ENGINE = BODY - 4
TAIL = (0xf7f083, 0xf7f1b0)
HANDLE = (0xf78b30,0xf78b50)
MODE, MODES = HEAP + 0x6000, HEAP + 0x7000


class NativeMotorStep(NativeLifecycle):
    def __init__(self, client, oracle):
        NativeFrame.__init__(self, client / 'WorldOfTanks.exe', oracle,
            [STEP,CLEAR,SAVE,REWIND,TAIL,HANDLE], {0x11c3c06:0})

    def evaluate(self, case):
        self.seed(case['initial'])
        self.values(BODY + 0xc8,case['buffers'])
        self.call(STEP,struct.unpack('<I',struct.pack('<f',case['dt']))[0])
        if self.uc.reg_read(self.reg.UC_X86_REG_EAX) & 255 != 1:
            raise ValueError('motor scenario requires accepted body integration')
        self.tensor()
        self.values(ENGINE + 0x2f0,[case['initial']['angular_velocity'][0],case['previous_speed'],case['dt']])
        self.word(ENGINE + 0x32c,0)
        self.word(ENGINE + 0x330,MODES)
        self.word(MODES,MODE)
        self.values(MODE + 8,[case['idle_speed']])
        self.values(MODE + 0x18,[case['inertia']])
        self.values(ENGINE + 0x320,[case['brake_cache']])
        self.word(ENGINE + 0x324,0xffffffff)
        self.values(STACK - 4,[case['dt']])
        for register,value in [(self.reg.UC_X86_REG_EBP,STACK),
                               (self.reg.UC_X86_REG_ESP,STACK - 0x100),
                               (self.reg.UC_X86_REG_EDI,ENGINE),
                               (self.reg.UC_X86_REG_EBX,ENGINE + 0x2f0)]:
            self.uc.reg_write(register,value)
        self.run(TAIL)
        result = self.result()
        result['motor_bits'] = list(struct.unpack('<3I',self.uc.mem_read(ENGINE + 0x2f0,12)))
        result['compensation_bits'] = struct.unpack('<I',self.uc.mem_read(ENGINE + 0x304,4))[0]
        return result


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client',type=Path,required=True)
    parser.add_argument('--helper',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args()
    inspect_client(args.client)
    rng=random.Random(1513)
    cases=[]
    identity=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]
    with Oracle(args.helper) as oracle:
        native=NativeMotorStep(args.client,oracle)
        for i in range(128):
            case=dict(initial=dict(basis=identity,center=[0.]*3,local_inverse_inertia=identity,
                inverse_mass=1.,linear_velocity=[0.]*3,
                angular_velocity=[rng.uniform(5,30),0.,0.],normalization_count=100,
                record_history=True),buffers=[0.]*18,dt=rng.uniform(.001,.02),
                inertia=rng.uniform(.1,2),idle_speed=10.,brake_cache=0. if i%2 else rng.uniform(-1,1),
                previous_speed=rng.uniform(5,30))
            case['buffers'][3]=rng.uniform(-100,100)
            cases.append(dict(input=case,**native.evaluate(case)))
    args.output.write_text(json.dumps(dict(format='wot-native-motor-step-v1',cases=cases),allow_nan=False))
    print('Captured %d accepted motor-body steps and compensation tails'%len(cases))


if __name__=='__main__':main()
