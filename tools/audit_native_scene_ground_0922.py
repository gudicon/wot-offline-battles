#!/usr/bin/env python3
"""Audit compiled-scene ground query failure and Chassis creation state.

Executes original #1513 constructor, both SceneObstaclesCollider point methods,
and composed Chassis ground ownership. Only diagnostic emission and previously
audited wheel acquisition/control are replaced. No game/world/allocator runs.
Static anchors also trace the compiled-scene provider into Tank/Chassis.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_ground_owner_0922 import NativeGroundOwner, CHASSIS, PROVIDER
from audit_native_solver_0922 import HEAP, STACK
from inspect_client import inspect_client

CONSTRUCTOR = (0xf81380, 0xf814cc)
POINTS = {'material': (0xf5f740, 0xf5f76c), 'firmness': (0xf5f6e0, 0xf5f70c)}


class NativeSceneGround(NativeGroundOwner):
    def __init__(self, client):
        super().__init__(client, scene_queries=True)
        # Creation -> stored WG provider -> Tank argument -> Vehicle field ->
        # Chassis field -> actual virtual point-query entries.
        anchors = [(0xf6479d, 'c70688d07401'), (0xf48a77, '8986d4070000'),
            (0xf4fe8d, 'ffb7d4070000'), (0xf8abe9, '8987b0010000'),
            (0xf90345, '8b8bb80100008b83b0010000894108'),
            (0x174d0a0, '40f7f500e0f6f500'), (CONSTRUCTOR[0], '558bec51894dfc'),
            (0xf5f749, '6850c47401'), (0xf5f6e9, '688cc47401')]
        for address, expected in anchors:
            if bytes(self.uc.mem_read(address, len(bytes.fromhex(expected)))) != bytes.fromhex(expected):
                raise ValueError('scene provider/constructor anchor mismatch: %x' % address)
        for address, target in [(0xf48a72, 0xf64730), (0xf4fe95, 0xf8a8e0),
                                (0xf8a910, 0xf8ab40), (0xf90144, 0xf86a50)]:
            opcode, relative = struct.unpack('<Bi', self.uc.mem_read(address, 5))
            if opcode != 0xe8 or address + 5 + relative != target:
                raise ValueError('scene provider forwarding call changed: %x' % address)
        for address, message in [(0x174c450, b'SceneObstaclesCollider::getTerrainMatKind: UNIMPLEMENTED\n\0'),
                                 (0x174c48c, b'SceneObstaclesCollider::getGroundType: UNIMPLEMENTED\n\0')]:
            if bytes(self.uc.mem_read(address, len(message))) != message:
                raise ValueError('scene query diagnostic mismatch')

    def initial(self):
        self.uc.mem_write(HEAP, bytes(0x10000))
        self.write(STACK, [0, HEAP + 0xa000, HEAP + 0xb000], 'I')
        self.uc.reg_write(self.reg.UC_X86_REG_ECX, CHASSIS)
        self.uc.reg_write(self.reg.UC_X86_REG_ESP, STACK)
        self.uc.emu_start(*CONSTRUCTOR, count=150)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != CONSTRUCTOR[1]:
            raise ValueError('constructor instruction budget exhausted')
        return dict(category=self.words(CHASSIS + 0xc, 1)[0],
                    material_id=self.words(CHASSIS + 0x10, 1)[0],
                    factor=self.words(CHASSIS + 0x14, 1)[0], record=self.words(CHASSIS + 0x68, 10))

    def point(self, kind, coordinates, sentinel):
        output = HEAP + 0xf000
        self.write(output, [sentinel], 'I')
        self.write(STACK, [0, output, *coordinates], 'I')
        self.uc.reg_write(self.reg.UC_X86_REG_ECX, PROVIDER)
        self.uc.reg_write(self.reg.UC_X86_REG_ESP, STACK)
        self.uc.emu_start(*POINTS[kind], count=60)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != POINTS[kind][1]:
            raise ValueError('scene point-query instruction budget exhausted')
        return dict(success=bool(self.uc.reg_read(self.reg.UC_X86_REG_EAX) & 255),
                    output=self.words(output, 1)[0])


def floats(words):
    return list(struct.unpack('<%df' % len(words), struct.pack('<%dI' % len(words), *words)))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args()
    inspect_client(args.client)
    native, rng = NativeSceneGround(args.client), random.Random(1513)
    initial = native.initial()
    points, cases = [], []
    for i in range(128):
        kind = ('material', 'firmness')[i % 2]
        coordinates = [rng.getrandbits(32) for _ in range(2)]
        if i < 16:
            coordinates[0] = [0, 0x80000000, 0x7fc00000, 0x7f800000][i % 4]
        sentinel = rng.getrandbits(32)
        points.append(dict(kind=kind, coordinates=coordinates, sentinel=sentinel,
                           result=native.point(kind, coordinates, sentinel)))
    for i in range(256):
        n = 1 + i % 3
        mapping = [[] for _ in range(n)]
        mapping[i % n].append(105)
        state = dict(category=initial['category'], material_id=initial['material_id'],
                     factor=floats([initial['factor']])[0], record=floats(initial['record']))
        if i % 2:
            state = dict(category=3, material_id=42, factor=-.25,
                         record=[rng.uniform(-3, 3) for _ in range(10)])
        c = dict(classes=[1] * (i % 11) + [2] * (10 - i % 11),
                 active=[(i + j) % 3 != 0 for j in range(10)],
                 material=42, firmness=2, material_ok=True, firmness_ok=True,
                 position=[rng.uniform(-500, 500) for _ in range(3)],
                 factors=[rng.uniform(-2, 2) for _ in range(3)], mapping_groups=mapping,
                 grounds=[{name: [rng.uniform(-2, 3) for _ in range(10)]
                           for name in ('soft', 'medium', 'firm')} for _ in range(n)], initial=state)
        cases.append(dict(input=c, result=native.evaluate(c)))
    args.output.write_text(json.dumps(dict(format='wot-scene-ground-v1', constructor=initial,
                                         point_queries=points, cases=cases), indent=2))
    print('Captured native creation state, %d scene point calls and %d composed owner cases' %
          (len(points), len(cases)))


if __name__ == '__main__':
    main()
