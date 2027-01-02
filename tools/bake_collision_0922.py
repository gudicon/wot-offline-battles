#!/usr/bin/env python3
"""Export authored #1513 static BSP triangles for the Rust geometry prototype.

This is not a complete gameplay map. Terrain, water and collision-mask semantics
are intentionally reported as missing, not replaced by empty geometry or
render-model proxies. A destructible's rubble is exported beside it under its
own marked id; bake_destructible_scene_0922.py names the items. Output stays
local to the user.
"""
import argparse
import json
import math
import os
from pathlib import Path
import struct
import tempfile
import zipfile

from bake_navigation_0922 import PackageVFS, _compiled_models, _transform_0922
from bw_primitives_geometry import _sections
from inspect_client import inspect_client


HEADER = struct.Struct('<8sQI')
RECORD = struct.Struct('<9fII')
MAX_TRIANGLES = 10_000_000
# Set in an instance id for the collider which replaces a broken instance.
BROKEN_INSTANCE = 0x80000000
MODEL_TYPE_DESTRUCTIBLE = 2
NO_MODEL = 0xffffffff
NORMAL_DESTRUCTIBLE_KINDS = range(71, 87)
# A tree without triangles keeps the box which no point has ever extended.
EMPTY_BSP_BOUNDS = struct.unpack('<6f', struct.pack('<6I', *[0x7F7FFFFF] * 3 + [0xFF7FFFFF] * 3))


def bsp_records(data):
    """Yield triangles with their BSP material index, resolved by material_flags."""
    if len(data) < 16:
        raise ValueError('truncated BSP header')
    magic = struct.unpack_from('<I', data)[0]
    if magic & 0x00FFFFFF != 0x00505342:
        raise ValueError('invalid BSP magic')
    version = magic >> 24
    if version == 0:
        count = struct.unpack_from('<I', data, 4)[0]
        offset = 16
        if offset + count * 40 > len(data):
            raise ValueError('truncated BSP v0 triangles')
    elif version == 2:
        if len(data) < 60 or struct.unpack_from('<3I', data, 4) != (16, 40, 40):
            raise ValueError('invalid BSP v2 ABI')
        count, nodes, shared = struct.unpack_from('<3I', data, 16)
        offset = 60
        if not nodes or offset + count * 40 + shared * 4 + nodes * 40 != len(data):
            raise ValueError('invalid BSP v2 size')
        bounds = struct.unpack_from('<6f', data, 28)
        empty = not count and bounds == EMPTY_BSP_BOUNDS
        if not empty and (not all(math.isfinite(v) for v in bounds) or
                          any(bounds[i] > bounds[i + 3] for i in range(3))):
            raise ValueError('invalid BSP v2 bounds')
    else:
        raise ValueError('unsupported BSP version %d' % version)
    if count > MAX_TRIANGLES:
        raise ValueError('BSP triangle count exceeds the resource limit')
    for index in range(count):
        values = struct.unpack_from('<9fHH', data, offset + index * 40)
        yield (values[:3], values[3:6], values[6:9]), values[9]


def material_flags(materials):
    """Map one compiled model's BSP material indices to native collision flags.

    One BSP file is shared by several compiled models: every intact module of a
    building and every wreck names only its own indices. The remaining triangles
    belong to those other models and are not part of this one.
    """
    flags = {}
    for row in materials:
        index, value = int(row['material_index']), int(row['flags'])
        if not 0 <= value <= 0xffff or flags.setdefault(index, value) != value:
            raise ValueError('ambiguous collider material %d' % index)
    return flags


def broken_models(bsmo, model_id):
    """The compiled replacement of a destructible model, if it has a collider."""
    info = bsmo['model_info_items'][model_id]
    if int(info['type']) != MODEL_TYPE_DESTRUCTIBLE:
        return ()
    replacement = int(bsmo['fragile_model_info_items'][
        int(info['info_index'])]['destroyed_model_index'])
    if replacement == NO_MODEL:
        return ()
    collider = bsmo['models_colliders'][replacement]
    if int(collider['bsp_material_kind_begin']) == NO_MODEL:
        return ()
    return (replacement,)


def valid_triangle(vertices):
    if not all(math.isfinite(v) for p in vertices for v in p):
        return False
    a, b, c = vertices
    u = [b[i] - a[i] for i in range(3)]
    v = [c[i] - a[i] for i in range(3)]
    cross = (u[1] * v[2] - u[2] * v[1],
             u[2] * v[0] - u[0] * v[2],
             u[0] * v[1] - u[1] * v[0])
    return any(value != 0.0 for value in cross)


