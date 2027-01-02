"""Export destructible references for the Rust server. Run with Python 2.7.

The crush gate runs the original #1513 Vehicle._isDestructibleMayBeBroken and
scaledDestructibleHealth bytecode on synthetic vehicles and items. The hull
contact runs the working destructibles_sensor.py on synthetic boxes.
"""
from __future__ import print_function
import argparse
import json
import marshal
import math
import os
import random
import sys
import types
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CLIENT = os.path.join(ROOT, 'src', 'res', 'scripts', 'client')
# Python 2 packages: only the owning game supplies gui/__init__.
for name in ('gui', 'gui.mods', 'gui.mods.offline_lan_0922'):
    package = sys.modules[name] = types.ModuleType(name)
    package.__path__ = [os.path.join(CLIENT, *name.split('.'))]
from gui.mods.offline_lan_0922 import destructibles_sensor as sensor


class Holder(object):
    def __init__(self, **values):
        self.__dict__.update(values)


def original(archive, member, name, scope):
    module = marshal.loads(archive.read(member)[8:])
    pending, found = [module], []
    while pending:
        code = pending.pop()
        children = [value for value in code.co_consts if isinstance(value, types.CodeType)]
        found += [value for value in children if value.co_name == name]
        pending += children
    if len(found) != 1:
        raise ValueError('reviewed function is missing or ambiguous: ' + name)
    return types.FunctionType(found[0], dict(scope, __builtins__=__builtins__))


def gates(archive, rng):
    scale = original(archive, 'scripts/common/DestructiblesCache.pyc',
                     'scaledDestructibleHealth', dict(math=math))
    described = {}
    controller = Holder(isDestructibleBroken=lambda *unused: False)
    area = Holder(
        g_cache=Holder(getDescByFilename=described.get, unitVehicleMass=35000.),
        g_destructiblesManager=Holder(getController=lambda unused: controller))
    breaks = original(archive, 'scripts/client/Vehicle.pyc', '_isDestructibleMayBeBroken', dict(
        AreaDestructibles=area, math=math,
        DestructiblesCache=Holder(DESTR_TYPE_STRUCTURE=3, scaledDestructibleHealth=scale)))
    cases = []
    for index in range(240):
        module, health = index % 3 == 0, rng.choice((1, 2, 3, 5, 19, 30, 80, 300))
        correction = 0. if module else rng.choice((0., 0., .5, -.4, 1.))
        size, mass = rng.uniform(.6, 1.6), rng.uniform(4000., 120000.)
        described['item'] = (
            dict(type=3, modules={73: dict(health=health)}) if module else
            dict(type=1, health=health, kineticDamageCorrection=correction))
        needed = math.sqrt(scale(size, health) / (.5 * mass * .00015) /
                           (mass / 35000.) ** correction)
        speed = needed * rng.choice((.5, .97, 1.03, 2.))
        vehicle = Holder(typeDescriptor=Holder(physics=dict(weight=mass)))
        cases.append(dict(module=module, health=scale(size, health), correction=correction,
                          mass=mass, speed=speed, breaks=bool(breaks(
                              vehicle, 1, 2, 73 if module else None, 'item', size, speed))))
    return cases


def contacts(rng):
    cases = []
    while len(cases) < 240:
        half = (rng.uniform(.8, 1.9), rng.uniform(.8, 1.6), rng.uniform(1.6, 3.8))
        position = Holder(x=rng.uniform(-9., 9.), y=rng.uniform(-1., 1.), z=rng.uniform(-9., 9.))
        yaw, motion, travel = [rng.uniform(-3.1, 3.1) for _ in range(2)] + [rng.uniform(0., 1.)]
        hull = sensor._vehicle_contact_box(
            position, yaw, ((-half[0], 0., -half[2]), (half[0], 2. * half[1], half[2])),
            travel=travel, motion_yaw=motion)
        a, b = rng.uniform(-3.1, 3.1), rng.uniform(-.3, .3)
        size = [rng.uniform(.05, 4.) for _ in range(3)]
        axes = ((math.cos(a), 0., -math.sin(a)),
                (math.sin(a) * math.sin(b), math.cos(b), math.cos(a) * math.sin(b)),
                (math.sin(a) * math.cos(b), -math.sin(b), math.cos(a) * math.cos(b)))
        item = ((rng.uniform(-6., 6.), rng.uniform(-1., 3.), rng.uniform(-6., 6.)),
                tuple(tuple(v * length for v in axis) for axis, length in zip(axes, size)))
        touches = bool(sensor._boxes_intersect(hull, item))
        # Keep both outcomes equally common.
        if touches != (len(cases) % 2 == 0):
            continue
        cases.append(dict(
            position=[position.x, position.y, position.z], yaw=yaw, half=half,
            travel=[math.sin(motion) * travel, 0., math.cos(motion) * travel],
            center=item[0], half_axes=item[1], touches=touches))
    return cases


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', required=True)
    parser.add_argument('output')
    args = parser.parse_args()
    rng = random.Random(20261231)
    with zipfile.ZipFile(os.path.join(args.client, 'res', 'packages', 'scripts.pkg')) as archive:
        result = dict(source='original #1513 crush gate and working hull contact; synthetic inputs',
                      gates=gates(archive, rng), contacts=contacts(rng))
    with open(args.output, 'wb') as stream:
        stream.write(json.dumps(result, separators=(',', ':'), sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
