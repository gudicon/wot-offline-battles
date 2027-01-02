#!/usr/bin/env python3
"""Report the shape of every installed detailed chassis `grounds` section.

Reads packed vehicle XML from the pinned scripts.pkg only. For each detailed
chassis it records the ground materials, the fields present, whether all
materials share one medium rollingFriction, and that value's ratio to the same
chassis's classic medium terrainResistance. It reports what the client ships;
it does not derive or validate any missing server-only field.
"""
import argparse
import collections
import json
from pathlib import Path
import zipfile

from bake_vehicles_0922 import resource_float, section, vector3
from inspect_client import inspect_client
from packed_xml import TYPE_ELEMENT, read_packed_xml


def shape(element):
    return {key.decode('ascii'): shape(value.value) if value.value_type == TYPE_ELEMENT else None
            for key, value in element.children}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    inspect_client(args.client)
    shapes = collections.Counter()
    ratios = collections.Counter()
    chassis_count = uniform = unmatched = 0
    with zipfile.ZipFile(args.client / 'res' / 'packages' / 'scripts.pkg') as package:
        for member in sorted(package.namelist()):
            if (not member.startswith('scripts/item_defs/vehicles/') or
                    not member.endswith('.xml') or member.count('/') != 4):
                continue
            try:
                root = read_packed_xml(package.read(member))
                detailed = section(root, 'physics/detailed/chassis')
            except (KeyError, ValueError):
                continue
            classic = {key: value.value for key, value in section(root, 'chassis').children
                       if value.value_type == TYPE_ELEMENT}
            for name, value in detailed.children:
                grounds = section(value.value, 'grounds')
                chassis_count += 1
                shapes[json.dumps(shape(grounds), sort_keys=True)] += 1
                rolling = {resource_float(section(item.value, 'medium'), 'rollingFriction')
                           for _, item in grounds.children}
                if len(rolling) != 1:
                    continue
                uniform += 1
                if name not in classic:
                    unmatched += 1
                    continue
                medium = vector3(classic[name], 'terrainResistance')[1]
                ratios['%.5f' % (rolling.pop() / medium)] += 1
    report = dict(format='wot-ground-resource-shape-v1', chassis=chassis_count,
                  uniform_medium_rolling_friction=uniform, without_classic_chassis=unmatched,
                  shapes=[dict(count=count, grounds=json.loads(text))
                          for text, count in shapes.most_common()],
                  rolling_to_medium_terrain_resistance=dict(ratios.most_common()))
    args.output.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    print('Inspected %d detailed chassis: %d shape(s), %d with uniform medium rollingFriction' %
          (chassis_count, len(shapes), uniform))


if __name__ == '__main__':
    main()
