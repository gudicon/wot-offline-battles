#!/usr/bin/env python3
"""Capture wheel COM, selected contact slope contributions and one shared row.

Original #1513 instructions run in bounded private emulation. Only surface-row
preparation is replaced with descriptor capture/private row storage; cache
binding and subsequent row-bound additions execute original instructions.
"""
import argparse
import json
from pathlib import Path
import random
import struct
from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

COM = (0xf82150, 0xf821f2)
TAIL = (0xf874f9, 0xf87649)
CHASSIS, CORE, FRAME, WHEELS = [HEAP + i * 0x1000 for i in range(4)]
MODE, MODES, WORLD, HANDLES, ROW, OUTPUT, HEADER, VEHICLE = [
    HEAP + i for i in (0x7000, 0x7800, 0x8000, 0x9000, 0xa000, 0xb000, 0xc000, 0xd000)]


class NativeSlope(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [COM, TAIL, (0xf969d0, 0xf969f8),
            (0xf78b30, 0xf78b4e), (0xf78ac0, 0xf78ad5), (0xf86bb0, 0xf86cd3)])
        import unicorn
        def hook(u, address, size, _):
            if address == 0xf86c6d:
                sp = u.reg_read(self.reg.UC_X86_REG_ESP)
                pointer, error, unused = self.words(sp, 3)
                self.descriptor = dict(axis=self.words(pointer, 3), anchor_a=self.words(pointer + 0x10, 3),
                    anchor_b=self.words(pointer + 0x20, 3), cache=self.words(pointer + 0x50, 1)[0],
                    kind=self.words(pointer + 0x44, 1)[0], error=error,
                    softness=self.words(pointer + 0x54, 1)[0], flags=self.words(pointer + 0x5c, 1)[0],
                    core=self.words(pointer + 0x30, 1)[0] == CORE, other=self.words(pointer + 0x34, 1)[0])
                self.creations += 1
                self.write(ROW + 0x60, self.values(pointer + 0x38, 2))
                self.write(HANDLES + 0x30, [HEADER, 0], 'I'); self.write(HEADER, [ROW], 'I')
                self.write(OUTPUT + 0x40, [0], 'I')
                u.reg_write(self.reg.UC_X86_REG_EAX, OUTPUT)
                u.reg_write(self.reg.UC_X86_REG_ESP, sp + 12)
                u.reg_write(self.reg.UC_X86_REG_EIP, address + 5)
            elif address == 0xf86cc8:
                # Security-cookie epilogue is outside the arithmetic contract.
                u.reg_write(self.reg.UC_X86_REG_EIP, address + 5)
        self.uc.hook_add(unicorn.UC_HOOK_CODE, hook)
        for address, expected in [(COM[0], '558bec83ec0c'), (TAIL[0], '80bfc803000000'),
                                  (0xf969d0, '558becf30f104104')]:
            if bytes(self.uc.mem_read(address, len(bytes.fromhex(expected)))) != bytes.fromhex(expected):
                raise ValueError('contact slope anchor mismatch: %x' % address)

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))
    def values(self, address, count):
        return list(struct.unpack('<%df' % count, self.uc.mem_read(address, count * 4)))
    def words(self, address, count):
        return list(struct.unpack('<%dI' % count, self.uc.mem_read(address, count * 4)))

    def evaluate(self, c):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000)); u.mem_write(STACK - 0x1000, bytes(0x2000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80); u.reg_write(r.UC_X86_REG_FPCW, 0x027f)
        self.write(CHASSIS + 4, [WORLD], 'I'); self.write(WORLD + 0xb8, [HANDLES], 'I')
        self.write(CHASSIS + 0x60, [VEHICLE], 'I')
        self.write(CHASSIS + 0x90, [CORE, FRAME], 'I')
        self.write(FRAME + 0x14, [c['core_up_y']]); self.write(FRAME + 0x20, c['forward'])
        self.write(VEHICLE + 0x2e4, c['velocity']); self.write(VEHICLE + 0x328, c['forward'])
        self.write(CHASSIS + 0xa4, [WHEELS, WHEELS + len(c['wheels']) * 0x4b4], 'I')
        self.write(CHASSIS + 0xc0, [0, MODES], 'I'); self.write(MODES, [MODE], 'I')
        self.write(CHASSIS + 0x13c, [c['row_cache']])
        self.write(CHASSIS + 0x140, [0xffffffff, WORLD], 'I')
        for i, params in enumerate(c['materials']): self.write(MODE + 0x16c + 12 * i, params)
        for i, wheel in enumerate(c['wheels']):
            address = WHEELS + i * 0x4b4
            self.write(address + 0x1c, [wheel['mass']]); self.write(address + 0x18c, wheel['center'])
            self.write(address + 0x15c, wheel['axis']); self.write(address + 0x3e4, wheel['normal'])
            self.write(address + 0x3f0, [wheel['material']], 'I')
            self.write(address + 0x430, [wheel['normal_cache']])
            self.write(address + 0x434, [0xffffffff, WORLD], 'I')
            u.mem_write(address + 0x3c8, bytes([int(wheel['contact'])]))
        u.reg_write(r.UC_X86_REG_ECX, CHASSIS); u.reg_write(r.UC_X86_REG_ESP, STACK)
        u.emu_start(*COM, count=300)
        if u.reg_read(r.UC_X86_REG_EIP) != COM[1]: raise ValueError('wheel COM budget exhausted')
        self.descriptor, self.creations = None, 0
        self.write(STACK - 0x1a8, [CHASSIS], 'I')
        for i in range(len(c['wheels'])):
            for reg, value in ((r.UC_X86_REG_ESI, CHASSIS), (r.UC_X86_REG_EDI, WHEELS + i * 0x4b4),
                               (r.UC_X86_REG_EBP, STACK), (r.UC_X86_REG_ESP, STACK - 0x300)):
                u.reg_write(reg, value)
            u.emu_start(*TAIL, count=400)
            if u.reg_read(r.UC_X86_REG_EIP) != TAIL[1]: raise ValueError('contact slope budget exhausted')
        return dict(center=self.words(CHASSIS + 0x98, 3), descriptor=self.descriptor,
                    creations=self.creations, bounds=self.words(ROW + 0x60, 2))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client', type=Path, required=True); p.add_argument('--output', type=Path, required=True)
    args = p.parse_args(); inspect_client(args.client)
    native, rng, cases = NativeSlope(args.client), random.Random(1513), []
    vec = lambda: [rng.uniform(-2, 2) for _ in range(3)]
    for i in range(384):
        c = dict(core_up_y=[.5, .8, 1.][i % 3], velocity=vec(), forward=vec(), row_cache=rng.uniform(-2, 2),
                 materials=[[rng.uniform(-.2, 2), .8, -.2], [1., 1., .1], [0., 2., -1.]], wheels=[])
        for j in range(1 + i % 10):
            c['wheels'].append(dict(mass=rng.uniform(.1, 5), center=vec(), axis=vec(), normal=vec(),
                material=j % 3, contact=(i+j) % 7 != 0, normal_cache=[-2., 0., 3.][(i+j) % 3]))
        if i < 24:
            c.update(core_up_y=.5, velocity=[0., 0., [-3., 0., 3.][i % 3]], forward=[0., 0., 1.],
                     materials=[[1., .8, .1]] * 3)
            for wheel in c['wheels']: wheel.update(axis=[1., 0., 0.], normal=[0., .8, -.6], contact=True)
        cases.append(dict(input=c, result=native.evaluate(c)))
    args.output.write_text(json.dumps(dict(format='wot-slope-resistance-v1', cases=cases), indent=2))
    print('Captured %d native contact-slope/COM cases' % len(cases))


if __name__ == '__main__': main()
