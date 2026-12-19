#!/usr/bin/env python3
"""Audit isolated #1513 prepared-row impulse sweeps in bounded x86 emulation.

Never launches the game or executes allocators, callbacks, row preparation,
world scheduling or body integration. Inputs are explicit prepared rows.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from inspect_client import inspect_client

HEAP = 0x40000000
STACK = 0x50008000
BOUNDED = (0xf73d70, 0xf73e65)
UNBOUNDED = (0xf73ea0, 0xf73f79)


class NativeSolver:
    def __init__(self, executable, extra_ranges=()):
        import pefile
        import unicorn
        from unicorn import x86_const
        self.reg = x86_const
        pe = pefile.PE(str(executable))
        base = pe.OPTIONAL_HEADER.ImageBase
        if pe.FILE_HEADER.Machine != 0x14c or base != 0x400000:
            raise ValueError('unsupported solver image')
        anchors = {
            BOUNDED[0]: '6b0e64',
            0xf73e19: 'f30f5df9',
            UNBOUNDED[0]: '6b0e64',
            0xf73f3c: 'f30f1166f8',
        }
        for address, expected in anchors.items():
            if pe.get_data(address-base,len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('solver anchor mismatch: %x'%address)
        self.uc = unicorn.Uc(unicorn.UC_ARCH_X86, unicorn.UC_MODE_32)
        size = (pe.OPTIONAL_HEADER.SizeOfImage+4095)&~4095
        self.uc.mem_map(base,size)
        self.uc.mem_write(base,pe.get_memory_mapped_image())
        self.uc.mem_protect(base,size,unicorn.UC_PROT_READ|unicorn.UC_PROT_EXEC)
        self.uc.mem_map(HEAP,0x10000,unicorn.UC_PROT_READ|unicorn.UC_PROT_WRITE)
        self.uc.mem_map(0x50000000,0x10000,unicorn.UC_PROT_READ|unicorn.UC_PROT_WRITE)
        def fence(uc,address,size,_):
            if not any(a<=address and address+size<=b for a,b in [BOUNDED,UNBOUNDED,*extra_ranges]):
                raise ValueError('solver escaped reviewed interval: %x'%address)
        self.uc.hook_add(unicorn.UC_HOOK_CODE,fence)

    def solve(self, velocity, velocity_coefficients, impulse_response, rhs,
              feedback, impulse, limits):
        u = self.uc
        r = self.reg
        u.mem_write(HEAP,bytes(0x4000))
        u.reg_write(r.UC_X86_REG_MXCSR,0x1f80)
        for register in [r.UC_X86_REG_EAX,r.UC_X86_REG_EBX,r.UC_X86_REG_ECX,
                         r.UC_X86_REG_EDX,r.UC_X86_REG_ESI,r.UC_X86_REG_EDI]:
            u.reg_write(register,0)
        for register in [r.UC_X86_REG_XMM0,r.UC_X86_REG_XMM1,r.UC_X86_REG_XMM2,
                         r.UC_X86_REG_XMM3,r.UC_X86_REG_XMM4,r.UC_X86_REG_XMM5,
                         r.UC_X86_REG_XMM6,r.UC_X86_REG_XMM7]:
            u.reg_write(register,0)
        row = HEAP+0x1000
        bodies = HEAP+0x2000
        u.mem_write(HEAP+0xac,struct.pack('<I',bodies))
        u.mem_write(row,struct.pack('<12f',*velocity_coefficients))
        u.mem_write(row+0x30,struct.pack('<12f',*impulse_response))
        u.mem_write(row+0x80,struct.pack('<3f',rhs,feedback,impulse))
        u.mem_write(row+0x90,struct.pack('<2I',0,1))
        for i in range(2):
            u.mem_write(bodies+i*100,struct.pack('<6f',*velocity[i*6:i*6+6]))
        if limits is not None:
            u.mem_write(row+0x60,struct.pack('<2f',*limits))
        u.reg_write(r.UC_X86_REG_EDI,HEAP)
        u.reg_write(r.UC_X86_REG_ESI,row+0x90)
        u.reg_write(r.UC_X86_REG_EBP,STACK)
        u.reg_write(r.UC_X86_REG_ESP,STACK-0x100)
        interval = UNBOUNDED if limits is None else BOUNDED
        u.emu_start(*interval,count=200)
        if u.reg_read(r.UC_X86_REG_EIP) != interval[1]:
            raise ValueError('solver instruction budget exhausted')
        output = []
        for i in range(2):
            output.extend(struct.unpack('<6I',u.mem_read(bodies+i*100,24)))
        output.extend(struct.unpack('<I',u.mem_read(row+0x88,4)))
        return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    solver = NativeSolver(args.client/'WorldOfTanks.exe')
    rng = random.Random(1513)
    cases = []
    for i in range(1024):
        row = dict(velocity=[rng.uniform(-10,10) for _ in range(12)],
                   velocity_coefficients=[rng.uniform(-2,2) for _ in range(12)],
                   impulse_response=[rng.uniform(-2,2) for _ in range(12)],
                   rhs=rng.uniform(-5,5), feedback=rng.uniform(0,1),
                   impulse=rng.uniform(-5,5), limits=None if i%2 else [-1.,2.])
        cases.append(dict(**row,result_bits=solver.solve(**row)))
    for limits in [[-0.,-0.],[0.,-0.]]:
        row = dict(velocity=[0.]*12,velocity_coefficients=[0.]*12,
                   impulse_response=[0.]*12,rhs=0.,feedback=1.,impulse=0.,limits=limits)
        cases.append(dict(**row,result_bits=solver.solve(**row)))
    args.output.write_text(json.dumps(dict(format='wot-native-solver-reference-v1',
        cases=cases),allow_nan=False),encoding='utf-8')
    print('Executed %d prepared two-body row cases'%len(cases))


if __name__ == '__main__':
    main()
