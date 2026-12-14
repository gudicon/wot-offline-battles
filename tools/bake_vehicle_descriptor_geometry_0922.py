#!/usr/bin/env python3
"""Export default-mode single-turret geometry for vehicle_modes::DescriptorGeometry.

Selects installable chassis/turret resources. Does not apply equipment, crew,
siege-mode overrides or start a native object. BSP cache state is explicit.
"""
import argparse
import json
from pathlib import Path
import re
import zipfile

from bake_vehicle_blacklist_0922 import NATIONS
from bake_vehicle_geometry_0922 import Resources, vector
from bake_vehicle_model_bounds_0922 import model_bounds
from bake_vehicles_0922 import Reader, scalar, section


def descriptor_geometry(archive, resources, vehicle, chassis, turret, *, bsp_cache_hit):
    identity = vehicle.split(':')
    if len(identity) != 2:
        raise ValueError('invalid vehicle resource identity')
    nation, name = identity
    if nation not in NATIONS or not re.fullmatch(r'[A-Za-z0-9_-]+', name):
        raise ValueError('invalid vehicle resource identity')
    reader = Reader(archive, nation)
    root = reader.load(name + '.xml')
    hull = section(root, 'hull')
    positions = section(hull, 'turretPositions')
    if len(positions.children) != 1 or positions.children[0][0] != b'turret':
        raise ValueError('descriptor geometry requires one turret position')
    if any(k.startswith(b'turrets') and k != b'turrets0' for k, _ in root.children):
        raise ValueError('descriptor geometry requires one turret slot')
    chassis_choices = dict(reader.components(section(root, 'chassis'), 'chassis'))
    turret_choices = dict(reader.components(section(root, 'turrets0'), 'turrets'))
    if chassis not in chassis_choices or turret not in turret_choices:
        raise ValueError('geometry component is not installable')
    selected_chassis, selected_turret = chassis_choices[chassis], turret_choices[turret]
    def bounds(component):
        path = scalar(section(component, 'hitTester'), 'collisionModelClient')
        return model_bounds(resources, path, bsp_cache_hit=bsp_cache_hit)['bounds']
    flags = [v for k, v in root.children if k == b'useHullZ']
    if len(flags) > 1:
        raise ValueError('ambiguous useHullZ flag')
    use_hull_z = False  # VehicleType.__init__: readBool('useHullZ', False).
    if flags:
        value = scalar(root, 'useHullZ')
        if value not in (0, 1, 'true', 'false'):
            raise ValueError('invalid useHullZ flag')
        use_hull_z = value in (1, 'true')
    return dict(chassis_bounds=bounds(selected_chassis), hull_bounds=bounds(hull),
        turret_bounds=bounds(selected_turret), hull_position=vector(selected_chassis, 'hullPosition', 3),
        turret_position=vector(positions, 'turret', 3), use_hull_z=use_hull_z)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client', type=Path, required=True)
    p.add_argument('--vehicle', required=True)
    p.add_argument('--chassis', required=True)
    p.add_argument('--turret', required=True)
    p.add_argument('--bsp-cache-state', choices=('fresh', 'cached'), required=True)
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args()
    from inspect_client import inspect_client
    inspect_client(args.client)
    resources = Resources(args.client / 'res/packages')
    try:
        with zipfile.ZipFile(args.client / 'res/packages/scripts.pkg') as archive:
            result = descriptor_geometry(archive, resources, args.vehicle, args.chassis, args.turret,
                                         bsp_cache_hit=args.bsp_cache_state == 'cached')
    finally:
        resources.close()
    args.output.write_text(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
