#!/usr/bin/env python3
"""Audit initial-image resources and isolated runtime publication instructions.

The group count and assignment kernel run original #1513 instructions. Python
sequence conversion, decref, and native invalid-call reset are excluded. Mutable
globals occupy private shadow data pages; original raw executable pages stay
read-only. Scalar samples run the native CVTPD2PS narrowing suffix only.
"""
import argparse
import json
import math
from pathlib import Path
import random
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from bake_physics_runtime_0922 import export_initial_state, MATERIAL_MAP, GROUP_COUNT

CLEAR = (0xf5fe4b, 0xf5fe5a)
COUNT = (0xf5fe88, 0xf5fe8d)
ASSIGN = (0xf5fee4, 0xf5fef3)
INVALID_ID = 0xf5ff02
LOOKUP = (0xf600d0, 0xf600eb)
NARROW = (0x68fc5a, 0x68fc6b)


class NativeRuntime(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [CLEAR, COUNT, ASSIGN, LOOKUP, NARROW])
        import pefile
        import unicorn
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in [(CLEAR[0], '680004000068'),
                                  (COUNT[0], 'a368b9a50185'),
                                  (ASSIGN[0], '3dff00000077'),
                                  (LOOKUP[0], '558bec8b4508'),
                                  (NARROW[0], 'f20f1045f88b')]:
            if image.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('runtime publication anchor mismatch: %x' % address)
        for page in [MATERIAL_MAP & ~4095, GROUP_COUNT & ~4095]:
            original = bytes(self.uc.mem_read(page, 4096))
            self.uc.mem_unmap(page, 4096)
            self.uc.mem_map(page, 4096, unicorn.UC_PROT_READ | unicorn.UC_PROT_WRITE)
            self.uc.mem_write(page, original)
        def writes(uc, access, address, size, value, _):
            end = address + size
            if not (HEAP <= address <= end <= HEAP + 0x10000 or
                    0x50000000 <= address <= end <= 0x50010000 or
                    MATERIAL_MAP <= address <= end <= MATERIAL_MAP + 1024 or
                    GROUP_COUNT <= address <= end <= GROUP_COUNT + 4):
                raise ValueError('runtime publication escaped declared private state')
        self.uc.hook_add(unicorn.UC_HOOK_MEM_WRITE, writes)

    def run(self, interval):
        self.uc.emu_start(*interval, count=100)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != interval[1]:
            raise ValueError('runtime publication instruction budget exhausted')

    def groups(self, groups):
        u, r = self.uc, self.reg
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        self.run(CLEAR)
        sp = u.reg_read(r.UC_X86_REG_ESP)
        if struct.unpack('<3I', u.mem_read(sp, 12)) != (MATERIAL_MAP, 255, 1024):
            raise ValueError('native material-map reset contract mismatch')
        u.mem_write(MATERIAL_MAP, bytes([255]) * 1024)
        u.reg_write(r.UC_X86_REG_EAX, len(groups))
        self.run(COUNT)
        for index, ids in enumerate(groups):
            for material in ids:
                u.reg_write(r.UC_X86_REG_EAX, material)
                u.reg_write(r.UC_X86_REG_EDI, index)
                u.reg_write(r.UC_X86_REG_ESI, 0)
                self.run((ASSIGN[0], INVALID_ID if material > 255 else ASSIGN[1]))
                if material > 255:
                    return dict(native_result='invalid_id_branch')
        mapping = list(struct.unpack('<256i', u.mem_read(MATERIAL_MAP, 1024)))
        probes = []
        for material in [*range(256), 256, 0xffffffff]:
            u.reg_write(r.UC_X86_REG_ESP, STACK)
            u.mem_write(STACK + 4, struct.pack('<I', material))
            self.run((LOOKUP[0], 0xf600e4 if material <= 255 else 0xf600e9))
            probes.append(struct.unpack('<i', struct.pack('<I', u.reg_read(r.UC_X86_REG_EAX)))[0])
        return dict(native_result='accepted', group_count=struct.unpack('<I', u.mem_read(GROUP_COUNT, 4))[0],
                    mapping=mapping, lookup=probes)

    def narrow(self, value):
        u, r = self.uc, self.reg
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
        u.mem_write(STACK - 8, struct.pack('<d', value))
        u.mem_write(STACK + 12, struct.pack('<I', HEAP + 0x1000))
        self.run(NARROW)
        result = struct.unpack('<I', u.mem_read(HEAP + 0x1000, 4))[0]
        return dict(input_bits=struct.unpack('<Q', struct.pack('<d', value))[0], result_bits=result,
                    finite=math.isfinite(struct.unpack('<f', struct.pack('<I', result))[0]) and math.isfinite(value))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    initial = export_initial_state(args.client)
    kernel = NativeRuntime(args.client)
    rng = random.Random(1513)
    groups = [[], [[]], [[0, 255], [0], [], [1, 255]], [[256]], [[0], [0xffffffff]]]
    groups += [[[rng.randrange(256) for _ in range(rng.randrange(20))]
                for _ in range(rng.randrange(12))] for _ in range(128)]
    values = [0., -0., 1. / 3., 0.5, -1., 3.4028234663852886e38, 3.5e38,
              float('inf'), float('-inf'), float('nan')]
    values += [rng.uniform(-1e6, 1e6) for _ in range(512)]
    cases = [dict(groups=value, **kernel.groups(value)) for value in groups]
    scalars = [kernel.narrow(value) for value in values]
    args.output.write_text(json.dumps(dict(format='wot-physics-runtime-reference-v1', initial=initial,
                                         groups=cases, scalars=scalars), allow_nan=False), encoding='utf-8')
    print('Captured %d material-group publications and %d native scalar narrowings' % (len(cases), len(scalars)))


if __name__ == '__main__':
    main()
