#!/usr/bin/env python3
"""Audit #1513 motor/wheel coupling and actual two-contact axle admission.

Original read-only-image instructions execute in bounded x86 emulation with
private objects. Row preparation, cache binding, axle-count dispatch and cookie
calls are intercepted. No game process or allocator executes.
"""
import argparse
import json
from pathlib import Path
import random
import struct
from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

START, END = 0xf8de60, 0xf8e053
CORE, CHASSIS, MOTOR, WHEELS, CONTROLS, MODE, MODES, VTABLE, WORLD, HANDLES, OUTPUT = [
    HEAP + i for i in (0x200, 0x1000, 0x3000, 0x4000, 0x8000, 0x9000, 0xa000, 0xb000, 0xc000, 0xd000, 0xe000)]
STRIDE = 0x4b4


class NativeTransmission(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [(START, END), (0xf87e60, 0xf87e90)])
        import unicorn
        for address, expected in [(START, '558bec81ec80000000'),
                                  (0xf8dfe9, 'e8023bfeff'), (0xf87e60, '558bec69')]:
            if bytes(self.uc.mem_read(address, len(bytes.fromhex(expected)))) != bytes.fromhex(expected):
                raise ValueError('transmission anchor mismatch: %x' % address)
        self.rows = []
        self.axles = 0

        def hook(uc, address, size, _):
            if address in (0xf8dee4, 0xf8e039):
                uc.reg_write(self.reg.UC_X86_REG_EAX, self.axles)
                uc.reg_write(self.reg.UC_X86_REG_EIP, address + 2)
            elif address in (0xf8dfe9, 0xf8dff0):
                sp = uc.reg_read(self.reg.UC_X86_REG_ESP)
                pointer, error, unused = self.words(sp, 3)
                body_b = self.words(pointer + 0x34, 1)[0]
                wheel = (body_b - WHEELS - 0x1c) // STRIDE
                self.rows.append(dict(wheel=wheel,
                    coefficients=self.words(pointer, 12), bounds=self.words(pointer + 0x38, 2),
                    correction_kind=self.words(pointer + 0x44, 1)[0],
                    correction=self.words(pointer + 0x48, 2), cache=self.words(pointer + 0x50, 1)[0],
                    softness=self.words(pointer + 0x54, 1)[0], flags=self.words(pointer + 0x5c, 1)[0],
                    error=error, motor_body=self.words(pointer + 0x30, 1)[0] == MOTOR + 4))
                self.write(OUTPUT + 0x40, [len(self.rows) - 1], 'I')
                uc.reg_write(self.reg.UC_X86_REG_EAX, OUTPUT)
                self.skip(address, 12)
            elif address == 0xf8dffd:
                self.skip(address, 8)
            elif address == 0xf8e04a:
                self.skip(address, 0)
        self.uc.hook_add(unicorn.UC_HOOK_CODE, hook)

    def skip(self, address, count):
        self.uc.reg_write(self.reg.UC_X86_REG_ESP, self.uc.reg_read(self.reg.UC_X86_REG_ESP) + count)
        self.uc.reg_write(self.reg.UC_X86_REG_EIP, address + 5)

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))

    def words(self, address, count):
        return list(struct.unpack('<%dI' % count, self.uc.mem_read(address, count * 4)))

    def evaluate(self, case):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000))
        u.mem_write(STACK - 0x1000, bytes(0x2000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        u.reg_write(r.UC_X86_REG_ECX, CORE)
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        self.write(STACK, [END], 'I')
        self.write(CORE + 0x1ac, [WORLD], 'I')
        self.write(CORE + 0x1b8, [CHASSIS], 'I')
        self.write(CORE + 0x1c0, [MOTOR], 'I')
        self.write(CORE + 0x648, [HANDLES], 'I')
        self.write(CHASSIS, [VTABLE], 'I')
        self.write(CHASSIS + 0xa4, [WHEELS], 'I')
        self.write(CHASSIS + 0xb4, [CONTROLS], 'I')
        self.write(CHASSIS + 0xc0, [0, MODES], 'I')
        self.write(MODES, [MODE], 'I')
        u.mem_write(MODE + 0x99, bytes([int(case['require_both_contacts'])]))
        for i, control in enumerate(case['controls']):
            self.write(CONTROLS + i * 0x1c, [control['ratio'], control['torque_limit']])
        for i, wheel in enumerate(case['wheels']):
            base = WHEELS + i * STRIDE
            self.write(base + 0x15c, wheel['axis'])
            self.write(base + 0x348, [wheel['control']], 'I')
            u.mem_write(base + 0x3c8, bytes([int(wheel['contact'])]))
            self.write(HANDLES + i * 12, [wheel['cached_impulse']])
        self.axles = len(case['wheels']) // 2
        self.rows = []
        u.emu_start(START, END, count=3000)
        if u.reg_read(r.UC_X86_REG_EIP) != END:
            raise ValueError('transmission instruction budget exhausted')
        return self.rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    native = NativeTransmission(args.client)
    rng = random.Random(1513)
    cases = []
    for i in range(256):
        controls = [dict(ratio=[0., -0., 1., -2., rng.uniform(-5, 5)][(i + j) % 5],
                         torque_limit=[0., 3., 3.4028234663852886e38][(i + j) % 3]) for j in range(3)]
        wheels = [dict(control=j % 3, contact=bool((i >> (j % 4)) & 1),
                       axis=[rng.uniform(-1, 1) for _ in range(3)], cached_impulse=rng.uniform(-2, 2))
                  for j in range([0, 2, 10][i % 3])]
        case = dict(controls=controls, wheels=wheels, require_both_contacts=bool(i % 2))
        cases.append(dict(input=case, rows=native.evaluate(case)))
    args.output.write_text(json.dumps(dict(format='wot-transmission-v1', cases=cases), indent=2))
    print('Captured %d native transmission cases' % len(cases))


if __name__ == '__main__':
    main()
