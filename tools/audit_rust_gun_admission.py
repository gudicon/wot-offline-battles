"""Capture gun transitions and scatter from the working Python GunState.

The explicit synthetic gun inputs exercise bookkeeping and cone geometry only,
not native firing or real shell ballistics. No coefficients are exported as
vehicle resources.
"""
import argparse
import json
import math
from pathlib import Path
import random
import sys
from types import SimpleNamespace as Object

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'src/res/scripts/client'))
from gui.mods.offline_lan_0922.gun_mechanics import GunState

# Admission never reads armour data; the contract still requires it.
IMPACT = dict(kind='ARMOR_PIERCING', caliber=37., damage=30., devices=20., piercing=[34., 27.])


class Vector:
    def __init__(self, x, y, z):
        self.x, self.y, self.z = x, y, z

    def normalise(self):
        length = math.sqrt(self.x ** 2 + self.y ** 2 + self.z ** 2)
        self.x, self.y, self.z = self.x / length, self.y / length, self.z / length


def gun_state(clip_size, ids, ammunition):
    gun = Object(shots=[{'shell': {'compactDescr': key}} for key in ids],
                 reloadTime=2., clip=(clip_size, .5), burst=(1, 0.),
                 shotDispersionAngle=.1, aimingTime=2.,
                 shotDispersionFactors={'afterShot': 1.5, 'turretRotation': 0.})
    descriptor = Object(gun=gun, maxAmmo=5, activeGunShotIndex=0,
                        chassis=Object(shotDispersionFactors=(0., 0.)))
    return GunState(descriptor, ammo_layout=dict(zip(ids, ammunition))), descriptor


def scripts():
    drain = [('fire', 0), ('tick', 250000), ('tick', 1750000)]
    for _ in range(7):
        drain.extend([('fire', 0), ('fire', 0), ('tick', 500000), ('tick', 1500000)])
    yield drain
    # A queued shell waits for the clip; a current shell restarts the reload.
    yield [('next_shell', 1), ('tick', 2000000), ('fire', 0), ('tick', 500000),
           ('fire', 0), ('tick', 2000000), ('fire', 0), ('tick', 500000),
           ('current_shell', 0), ('tick', 100000), ('next_shell', 1),
           ('next_shell', 0), ('current_shell', 1), ('tick', 2000000),
           ('reload_clip', 0), ('fire', 0), ('reload_clip', 0),
           ('reload_clip', 0), ('tick', 2000000), ('next_shell', 0),
           ('reload_clip', 0), ('tick', 2000000), ('fire', 0)]


def capture():
    cases = []
    for clip_size in (1, 3):
        for actions in scripts():
            ids, ammunition = [101, 102], [2, 3]
            state, descriptor = gun_state(clip_size, ids, ammunition)
            definition = dict(
                shells=[dict(id=key, ammunition=count, speed=100., gravity=9.81,
                             max_distance=1., impact=IMPACT) for key, count in zip(ids, ammunition)],
                selected=0, clip_size=clip_size,
                reload_us=round(state.reload * 1000000),
                clip_reload_us=round(state.clip_reload * 1000000))
            trace = []
            for kind, value in actions:
                fired = None
                if kind == 'tick':
                    state.tick(value / 1000000., True, 0., 0., 0., descriptor)
                elif kind == 'fire':
                    fired = state.commit_fire()
                elif kind == 'reload_clip':
                    state.reload_partial_clip()
                elif state.ammo[value] <= 0:
                    continue  # The stock ammo panel never requests these.
                elif kind == 'next_shell':
                    state.request_shell_index(value)
                else:
                    state.sync_shell_index(value)
                trace.append(dict(
                    kind=kind, value=value, fired=fired, ammunition=list(state.ammo),
                    selected=state.shot_index, pending=state.pending_index, clip=state.clip,
                    remaining_us=round(state.reload_time * 1000000),
                    reload_us=round(state.reload_duration * 1000000)))
            cases.append(dict(definition=definition, trace=trace))
    return dict(source='existing Python GunState; synthetic inputs', cases=cases,
                scatter=scatter())


def scatter():
    generator, state = random.Random(922), gun_state(1, [1], [1])[0]
    result = []
    for index in range(48):
        direction = [generator.uniform(-1., 1.) for _ in range(3)]
        angle = 0. if index % 12 == 0 else generator.uniform(.001, .1)
        # Force redistribution outside the two-sigma cone in every third case.
        normal = generator.uniform(2.1, 4.) if index % 3 == 1 else generator.gauss(0., 1.)
        redistributed, azimuth = generator.random(), generator.random()
        uniforms = [azimuth] if abs(normal) <= 2. else [redistributed, azimuth]
        vector = Vector(*direction)
        vector.normalise()  # The worker normalises before scattering.
        state.scatter(vector, dispersion_angle=angle,
                      gauss=lambda mean, sigma: normal * sigma,
                      uniform=lambda low, high: low + (high - low) * uniforms.pop(0))
        result.append(dict(direction=direction, angle=angle, normal=normal,
                           redistributed=redistributed, azimuth=azimuth,
                           result=[vector.x, vector.y, vector.z]))
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    with args.output.open('w', newline='\n', encoding='utf-8') as stream:
        json.dump(capture(), stream, indent=1, allow_nan=False)
        stream.write('\n')
