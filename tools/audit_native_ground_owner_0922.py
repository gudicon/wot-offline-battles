#!/usr/bin/env python3
"""Capture #1513 Chassis ground selection after explicit wheel acquisition.

Original counting, threshold helper, query admission, signed firmness clamp,
material-map selection, record copying and factor selection run in bounded
private emulation. Wheel acquisition/control and the two point queries are
explicit boundaries; no world traversal, allocation or game process runs.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

OWNER = (0xf81ff0, 0xf82148)
INITIAL_THRESHOLD = (0xf823b1, 0xf823bb)
CHASSIS, WHEELS, FRAME, MODE, MODES, RECORDS, CONTROLS, PROVIDER = [
    HEAP + offset for offset in (0, 0x1000, 0x5000, 0x6000, 0x6800, 0x7000, 0x8000, 0x9000)]


class NativeGroundOwner(NativeSolver):
    def __init__(self, client, scene_queries=False):
        self.scene_queries = scene_queries
        ranges = [OWNER, INITIAL_THRESHOLD, (0xf82aa0, 0xf82ab6),
                  (0xf96860, 0xf968ca), (0xf600d0, 0xf600eb)]
        if scene_queries:
            ranges.extend([(0xf81380, 0xf814cc), (0xf5f6e0, 0xf5f70f), (0xf5f740, 0xf5f76f)])
        super().__init__(client / 'WorldOfTanks.exe', ranges)
        import unicorn
        def hook(u, address, size, _):
            if address in (0xf8201b, 0xf82056):
                # Independently audited acquisition/control precede this owner.
                if address == 0xf82056:
                    u.reg_write(self.reg.UC_X86_REG_ESP, u.reg_read(self.reg.UC_X86_REG_ESP) + 8)
                u.reg_write(self.reg.UC_X86_REG_EIP, address + 5)
            elif address in (0xf820a2, 0xf820d0):
                kind = 'material' if address == 0xf820a2 else 'firmness'
                sp = u.reg_read(self.reg.UC_X86_REG_ESP)
                pointer, x, z = self.words(sp, 3)
                self.queries.append(dict(kind=kind, xz=[x, z]))
                if self.scene_queries:
                    return  # Execute actual SceneObstaclesCollider virtual method.
                self.write(pointer, [self.case[kind] & 0xffffffff], 'I')
                u.reg_write(self.reg.UC_X86_REG_EAX, int(self.case[kind + '_ok']))
                u.reg_write(self.reg.UC_X86_REG_ESP, sp + 12)
                u.reg_write(self.reg.UC_X86_REG_EIP, address + 2)
            elif self.scene_queries and address in (0xf5f6f9, 0xf5f759):
                # Skip the complete diagnostic construction/emission boundary.
                # Its argument pushes and local stack are discarded by the
                # original mov esp,ebp epilogue; the false return still executes.
                u.reg_write(self.reg.UC_X86_REG_EIP, address + 14)
        self.uc.hook_add(unicorn.UC_HOOK_CODE, hook)
        for address, expected in [(OWNER[0], '558bec83ec08'),
                                  (INITIAL_THRESHOLD[0], 'c7869c01000005000000'),
                                  (0xf82a31, '83be9c01000005'),
                                  (0x174dd28, 'a02af800')]:
            if bytes(self.uc.mem_read(address, len(bytes.fromhex(expected)))) != bytes.fromhex(expected):
                raise ValueError('ground owner anchor mismatch: %x' % address)

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))

    def words(self, address, count):
        return list(struct.unpack('<%dI' % count, self.uc.mem_read(address, count * 4)))

    def evaluate(self, c):
        u, r = self.uc, self.reg
        self.case, self.queries = c, []
        u.mem_write(HEAP, bytes(0x10000))
        u.mem_write(STACK - 0x1000, bytes(0x2000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        self.write(CHASSIS, [0x174dd08], 'I')
        self.write(CHASSIS + 8, [PROVIDER], 'I')
        self.write(PROVIDER, [0x174d088 if self.scene_queries else PROVIDER + 0x100], 'I')
        self.write(CHASSIS + 0xc, [c['initial']['category'], c['initial']['material_id']], 'I')
        self.write(CHASSIS + 0x14, [c['initial']['factor']])
        self.write(CHASSIS + 0x34, c['factors'])
        self.write(CHASSIS + 0x68, c['initial']['record'])
        self.write(CHASSIS + 0x94, [FRAME], 'I')
        self.write(FRAME + 0x30, c['position'])
        self.write(CHASSIS + 0xa4, [WHEELS, WHEELS + len(c['classes']) * 0x4b4], 'I')
        self.write(CHASSIS + 0xb4, [CONTROLS], 'I')
        for i, kind in enumerate(c['classes']):
            self.write(WHEELS + i * 0x4b4 + 0x348, [i % 2], 'I')
            self.write(WHEELS + i * 0x4b4 + 0x3f0, [kind], 'I')
            u.mem_write(WHEELS + i * 0x4b4 + 0x3c8, bytes([int(c['active'][i])]))
        self.write(CHASSIS + 0xc0, [0, MODES], 'I')
        self.write(MODES, [MODE], 'I')
        self.write(MODE + 0x54, [RECORDS, RECORDS + len(c['grounds']) * 120], 'I')
        for i, group in enumerate(c['grounds']):
            for j, name in enumerate(('soft', 'medium', 'firm')):
                self.write(RECORDS + 120 * i + 40 * j, group[name])
        mapping = [-1] * 256
        for i, group in enumerate(c['mapping_groups']):
            for identity in group:
                mapping[identity] = i
        self.write(0x21316f8, mapping, 'i')
        u.reg_write(r.UC_X86_REG_ESI, MODE)
        u.emu_start(*INITIAL_THRESHOLD, count=1)
        u.reg_write(r.UC_X86_REG_ECX, CHASSIS)
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        u.emu_start(*OWNER, count=1200)
        if u.reg_read(r.UC_X86_REG_EIP) != OWNER[1]:
            raise ValueError('ground owner instruction budget exhausted')
        return dict(category=self.words(CHASSIS + 0xc, 1)[0],
                    material_id=self.words(CHASSIS + 0x10, 1)[0],
                    factor=self.words(CHASSIS + 0x14, 1)[0],
                    record=self.words(CHASSIS + 0x68, 10), queries=self.queries)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args()
    inspect_client(args.client)
    native, rng, cases = NativeGroundOwner(args.client), random.Random(1513), []
    for i in range(384):
        count = i % 11
        classes = [1] * count + [i % 3 * 2] * (10 - count)
        rng.shuffle(classes)
        n = 1 + i % 3
        mapping = [[] for _ in range(n)]
        for j, identity in enumerate((105, 42, 255)):
            mapping[(i + j) % n].append(identity)
        c = dict(classes=classes, active=[(i + j) % 3 != 0 for j in range(10)],
            material=[0, 42, 105, 255, 256, 0xffffffff][i % 6],
            firmness=[-2147483648, -100, 0, 1, 2, 3, 4, 2147483647][i % 8],
            material_ok=(i // 11) % 3 != 0, firmness_ok=(i // 33) % 3 != 0,
            factors=[rng.uniform(-2, 2) for _ in range(3)],
            position=[rng.uniform(-500, 500) for _ in range(3)], mapping_groups=mapping,
            grounds=[{name: [rng.uniform(-2, 3) for _ in range(10)]
                      for name in ('soft', 'medium', 'firm')} for _ in range(n)],
            initial=dict(category=2, material_id=47, factor=-.25,
                         record=[rng.uniform(-3, 3) for _ in range(10)]))
        cases.append(dict(input=c, result=native.evaluate(c)))
    args.output.write_text(json.dumps(dict(format='wot-ground-owner-v1', cases=cases), indent=2))
    print('Captured %d native shared-ground owner cases' % len(cases))


if __name__ == '__main__':
    main()
