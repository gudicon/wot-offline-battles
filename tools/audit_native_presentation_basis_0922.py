#!/usr/bin/env python3
"""Audit #1513's configured core/helper presentation-basis selector.

Executes only the original bounded selector, with explicit synthetic mode and
Vehicle storage. Does not run the game, transform/quantize orientation, create
objects, or assert physical or rendered acceptance.
"""
import argparse
import json
from pathlib import Path
import struct

from audit_native_solver_0922 import HEAP, STACK, NativeSolver
from inspect_client import inspect_client

SELECT = (0xf56c42, 0xf56c73)


class NativePresentationBasis(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [SELECT])
        import pefile
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        anchors = {
            0xf56c3c: '8bb010090000',
            SELECT[0]: 'bf800800008b96380600008b863c060000',
            0xf56c60: '8b04d080b888000000008b86b80100000f44f9',
            0xf84add: '68c8db7401',
            0xf84afb: '888688000000',
            0xf9072d: 'c6818800000001',
            # Translation is always taken from the physical core, independently
            # of the orientation selector above.
            0xf56df1: 'f30f7e8638030000',
            0xf56e06: '8b8640030000894738',
        }
        for address, expected in anchors.items():
            if image.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('presentation-basis route changed: %x' % address)
        if image.get_data(0x174dbc8 - 0x400000, 19) != b'enableSabilization\0':
            raise ValueError('presentation stabilization key changed')

    def select(self, modes, selected):
        vehicle, pointers = HEAP, HEAP + 0x1000
        self.uc.mem_write(vehicle + 0x638, struct.pack('<2I', selected, pointers))
        self.uc.mem_write(vehicle + 0x1b8, struct.pack('<I', HEAP + 0x2000))
        for index, enabled in enumerate(modes):
            mode = HEAP + 0x3000 + index * 0x100
            self.uc.mem_write(pointers + index * 8, struct.pack('<2I', mode, 0))
            self.uc.mem_write(mode + 0x88, bytes([enabled]))
        self.uc.reg_write(self.reg.UC_X86_REG_ESI, vehicle)
        self.uc.reg_write(self.reg.UC_X86_REG_ECX, 0x308)
        self.uc.reg_write(self.reg.UC_X86_REG_EBP, STACK)
        self.uc.reg_write(self.reg.UC_X86_REG_ESP, STACK - 0x100)
        self.uc.emu_start(*SELECT, count=30)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != SELECT[1]:
            raise ValueError('presentation selector instruction budget exhausted')
        return self.uc.reg_read(self.reg.UC_X86_REG_EDI)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    native = NativePresentationBasis(args.client)
    cases = []
    for modes in ([0, 1], [1, 0], [1, 1], [0, 0], [2, 0], [0, 255]):
        for selected, enabled in enumerate(modes):
            result = native.select(modes, selected)
            expected = 0x880 if enabled else 0x308
            if result != expected:
                raise ValueError('presentation-basis selector mismatch')
            cases.append(dict(mode_flags=modes, selected=selected, basis_offset=result))
    args.output.write_text(json.dumps(dict(format='wot-presentation-basis-v1', cases=cases),
                                      indent=2) + '\n', encoding='utf-8')
    print('Audited %d current-mode presentation-basis selections' % len(cases))


if __name__ == '__main__':
    main()
