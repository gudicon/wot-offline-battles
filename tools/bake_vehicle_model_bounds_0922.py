#!/usr/bin/env python3
"""Export #1513 NodelessModel bounds with an explicit BSP cache state.

The Visual loader has different fresh/cached BSP paths. This exporter does not
guess which path an existing game process took. It never launches that process.
"""
import argparse
import json
import math
from pathlib import Path
import struct

from bake_vehicle_geometry_0922 import Resources, normalize, vector
from bake_vehicles_0922 import scalar, section
from bake_collision_0922 import EMPTY_BSP_BOUNDS, bsp_records
from bw_primitives_geometry import _sections
from inspect_client import inspect_client
from packed_xml import read_packed_xml


def f32(value):
    return struct.unpack('<f', struct.pack('<f', value))[0]


def loaded_bounds(visual, bsp, *, bsp_cache_hit):
    """0x97873f..0x97886a, restricted to valid, present BSP v2 bounds.

    A fresh embedded bsp2 returns true from loadBSPTreeNoCache, suppressing the
    union. A BSP cache hit returns false and enables the union. Model-cache
    hits reuse the already constructed model instead of invoking this loader.
    """
    for bounds in (visual, bsp):
        if len(bounds) != 2 or any(len(v) != 3 for v in bounds):
            raise ValueError('invalid loader bounds shape')
        if any(not math.isfinite(v) for p in bounds for v in p):
            raise ValueError('nonfinite loader bounds')
        if any(bounds[0][i] > bounds[1][i] for i in range(3)):
            raise ValueError('inverted loader bounds')
    if type(bsp_cache_hit) is not bool:
        raise ValueError('BSP cache state must be explicit')
    if not bsp_cache_hit:
        return [list(p) for p in visual]
    # Native comparisons preserve the Visual operand on equality (signed zero).
    return [[bsp[0][i] if visual[0][i] > bsp[0][i] else visual[0][i] for i in range(3)],
            [bsp[1][i] if bsp[1][i] > visual[1][i] else visual[1][i] for i in range(3)]]


def bounding_radius(bounds):
    """getBoundingBox's third tuple item, 0xf44b12..0xf44b66.

    This is the larger of the two corner norms, not an AABB half diagonal.
    Keep the original scalar SSE summation order for asymmetric boxes.
    """
    minimum, maximum = bounds
    square = lambda v: f32(v * v)
    lo = f32(f32(square(minimum[1]) + square(minimum[0])) + square(minimum[2]))
    hi = f32(f32(square(maximum[0]) + square(maximum[1])) + square(maximum[2]))
    return f32(math.sqrt(max(lo, hi)))


def model_bounds(resources, model, *, bsp_cache_hit):
    model = normalize(model)
    if model.startswith('vehicles/russian/r00_placeholder/'):
        raise ValueError('retired placeholder vehicle model')
    root = read_packed_xml(resources.read(model))
    visual = normalize(scalar(root, 'nodelessVisual'))
    # VisualLoader first tries a separate _bsp.visual resource. That branch is
    # outside this embedded-bsp2 producer; never silently treat it as absent.
    if visual + '_bsp.visual_processed' in resources.index:
        raise ValueError('separate BSP visual requires its own loader path')
    definition = read_packed_xml(resources.read(visual + '.visual_processed'))
    if any(k == b'primitivesName' for k, _ in definition.children):
        raise ValueError('unreviewed visual primitive resource override')
    box = section(definition, 'boundingBox')
    authored = [vector(box, 'min', 3), vector(box, 'max', 3)]
    payload = _sections(resources.read(visual + '.primitives_processed'))['bsp2']
    # Validate the complete BSP header/record budget before trusting its box.
    count = sum(1 for _ in bsp_records(payload))
    if struct.unpack_from('<I', payload)[0] != 0x02505342:
        raise ValueError('native bounds producer requires BSP v2')
    values = struct.unpack_from('<6f', payload, 28)
    bsp = [list(values[:3]), list(values[3:])]
    # The fixed turrets of two vehicles have no triangles. A union with their
    # never extended box is the Visual box, so both cache states give that one.
    result = loaded_bounds(authored, authored if values == EMPTY_BSP_BOUNDS else bsp,
                           bsp_cache_hit=bsp_cache_hit)
    return dict(model=model, visual=visual, bsp_cache_hit=bsp_cache_hit,
                visual_bounds=authored, bsp_header_bounds=bsp,
                bounds=result, radius=bounding_radius(result))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--model', action='append', required=True)
    parser.add_argument('--bsp-cache-state', choices=('fresh', 'cached'), required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    resources = Resources(args.client / 'res/packages')
    try:
        result = [model_bounds(resources, model, bsp_cache_hit=args.bsp_cache_state == 'cached')
                  for model in args.model]
    finally:
        resources.close()
    args.output.write_text(json.dumps(dict(format='wot-model-loader-bounds-v1',
        client_build='wot-0.9.22.0.1-cn-1513', models=result), indent=2))


if __name__ == '__main__':
    main()
