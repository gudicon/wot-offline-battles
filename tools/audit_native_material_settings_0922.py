#!/usr/bin/env python3
"""Capture #1513 ground placement/selection and slope-grip construction/use.

Only vector append is replaced with private preallocated storage. Original
constructors, material-ID mapper, selector and both contact-curve consumers run
in bounded emulation. Python dictionary extraction/allocation is outside scope.
The explicit material map is seeded in the private image, not the live client.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

CTOR = (0xf788b0, 0xf789a9)
INSTALL = (0xf968d0, 0xf96972)
SELECT = (0xf96860, 0xf968ca)
USE = (0xf8000d, 0xf800ba)
TABLE, RECORDS, INPUT, CHASSIS, MODES, MODE, WHEEL, POINTS = [
    HEAP + i * 0x1000 for i in range(8)]


class NativeMaterials(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [CTOR, INSTALL, SELECT, USE,
            (0xf78aa0, 0xf78ab3), (0xf78b50, 0xf78bdf), (0xf600d0, 0xf600eb)])
        import unicorn
        def hook(u, address, size, _):
            if address in (0xf7891b, 0xf78982):
                sp = u.reg_read(self.reg.UC_X86_REG_ESP)
                vector = u.reg_read(self.reg.UC_X86_REG_ECX)
                source = self.words(sp, 1)[0]
                end = self.words(vector + 4, 1)[0]
                if end >= self.words(vector, 1)[0] + 16:
                    raise ValueError('curve append escaped private capacity')
                u.mem_write(end, bytes(u.mem_read(source, 8)))
                self.write(vector + 4, [end + 8], 'I')
                u.reg_write(self.reg.UC_X86_REG_ESP, sp + 4)
                u.reg_write(self.reg.UC_X86_REG_EIP, address + 5)
        self.uc.hook_add(unicorn.UC_HOOK_CODE, hook)
        for address, expected in [(CTOR[0], '558bec83ec08'),
                                  (SELECT[0], '558bec5657'),
                                  (INSTALL[0], '558bec535657'),
                                  (USE[0], '8b4718')]:
            if bytes(self.uc.mem_read(address, len(bytes.fromhex(expected)))) != bytes.fromhex(expected):
                raise ValueError('material anchor mismatch: %x' % address)

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))

    def words(self, address, count):
        return list(struct.unpack('<%dI' % count, self.uc.mem_read(address, count * 4)))

    def call(self, interval, owner, arguments):
        self.write(STACK, [USE[1], *arguments], 'I')
        self.uc.reg_write(self.reg.UC_X86_REG_ECX, owner)
        self.uc.reg_write(self.reg.UC_X86_REG_ESP, STACK)
        self.uc.emu_start(interval[0], USE[1], count=500)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != USE[1]:
            raise ValueError('material call instruction budget exhausted')

    def evaluate(self, c):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000))
        u.mem_write(STACK - 0x1000, bytes(0x2000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        u.reg_write(r.UC_X86_REG_FPCW, 0x027f)
        groups = c['groups']
        self.write(TABLE, [RECORDS, RECORDS + 120 * len(groups)], 'I')
        for i, group in enumerate(groups):
            for j, name in enumerate(('firm', 'medium', 'soft')):
                self.write(INPUT + 40 * j, group[name])
            self.call(INSTALL, TABLE, [i, INPUT, INPUT + 40, INPUT + 80])
            if u.reg_read(r.UC_X86_REG_EAX) & 255 != 1:
                raise ValueError('valid ground group rejected')
        # The original mapper is executed; its explicit runtime state is private.
        mapping = [-1] * 256
        if c['material_id'] < 256:
            mapping[c['material_id']] = c['mapped']
        self.write(0x21316f8, mapping, 'i')
        self.call(SELECT, TABLE, [c['material_id'], c['category']])
        ground = self.words(u.reg_read(r.UC_X86_REG_EAX), 10)
        self.write(CHASSIS + 0xc0, [0, MODES], 'I')
        self.write(MODES, [MODE], 'I')
        self.write(WHEEL + 0x18, [CHASSIS], 'I')
        counts = []
        for j, values in enumerate(c['profiles']):
            owner = MODE + 0xac + 48 * c['kind'] + 24 * j
            self.write(owner, [0x174a728, POINTS + 32*j], 'I')
            self.write(INPUT, values)
            self.write(STACK, [USE[1], INPUT], 'I')
            u.reg_write(r.UC_X86_REG_ECX, owner)
            u.reg_write(r.UC_X86_REG_ESP, STACK)
            u.emu_start(*CTOR, count=300)
            if u.reg_read(r.UC_X86_REG_EIP) != CTOR[1]:
                raise ValueError('curve constructor instruction budget exhausted')
            counts.append((self.words(owner + 8, 1)[0] - self.words(owner + 4, 1)[0]) // 8)
        self.write(STACK - 0x30, [c['kind']], 'I')
        self.write(STACK - 0xc, [c['normal_y']])
        for reg, value in ((r.UC_X86_REG_EDI, WHEEL), (r.UC_X86_REG_EBP, STACK),
                           (r.UC_X86_REG_ESP, STACK - 0x300)):
            u.reg_write(reg, value)
        u.emu_start(*USE, count=500)
        if u.reg_read(r.UC_X86_REG_EIP) != USE[1]:
            raise ValueError('curve consumer instruction budget exhausted')
        return dict(ground=ground, counts=counts,
                    scales=[self.words(WHEEL + offset, 1)[0] for offset in (0x3b0, 0x3ac)])


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args()
    inspect_client(args.client)
    native, rng, cases = NativeMaterials(args.client), random.Random(1513), []
    profiles = [[1., 1., 0., .2], [0., .3, 1., .8], [.5, .7, .5, .7],
                [.5001, .7001, .5, .7], [.501, .7, .5, .7], [1., -.2, -1., 2.],
                [.0001, 0., 0., 0.], [.00005, 0., 0., 0.]]
    for i in range(384):
        curves = [profiles[i % len(profiles)], profiles[(i // 6) % len(profiles)]]
        if i >= 144:
            curves = [[rng.uniform(-1, 1) for _ in range(4)] for _ in range(2)]
        c = dict(groups=[{name: [rng.uniform(-2, 3) for _ in range(10)]
                          for name in ('firm', 'medium', 'soft')} for _ in range(1 + i % 3)],
                 material_id=[0, 255, 256, 0xffffffff][i % 4], mapped=[-1, 0, 1, 2, 3][i % 5],
                 category=[0, 1, 2, 3, 4, 0xffffffff][i % 6], kind=1 + i % 3,
                 profiles=curves, normal_y=[-.5, 0., .5, .5001, .501, 1.][(i // 6) % 6])
        cases.append(dict(input=c, result=native.evaluate(c)))
    for count in range(1, 4):
        for mapped in (-1, 0, 1, 2, 3):
            for category in (0, 1, 2, 3, 4, 0xffffffff):
                for material_id in (0, 255, 256, 0xffffffff):
                    c = dict(groups=[{name: [float(100*j + 10*k + n) for n in range(10)]
                                      for k, name in enumerate(('firm', 'medium', 'soft'))}
                                     for j in range(count)], mapped=mapped, category=category,
                             material_id=material_id, kind=count, profiles=profiles[:2], normal_y=.25)
                    cases.append(dict(input=c, result=native.evaluate(c)))
    args.output.write_text(json.dumps(dict(format='wot-material-settings-v1', cases=cases), indent=2))
    print('Captured %d native ground/profile cases' % len(cases))


if __name__ == '__main__':
    main()
