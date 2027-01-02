#!/usr/bin/env python3
"""Read reviewed #1513 runtime globals from an explicitly selected process.

Read-only process access. No injection, debugging, process launch or writes.
The caller labels the observed client stage; values alone cannot prove it.
"""
import argparse
import ctypes
from ctypes import wintypes
import json
from pathlib import Path
import struct
from datetime import datetime, timezone

from inspect_client import inspect_client

FIELDS = (
    ('SLOPE_ROLL_RES_HULL_TILT_COSINE_SLACK', 0x2131b00),
    ('SLOPE_ROLL_RES_ARG_ONE', 0x2131b04),
    ('SLOPE_ROLL_RES_ARG_MAX', 0x2131b08),
    ('SLOPE_ROLL_RES_VAL_MAX', 0x2131b0c),
)

DYNAMICS_FLOAT_FIELDS = FIELDS + (
    ('ROLLER_FRICTION_GAIN_MIN',0x1a5b9f0),
    ('ROLLER_FRICTION_GAIN_MAX',0x1a5b9f4),
    ('ROLLER_FRICTION_ANGLE_MIN',0x1a5b9f8),
    ('ROLLER_FRICTION_ANGLE_MAX',0x1a5b9fc),
    ('TRACKED_FRICTION_MODIFIER_BROKEN',0x1a5ba00),
    ('TRACKED_FRICTION_MODIFIER_INTACT',0x1a5ba04),
    ('NORMAL_FORCE_EXCESS_MAX',0x1a5ba30),
    ('CONTACT_PENETRATION',0x1a5b9d4),
    ('RAIL_SLOPE_FACTOR_ARG_ONE',0x1a5ba38),
    ('RAIL_SLOPE_FACTOR_ARG_ZERO',0x2131b10),
    ('ROLLER_CORRECTION_EPSILON',0x1a5ba40),
)
DYNAMICS_BOOL=('APPLY_ROLLING_FRICTION_BY_CONSTRAINT',0x2131b14)
MATERIAL_MAP, GROUP_COUNT=0x21316f8,0x1a5b968

EXTRA_ROUTES=(
    (0xf6065d,0x174c864,'ROLLER_FRICTION_GAIN_MIN',0x1a5b9f0),
    (0xf6067e,0x174c880,'ROLLER_FRICTION_GAIN_MAX',0x1a5b9f4),
    (0xf6069f,0x174c89c,'ROLLER_FRICTION_ANGLE_MIN',0x1a5b9f8),
    (0xf606c0,0x174c8b8,'ROLLER_FRICTION_ANGLE_MAX',0x1a5b9fc),
    (0xf60555,0x174c764,'TRACKED_FRICTION_MODIFIER_BROKEN',0x1a5ba00),
    (0xf60576,0x174c788,'TRACKED_FRICTION_MODIFIER_INTACT',0x1a5ba04),
    (0xf60a1a,0x174cb48,'NORMAL_FORCE_EXCESS_MAX',0x1a5ba30),
    (0xf604bc,0x174c700,'CONTACT_PENETRATION',0x1a5b9d4),
    (0xf60b43,0x174cc40,'RAIL_SLOPE_FACTOR_ARG_ONE',0x1a5ba38),
    (0xf60b64,0x174cc5c,'RAIL_SLOPE_FACTOR_ARG_ZERO',0x2131b10),
    (0xf60b85,0x174cc78,'ROLLER_CORRECTION_EPSILON',0x1a5ba40),
)

def validate_dynamics_layout(image):
    """Verify all added key/setter destinations before reading live words."""
    if [(key,address) for _,_,key,address in EXTRA_ROUTES]!=list(DYNAMICS_FLOAT_FIELDS[4:]):
        raise ValueError('inconsistent Dynamics field declarations')
    for start,string,key,destination in EXTRA_ROUTES:
        expected=(b'\x68'+struct.pack('<I',string)+b'\x56\xe8'+struct.pack('<i',0x611350-(start+11))+
            b'\x83\xc4\x08\x84\xc0\x74\x0f\x68'+struct.pack('<I',0x14acde4)+b'\x68'+struct.pack('<I',destination)+
            b'\xe9'+struct.pack('<i',0xf60d99-(start+33)))
        if image.get_data(start-0x400000,len(expected))!=expected or image.get_data(string-0x400000,len(key)+1)!=key.encode('ascii')+b'\0':
            raise ValueError('Dynamics setter route changed: '+key)
    if image.get_data(0xf60bbd-0x400000,5)!=b'\x68'+struct.pack('<I',DYNAMICS_BOOL[1]) or image.get_data(0x174cc94-0x400000,len(DYNAMICS_BOOL[0])+1)!=DYNAMICS_BOOL[0].encode('ascii')+b'\0':
        raise ValueError('rolling-friction consumer-byte route changed')


