"""Export hull-contact references from the working tank_collision.py.

Synthetic boxes, masses and motions exercise the existing solver only. They
are neither vehicle resources nor captures of native #1513 contacts.
"""
import argparse
import json
from pathlib import Path
import random
import sys
from types import SimpleNamespace as Object

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'src/res/scripts/client'))
from gui.mods.offline_lan_0922 import tank_collision


def body(rng, shape, center=(0., 0.)):
    return dict(position=[center[0] + rng.uniform(-3.5, 3.5), rng.uniform(-1.2, 1.2),
                          center[1] + rng.uniform(-3.5, 3.5)],
                yaw=rng.uniform(-3.2, 3.2), mass=rng.uniform(4000., 60000.),
                velocity=[rng.uniform(-12., 12.), rng.uniform(-12., 12.)], shape=shape)


def tank(identity, value):
    x, y, z = value['position']
    return dict(id=identity, x=x, y=y, z=z, yaw=value['yaw'], mass=value['mass'],
                vx=value['velocity'][0], vz=value['velocity'][1], shape=value['shape'])


def capture():
    rng, shapes = random.Random(20261230), []
    for _ in range(8):
        chassis = [[-rng.uniform(.5, 1.8), rng.uniform(-.1, .2), -rng.uniform(.8, 3.5)],
                   [rng.uniform(.5, 1.8), rng.uniform(.8, 1.6), rng.uniform(.8, 3.5)]]
        mount, top = rng.uniform(.4, 1.2), rng.uniform(-.2, 1.1)
        descriptor = Object(
            chassis=Object(hitTester=Object(bbox=chassis + [0.]),
                           hullPosition=[0., mount, 0.]),
            hull=Object(hitTester=Object(bbox=[[-1., -.5, -2.], [1., top, 2.], 0.])))
        shapes.append(dict(chassis=chassis, hull_mount_y=mount, hull_top=top,
                           shape=tank_collision.chassis_shape(descriptor)))
    cases = []
    for _ in range(400):
        a, b = [body(rng, rng.choice(shapes)['shape']) for _ in range(2)]
        responses = []
        for own, other in ((tank(1, a), tank(2, b)), (tank(2, b), tank(1, a))):
            result = tank_collision.resolve_tank(own, [other])
            responses.append(dict(correction=result['correction'],
                                  delta_velocity=result['delta_velocity']))
        cases.append(dict(bodies=[a, b], responses=responses))
    return dict(source='existing Python tank_collision.py; synthetic inputs',
                shapes=shapes, cases=cases)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    with args.output.open('w', newline='\n', encoding='utf-8') as stream:
        json.dump(capture(), stream, separators=(',', ':'), allow_nan=False)
        stream.write('\n')
