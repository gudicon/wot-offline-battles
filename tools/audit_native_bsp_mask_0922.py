#!/usr/bin/env python3
"""Audit #1513 BSPRaycastNoDestrCb_ triangle admission in fenced x86 code.

The original executable is read-only. Execution stops at the admission decision,
before normal construction or any scene/destruction callback. No game runs.
"""
import argparse
import json
from pathlib import Path
import struct

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

PREFIX = (0xf5e600, 0xf5e62d)
REJECT = 0xf5e614


class NativeBspMask(NativeSolver):
    def __init__(self, client):
        import pefile
        import unicorn
        super().__init__(client / 'WorldOfTanks.exe', [PREFIX])
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in [(0xf5e609, '0fb74224'),
                                  (0xf5e610, 'a850'),
                                  (0xf5e622, 'c1e908'),
                                  (0xf5e625, '8d41b9')]:
            if image.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('BSP admission anchor mismatch: %x' % address)
        self.uc.mem_write(STACK + 8, struct.pack('<I', HEAP + 0x100))

        def reject(uc, address, size, context):
            if address == REJECT:
                uc.emu_stop()
        self.uc.hook_add(unicorn.UC_HOOK_CODE, reject)

    def accepts(self, flags):
        self.uc.mem_write(HEAP + 0x124, struct.pack('<H', flags))
        self.uc.reg_write(self.reg.UC_X86_REG_ESP, STACK)
        self.uc.reg_write(self.reg.UC_X86_REG_ECX, HEAP)
        self.uc.emu_start(*PREFIX, count=50)
        stop = self.uc.reg_read(self.reg.UC_X86_REG_EIP)
        if stop not in (REJECT, PREFIX[1]):
            raise ValueError('BSP admission budget exhausted')
        return stop == PREFIX[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--exhaustive', action='store_true')
    args = parser.parse_args()
    inspect_client(args.client)
    native = NativeBspMask(args.client)
    flags = range(65536) if args.exhaustive else sorted({
        (material << 8) | low
        for material in [0, 1, 0x46, 0x47, 0x48, 0x63, 0x64, 0x65, 0xff]
        for low in [0, 1, 0xf, 0x10, 0x20, 0x40, 0x50, 0x80, 0xff]
    })
    cases = [dict(flags=flag, accepts=native.accepts(flag)) for flag in flags]
    args.output.write_text(json.dumps(dict(
        format='wot-bsp-mask-reference-v1', cases=cases), indent=2) + '\n')
    print('Native BSP no-destructible admission: %d cases' % len(cases))


if __name__ == '__main__':
    main()
