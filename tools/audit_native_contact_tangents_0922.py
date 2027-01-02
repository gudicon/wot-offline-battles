#!/usr/bin/env python3
"""Audit native track contact tangents with the owned system-D3DX helper.

Only 0xf8839c..0xf884a5 executes in the immutable game image. The D3DX
normalize call is serviced by the reviewed x86 helper; no game process,
contact acquisition, allocation or world callback executes.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_d3dx_math_0922 import Oracle
from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

START, CALL, RESUME, END = 0xf8839c, 0xf88420, 0xf88425, 0xf884a5


class NativeTangents(NativeSolver):
    def __init__(self, client, oracle):
        super().__init__(client / 'WorldOfTanks.exe', [(START, END)])
        self.oracle = oracle
        import pefile
        import unicorn
        pe = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in [(START, 'f30f108f64010000'),
                                  (CALL, 'e899b72300')]:
            if pe.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('contact tangent anchor mismatch: %x' % address)
        # The call thunk itself identifies the actual IAT entry below.
        thunk = pe.get_data(0x11c3bbe - 0x400000, 6)
        if thunk[:2] != b'\xff\x25':
            raise ValueError('normalize import thunk mismatch')
        iat = struct.unpack('<I', thunk[2:])[0]
        imports = [(entry.dll, item.name) for entry in pe.DIRECTORY_ENTRY_IMPORT
                   for item in entry.imports if item.address == iat]
        if imports != [(b'd3dx9_43.dll', b'D3DXVec3Normalize')]:
            raise ValueError('contact normalization import mismatch')

        def normalize(uc, address, size, _):
            if address != CALL:
                return
            esp = uc.reg_read(self.reg.UC_X86_REG_ESP)
            dst, src = struct.unpack('<2I', uc.mem_read(esp, 8))
            vector = struct.unpack('<3f', uc.mem_read(src, 12))
            output = self.oracle.call(1, vector)
            uc.mem_write(dst, struct.pack('<3I', *output))
            uc.reg_write(self.reg.UC_X86_REG_ESP, esp + 8)
            uc.reg_write(self.reg.UC_X86_REG_EAX, dst)
            uc.reg_write(self.reg.UC_X86_REG_EIP, RESUME)
        self.uc.hook_add(unicorn.UC_HOOK_CODE, normalize)

    def evaluate(self, forward, normal):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x2000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x200)
        u.reg_write(r.UC_X86_REG_EDI, HEAP)
        u.mem_write(HEAP + 0x15c, struct.pack('<3f', *forward))
        u.mem_write(STACK - 0x78, struct.pack('<I', HEAP + 0x1000))
        for offset, value in zip((0x7c, 0x88, 0x84), normal):
            u.mem_write(STACK - offset, struct.pack('<f', -value))
        u.emu_start(START, END, count=100)
        if u.reg_read(r.UC_X86_REG_EIP) != END:
            raise ValueError('contact tangent instruction budget exhausted')
        return list(struct.unpack('<6I', u.mem_read(HEAP + 0x374, 24)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--helper', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    rng = random.Random(1513)
    inputs = [([rng.uniform(-5, 5) for _ in range(3)],
               [rng.uniform(-3, 3) for _ in range(3)]) for _ in range(512)]
    inputs += [(a, b) for a in [[0., 0., 0.], [0., 0., 1.], [1., 0., 0.],
                               [-0., 1e-10, -0.], [1e-10, 0., 0.]]
               for b in [[0., 0., 0.], [0., 2., 0.], [0., 0., 1.], [1e-10, 0., 0.]]]
    cases = []
    with Oracle(args.helper) as oracle:
        native = NativeTangents(args.client, oracle)
        for forward, normal in inputs:
            # Corpus inputs are the actual f32 values written to native memory.
            forward = list(struct.unpack('<3f', struct.pack('<3f', *forward)))
            normal = list(struct.unpack('<3f', struct.pack('<3f', *normal)))
            cases.append(dict(forward=forward, normal=normal,
                              result_bits=native.evaluate(forward, normal)))
    args.output.write_text(json.dumps(dict(format='wot-contact-tangents-v1', cases=cases),
                                      allow_nan=False), encoding='utf-8')
    print('Executed %d contact tangent cases' % len(cases))


if __name__ == '__main__':
    main()
