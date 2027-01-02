#!/usr/bin/env python3
"""Capture the working repository server's ordinary suspension projection.

No game or native binary runs. The already resolved descriptor mass is supplied
at derive_params' boundary; the real derive_suspension_params function and its
geometry, interpolation, spring and damping helpers run unchanged.
"""
import argparse
import json
from pathlib import Path
import struct
import sys
from types import SimpleNamespace as Object
from unittest.mock import patch


def capture(mass, geometry):
    from gui.mods.offline_lan_0922 import vehicle_physics as physics
    descriptor = Object(
        physics={'weight': mass},
        chassis=Object(name='selected', hullPosition=geometry['hull_position'],
                       hitTester=Object(bbox=geometry['chassis_bounds'])),
        hull=Object(hitTester=Object(bbox=geometry['hull_bounds'])),
        type=Object(xphysics={'detailed': {'chassis': {'selected': {}}}}))
    with patch.object(physics, 'derive_params', return_value={'mass': mass}):
        result = physics.derive_suspension_params(descriptor)
    springs = result['springs']
    return dict(body_height=geometry['chassis_bounds'][1][1]-geometry['chassis_bounds'][0][1],
                clearance=result['clearance'],
                road_wheel_positions=[spring['z'] for spring in springs[:5]],
                track_gauge_factor=2*physics.SPRING_TRACK_WIDTH_RATIO,
                stiffness0=springs[0]['stiffness']*physics.WEIGHT_SCALE,
                stiffness1=0., damping=springs[0]['damping']*physics.WEIGHT_SCALE,
                hull_inertia_factors=list(physics.TRIAL_HULL_INERTIA_FACTORS))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]/'src/res/scripts/client'))
    cases = []
    f32 = lambda value: struct.unpack('<f', struct.pack('<f', value))[0]
    for index, mass in enumerate([4759., 30000., 45000., 60000., 90000., 10000., 20000., 100000.]):
        width, height, length = 1.7+index*.15, .8+index*.07, 3.+index*.5
        geometry = dict(chassis_bounds=[[-width/2, 0., -length/2], [width/2, height, length/2]],
                        hull_bounds=[[-1., -.2, -2.], [1., .5, 2.]],
                        hull_position=[0., .4+index*.04, 0.],
                        turret_bounds=[[-.5, 0., -.5], [.5, 1., .5]],
                        turret_position=[0., .5, 0.], use_hull_z=False)
        for key, value in geometry.items():
            if isinstance(value, list):
                geometry[key] = ([list(map(f32, row)) for row in value]
                                 if isinstance(value[0], list) else list(map(f32, value)))
        cases.append(dict(mass_kg=mass, geometry=geometry, result=capture(mass, geometry)))
    args.output.write_text(json.dumps(dict(format='copied-server-suspension-v1', cases=cases), indent=2)+'\n', encoding='utf-8')
    print('Captured %d working-server suspension projections' % len(cases))


if __name__ == '__main__':
    main()
