#!/usr/bin/env python3
"""Audit selected Vehicle-to-TrackChassis geometry argument publication.

Two bounded original instruction slices copy hullSize and forward the selected
hullCOMShiftY. No virtual call, allocator, game process or DLL is executed.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

COPY = (0xf843e3, 0xf84406)
FORWARD = (0xf844ee, 0xf84514)
VEHICLE, CHASSIS, MODES, MODE, VTABLE = [HEAP + i * 0x1000 for i in range(5)]


class NativeSetup(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [COPY, FORWARD])
        import pefile
        p = pefile.PE(str(client / 'WorldOfTanks.exe'))
        key = 0x174dab0
        if p.get_data(key - 0x400000, 14) != b'hullCOMShiftY\0':
            raise ValueError('selected offset key changed')
        if p.get_data(0xf847d5 - 0x400000, 5) != b'\x68' + struct.pack('<I', key):
            raise ValueError('selected offset reader key changed')
        if p.get_data(0xf847f8 - 0x400000, 5) != bytes.fromhex('f30f114620'):
            raise ValueError('selected offset reader destination changed')

    def evaluate(self, hull_size, vertical_offset, selected):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x6000))
        u.mem_write(STACK - 0x1000, bytes(0x2000))
        def word(a, v): u.mem_write(a, struct.pack('<I', v))
        word(VEHICLE + 0x638, selected)
        word(VEHICLE + 0x63c, MODES)
        word(MODES + selected * 8, MODE)
        word(VEHICLE + 0x1b8, CHASSIS)
        word(CHASSIS, VTABLE)
        u.mem_write(MODE + 0x14, struct.pack('<4f', *hull_size, vertical_offset))
        u.reg_write(r.UC_X86_REG_EBX, VEHICLE)
        u.reg_write(r.UC_X86_REG_EDX, MODES)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
        for start, end in (COPY, FORWARD):
            u.emu_start(start, end, count=100)
            if u.reg_read(r.UC_X86_REG_EIP) != end:
                raise ValueError('selected setup instruction budget exhausted')
        sp = u.reg_read(r.UC_X86_REG_ESP)
        pointer, offset = struct.unpack('<2I', u.mem_read(sp, 8))
        if u.reg_read(r.UC_X86_REG_ECX) != CHASSIS or pointer != STACK - 0x10:
            raise ValueError('selected setup argument identity changed')
        return list(struct.unpack('<2I', u.mem_read(pointer, 8))) + [offset]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    native, rng, cases = NativeSetup(args.client), random.Random(1513), []
    for i in range(256):
        hull = [rng.uniform(.1, 15.) for _ in range(3)]
        offset = [-0., 0., rng.uniform(-3., 3.)][i % 3]
        cases.append(dict(hull_size=hull, vertical_offset=offset,
                          output_bits=native.evaluate(hull, offset, i % 3)))
    args.output.write_text(json.dumps(dict(format='wot-selected-wheel-setup-v1', cases=cases),
                                      indent=2, allow_nan=False) + '\n', encoding='utf-8')
    print('Captured %d selected wheel setup argument cases' % len(cases))


if __name__ == '__main__':
    main()
