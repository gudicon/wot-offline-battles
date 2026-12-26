#!/usr/bin/env python3
"""Audit exact owner timing, body-call dt arguments and registration reset.

Fenced x86 emulation executes read-only #1513 bytes on private scratch objects.
Calls stop before body integration or contact/world work. No game process, DLL,
allocator or math oracle runs; this is not full owner/gameplay acceptance.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

OUTER = (0xf57c89, 0xf57cc4)
HEADER = (0xf57dc0, 0xf57e20)
ADDITIONAL = (0xf583f5, 0xf5845b)
VEHICLE = (0xf51610, 0xf51632)
CORE = (0xf855c0, 0xf85606)
TRACK_DISPATCH = (0xf856bb, 0xf856c9)
TRACK = (0xf893f0, 0xf8942d)
TRACK_BODY = (0xf80430, 0xf80458)
OBJECT = (0xf7cc00, 0xf7cc21)
ENGINE = (0xf7f040, 0xf7f07e)
POST_BODY = (0xf8b874, 0xf8b887)
RESET = (0xf718e0, 0xf719e0)
CREATION_COUNTS = (0xf56fad, 0xf56fc1)
CREATION_FIRST = (0xf57056, 0xf57060)
OWNER, WORLD = HEAP + 0x100, HEAP + 0x118
WRAPPER, CORE_OBJECT, TRACK_OBJECT = HEAP + 0x2000, HEAP + 0x4000, HEAP + 0x7000
ELEMENT, OBJECT_OBJECT, ENGINE_OBJECT = HEAP + 0x9000, HEAP + 0xb000, HEAP + 0xd000


class NativeOwner(NativeSolver):
    def __init__(self, client):
        ranges = [OUTER, HEADER, ADDITIONAL, VEHICLE, CORE, TRACK_DISPATCH,
                  TRACK, TRACK_BODY, OBJECT, ENGINE, POST_BODY, RESET,
                  CREATION_COUNTS, CREATION_FIRST]
        super().__init__(client / 'WorldOfTanks.exe', ranges)
        import pefile
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in [(HEADER[0], '558bec83ec08'),
                                  (0xf57cbb, 'f30f5ec8'),
                                  (0xf5841e, 'f30f594508'),
                                  (0xf855d3, 'f30f104820'),
                                  (0xf893fe, 'f30f104020'),
                                  (0xf7cc21, 'e87a33ffff')]:
            if image.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('owner anchor mismatch: %x' % address)
        for table, name in [(0x174de74, b'.?AVVehicle@WGPhysics@BW@@'),
                            (0x174deb4, b'.?AVTank@WGPhysics@BW@@'),
                            (0x174dd08, b'.?AVTrackChassis@WGPhysics@BW@@')]:
            col = struct.unpack('<I', image.get_data(table - 0x400000 - 4, 4))[0]
            td = struct.unpack('<I', image.get_data(col - 0x400000 + 12, 4))[0]
            if image.get_data(td - 0x400000 + 8, len(name) + 1) != name + b'\0':
                raise ValueError('owner vtable RTTI mismatch')
        for table, offset, target in [(0x174de74, 0x18, CORE[0]),
                                      (0x174deb4, 0x18, CORE[0]),
                                      (0x174dd08, 0x14, TRACK[0])]:
            if image.get_data(table - 0x400000 + offset, 4) != struct.pack('<I', target):
                raise ValueError('owner body dispatch mismatch')

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))

    def words(self, address, count):
        return list(struct.unpack('<%dI' % count, self.uc.mem_read(address, count * 4)))

    def word(self, address, value):
        self.write(address, [value], 'I')

    def run(self, start, end):
        self.uc.emu_start(start, end, count=3000)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != end:
            raise ValueError('owner instruction budget exhausted')

    def settings(self):
        return dict(dt_bits=self.words(WORLD + 0x20, 1)[0],
                    inverse_dt_bits=self.words(WORLD + 0x24, 1)[0],
                    first=self.words(WORLD + 0x28, 1)[0],
                    second=self.words(WORLD + 0x2c, 1)[0])

    def creation(self):
        self.uc.mem_write(OWNER, bytes([0xa5]) * 0x114)
        self.uc.reg_write(self.reg.UC_X86_REG_ESI, OWNER)
        self.run(*CREATION_COUNTS)
        self.run(*CREATION_FIRST)
        return dict(substeps=self.words(OWNER + 0xdc, 1)[0],
                    first=self.words(OWNER + 0x10c, 1)[0],
                    total=self.words(OWNER + 0xe0, 1)[0])

    def body_argument(self, start, end, expected_body):
        self.run(start, end)
        if self.uc.reg_read(self.reg.UC_X86_REG_ECX) != expected_body:
            raise ValueError('unexpected owner body pointer')
        return self.words(self.uc.reg_read(self.reg.UC_X86_REG_ESP), 1)[0]

    def select(self, frame_dt, substeps, first, total):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        self.word(STACK - 0x20, OWNER)
        self.write(STACK + 8, [frame_dt])
        self.word(OWNER + 0xdc, substeps)
        self.word(OWNER + 0x10c, first)
        self.word(OWNER + 0xe0, total)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
        self.run(*OUTER)
        substep_bits = u.reg_read(r.UC_X86_REG_XMM1) & 0xffffffff
        self.word(STACK + 4, substep_bits)
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        u.reg_write(r.UC_X86_REG_ECX, OWNER)
        self.run(*HEADER)
        primary = self.settings()
        self.word(STACK - 8, OWNER)
        self.word(STACK + 8, substep_bits)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
        u.reg_write(r.UC_X86_REG_EBX, WORLD)
        self.run(*ADDITIONAL)
        additional = self.settings()
        # Original Vehicle/Tank virtual dispatch, stopped before body integration.
        self.word(WORLD + 0x20, primary['dt_bits'])
        self.word(WRAPPER + 0x910, CORE_OBJECT)
        self.word(CORE_OBJECT, 0x174de74 if substeps % 2 else 0x174deb4)
        self.word(CORE_OBJECT + 0x1ac, WORLD)
        self.word(STACK + 4, substep_bits)
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        u.reg_write(r.UC_X86_REG_ECX, WRAPPER)
        vehicle_dt = self.body_argument(VEHICLE[0], CORE[1], CORE_OBJECT + 0x1c8)
        # Actual internal chassis slot+0x14 dispatch and element integration prefix.
        self.word(CORE_OBJECT + 0x1b8, TRACK_OBJECT)
        self.word(TRACK_OBJECT, 0x174dd08)
        self.word(TRACK_OBJECT + 4, WORLD)
        self.write(TRACK_OBJECT + 0xa4, [ELEMENT, ELEMENT + 0x4b4], 'I')
        self.word(STACK + 8, 0)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
        u.reg_write(r.UC_X86_REG_EDI, CORE_OBJECT)
        track_dt = self.body_argument(TRACK_DISPATCH[0], TRACK_BODY[1], ELEMENT + 0x1c)
        self.word(STACK + 4, substep_bits)
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        u.reg_write(r.UC_X86_REG_ECX, OBJECT_OBJECT)
        object_dt = self.body_argument(OBJECT[0], OBJECT[1], OBJECT_OBJECT + 0x480)
        self.word(ENGINE_OBJECT, WORLD)
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        u.reg_write(r.UC_X86_REG_ECX, ENGINE_OBJECT)
        engine_dt = self.body_argument(ENGINE[0], ENGINE[1], ENGINE_OBJECT + 4)
        self.word(WORLD + 0x20, additional['dt_bits'])
        self.word(CORE_OBJECT + 0x740 + 0x3b0, WORLD)
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        u.reg_write(r.UC_X86_REG_ESI, CORE_OBJECT + 0x740)
        post_dt = self.body_argument(POST_BODY[0], POST_BODY[1], CORE_OBJECT + 0x740)
        return dict(substep_bits=substep_bits, primary=primary, additional=additional,
                    vehicle_dt_bits=vehicle_dt, track_dt_bits=track_dt,
                    object_dt_bits=object_dt, engine_dt_bits=engine_dt, post_dt_bits=post_dt)

    def reset(self):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x10000))
        accumulators, groups, members = HEAP + 0x1000, HEAP + 0x6000, HEAP + 0x7000
        bodies = [HEAP + 0x2000, HEAP + 0x3000]
        self.write(WORLD + 0x10, [groups, groups + 20], 'I')
        self.word(WORLD + 0x1c, 1)
        self.write(groups, [members, members + 8], 'I')
        self.write(groups + 0x10, [2.5])
        self.write(WORLD + 4, [members, members + 8], 'I')
        self.write(WORLD + 0x34, [members, members + 8], 'I')
        self.word(WORLD + 0xac, accumulators)
        self.word(WORLD + 0xb0, len(bodies))
        self.word(WORLD + 0xbc, 17)
        offsets = [0x44, 0x50, 0x5c, 0x68, 0x74, 0x80, 0x8c, 0x98, 0xa4]
        for i, offset in enumerate(offsets):
            self.word(WORLD + offset, i + 1)
        before = []
        for i, body in enumerate(bodies):
            self.word(accumulators + i * 100 + 0x40, body)
            self.word(body + 0x1c4, i)
            self.write(body + 0xc8, [float(i + 1)] * 18)
            before.append(bytes(u.mem_read(body + 0xc8, 72)))
        u.reg_write(r.UC_X86_REG_ECX, WORLD)
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        self.run(*RESET)
        return dict(registration_bits=[self.words(body + 0x1c4, 1)[0] for body in bodies],
                    counts=[self.words(WORLD + offset, 1)[0] for offset in offsets + [0xb0, 0xbc, 0x1c]],
                    report_members_reset=self.words(groups, 2)[0] == self.words(groups, 2)[1],
                    report_sum_bits=self.words(groups + 0x10, 1)[0],
                    callbacks_preserved=self.words(WORLD + 0x34, 2) == [members, members + 8],
                    buffers_preserved=all(bytes(u.mem_read(body + 0xc8, 72)) == snapshot
                                          for body, snapshot in zip(bodies, before)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    kernel = NativeOwner(args.client)
    rng = random.Random(1513)
    cases = []
    for i in range(256):
        case = dict(frame_dt=rng.uniform(.000001, .1), substeps=1 + i % 11,
                    first=i % 5, total=i % 5 + i % 9)
        cases.append(dict(**case, **kernel.select(**case)))
    for dt in [-1., -0., 0., 1e-12, .0001, .02, 1.]:
        for count in [1, 2, 3, 7, 0xffffff, 0x1000001, 0x7fffffff, 0x80000000, 0xffffffff]:
            case = dict(frame_dt=dt, substeps=count, first=0, total=0)
            cases.append(dict(**case, **kernel.select(**case)))
    args.output.write_text(json.dumps(dict(format='wot-owner-reference-v1', cases=cases,
                                         reset=kernel.reset(), creation=kernel.creation()), allow_nan=False), encoding='utf-8')
    print('Captured %d owner timing/body-dispatch cases and registration reset' % len(cases))


if __name__ == '__main__':
    main()
