#!/usr/bin/env python3
"""Audit original #1513 motor curve publication and torque application.

All native instructions are fenced and the game image is read-only. Private
mode/curve/motor objects replace allocation. D3DX runs only in an owned helper.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from audit_d3dx_math_0922 import Oracle, floats
from inspect_client import inspect_client

REFRESH = (0xf7ec00, 0xf7ecc6)
APPLY = (0xf7e940, 0xf7ea42)
POINT = (0xf78b50, 0xf78bdf)
RATIO = (0xf56ea0, 0xf56ead)
MINIMUM = (0xf7e6e0, 0xf7e7cc)
LIMIT = (0xf7e7e0, 0xf7e93c)
ENGINE, MODE, MODES, POINTS = [HEAP + value for value in (0, 0x1000, 0x2000, 0x3000)]


class NativeMotor(NativeSolver):
    def __init__(self, client, oracle):
        import pefile
        import unicorn
        super().__init__(client / 'WorldOfTanks.exe', [REFRESH, APPLY, POINT, RATIO, MINIMUM, LIMIT])
        self.oracle = oracle
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in [(REFRESH[0], '558bec5156'),
                                  (APPLY[0], '558bec83ec1c'),
                                  (RATIO[0], '558becd94104'),
                                  (POINT[0], '558bec568bf1')]:
            if image.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('motor anchor mismatch: %x' % address)
        self.minimum = struct.unpack('<f', image.get_data(0x174d678 - 0x400000, 4))[0]
        self.disabled = list(struct.unpack('<3f', self.uc.mem_read(0x21538b4, 12)))

        def transform(uc, address, size, context):
            if address == 0xf7e92d:
                uc.emu_stop()
                return
            if address not in (0xf7e9b8, 0xf7ea06):
                return
            sp = uc.reg_read(self.reg.UC_X86_REG_ESP)
            output, vector, matrix = self.words(sp, 3)
            data = self.values(vector, 3) + self.values(matrix, 16)
            self.write(output, oracle.call(0, data), 'I')
            uc.reg_write(self.reg.UC_X86_REG_ESP, sp + 12)
            uc.reg_write(self.reg.UC_X86_REG_EAX, output)
            uc.reg_write(self.reg.UC_X86_REG_EIP, address + 5)
        self.uc.hook_add(unicorn.UC_HOOK_CODE, transform)

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))

    def words(self, address, count):
        return list(struct.unpack('<%dI' % count, self.uc.mem_read(address, count * 4)))

    def values(self, address, count):
        return list(struct.unpack('<%df' % count, self.uc.mem_read(address, count * 4)))

    def execute(self, interval, argument):
        self.write(STACK, [0, int(argument)], 'I')
        self.uc.reg_write(self.reg.UC_X86_REG_ESP, STACK)
        self.uc.reg_write(self.reg.UC_X86_REG_ECX, ENGINE)
        self.uc.emu_start(*interval, count=2000)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != interval[1]:
            raise ValueError('motor instruction budget exhausted')

    def evaluate(self, case):
        self.uc.mem_write(HEAP, bytes(0x6000))
        self.uc.reg_write(self.reg.UC_X86_REG_MXCSR, 0x1f80)
        self.uc.reg_write(self.reg.UC_X86_REG_FPCW, 0x027f)
        self.write(ENGINE + 0x32c, [0, MODES], 'I')
        self.write(MODES, [MODE], 'I')
        self.write(MODE + 8, [case['idle_speed']])
        points = case['points']
        self.write(MODE + 0x30, [0x174a728, POINTS, POINTS + len(points) * 8], 'I')
        self.write(POINTS, [v for point in points for v in point])
        self.write(MODE + 0x48, [0x174a950], 'I')
        self.write(MODE + 0x4c, [case['power']])
        self.write(ENGINE + 0x114, [case['speed']])
        self.write(ENGINE + 0x310, [case['power_factor']])
        self.execute(REFRESH, case['include_idle'])
        cache = self.words(ENGINE + 0x2fc, 2)
        self.uc.mem_write(ENGINE + 0x308, bytes([case['enabled']]))
        self.write(ENGINE + 0x30c, [case['throttle']])
        self.write(ENGINE + 0x304, [case['compensation']])
        for index, row in enumerate(case['basis']):
            self.write(ENGINE + 0x144 + index * 16, row)
        self.write(ENGINE + 0xd8, case['initial_torque'])
        self.execute(APPLY, case['include_compensation'])
        # APPLY ends immediately before its final z-store, so include XMM0.
        torque = self.words(ENGINE + 0xd8, 2)
        torque.append(self.uc.reg_read(self.reg.UC_X86_REG_XMM0) & 0xffffffff)
        result = dict(cache_bits=cache, torque_bits=torque)
        self.write(MODE, [case['minimum_speed']])
        self.write(ENGINE, [HEAP + 0x4000], 'I')
        self.write(HEAP + 0x4020, [case['dt']])
        self.execute(MINIMUM, 0)
        result['minimum_row'] = self.descriptor()
        self.write(ENGINE + (0x320 if case['hard_limit'] else 0x314), [case['limit_cache']])
        self.write(STACK, [0], 'I')
        self.write(STACK + 4, [case['limit_target']])
        self.write(STACK + 8, [int(case['hard_limit'])], 'I')
        self.write(STACK + 12, [case['extra_torque']])
        self.uc.reg_write(self.reg.UC_X86_REG_ESP, STACK)
        self.uc.reg_write(self.reg.UC_X86_REG_ECX, ENGINE)
        self.uc.emu_start(LIMIT[0], 0xf7e91c, count=2000)
        stop = self.uc.reg_read(self.reg.UC_X86_REG_EIP)
        if stop not in (0xf7e91c,0xf7e92d):
            raise ValueError('motor limiter budget exhausted')
        result['limit_row'] = self.descriptor() if stop == 0xf7e91c else None
        return result

    def descriptor(self):
        sp = self.uc.reg_read(self.reg.UC_X86_REG_ESP)
        descriptor = self.words(sp,1)[0]
        if self.words(descriptor + 0x30,1) != [ENGINE + 4]:
            raise ValueError('unexpected motor limiter body')
        return dict(coefficients_bits=self.words(descriptor,6),
                    limits_bits=self.words(descriptor + 0x38,2),
                    correction=self.words(descriptor + 0x44,3),
                    cache_softness_bits=self.words(descriptor + 0x50,2),
                    error_bits=self.words(sp + 4,1)[0])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--helper', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    rng = random.Random(1513)
    cases = []
    with Oracle(args.helper) as oracle:
        native = NativeMotor(args.client, oracle)
        for index in range(256):
            rotation = oracle.call(2, [rng.uniform(-1, 1) for _ in range(3)] + [rng.uniform(-3,3)])
            matrix = floats(oracle.call(3, floats(rotation)))
            case = dict(power=rng.uniform(.1,1000), idle_speed=rng.uniform(1,100),
                speed=rng.uniform(-5,500), power_factor=rng.uniform(0,2),
                points=[[0.,.1],[100.,.5],[200.,1.]], include_idle=index % 2 == 0,
                enabled=index % 8 != 0, throttle=rng.uniform(-1,2),
                compensation=rng.uniform(-2,2), include_compensation=index % 3 == 0,
                minimum_speed=rng.uniform(1,10),dt=rng.uniform(.005,.05),
                limit_target=rng.uniform(10,300),hard_limit=index % 2 == 0,
                limit_cache=rng.uniform(-1,0),extra_torque=rng.uniform(0,1),
                initial_torque=[rng.uniform(-2,2) for _ in range(3)],
                basis=[matrix[i*4:i*4+3] for i in range(3)])
            cases.append(dict(input=case, **native.evaluate(case)))
        minimum, disabled = native.minimum, native.disabled
    args.output.write_text(json.dumps(dict(format='wot-native-motor-v1',
        curve_speed_minimum=minimum, disabled_torque=disabled, cases=cases), allow_nan=False))
    print('Captured %d native motor cache/torque cases' % len(cases))


if __name__ == '__main__':
    main()
