#!/usr/bin/env python3
"""Audit #1513 prepared friction bounds and sweeps in fenced x86 emulation.

No game, DLL, registration, allocator or contact generator executes. The first
second-phase row update freezes bounds from a supplied published normal cache;
three later native row updates reuse them even after that cache changes.
"""
import argparse
import json
from pathlib import Path
import random
import struct
import subprocess

from audit_native_solver_0922 import NativeSolver, HEAP, STACK
from inspect_client import inspect_client

SURFACE_FIRST = (0xf75280, 0xf75351)
PAIR_FIRST = (0xf75394, 0xf754ca)
SURFACE_LATER = (0xf75bb0, 0xf75c43)
PAIR_LATER = (0xf75c80, 0xf75d75)
ROW, BODIES, CONSTRAINTS = HEAP + 0x1000, HEAP + 0x2000, HEAP + 0x3000


class NativeFriction(NativeSolver):
    def __init__(self, client, extra_ranges=()):
        super().__init__(client / 'WorldOfTanks.exe',
                         [SURFACE_FIRST, PAIR_FIRST, SURFACE_LATER, PAIR_LATER, *extra_ranges])
        import pefile
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in [
            (SURFACE_FIRST[0], bytes.fromhex('8b4634')),
            (PAIR_FIRST[0], bytes.fromhex('8b4634')),
            (0xf75320, bytes.fromhex('f30f5fe1')),
            (0xf7547e, bytes.fromhex('f30f5df9')),
            (0x14b0590, struct.pack('<4f', 1., 1., 1., 1.)),
            (0x14af130, struct.pack('<I', 0x80000000)),
            (0x14ae980, struct.pack('<4I', *([0x7fffffff] * 4))),
        ]:
            if image.get_data(address - 0x400000, len(expected)) != expected:
                raise ValueError('friction anchor mismatch: %x' % address)

    def write(self, address, values, kind='f'):
        self.uc.mem_write(address, struct.pack('<%d%s' % (len(values), kind), *values))

    def words(self, address, count):
        return list(struct.unpack('<%dI' % count, self.uc.mem_read(address, count * 4)))

    def run(self, interval):
        self.uc.emu_start(*interval, count=300)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != interval[1]:
            raise ValueError('friction instruction budget exhausted')

    def solve(self, case):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x5000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        surface = case['kind'] == 'surface'
        self.write(HEAP + 0xac, [BODIES], 'I')
        self.write(HEAP + 0xb8, [CONSTRAINTS], 'I')
        self.write(CONSTRAINTS + 0x4c, [case['normal_impulse']])
        self.write(CONSTRAINTS + 0x90 + 0x50, [0], 'I')
        self.write(CONSTRAINTS + 0x90 + 0x54,
                   [case['negative_coefficient'], case['positive_coefficient']])
        self.write(ROW + 0x98, [1], 'I')
        self.write(ROW + 0x90, [0, 1], 'I')
        if surface:
            self.write(ROW, case['velocity_coefficients'] + [case['rhs'], case['feedback']])
            self.write(ROW + 0x30, case['impulse_response'] + [0., 0.])
        else:
            self.write(ROW, case['velocity_coefficients'] + case['impulse_response'])
            self.write(ROW + 0x80, [case['rhs'], case['feedback']])
        self.write(ROW + 0x88, [case['impulse']])
        for i in range(1 if surface else 2):
            self.write(BODIES + i * 100, case['velocity'][i * 6:i * 6 + 6] + [37., -29.])
        return self.finish_sweeps(case)

    def finish_sweeps(self, case):
        u, r = self.uc, self.reg
        surface = case['kind'] == 'surface'
        u.reg_write(r.UC_X86_REG_EDI, HEAP)
        u.reg_write(r.UC_X86_REG_ESI, ROW + 0x64)
        u.reg_write(r.UC_X86_REG_EBP, STACK)
        u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
        u.reg_write(r.UC_X86_REG_XMM3, 0x80000000)
        ones = int.from_bytes(struct.pack('<4f', 1., 1., 1., 1.), 'little')
        u.reg_write(r.UC_X86_REG_XMM4, ones)
        self.write(STACK - 0x30, [1.] * 4)
        self.run(SURFACE_FIRST if surface else PAIR_FIRST)
        bounds = self.words(ROW + 0x60, 2)
        def result():
            body_bits = []
            for i in range(1 if surface else 2):
                body_bits.extend(self.words(BODIES + i * 100, 6))
            return body_bits + self.words(ROW + 0x88, 1)
        sweeps = [result()]
        # A changed normal cache is deliberately not used by later sweeps.
        self.write(CONSTRAINTS + 0x4c, [case['later_normal_impulse']])
        for _ in range(3):
            u.reg_write(r.UC_X86_REG_EDI, HEAP)
            u.reg_write(r.UC_X86_REG_ESI, ROW + 0x90)
            u.reg_write(r.UC_X86_REG_EDX, ROW + 0x10)
            u.reg_write(r.UC_X86_REG_EBP, STACK)
            u.reg_write(r.UC_X86_REG_ESP, STACK - 0x100)
            u.reg_write(r.UC_X86_REG_XMM3, ones)
            self.write(STACK - 0x30, [1.] * 4)
            self.run(SURFACE_LATER if surface else PAIR_LATER)
            if self.words(ROW + 0x60, 2) != bounds:
                raise ValueError('later friction sweep changed frozen bounds')
            sweeps.append(result())
        return dict(bounds_bits=bounds, sweep_bits=sweeps)


