"""Export pure transform references from the existing working Python adapter.

Synthetic descriptor mounts exercise geometry only; these are not new vehicle
resources, native-runtime captures, dispersion laws or accepted fire intents.
"""
import argparse
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'src/res/scripts/client'))
from gui.mods.offline_lan_0922 import shot_geometry


def capture():
    mounts = dict(hull_position=[0.2, 0.7, -0.1],
                  turret_positions=[[0.15, 1.1, 0.3], [2., -0.4, 0.8]],
                  gun_position=[0.05, 0.22, 1.4])
    descriptor = dict(chassis=dict(hullPosition=mounts['hull_position']),
                      hull=dict(turretPositions=mounts['turret_positions']),
                      turret=dict(gunPosition=mounts['gun_position']),
                      gun=dict(hitTester=dict(bbox=[[-0.2, -0.2, -1.], [0.2, 0.2, 3.75]])))
    cases = []
    for yaw, pitch, roll in [(0., 0., 0.), (0.73, -0.21, 0.17),
                             (-2.1, 0.3, -0.4), (3.1, -0.5, 0.8)]:
        for turret_yaw in [-2.9, -0.46, 0., 1.8]:
            for gun_pitch in [-0.6, -0.28, 0.4]:
                pose = dict(position=[10., 20., -30.], yaw=yaw, pitch=pitch,
                            roll=roll, turret_yaw=turret_yaw, gun_pitch=gun_pitch)
                args = (pose['position'], yaw, pitch, roll, turret_yaw, gun_pitch)
                origin, direction = shot_geometry.shot_origin_and_direction(descriptor, *args)
                barrels = []
                for active in range(2):
                    descriptor['activeTurretPosition'] = active
                    barrels.append(shot_geometry.barrel_world_point(descriptor, *args))
                cases.append(dict(pose=pose, origin=origin, direction=direction,
                                  local_angles=shot_geometry.world_direction_to_local_gun_angles(
                                      direction, yaw, pitch, roll), barrels=barrels))
    return dict(source='existing Python shot_geometry.py; synthetic transform inputs',
                mounts=mounts, barrel_maximum_z=3.75, cases=cases)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    with args.output.open('w', newline='\n', encoding='utf-8') as stream:
        json.dump(capture(), stream, indent=2, allow_nan=False)
        stream.write('\n')
