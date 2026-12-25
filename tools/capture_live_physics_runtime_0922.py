#!/usr/bin/env python3
"""Read four reviewed #1513 runtime words from an explicitly selected process.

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


def capture(pid, stage):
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
        for address in [0xf60a3b, 0xf60a5c, 0xf60a7d, 0xf60a9e]:
            rva = address - preferred
            if read(base + rva, 12) != image.get_data(rva, 12):
                raise ValueError('live runtime setter anchor differs at %x' % address)
        raw = read(base + FIELDS[0][1] - preferred, 16)
        values = []
        for index, (key, address) in enumerate(FIELDS):
            word = raw[index * 4:index * 4 + 4]
            value = struct.unpack('<f', word)[0]
            import math
            if not math.isfinite(value):
                raise ValueError('non-finite live runtime parameter: ' + key)
            values.append(dict(key=key, address=hex(base + address - preferred),
                               bits=struct.unpack('<I', word)[0], value=value))
        return dict(format='wot-live-physics-runtime-v1', client_build='wot-0.9.22.0.1-cn-1513',
                    pid=pid, executable=str(executable), image_base=hex(base),
                    captured_at=datetime.now(timezone.utc).isoformat(),
                    stage_label=stage, stage_source='caller_observation', values=values)
    finally:
        kernel.CloseHandle(handle)


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('--pid', type=int, required=True)
    parser.add_argument('--stage', required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    result = capture(args.pid, args.stage)
    args.output.write_text(json.dumps(result, indent=2, allow_nan=False) + '\n', encoding='utf-8')
    for value in result['values']:
        print('%s = %r (bits %08x)' % (value['key'], value['value'], value['bits']))


if __name__ == '__main__':
    main()
