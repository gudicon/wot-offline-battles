#!/usr/bin/env python3
"""Export exact #1513 PE-loader initial globals, not effective game configuration.

No game process runs. Later wg_setupPhysicsParam/wg_setupGroundMaterialsMap
calls can override these fields; their existence must not be inferred away.
"""
import argparse
import json
from pathlib import Path
import struct

from inspect_client import inspect_client

ARG_ONE = 0x1a5ba38
ARG_ZERO = 0x2131b10
MATERIAL_MAP = 0x21316f8
GROUP_COUNT = 0x1a5b968


def image_initial_bytes(image, address, size):
    relative = address - image.OPTIONAL_HEADER.ImageBase
    sections = [section for section in image.sections
                if section.VirtualAddress <= relative and relative + size <=
                section.VirtualAddress + section.Misc_VirtualSize]
    if len(sections) != 1:
        raise ValueError('initial-state range is not inside one PE section')
    section = sections[0]
    offset = relative - section.VirtualAddress
    name = section.Name.rstrip(b'\0').decode('ascii')
    if offset + size <= section.SizeOfRawData:
        data = image.get_data(relative, size)
        if len(data) != size:
            raise ValueError('truncated initialized PE section')
        storage = 'section_raw_data'
    elif offset >= section.SizeOfRawData:
        data = bytes(size)
        storage = 'section_zero_fill'
    else:
        raise ValueError('initial-state range straddles raw and zero-fill storage')
    return data, dict(section=name, storage=storage)


def initial_word(image, address):
    data, origin = image_initial_bytes(image, address, 4)
    return dict(address=address, word=struct.unpack('<I', data)[0], **origin)


def export_initial_state(client):
    inspect_client(client)
    import pefile
    image = pefile.PE(str(client / 'WorldOfTanks.exe'))
    if image.FILE_HEADER.Machine != 0x14c or image.OPTIONAL_HEADER.ImageBase != 0x400000:
        raise ValueError('unsupported runtime-parameter image')
    for address, expected in [
        (0xf600dd, '8b0485f8161302'),
        (0xf60b55, '68e4cd4a016838baa501'),
        (0xf60b76, '68e4cd4a0168101b1302'),
    ]:
        if image.get_data(address - 0x400000, len(bytes.fromhex(expected))) != bytes.fromhex(expected):
            raise ValueError('runtime-global producer/consumer anchor mismatch: %x' % address)
    data, origin = image_initial_bytes(image, MATERIAL_MAP, 256 * 4)
    return dict(format='wot-physics-runtime-initial-v1',
                client_build='wot-0.9.22.0.1-cn-1513',
                state_scope='pe_loader_initial_state',
                image_base=image.OPTIONAL_HEADER.ImageBase,
                architecture='x86',
                rail=dict(arg_one=initial_word(image, ARG_ONE),
                          arg_zero=initial_word(image, ARG_ZERO)),
                ground_materials=dict(address=MATERIAL_MAP,
                                      entries=list(struct.unpack('<256i', data)),
                                      group_count=initial_word(image, GROUP_COUNT), **origin))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    result = export_initial_state(args.client)
    args.output.write_text(json.dumps(result, indent=2, allow_nan=False) + '\n', encoding='utf-8')
    print('Exported PE-loader initial Rail globals and 256-entry material map; later overrides remain explicit')


if __name__ == '__main__':
    main()
