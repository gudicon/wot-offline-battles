#!/usr/bin/env python3
"""Audit configured COM arguments, selected axle mean and native origin sign.

CPython 2.7 executes only configurePhysics bytecode 335..413, capturing the
Vector3 constructor's scalar arguments. Native conversion, the five-axle mean
and COM negation run bounded original read-only-image instructions. This does
not run the game, construct a native object, quantize orientation or execute
the D3DX transform. Inputs are explicit configured modes, not stock settings.
"""
from __future__ import print_function
import json
import os
import struct
import sys


def python_arguments(client):
    import dis
    import marshal
    import types
    import zipfile
    with zipfile.ZipFile(os.path.join(client, 'res/packages/scripts.pkg')) as archive:
        payload = archive.read('scripts/common/physics_shared.pyc')
    if payload[:4] != b'\x03\xf3\r\n':
        raise ValueError('unsupported bytecode magic')
    root = marshal.loads(payload[8:])
    code, = [c for c in root.co_consts if isinstance(c, types.CodeType)
             and c.co_name == 'configurePhysics']
    if (code.co_varnames[:5] != ('physics', 'baseCfg', 'typeDesc', 'gravityFactor', 'cfg')
            or code.co_code[335:341] != b'\x74\x0e\x00\x6a\x0f\x00'
            or code.co_code[407:413] != b'\x7c\x00\x00\x5f\x11\x00'
            or code.co_names[14:18] != ('Math', 'Vector3', 'hullCOMZ', 'centerOfMass')):
        raise ValueError('configured COM bytecode changed')
    # Supply already configured cfg as local 4; skip config/GUI/native calls.
    bytecode = (chr(dis.opmap['JUMP_ABSOLUTE']) + struct.pack('<H', 335)
                + chr(dis.opmap['NOP']) * 332 + code.co_code[335:413]
                + chr(dis.opmap['LOAD_FAST']) + struct.pack('<H', 0)
                + chr(dis.opmap['RETURN_VALUE']))
    suffix = types.CodeType(5, code.co_nlocals, code.co_stacksize, code.co_flags,
                           bytecode, code.co_consts, code.co_names, code.co_varnames,
                           code.co_filename, code.co_name, code.co_firstlineno,
                           code.co_lnotab, code.co_freevars, code.co_cellvars)

    class Object(object):
        pass

    math = Object()
    math.Vector3 = lambda arguments: arguments  # Capture, not native emulation.
    function = types.FunctionType(suffix, {'Math': math})
    output = []
    for case in json.load(sys.stdin):
        physics = Object()
        physics.hullCOMZ = case['hull_com_z']
        cfg = {'modes': {'normal': case['normal']}}
        result = function(physics, None, None, None, cfg)
        output.append(result.centerOfMass)
    print(json.dumps(output))


if sys.version_info[:2] == (2, 7):
    if len(sys.argv) != 3 or sys.argv[1] != '--python-arguments':
        raise SystemExit('CPython 2.7 is used only for isolated constructor arguments')
    python_arguments(sys.argv[2])
    raise SystemExit(0)

import argparse
from pathlib import Path
import random
import subprocess
from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from audit_native_physics_runtime_0922 import NativeRuntime
from inspect_client import inspect_client

MEAN = (0xf82b36, 0xf82b73)
NEGATE = (0xf56e1a, 0xf56e52)


class NativeOrigin(NativeSolver):
    def __init__(self, client):
        super().__init__(client / 'WorldOfTanks.exe', [MEAN, NEGATE])
        import pefile
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        anchors = {
            0xf5065a: '8b80100900008b80b80100008b88c00000008b80c40000008b0cc8e8b6240300',
            0xf542ea: '6838b8740105a807000050ff750ce843bf73ff',
            0xf56df1: 'f30f7e8638030000f30f100d30f14a01660fd647308b86400300008947388b45c0c7473c0000803f',
            NEGATE[0]: 'f30f1080a80700000f57c1f30f1145e4',
            0xf56e52: 'e8afcd2600',  # Reviewed vector transform forwarding site.
        }
        for address, expected in anchors.items():
            if image.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('model-origin native route changed: %x' % address)
        if image.get_data(0x174b838 - 0x400000, 13) != b'centerOfMass\0':
            raise ValueError('native COM property changed')

    def run(self, interval):
        self.uc.reg_write(self.reg.UC_X86_REG_EBP, STACK)
        self.uc.reg_write(self.reg.UC_X86_REG_ESP, STACK - 0x100)
        self.uc.reg_write(self.reg.UC_X86_REG_MXCSR, 0x1f80)
        self.uc.emu_start(*interval, count=150)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != interval[1]:
            raise ValueError('model-origin instruction budget exhausted')

    def mean(self, positions):
        self.uc.mem_write(HEAP + 4, struct.pack('<5f', *positions))
        self.uc.mem_write(HEAP + 0x19c, struct.pack('<I', 5))
        self.uc.reg_write(self.reg.UC_X86_REG_ECX, HEAP)
        self.run(MEAN)
        return struct.unpack('<f', self.uc.mem_read(STACK - 4, 4))[0]

    def negate(self, words):
        self.uc.mem_write(HEAP + 0x7a8, struct.pack('<3I', *words))
        self.uc.reg_write(self.reg.UC_X86_REG_EAX, HEAP)
        self.uc.reg_write(self.reg.UC_X86_REG_XMM1, 0x80000000)
        self.run(NEGATE)
        return list(struct.unpack('<3I', self.uc.mem_read(STACK - 0x1c, 12)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--python27', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    native, narrowing = NativeOrigin(args.client), NativeRuntime(args.client)
    rng, cases = random.Random(1513), []
    for index in range(256):
        normal = dict(clearance=rng.uniform(-2., 2.), bodyHeight=rng.uniform(.1, 5.),
                      hullCOMShiftY=rng.uniform(-2., 2.))
        if index % 8 == 0:
            normal = dict(clearance=0., bodyHeight=0., hullCOMShiftY=-0.)
        positions = [rng.uniform(-4., 4.) for unused in range(5)]
        if index % 8 == 1:
            positions = [0.] * 5
        cases.append(dict(normal=normal, selected=dict(chassis=dict(roadWheelPositions=positions)),
                          hull_com_z=native.mean(positions)))
    result = subprocess.run(
        [str(args.python27), '-B', str(Path(__file__).resolve()), '--python-arguments', str(args.client)],
        input=json.dumps(cases), text=True, capture_output=True, check=True)
    arguments = json.loads(result.stdout)
    for case, values in zip(cases, arguments):
        words = [narrowing.narrow(v)['result_bits'] for v in values]
        case['model_origin_bits'] = native.negate(words)
        del case['hull_com_z']
    args.output.write_text(json.dumps(dict(format='wot-model-origin-v1', cases=cases),
                                      indent=2, allow_nan=False) + '\n', encoding='utf-8')
    print('Captured %d configured model-origin cases' % len(cases))


if __name__ == '__main__':
    main()
