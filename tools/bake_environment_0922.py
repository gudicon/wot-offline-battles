#!/usr/bin/env python3
"""Export #1513 integer terrain samples, preserved holes and bounded BWWa cells.

The Rust sampler uses explicit bilinear interpolation. This export does not
establish native terrain topology, hole-bit lookup or water-alpha semantics.
"""
import argparse
import importlib.util
import io
import json
import math
import os
from pathlib import Path
import struct
import sys
import tempfile
import zipfile
import zlib

from PIL import Image
from bake_navigation_0922 import VENDOR_ROOT, processed_height_chunks, bwwa_contains
from inspect_client import inspect_client
from space_bin_0922 import CompiledSpace


MAX_HOLE_BYTES = 2 * 1024 * 1024 + 16


def decode_heights(payload):
    if len(payload) < 36 or payload[:4] != b'hmp\0':
        raise ValueError('invalid #1513 heightfield header')
    width, height, compression, version = struct.unpack_from('<4I', payload, 4)
    if compression != 0 or version != 4:
        raise ValueError('unsupported #1513 heightfield encoding')
    if (not 6 <= width <= 1029 or not 6 <= height <= 1029
            or (width - 5) & (width - 6) or (height - 5) & (height - 6)):
        raise ValueError('invalid heightfield dimensions')
    with Image.open(io.BytesIO(payload[36:])) as image:
        if image.format != 'PNG' or image.mode != 'RGBA' or image.size != (width, height):
            raise ValueError('heightfield PNG does not match its header or RGBA encoding')
        raw = image.tobytes()
    values = [value for (value,) in struct.iter_unpack('<i', raw)]
    if len(values) != width * height:
        raise ValueError('invalid heightfield sample count')
    return {'width': width, 'height': height, 'heights_mm': values}


def decode_holes(payload):
    """Preserve validated row-packed bytes; do not guess their native bit order."""
    if len(payload) < 12 or payload[:8] != b'\0piz\x21\x90\xaf\x42':
        raise ValueError('unsupported hole-mask container')
    size = struct.unpack_from('<I', payload, 8)[0]
    if not 16 < size <= MAX_HOLE_BYTES:
        raise ValueError('invalid hole-mask decoded size')
    decoder = zlib.decompressobj()
    raw = decoder.decompress(payload[12:], size + 1)
    if len(raw) != size or not decoder.eof or decoder.unused_data or decoder.unconsumed_tail:
        raise ValueError('invalid compressed hole-mask size or trailing data')
    magic, width, height, version = struct.unpack_from('<4s3I', raw)
    if magic != b'hol\0' or version != 1 or not 0 < width <= 4096 or not 0 < height <= 4096:
        raise ValueError('unsupported hole-mask header')
    expected = ((width + 7) // 8) * height
    if len(raw) != 16 + expected:
        raise ValueError('hole-mask dimensions do not match its data')
    return {'width': width, 'height': height, 'bytes': list(raw[16:])}


def water_cells(records, cells):
    result = []
    for record_id, record in enumerate(records):
        first, last = int(record['start_id']), int(record['end_id'])
        if first < 0 or last < first or last > len(cells):
            raise ValueError('invalid BWWa cell range')
        position = tuple(float(v) for v in record['position'])
        orientation = float(record['orientation'])
        if len(position) != 3 or not all(math.isfinite(v) for v in position + (orientation,)):
            raise ValueError('non-finite BWWa transform')
        for cell_id in range(first, last):
            cell = tuple(float(v) for v in cells[cell_id])
            if len(cell) != 6 or not all(math.isfinite(v) for v in cell) or any(cell[i] > cell[i+3] for i in range(3)):
                raise ValueError('invalid BWWa bounds')
            if cell[0] == cell[3] or cell[2] == cell[5]:
                raise ValueError('empty BWWa footprint')
            result.append({'record_id': record_id, 'cell_id': cell_id,
                           'position': position, 'orientation': orientation,
                           'bounds': [cell[:3], cell[3:]]})
    return result


def export_environment(client_root, map_name, output):
    if not map_name or len(map_name) > 96 or any(c not in 'abcdefghijklmnopqrstuvwxyz0123456789_' for c in map_name):
        raise ValueError('map must be a geometry name, not a path')
    client_root = Path(client_root).resolve()
    inspect_client(client_root)
    package_path = client_root / 'res' / 'packages' / (map_name + '.pkg')
    with zipfile.ZipFile(package_path) as package:
        space_data = package.read('spaces/%s/space.bin' % map_name)
        terrain = CompiledSpace(space_data).terrain_info_0920()
        if terrain.chunk_size != 100.0:
            raise ValueError('unsupported terrain chunk size')
        if VENDOR_ROOT not in sys.path:
            sys.path.insert(0, VENDOR_ROOT)
        from wot_space_bin_utils import CompiledSpace as VendorSpace
        water = VendorSpace(io.BytesIO(space_data), '0.9.22.0.1', 'RU', ['BWWa']).sections['BWWa']._data
        chunks = []
        seen = set()
        for coordinate, member, unused_size in processed_height_chunks(package, map_name):
            if coordinate in seen:
                raise ValueError('duplicate terrain chunk')
            seen.add(coordinate)
            x, z = coordinate
            min_x, max_x, min_z, max_z = terrain.bounds
            if not min_x <= x <= max_x or not min_z <= z <= max_z:
                raise ValueError('terrain chunk outside compiled bounds')
            with zipfile.ZipFile(io.BytesIO(package.read(member))) as block:
                chunk = decode_heights(block.read('terrain2/heights'))
                chunk['coordinate'] = coordinate
                chunk['holes'] = decode_holes(block.read('terrain2/holes')) if 'terrain2/holes' in block.namelist() else None
                chunks.append(chunk)
        if not chunks:
            raise ValueError('map has no decoded terrain chunks')
        # BWT2 can name absent chunks; do not synthesize them. Queries must report missing terrain.
        asset = {'format': 'wot-environment-prototype-v1',
                 'identity': {'client_build': 'wot-0.9.22.0.1-cn-1513', 'map': map_name},
                 'chunk_size': terrain.chunk_size, 'bounds': terrain.bounds,
                 'chunks': chunks, 'water_cells': water_cells(water['1'], water['2'])}
    output = Path(output).resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(mode='w', encoding='utf-8', newline='\n', dir=output.parent,
                                         prefix=output.name + '.', suffix='.tmp', delete=False) as handle:
            temporary = Path(handle.name)
            json.dump(asset, handle, separators=(',', ':'), allow_nan=False)
            handle.write('\n')
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temporary, output)
        temporary = None
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)
    return asset


