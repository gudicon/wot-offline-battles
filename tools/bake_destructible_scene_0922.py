#!/usr/bin/env python3
"""Export #1513 destructible identities and strengths for the Rust server.

The map's reviewed catalog (bake_destructibles_0922.py) names every item whose
native chunk/item identity is unambiguous. This tool joins those items with the
instances of the matching WOTCOLL4 export and with stock health values. Items
the catalog does not resolve are left out and stay solid. Output stays local.
"""
import argparse
import io
import json
import math
from pathlib import Path
import zipfile

from bake_destructibles_0922 import (
    CompiledSpace, DECODER_REGION, DECODER_VERSION, bake_compiled_map, native_wires)
from bake_navigation_0922 import _transform_0922
from packed_xml import read_packed_xml

CLIENT_BUILD = 'wot-0.9.22.0.1-cn-1513'
FIRST_MODULE_KIND = 73
# The working sensor's vegetation gate: bushes and grass (health below 10) are
# driven through, and Christmas trees (40000) cannot be felled.
TREE_HEALTH = (10, 1000)


def _values(element):
    return dict((name.decode(), value) for name, value in element.children)


def _text(value):
    value = value.value
    return value.decode() if isinstance(value, bytes) else str(value)


def strengths(data):
    """Read health as DestructiblesCache does, by exact descriptor filename."""
    root = _values(read_packed_xml(data))
    items = {}
    for section in ('trees', 'fallingAtoms', 'fragiles', 'structures'):
        for name, entry in root[section].value.children:
            row = _values(entry.value)
            filename = _text(row['filename']).replace('\\', '/').strip()
            if section == 'structures':
                modules = [_values(module.value) for _, module in row['modules'].value.children]
                modules.sort(key=lambda module: _text(module['matName']))
                health = [int(_text(module['health'])) for module in modules]
                correction = 0.
                physics = None
            else:
                health = int(_text(row['health']))
                correction = (float(_text(row['kineticDamageCorrection']))
                              if 'kineticDamageCorrection' in row else 0.)
                physics = ([float(value) for value in _text(row['physicParams']).split()]
                           if section == 'trees' else None)
                if physics is not None and len(physics) != 7:
                    raise ValueError('invalid fall parameters: ' + filename)
            items[filename] = (health, correction, physics)
    loss = _text(root['projectilePiercingPowerReduction'].value.children[0][1]).split()
    for _, value in root['projectilePiercingPowerReduction'].value.children:
        if _text(value).split() != loss:
            raise ValueError('shell reduction differs between materials')
    if len(loss) != 2 or float(loss[0]) != 0.:
        raise ValueError('shell reduction is not a fixed loss')
    return items, dict(unit_vehicle_mass_kg=float(_text(root['unitVehicleMass'])),
                       shell_through_health=int(_text(root['maxHpForShootingThrough'])),
                       shell_piercing_loss=float(loss[1]))


def scaled_health(scale, health):
    """DestructiblesCache.scaledDestructibleHealth."""
    return int(math.ceil(scale * scale * health))


def world_box(transform, bounds):
    """An oriented box of one local bounding box: centre and three half axes."""
    low, high = bounds[:3], bounds[3:6]
    middle = [(a + b) * .5 for a, b in zip(low, high)]
    center = _transform_0922(transform, middle)
    axes = []
    for axis in range(3):
        point = list(middle)
        point[axis] = high[axis]
        axes.append([a - b for a, b in zip(_transform_0922(transform, point), center)])
    return dict(center=list(center), half_axes=axes)


def export_scene(client_root, map_name, output):
    packages = Path(client_root).resolve() / 'res' / 'packages'
    with zipfile.ZipFile(packages / 'scripts.pkg') as archive:
        xml = archive.read('scripts/destructibles.xml')
    package = (packages / (map_name + '.pkg')).read_bytes()
    with zipfile.ZipFile(packages / (map_name + '.pkg')) as archive:
        space = archive.read('spaces/%s/space.bin' % map_name)
    catalog = bake_compiled_map(map_name, package, space, xml)
    health, constants = strengths(xml)
    compiled = CompiledSpace(io.BytesIO(space), DECODER_VERSION, DECODER_REGION,
                             ['BWST', 'BSMI', 'BSMO', 'WGDE', 'SpTr'])
    bsmo, bsmi = compiled.sections['BSMO']._data, compiled.sections['BSMI']
    models, transforms = list(bsmi.model_ids()), bsmi._data['transforms']
    _, wire_rows, tree_wires = native_wires(compiled, len(models))
    speedtrees = compiled.sections['SpTr']._data['speedtree_list']
    placed = dict((wire, speedtrees[index]['transform']) for index, wire in tree_wires.items())
    items = []
    for row in catalog['instances']:
        filename, box_index, chunk_id, item_index, scale = row[12:]
        resource = catalog['resources'][filename]
        strength, correction, _ = health[filename]
        parts = {}
        for instance in sorted(wire_rows[(chunk_id, item_index)]):
            collider = bsmo['models_colliders'][models[instance]]
            kind = None
            if resource['kind'] == 'structure':
                kind = int(bsmo['bsp_material_kinds'][
                    int(collider['bsp_material_kind_begin'])]['flags']) >> 8
            parts.setdefault(kind, []).append(instance)
        for kind, instances in sorted(parts.items(), key=lambda part: part[0] or 0):
            boxes = [box for index, box in enumerate(resource['boxes'])
                     if (box[6] == kind if kind is not None else index == box_index)]
            value = strength[kind - FIRST_MODULE_KIND] if kind is not None else strength
            items.append(dict(
                kind={'structure': 'module'}.get(resource['kind'], resource['kind']),
                chunk_id=chunk_id, item_index=item_index, material_kind=kind,
                health=scaled_health(scale, value), mass_correction=correction,
                position=[value / 1000. for value in row[:3]], instances=instances,
                boxes=[world_box(transforms[instances[0]], box) for box in boxes]))
    low, high = TREE_HEALTH
    trees = [dict(chunk_id=row[13], item_index=row[14],
                  position=list(placed[row[13], row[14]][12:15]),
                  axes=[list(placed[row[13], row[14]][axis * 4:axis * 4 + 3]) for axis in range(3)],
                  fall=health[row[12]][2])
             for row in catalog['tree_instances'] if low <= health[row[12]][0] <= high]
    result = dict(format='wot-destructibles-v2',
                  map_identity=dict(client_build=CLIENT_BUILD, map=map_name),
                  items=items, trees=trees, **constants)
    Path(output).write_text(json.dumps(result, separators=(',', ':'), allow_nan=False) + '\n',
                            encoding='utf-8')
    return dict(items=len(items), trees=len(trees),
                unresolved=len(catalog['ambiguous_instances']), **constants)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', required=True)
    parser.add_argument('--map', required=True)
    parser.add_argument('--output', required=True)
    args = parser.parse_args()
    print(json.dumps(export_scene(args.client, args.map, args.output), indent=2))


if __name__ == '__main__':
    main()