def export_collision(client_root, map_name, output):
    client_root = Path(client_root).resolve()
    if not map_name or any(c not in 'abcdefghijklmnopqrstuvwxyz0123456789_' for c in map_name):
        raise ValueError('map must be a geometry name, not a path')
    # Validate the actual supplied installation, rather than trusting its folder name.
    inspection = inspect_client(client_root)
    identity = json.dumps({'client_build': 'wot-0.9.22.0.1-cn-1513', 'map': map_name}, sort_keys=True, separators=(',', ':')).encode('utf-8')
    packages = client_root / 'res' / 'packages'
    with zipfile.ZipFile(packages / (map_name + '.pkg')) as archive:
        unused_world, compiled = _compiled_models(archive.read('spaces/%s/space.bin' % map_name))
    bsmo = compiled.sections['BSMO']._data
    bsmi = compiled.sections['BSMI']
    strings = compiled.sections['BWST']
    transforms = bsmi._data['transforms']
    model_ids = list(bsmi.model_ids())
    masks = bsmi._data['visibility_masks']
    if len(transforms) != len(model_ids) or len(masks) != len(model_ids):
        raise ValueError('BSMI identity/transform/visibility counts disagree')
    output = Path(output).resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    manifest = {
        'format': 'wot-static-collision-prototype-v4',
        'client_build': 'wot-0.9.22.0.1-cn-1513',
        'map': map_name,
        'gameplay_ready': False,
        'missing': ['terrain', 'water', 'vehicle_geometry'],
        'triangle_count': 0,
        'invalid_triangle_count': 0,
        'no_authored_collision_count': 0,
        'triangles_of_other_models': 0,
        'unresolved': [],
        'instances': [],
        'client_version': inspection['version'],
    }
    vfs = PackageVFS(str(packages))
    cache = {}

    def write_shape(handle, instance_id, model_id, transform):
        collider = bsmo['models_colliders'][model_id]
        broken = bool(instance_id & BROKEN_INSTANCE)
        resource = strings.get(collider['bsp_section_name_fnv'])
        if not resource:
            if not broken:
                manifest['no_authored_collision_count'] += 1
            return
        if not resource.endswith('.primitives'):
            raise ValueError('unsupported collider resource: %s' % resource)
        resource = resource[:-len('.primitives')] + '.primitives_processed'
        if resource not in cache:
            try:
                sections = _sections(vfs.read(resource))
            except KeyError:
                cache[resource] = None
                manifest['unresolved'].append({'resource': resource, 'reason': 'missing_resource'})
            else:
                if 'bsp2' not in sections:
                    cache[resource] = None
                    manifest['unresolved'].append({'resource': resource, 'reason': 'missing_bsp2'})
                else:
                    cache[resource] = list(bsp_records(sections['bsp2']))
        records = cache[resource]
        if records is None:
            return
        first = int(collider['bsp_material_kind_begin'])
        last = int(collider['bsp_material_kind_end'])
        if first < 0 or last < first or last >= len(bsmo['bsp_material_kinds']):
            raise ValueError('invalid collider material range')
        materials = bsmo['bsp_material_kinds'][first:last + 1]
        flags = material_flags(materials)
        if broken:
            # The client controller reports the item broken, so its own normal
            # material no longer collides. Rubble of another kind stays.
            flags = dict((index, value) for index, value in flags.items()
                         if value >> 8 not in NORMAL_DESTRUCTIBLE_KINDS)
        start = manifest['triangle_count']
        for local, material in records:
            if material not in flags:
                manifest['triangles_of_other_models'] += 1
                continue
            transformed = tuple(_transform_0922(transform, p) for p in local)
            if not valid_triangle(transformed):
                manifest['invalid_triangle_count'] += 1
                continue
            # Validate the serialized float32 vertices as well: quantization can collapse a tiny face.
            record = RECORD.pack(*(v for p in transformed for v in p), instance_id, flags[material])
            quantized = struct.unpack_from('<9f', record)
            if not valid_triangle((quantized[:3], quantized[3:6], quantized[6:9])):
                manifest['invalid_triangle_count'] += 1
                continue
            handle.write(record)
            manifest['triangle_count'] += 1
            if manifest['triangle_count'] > MAX_TRIANGLES:
                raise ValueError('map triangle count exceeds the Rust reader limit')
        manifest['instances'].append({
            'id': instance_id, 'model_id': model_id, 'resource': resource,
            'model_type': bsmo['model_info_items'][model_id]['type'],
            'first_triangle': start, 'triangle_count': manifest['triangle_count'] - start,
            'materials': materials,
        })

    temporary = None
    try:
        with tempfile.NamedTemporaryFile(mode='w+b', dir=output.parent, prefix=output.name + '.', suffix='.tmp', delete=False) as handle:
            temporary = Path(handle.name)
            handle.write(HEADER.pack(b'WOTCOLL4', 0, len(identity)))
            handle.write(identity)
            for instance_id, (model_id, transform, mask) in enumerate(zip(model_ids, transforms, masks)):
                if not mask & 1:  # Compiled CTF visibility; other modes are not exported.
                    continue
                if model_id < 0 or model_id >= len(bsmo['models_colliders']):
                    raise ValueError('BSMI references an invalid collider')
                for owner, shape in ((instance_id, model_id),) + tuple(
                        (instance_id | BROKEN_INSTANCE, replacement)
                        for replacement in broken_models(bsmo, model_id)):
                    write_shape(handle, owner, shape, transform)
            if not manifest['triangle_count']:
                raise ValueError('map has no decoded authored collision triangles')
            handle.seek(0)
            handle.write(HEADER.pack(b'WOTCOLL4', manifest['triangle_count'], len(identity)))
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temporary, output)
        temporary = None
        # Sidecar is inspection evidence, not a gameplay completeness certificate.
        output.with_suffix(output.suffix + '.json').write_text(json.dumps(manifest, indent=2, sort_keys=True) + '\n', encoding='utf-8')
    finally:
        vfs.close()
        if temporary is not None:
            temporary.unlink(missing_ok=True)
    return manifest


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', required=True)
    parser.add_argument('--map', required=True)
    parser.add_argument('--output', required=True)
    args = parser.parse_args()
    result = export_collision(args.client, args.map, args.output)
    print(json.dumps({key: value for key, value in result.items() if key != 'instances'}, indent=2))


if __name__ == '__main__':
    main()
