#!/usr/bin/env python3
"""Capture original Gimlet admission and descriptors before registration.

Virtual idle and the selected material pointer are explicit inputs. The native
predicate, material field load and all descriptor arithmetic execute in fenced
read-only-image emulation. No allocators, callbacks or game process run.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_helper_rows_0922 import HelperRows
from audit_native_solver_0922 import HEAP, STACK
from inspect_client import inspect_client

ROW = (0xf974c4, 0xf97779)


class GimletRow(HelperRows):
    def __init__(self, client):
        import pefile
        pe = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in {ROW[0]: '8b7708', 0x9e7430: 'd94124c3'}.items():
            if pe.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('Gimlet row anchor mismatch: %x' % address)
        super().__init__(client, [ROW, (0xf97970, 0xf9799d), (0x9e7430, 0x9e7434)])
        import unicorn

        def supplied(uc, address, size, unused):
            if address == 0xf9750b:
                uc.reg_write(self.reg.UC_X86_REG_EAX, self.idle)
                uc.reg_write(self.reg.UC_X86_REG_EIP, 0xf9750d)
            elif address == 0xf9770b:
                uc.reg_write(self.reg.UC_X86_REG_EAX, HEAP + 0xa000)
                uc.reg_write(self.reg.UC_X86_REG_EIP, 0xf97710)
            elif address == 0xf97774:
                uc.emu_stop()
        self.uc.hook_add(unicorn.UC_HOOK_CODE, supplied)

    def capture(self, case):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x180)
        helper, vehicle, engine, chassis, modes, mode, cmodes, cmode, world = [
            HEAP + x for x in [0x1000, 0x2000, 0x3000, 0x4000,
                              0x5000, 0x6000, 0x7000, 0x8000, 0xb000]]
        self.words(helper + 4, [world, vehicle])
        self.floats(helper + 0xc, [case['push_when_moving'], case['push_on_spot']])
        self.floats(helper + 0x4c, [case['cache']])
        self.words(vehicle, [HEAP + 0x9000, case['core_mode']])
        self.words(vehicle + 0x1c0, [engine])
        self.words(vehicle + 0x1b8, [chassis])
        u.mem_write(engine + 0x308, bytes([case['motor_enabled']]))
        for offset, value in [(0x1c, case['requested'] & 2 != 0),
                              (0x15, case['requested'] & 8 != 0),
                              (0x16, case['requested'] & 0xc != 0),
                              (0x1d, case['requested'] & 3 != 0),
                              (0x730, case['vehicle_flag_730'])]:
            u.mem_write(vehicle + offset, bytes([value]))
        self.floats(vehicle + 0x318, case['up'])
        self.words(chassis + 0xb4, [HEAP + 0xc000, HEAP + 0xc038])
        u.mem_write(HEAP + 0xc00c, bytes([case['any_brake']]))
        self.words(chassis + 0xc0, [0, cmodes])
        self.words(cmodes, [cmode])
        self.words(vehicle + 0x638, [0, modes])
        self.words(modes, [mode])
        self.floats(mode + 4, [case['full_mass']])
        self.floats(world + 0x20, [case['dt']])
        u.mem_write(chassis + 0x111, bytes([case['chassis_flag_111']]))
        self.floats(chassis + 0x118, [case['chassis_yaw']])
        self.floats(cmode + 0x1bc, [0., case['stiffness'], case['damping'],
                                  case['restitution'], case['engagement_threshold'],
                                  case['direct_threshold']])
        self.words(chassis + 0xc, [1])
        self.floats(chassis + 0x1c, [case['category_factor']])
        self.floats(HEAP + 0xa024, [case['rotation_factor']])
        self.idle = case['idle_predicate']
        u.reg_write(r.UC_X86_REG_EDI, helper)
        u.emu_start(ROW[0], 0xf97791, count=2000)
        end = u.reg_read(r.UC_X86_REG_EIP)
        if end == 0xf97791:
            return None
        if end != 0xf97774:
            raise ValueError('Gimlet row escaped: %x' % end)
        return dict(coefficient_bits=list(struct.unpack('<6I', u.mem_read(STACK - 0x64, 24))),
                    factor_bits=struct.unpack('<I', u.mem_read(STACK - 0x1c, 4))[0],
                    softness_bits=struct.unpack('<I', u.mem_read(STACK - 0x10, 4))[0],
                    error_bits=struct.unpack('<I', u.mem_read(STACK - 0x24, 4))[0],
                    cache_bits=struct.unpack('<I', u.mem_read(STACK - 0x14, 4))[0])


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('--client', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    inspect_client(args.client)
    native = GimletRow(args.client)
    rng = random.Random(1513)
    cases = []
    for index in range(384):
        case = dict(core_mode=index % 3, requested=rng.randrange(16),
                    motor_enabled=index % 7 != 0, any_brake=index % 11 == 0,
                    idle_predicate=index % 13 == 0,
                    chassis_flag_111=index % 4 != 0, vehicle_flag_730=index % 9 == 0,
                    chassis_yaw=[0., .01, -.01, .1, -.1, .5][index % 6],
                    engagement_threshold=.2, direct_threshold=.05,
                    stiffness=rng.uniform(1, 100), damping=rng.uniform(1, 10),
                    restitution=rng.uniform(.1, 1), full_mass=rng.uniform(1, 100),
                    push_when_moving=rng.uniform(-5, 5), push_on_spot=rng.uniform(-5, 5),
                    category_factor=rng.uniform(-2, 2), rotation_factor=rng.uniform(-2, 2),
                    up=[rng.uniform(-1, 1) for _ in range(3)],
                    dt=[.0001, .01, .02, .1][index % 4], cache=rng.uniform(-5, 5))
        cases.append(dict(input=case, row=native.capture(case)))
    args.output.write_text(json.dumps(dict(format='wot-gimlet-row-v1', cases=cases), indent=2), encoding='utf-8')
    print('Captured %d original Gimlet row cases' % len(cases))


if __name__ == '__main__':
    main()