def reference_queries(asset):
    """Independent Python-side sampling law for local Rust interoperability audits.

    Height interpolation follows the existing #1513 navigation-bake adapter;
    water uses its reviewed record-local predicate. Neither proves native parity.
    """
    chunks = {tuple(c['coordinate']): c for c in asset['chunks']}

    def query(x, z):
        coordinate = math.floor(x/100), math.floor(z/100)
        chunk = chunks.get(coordinate)
        height, surface, status = None, None, 'missing_terrain'
        if chunk:
            width, rows = chunk['width'], chunk['height']
            ix = 2 + (x-coordinate[0]*100)*(width-5)/100
            iz = 2 + (z-coordinate[1]*100)*(rows-5)/100
            x0, z0 = math.floor(ix), math.floor(iz)
            fx, fz = ix-x0, iz-z0
            def sample(x, z):
                return chunk['heights_mm'][z*width+x]/1000
            height = ((sample(x0,z0)*(1-fx)+sample(x0+1,z0)*fx)*(1-fz)
                      +(sample(x0,z0+1)*(1-fx)+sample(x0+1,z0+1)*fx)*fz)
            status = 'unreviewed_holes' if chunk['holes'] is not None else 'heightfield_sample'
        for cell in asset['water_cells']:
            bounds = tuple(cell['bounds'][0])+tuple(cell['bounds'][1])
            if bwwa_contains(cell, bounds, x, z):
                surface = cell['position'][1] if surface is None else max(surface, cell['position'][1])
        depth = None if status != 'heightfield_sample' else (0 if surface is None else max(0, surface-height))
        return {'map': asset['identity']['map'], 'x': x, 'z': z, 'height': height,
                'status': status, 'water_surface': surface, 'water_depth': depth}

    for chunk in asset['chunks']:
        for dx, dz in ((0,0),(31.25,68.75),(99.999,0.001)):
            yield query(chunk['coordinate'][0]*100+dx,chunk['coordinate'][1]*100+dz)
    for cell in asset['water_cells']:
        cosine, sine = math.cos(cell['orientation']), math.sin(cell['orientation'])
        x = (cell['bounds'][0][0]+cell['bounds'][1][0])/2
        z = (cell['bounds'][0][2]+cell['bounds'][1][2])/2
        yield query(cell['position'][0]+x*cosine-z*sine,cell['position'][2]+x*sine+z*cosine)


def export_all_environment(client_root, output):
    schema_path = Path(__file__).resolve().parents[1] / 'src/res/scripts/client/gui/mods/offline_lan_0922/navigation_graph_schema.py'
    spec = importlib.util.spec_from_file_location('_environment_map_schema', schema_path)
    schema = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(schema)
    output = Path(output)
    report, cases = [], []
    for map_name in schema.SUPPORTED_MAPS:
        asset = export_environment(client_root, map_name, output/(map_name+'.json'))
        cases.extend(reference_queries(asset))
        entry = {'map': map_name, 'chunks': len(asset['chunks']),
                 'hole_chunks': sum(c['holes'] is not None for c in asset['chunks']),
                 'water_cells': len(asset['water_cells'])}
        report.append(entry)
        print(json.dumps(entry), flush=True)
    (output/'references.json').write_text(json.dumps({'cases': cases}, separators=(',', ':'), allow_nan=False)+'\n', encoding='utf-8')
    (output/'audit.json').write_text(json.dumps({'maps': report, 'cases': len(cases)}, indent=2)+'\n', encoding='utf-8')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', required=True)
    maps = parser.add_mutually_exclusive_group(required=True)
    maps.add_argument('--map')
    maps.add_argument('--all', action='store_true')
    parser.add_argument('--output', required=True)
    args = parser.parse_args()
    if args.all:
        export_all_environment(args.client, args.output)
        return
    asset = export_environment(args.client, args.map, args.output)
    print(json.dumps({'identity': asset['identity'], 'height_chunks': len(asset['chunks']),
                      'hole_chunks_unreviewed': sum(c['holes'] is not None for c in asset['chunks']),
                      'water_cells': len(asset['water_cells']), 'gameplay_ready': False}))


if __name__ == '__main__':
    main()