WRAPPER = (0xf73970, 0xf73a30)
PAIR_PREPARE = (0xf71ed0, 0xf72392)
SURFACE_PREPARE = (0xf72770, 0xf72c07)
RECIPROCAL, RECIPROCAL_RESUME = 0xf722ac, 0xf722af
TRANSFORM, TRANSFORM_RESUME = 0xf729a0, 0xf729a5
ANCHORS, TANGENT = HEAP + 0x7000, HEAP + 0x7800


class NativeFrictionPreparation(NativeFriction):
    def __init__(self, client, oracle):
        super().__init__(client, [WRAPPER, PAIR_PREPARE, SURFACE_PREPARE,
                                 (0xf711a0, 0xf711ba), (0xf71355, 0xf7135c)])
        self.oracle = oracle
        import pefile
        image = pefile.PE(str(client / 'WorldOfTanks.exe'))
        for address, expected in [
            (WRAPPER[0], bytes.fromhex('558bec83ec64')),
            (RECIPROCAL, bytes.fromhex('0f53c1')),
            (TRANSFORM, bytes.fromhex('e861122500')),
            (0x11c3c06, bytes.fromhex('ff254c214901')),
            (0x174bc00, struct.pack('<4f', .8, .02, 0., 0.)),
        ]:
            if image.get_data(address - 0x400000, len(expected)) != expected:
                raise ValueError('friction preparation anchor mismatch: %x' % address)
        imports = [(entry.dll, item.name) for entry in image.DIRECTORY_ENTRY_IMPORT
                   for item in entry.imports if item.address == 0x149214c]
        if imports != [(b'd3dx9_43.dll', b'D3DXVec3TransformNormal')]:
            raise ValueError('friction preparation transform import mismatch')

    def run(self, interval):
        # Prefix/suffix calls select different stop addresses inside reused code.
        # Flush translated blocks so Unicorn installs each requested exit fence.
        self.uc.ctl_flush_tb()
        self.uc.emu_start(*interval, count=3000)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != interval[1]:
            raise ValueError('friction preparation instruction budget exhausted')

    def floats(self, address, count):
        return list(struct.unpack('<%df' % count, self.uc.mem_read(address, count * 4)))

    def begin(self, case):
        u, r = self.uc, self.reg
        u.mem_write(HEAP, bytes(0x9000))
        u.reg_write(r.UC_X86_REG_MXCSR, 0x1f80)
        surface = case['kind'] == 'surface'
        self.write(HEAP + 0xac, [BODIES], 'I')
        self.write(HEAP + 0xb8, [CONSTRAINTS, 1, 2], 'I')
        self.write(CONSTRAINTS + 0x4c, [case['normal_impulse']])
        self.write(HEAP + 0x24, [case['inverse_dt']])
        self.write(HEAP + (0x7c if surface else 0x88), [ROW, 0, 1], 'I')
        for i, p in enumerate(case['properties']):
            body = HEAP + 0x5000 + i * 0x1000
            self.write(body + 0x1c4, [i], 'I')
            self.write(body + 4, [p['inverse_mass']])
            self.write(body + 0x170, p['center'])
            for j, values in enumerate(p['inverse_inertia']):
                self.write(body + 0x88 + j * 16, values)
            self.write(BODIES + i * 100, case['accumulators'][i])
            self.write(BODIES + i * 100 + 0x44, p['free_motion'])
        self.write(ANCHORS + 0x10, case['anchor_a'])
        self.write(ANCHORS + 0x20, case['anchor_b'])
        self.write(ANCHORS + 0x30, [HEAP + 0x5000, 0 if surface else HEAP + 0x6000], 'I')
        self.write(TANGENT, case['axis'] + [case['negative_coefficient'], case['positive_coefficient']])
        self.write(STACK, [0, 0, ANCHORS, TANGENT], 'I')
        u.reg_write(r.UC_X86_REG_ESP, STACK)
        u.reg_write(r.UC_X86_REG_ECX, HEAP)
        entry = SURFACE_PREPARE[0] if surface else PAIR_PREPARE[0]
        self.run((WRAPPER[0], entry))
        sp = u.reg_read(r.UC_X86_REG_ESP)
        arguments = self.words(sp + 4, 3)
        if arguments[1:] != [0, 0]:
            raise ValueError('friction wrapper error/reference arguments mismatch')
        local = arguments[0]
        for offset, source, size in [(0, TANGENT, 12), (0x10, ANCHORS + 0x10, 12),
                                     (0x20, ANCHORS + 0x20, 12), (0x30, ANCHORS + 0x30, 8)]:
            if bytes(u.mem_read(local + offset, size)) != bytes(u.mem_read(source, size)):
                raise ValueError('friction wrapper descriptor-copy mismatch')
        if self.words(local + 0x38, 2) != [0xff7fffff, 0x7f7fffff]:
            raise ValueError('friction wrapper provisional bounds mismatch')
        if self.words(local + 0x44, 1) != [0] or self.words(local + 0x50, 2) != [0, 0]:
            raise ValueError('friction wrapper type/cache/softness mismatch')
        stop = TRANSFORM if surface else RECIPROCAL
        self.run((entry, stop))
        if not surface:
            return list(struct.unpack('<4I', u.reg_read(r.UC_X86_REG_XMM1).to_bytes(16, 'little')))
        sp = u.reg_read(r.UC_X86_REG_ESP)
        output, vector, matrix = self.words(sp, 3)
        if (output, vector, matrix) != (ROW + 0x3c, CONSTRAINTS + 0x90 + 0xc, HEAP + 0x5088):
            raise ValueError('friction wrapper transform arguments mismatch')
        transformed = self.oracle.call(0, self.floats(vector, 3) + self.floats(matrix, 16))
        self.write(output, transformed, 'I')
        u.reg_write(r.UC_X86_REG_EAX, output)
        u.reg_write(r.UC_X86_REG_ESP, sp + 12)
        return None

    def finish(self, case, reciprocal_bits=None):
        u, r = self.uc, self.reg
        surface = case['kind'] == 'surface'
        if surface:
            start = TRANSFORM_RESUME
        else:
            u.reg_write(r.UC_X86_REG_XMM0, int.from_bytes(struct.pack('<4I', *reciprocal_bits), 'little'))
            start = RECIPROCAL_RESUME
        self.run((start, WRAPPER[1]))
        if self.words(CONSTRAINTS + 0x90 + 0x50, 1) != [0]:
            raise ValueError('friction wrapper normal-cache reference mismatch')
        if self.words(CONSTRAINTS + 0x90 + 0x54, 2) != self.words(TANGENT + 12, 2):
            raise ValueError('friction wrapper coefficient forwarding mismatch')
        if self.words(ROW + 0x60, 2) != [0xff7fffff, 0x7f7fffff]:
            raise ValueError('friction preparation changed provisional bounds')
        width = 6 if surface else 12
        prepared = self.words(ROW, width) + self.words(ROW + 0x30, width)
        prepared += self.words(ROW + (0x18 if surface else 0x80), 2)
        prepared += self.words(ROW + 0x88, 1)
        for i in range(1 if surface else 2):
            prepared += self.words(BODIES + i * 100, 6)
        return dict(prepared_bits=prepared, **self.finish_sweeps(case))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--math-helper', type=Path)
    parser.add_argument('--reciprocal-helper', type=Path)
    args = parser.parse_args()
    if bool(args.math_helper) != bool(args.reciprocal_helper):
        parser.error('supply both --math-helper and --reciprocal-helper for wrapper preparation')
    inspect_client(args.client)
    kernel = NativeFriction(args.client)
    rng = random.Random(1513)
    cases = []
    for kind, width in [('surface', 6), ('pair', 12)]:
        for _ in range(512):
            case = dict(kind=kind, velocity=[rng.uniform(-10, 10) for _ in range(width)],
                        velocity_coefficients=[rng.uniform(-2, 2) for _ in range(width)],
                        impulse_response=[rng.uniform(-2, 2) for _ in range(width)],
                        rhs=rng.uniform(-5, 5), feedback=rng.uniform(-1, 1),
                        impulse=rng.uniform(-5, 5), normal_impulse=rng.uniform(-10, 10),
                        later_normal_impulse=rng.uniform(-100, 100),
                        negative_coefficient=rng.uniform(0, 2), positive_coefficient=rng.uniform(0, 2))
            cases.append(dict(input=case, **kernel.solve(case)))
        for normal in [0., -0.]:
            for negative in [0., -0., 1., -1.]:
                for positive in [0., -0., 1., -1.]:
                    case = dict(kind=kind, velocity=[0.] * width, velocity_coefficients=[0.] * width,
                                impulse_response=[0.] * width, rhs=0., feedback=1., impulse=0.,
                                normal_impulse=normal, later_normal_impulse=42.,
                                negative_coefficient=negative, positive_coefficient=positive)
                    cases.append(dict(input=case, **kernel.solve(case)))
    references = dict(format='wot-friction-reference-v1', cases=cases)
    if args.math_helper:
        from audit_d3dx_math_0922 import Oracle
        inputs = []
        for kind, count in [('surface', 1), ('pair', 2)]:
            for _ in range(256):
                properties = []
                for _ in range(count):
                    off = [rng.uniform(-.01, .01) for _ in range(3)]
                    properties.append(dict(center=[rng.uniform(-10, 10) for _ in range(3)],
                                           inverse_mass=rng.uniform(.01, 2),
                                           inverse_inertia=[[rng.uniform(.1, 2), off[0], off[1]],
                                                            [off[0], rng.uniform(.1, 2), off[2]],
                                                            [off[1], off[2], rng.uniform(.1, 2)]],
                                           free_motion=[rng.uniform(-5, 5) for _ in range(6)]))
                inputs.append(dict(kind=kind, properties=properties,
                                   axis=[rng.uniform(-1, 1) for _ in range(3)],
                                   anchor_a=[rng.uniform(-10, 10) for _ in range(3)],
                                   anchor_b=[rng.uniform(-10, 10) for _ in range(3)],
                                   inverse_dt=rng.uniform(10, 100), normal_impulse=rng.uniform(-10, 10),
                                   later_normal_impulse=rng.uniform(-100, 100),
                                   negative_coefficient=rng.uniform(0, 2), positive_coefficient=rng.uniform(0, 2),
                                   accumulators=[[rng.uniform(-1, 1) for _ in range(6)] for _ in range(count)]))
        preparations = []
        with Oracle(args.math_helper) as oracle:
            preparation = NativeFrictionPreparation(args.client, oracle)
            diagonals = []
            for case in inputs:
                values = preparation.begin(case)
                if values is None:
                    preparations.append(dict(input=case, **preparation.finish(case)))
                else:
                    preparations.append(dict(input=case, diagonal_bits=values))
                    diagonals.extend(values)
            output = subprocess.run([str(args.reciprocal_helper.resolve())],
                                    input=''.join('%d\n' % value for value in diagonals),
                                    text=True, capture_output=True, check=True, timeout=30,
                                    creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0))
            samples = [int(value) for value in output.stdout.splitlines()]
            if len(samples) != len(diagonals) or any(value < 0 or value > 0xffffffff for value in samples):
                raise ValueError('invalid friction RCPPS helper result')
            offset = 0
            for case in preparations:
                if case['input']['kind'] != 'pair':
                    continue
                if preparation.begin(case['input']) != case['diagonal_bits']:
                    raise ValueError('nondeterministic friction preparation diagonal')
                case['reciprocal_bits'] = samples[offset:offset + 4]
                offset += 4
                case.update(preparation.finish(case['input'], case['reciprocal_bits']))
            references.update(preparations=preparations, math_profile=oracle.profile,
                              math_version=oracle.version, reciprocal_provider='host_native_rcpps')
        print('Captured %d original friction wrapper preparations and four sweeps each' % len(preparations))
    args.output.write_text(json.dumps(references,
                                     allow_nan=False), encoding='utf-8')
    print('Captured %d frozen-bound friction cases and four sweeps each' % len(cases))


if __name__ == '__main__':
    main()
