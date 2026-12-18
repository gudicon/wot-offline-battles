#!/usr/bin/env python3
"""Audit Engine mode application 0xf7ea60 in fenced x86 emulation.

Original reset, speed-setter and matrix-product instructions run from a
read-only image. D3DXMatrixScaling is the reviewed exact diagonal store and
D3DXMatrixInverse goes to the owned system-math helper, so results cover this
installed D3DX/CPU profile. The stored transposed basis at body +0x180 is an
explicit input equal to the transpose of the seeded basis. No game process is
launched; mode selection and engine construction are outside this audit.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_d3dx_math_0922 import Oracle, bits, floats
from audit_native_frame_0922 import NativeFrame
from audit_native_solver_0922 import HEAP, STACK
from inspect_client import inspect_client

RESET = (0xf7ea60, 0xf7eb13)
SET_SPEED = (0xf560d0, 0xf56133)
SCALING = 0x11c3bca
INVERSE = 0x11c3bb8
MOTOR = HEAP + 0x1000
MODES = HEAP + 0x3000
MODE = HEAP + 0x3100


class NativeReset(NativeFrame):
    def __init__(self, client, oracle, extra_ranges=()):
        executable = client / 'WorldOfTanks.exe'
        super().__init__(executable, oracle,
                         [RESET, SET_SPEED, (SCALING, SCALING + 6), (INVERSE, INVERSE + 6),
                          *extra_ranges])
        import pefile
        import unicorn
        image = pefile.PE(str(executable))
        for address, value in [(RESET[0], '538bd95657'), (SET_SPEED[0], '558bec83ec0c'),
                               (SCALING, 'ff255c214901'), (INVERSE, 'ff2520214901')]:
            if image.get_data(address - 0x400000, len(bytes.fromhex(value))) != bytes.fromhex(value):
                raise ValueError('engine reset anchor mismatch: %x' % address)
        imports = {item.address: (entry.dll, item.name) for entry in image.DIRECTORY_ENTRY_IMPORT
                   for item in entry.imports if item.address in (0x149215c, 0x1492120)}
        if imports != {0x149215c: (b'd3dx9_43.dll', b'D3DXMatrixScaling'),
                       0x1492120: (b'd3dx9_43.dll', b'D3DXMatrixInverse')}:
            raise ValueError('engine reset import mismatch')

        def matrix(uc, address, size, _):
            if address not in (SCALING, INVERSE):
                return
            r = self.reg
            sp = uc.reg_read(r.UC_X86_REG_ESP)
            args = struct.unpack('<5I', uc.mem_read(sp, 20))
            if address == SCALING:
                words = [0] * 16
                words[0], words[5], words[10], words[15] = args[2], args[3], args[4], 0x3f800000
                argc = 4
            else:
                source = struct.unpack('<16I', uc.mem_read(args[3], 64))
                scaling = [0] * 16
                scaling[0], scaling[5], scaling[10], scaling[15] = (
                    source[0], source[5], source[10], 0x3f800000)
                if args[2] != 0 or list(source) != scaling:
                    raise ValueError('engine reset inverse is not a plain scaling inverse')
                words = self.oracle.call(5, floats([source[0], source[5], source[10]]))
                argc = 3
            self.write(args[1], struct.pack('<16I', *words))
            uc.reg_write(r.UC_X86_REG_EAX, args[1])
            uc.reg_write(r.UC_X86_REG_ESP, sp + 4 + argc * 4)
            uc.reg_write(r.UC_X86_REG_EIP, args[0])
        self.uc.hook_add(unicorn.UC_HOOK_CODE, matrix)

    def reset(self, enabled, inertia, speed, basis, center):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x8000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        body = MOTOR + 4
        # Distinct stale values prove which fields the reset replaces.
        self.values(body, [7., 9.])
        self.matrix(body + 0x48, [[3., 1., 2.], [1., 4., 5.], [2., 5., 6.]])
        self.matrix(body + 0x88, [[8., 1., 2.], [1., 9., 5.], [2., 5., 7.]])
        self.matrix(body + 0x140, basis, center)
        self.matrix(body + 0x180, [[basis[j][i] for j in range(3)] for i in range(3)])
        self.values(body + 0x110, speed)
        for slot in range(3):
            self.values(body + 0x2a0 + slot * 12, speed)
        self.values(MOTOR + 0x304, [0.25])
        u.mem_write(MOTOR + 0x308, bytes([int(enabled)]))
        self.word(MOTOR + 0x32c, 1)
        self.word(MOTOR + 0x330, MODES)
        self.word(MODES + 8, MODE)
        self.values(MODE + 0x18, [inertia])
        self.word(STACK, 0)
        u.reg_write(r.UC_X86_REG_ECX, MOTOR)
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        self.run(RESET)
        if u.reg_read(r.UC_X86_REG_ESP) != STACK:
            raise ValueError('engine reset left an unbalanced stack')

        def words(offset, count):
            return list(struct.unpack('<%dI' % count, u.mem_read(body + offset, count * 4)))
        return dict(
            enabled=u.mem_read(MOTOR + 0x308, 1) != b'\0',
            mass_bits=words(0, 2),
            compensation_bits=struct.unpack('<I', u.mem_read(MOTOR + 0x304, 4))[0],
            local_bits=[w for row in range(3) for w in words(0x48 + row * 16, 3)],
            world_bits=[w for row in range(3) for w in words(0x88 + row * 16, 3)],
            angular_bits=words(0x110, 3),
            history_bits=[w for slot in range(3) for w in words(0x2a0 + slot * 12, 3)])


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
        kernel = NativeReset(args.client, oracle)
        for index in range(256):
            axis = [rng.uniform(-1, 1) for _ in range(3)]
            matrix = floats(oracle.call(3, floats(oracle.call(2, axis + [rng.uniform(-3, 3)]))))
            row = dict(
                enabled=index % 2 == 0,
                inertia=floats([bits([.02, 1., rng.uniform(1e-3, 5.)][index % 3])])[0],
                speed=floats([bits(rng.uniform(-300, 300)) for _ in range(3)]),
                basis=[[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]] if index < 4 else
                [matrix[j * 4:j * 4 + 3] for j in range(3)],
                center=floats([bits(rng.uniform(-100, 100)) for _ in range(3)]))
            cases.append(dict(input=row, **kernel.reset(**row)))
        profile = oracle.profile
    args.output.write_text(json.dumps(dict(format='wot-engine-reset-reference-v1',
                                           profile=profile, cases=cases), allow_nan=False),
                           encoding='utf-8')
    print('Captured %d original Engine mode applications' % len(cases))


if __name__ == '__main__':
    main()