def capture(pid, stage, dynamics=False):
    kernel = ctypes.WinDLL('kernel32', use_last_error=True)
    psapi = ctypes.WinDLL('psapi', use_last_error=True)
    kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    kernel.OpenProcess.restype = wintypes.HANDLE
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    kernel.CloseHandle.restype = wintypes.BOOL
    kernel.QueryFullProcessImageNameW.argtypes = [wintypes.HANDLE, wintypes.DWORD,
                                                wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD)]
    kernel.QueryFullProcessImageNameW.restype = wintypes.BOOL
    kernel.ReadProcessMemory.argtypes = [wintypes.HANDLE, ctypes.c_void_p, ctypes.c_void_p,
                                        ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
    kernel.ReadProcessMemory.restype = wintypes.BOOL
    psapi.EnumProcessModulesEx.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.HMODULE),
                                         wintypes.DWORD, ctypes.POINTER(wintypes.DWORD), wintypes.DWORD]
    psapi.EnumProcessModulesEx.restype = wintypes.BOOL
    handle = kernel.OpenProcess(0x410, False, pid)  # QUERY_INFORMATION | VM_READ
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        path = ctypes.create_unicode_buffer(32768)
        length = wintypes.DWORD(len(path))
        if not kernel.QueryFullProcessImageNameW(handle, 0, path, ctypes.byref(length)):
            raise ctypes.WinError(ctypes.get_last_error())
        executable = Path(path.value)
        if executable.name.lower() != 'worldoftanks.exe':
            raise ValueError('selected process is not WorldOfTanks.exe')
        inspect_client(executable.parent)
        modules = (wintypes.HMODULE * 1024)()
        needed = wintypes.DWORD()
        if not psapi.EnumProcessModulesEx(handle, modules, ctypes.sizeof(modules), ctypes.byref(needed), 3):
            raise ctypes.WinError(ctypes.get_last_error())
        if needed.value == 0 or needed.value > ctypes.sizeof(modules):
            raise ValueError('incomplete process module enumeration')
        base = modules[0]

        def read(address, count):
            buffer = ctypes.create_string_buffer(count)
            received = ctypes.c_size_t()
            if not kernel.ReadProcessMemory(handle, address, buffer, count, ctypes.byref(received)):
                raise ctypes.WinError(ctypes.get_last_error())
            if received.value != count:
                raise ValueError('partial memory read')
            return buffer.raw

        # Verify live instruction anchors as well as the executable on disk.
        import pefile
        image = pefile.PE(str(executable))
        preferred = image.OPTIONAL_HEADER.ImageBase
        anchors=[0xf60a3b, 0xf60a5c, 0xf60a7d, 0xf60a9e]
        if dynamics:
            validate_dynamics_layout(image)
            anchors += [a for a,_,_,_ in EXTRA_ROUTES]+[0xf60bb8,0xf600dd]
        for address in anchors:
            rva = address - preferred
            if read(base + rva, 12) != image.get_data(rva, 12):
                raise ValueError('live runtime setter anchor differs at %x' % address)
        fields=DYNAMICS_FLOAT_FIELDS if dynamics else FIELDS
        def snapshot():
            result=[read(base+address-preferred,4) for _,address in fields]
            if dynamics:
                result += [read(base+DYNAMICS_BOOL[1]-preferred,1),
                    read(base+GROUP_COUNT-preferred,4),read(base+MATERIAL_MAP-preferred,1024)]
            return result
        raw=snapshot()
        if raw!=snapshot():raise ValueError('runtime globals changed during capture; retry')
        values = []
        for index, (key, address) in enumerate(fields):
            word = raw[index]
            value = struct.unpack('<f', word)[0]
            import math
            if not math.isfinite(value):
                raise ValueError('non-finite live runtime parameter: ' + key)
            values.append(dict(key=key, address=hex(base + address - preferred),
                               bits=struct.unpack('<I', word)[0], value=value))
        result=dict(format='wot-live-physics-runtime-v1', client_build='wot-0.9.22.0.1-cn-1513',
                    pid=pid, executable=str(executable), image_base=hex(base),
                    captured_at=datetime.now(timezone.utc).isoformat(),
                    stage_label=stage, stage_source='caller_observation', values=values)
        if dynamics:
            key,address=DYNAMICS_BOOL;byte=raw[len(fields)][0]
            values.append(dict(key=key,address=hex(base+address-preferred),bits=byte,value=bool(byte)))
            count=struct.unpack('<I',raw[len(fields)+1])[0]
            entries=list(struct.unpack('<256i',raw[len(fields)+2]))
            if count>0x7fffffff or any(v < -1 or (v>=0 and v>=count) for v in entries):
                raise ValueError('live ground map exceeds declared group count')
            result.update(format='wot-live-dynamics-globals-v1',state_scope='observed_process_globals',
                consistency='repeat_bytes_match',ground_materials=dict(
                    address=hex(base+MATERIAL_MAP-preferred),entries=entries,
                    group_count=dict(address=hex(base+GROUP_COUNT-preferred),value=count)))
        return result
    finally:
        kernel.CloseHandle(handle)


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('--pid', type=int, required=True)
    parser.add_argument('--stage', required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--dynamics',action='store_true',help='capture complete selected-machine globals and ground map')
    args = parser.parse_args()
    result = capture(args.pid, args.stage,args.dynamics)
    args.output.write_text(json.dumps(result, indent=2, allow_nan=False) + '\n', encoding='utf-8')
    for value in result['values']:
        print('%s = %r (bits %08x)' % (value['key'], value['value'], value['bits']))


if __name__ == '__main__':
    main()
