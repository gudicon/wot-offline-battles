#!/usr/bin/env python3
"""Export bounds of authored hull/chassis BSP faces, never visual proxies.

These bounds describe source collision triangles, not audited native loader
bounds, a moving hull collider, or complete vehicle presentation availability.
"""
import argparse
import json
import math
import re
from pathlib import Path
import struct
import zipfile

from bake_collision_0922 import bsp_records, valid_triangle
from bake_vehicle_blacklist_0922 import NATIONS, _vehicle_names
from bake_vehicles_0922 import Reader, scalar, section
from bw_primitives_geometry import _sections
from inspect_client import inspect_client
from packed_xml import TYPE_VECTOR, read_packed_xml


def vector(element, name, size):
    values = [v for k, v in element.children if k.decode('ascii') == name]
    if len(values) != 1:
        raise ValueError('missing or ambiguous vector: ' + name)
    value = values[0]
    if value.value_type == TYPE_VECTOR:
        result = list(struct.unpack('<%df' % size, value.value))
    else:
        result = [float(v) for v in scalar(element, name).split()]
        result = [struct.unpack('<f', struct.pack('<f', v))[0] for v in result]
    if len(result) != size or any(not math.isfinite(v) for v in result):
        raise ValueError('invalid finite vector: ' + name)
    return result


def normalize(name):
    name = re.sub('/+', '/', name.replace('\\', '/').strip())
    if name.startswith('/') or ':' in name or any(p in ('', '.', '..') for p in name.split('/')):
        raise ValueError('invalid resource path')
    return name.lower()


class Resources:
    """Reject differing duplicates rather than guessing package precedence."""
    def __init__(self, packages):
        self.archives = {}
        self.index = {}
        for package in sorted(packages.glob('*.pkg')):
            with zipfile.ZipFile(package) as archive:
                for info in archive.infolist():
                    name = info.filename.lower()
                    if name.startswith('vehicles/') and name.endswith(('.model', '.visual_processed', '.primitives_processed')):
                        self.index.setdefault(name, []).append((package, info))

    def read(self, name):
        entries = self.index.get(normalize(name))
        if not entries:
            raise KeyError(name)
        result = None
        for package, info in entries:
            if info.file_size > 64 * 1024 * 1024:
                raise ValueError('vehicle resource size budget exceeded')
            if package not in self.archives:
                self.archives[package] = zipfile.ZipFile(package)
            payload = self.archives[package].read(info)
            if result is not None and payload != result:
                raise ValueError('ambiguous package resource: ' + name)
            result = payload
        return result

    def close(self):
        for archive in self.archives.values():
            archive.close()


def bounds_from_bsp(payload):
    minimum, maximum = [math.inf]*3, [-math.inf]*3
    count = 0
    for face, _ in bsp_records(payload):
        if not valid_triangle(face):
            raise ValueError('invalid authored vehicle collision face')
        count += 1
        if count > 1_000_000:
            raise ValueError('vehicle face budget exceeded')
        for point in face:
            for axis in range(3):
                minimum[axis] = min(minimum[axis], point[axis])
                maximum[axis] = max(maximum[axis], point[axis])
    if not count or any(minimum[i] >= maximum[i] for i in range(3)):
        raise ValueError('vehicle BSP has no finite volume')
    return [minimum, maximum], count


class Models:
    def __init__(self, resources):
        self.resources = resources
        self.cache = {}

    def bounds(self, model):
        key = normalize(model)
        if key.startswith('vehicles/russian/r00_placeholder/'):
            raise ValueError('retired placeholder vehicle model')
        if key not in self.cache:
            root = read_packed_xml(self.resources.read(model))
            visual = scalar(root, 'nodelessVisual')
            normalize(visual)
            definition = read_packed_xml(self.resources.read(visual + '.visual_processed'))
            if any(k == b'primitivesName' for k, _ in definition.children):
                raise ValueError('unreviewed visual primitive resource override')
            transform = vector(section(definition, 'node'), 'transform', 12)
            if transform != [1.,0.,0.,0.,1.,0.,0.,0.,1.,0.,0.,0.]:
                raise ValueError('unreviewed vehicle visual root transform')
            # The visual identifies the collision resource; its render vertices,
            # visibility box and authored visual AABB do not substitute for BSP.
            sections = _sections(self.resources.read(visual + '.primitives_processed'))
            bounds, count = bounds_from_bsp(sections['bsp2'])
            self.cache[key] = dict(model=key, bounds=bounds, triangles=count)
        return self.cache[key]


def available(callback):
    try:
        return dict(status='available', data=callback())
    except (KeyError, ValueError, OverflowError, struct.error, zipfile.BadZipFile) as error:
        return dict(status='unavailable', reason=str(error))


def export(archive, models):
    vehicles = {}
    for nation in NATIONS:
        reader = Reader(archive, nation)
        for name in _vehicle_names(archive, nation):
            def vehicle(name=name):
                root = reader.load(name + '.xml')
                hull = available(lambda: models.bounds(scalar(section(root, 'hull/hitTester'), 'collisionModelClient')))
                chassis = {}
                for component, item in reader.components(section(root, 'chassis'), 'chassis'):
                    def geometry(item=item):
                        return dict(bsp=models.bounds(scalar(section(item, 'hitTester'), 'collisionModelClient')),
                                    hull_position=vector(item, 'hullPosition', 3))
                    chassis[component] = available(geometry)
                if not chassis:
                    raise ValueError('vehicle has no chassis geometry choices')
                return dict(hull=hull, chassis=chassis)
            vehicles[nation + ':' + name] = available(vehicle)
    return dict(format='wot-chassis-bsp-geometry-v1', client_build='wot-0.9.22.0.1-cn-1513', vehicles=vehicles)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    resources = Resources(args.client / 'res/packages')
    try:
        with zipfile.ZipFile(args.client / 'res/packages/scripts.pkg') as archive:
            asset = export(archive, Models(resources))
    finally:
        resources.close()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(asset, sort_keys=True, allow_nan=False), encoding='utf-8')
    ready = sum(v['status']=='available' and v['data']['hull']['status']=='available' and
                all(c['status']=='available' for c in v['data']['chassis'].values())
                for v in asset['vehicles'].values())
    print(json.dumps(dict(fully_covered=ready, partial_or_unavailable=len(asset['vehicles'])-ready)))


if __name__ == '__main__':
    main()
