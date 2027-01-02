"""Export spotting references for the Rust server. Run with Python 2.7.

Concealment and detection run the working foliage.py and spotting.py. Falling
crowns run the original #1513 encoder and _DestructiblesAnimator bytecode with
row-vector matrices. All vehicles, bushes and trees are synthetic.
"""
from __future__ import print_function
import argparse
import json
import math
import os
import random
import types
import zipfile

from audit_rust_destructibles import Holder, original
from gui.mods.offline_lan_0922 import foliage, spotting

AREA = 'scripts/client/AreaDestructibles.pyc'
ANIMATOR = '_DestructiblesAnimator__'


class Vector(object):
    def __init__(self, x, y, z):
        self.x, self.y, self.z = x, y, z

    @property
    def length(self):
        return math.sqrt(self.x ** 2 + self.y ** 2 + self.z ** 2)

    def __sub__(self, other):
        return Vector(self.x - other[0], self.y - other[1], self.z - other[2])


class Matrix(object):
    """The part of Math.Matrix which the animator uses."""
    def __init__(self, other=None):
        self.rows = ([list(row) for row in other.rows] if other else
                     [[float(a == b) for b in range(4)] for a in range(4)])

    def setRotateX(self, angle):
        sin, cos = math.sin(angle), math.cos(angle)
        self.rows = [[1., 0., 0., 0.], [0., cos, sin, 0.], [0., -sin, cos, 0.], [0., 0., 0., 1.]]

    def setRotateY(self, angle):
        sin, cos = math.sin(angle), math.cos(angle)
        self.rows = [[cos, 0., -sin, 0.], [0., 1., 0., 0.], [sin, 0., cos, 0.], [0., 0., 0., 1.]]

    @staticmethod
    def product(a, b):
        return [[sum(a[i][k] * b[k][j] for k in range(4)) for j in range(4)] for i in range(4)]

    def postMultiply(self, other):
        self.rows = self.product(self.rows, other.rows)

    def preMultiply(self, other):
        self.rows = self.product(other.rows, self.rows)

    def applyVector(self, value):
        return Vector(*[sum(value[i] * self.rows[i][j] for i in range(3)) for j in range(3)])

    def applyPoint(self, value):
        return [sum(value[i] * self.rows[i][j] for i in range(3)) + self.rows[3][j]
                for j in range(3)]

    @property
    def translation(self):
        return Vector(*self.rows[3][:3])

    @translation.setter
    def translation(self, value):
        self.rows[3][:3] = [value.x, value.y, value.z]


def bush(rng, span):
    a, b = rng.uniform(-3.1, 3.1), rng.uniform(1.2, 1.9)
    axes = [rng.uniform(.5, 9.) * value for value in (math.sin(a), math.cos(a))]
    other = [rng.uniform(.5, 9.) * value for value in (math.sin(a + b), math.cos(a + b))]
    determinant = axes[0] * other[1] - other[0] * axes[1]
    x, z, bottom = rng.uniform(-span, span), rng.uniform(-span, span), rng.uniform(-3., 1.)
    return [x, bottom, z, bottom + rng.uniform(1., 7.), other[1] / determinant,
            -other[0] / determinant, -axes[1] / determinant, axes[0] / determinant, .15,
            math.hypot(*axes) + math.hypot(*other)]


def cover(rng):
    """Random scenes: standing bushes and crowns that already lie."""
    scenes = []
    for _ in range(12):
        rows, bounds = [bush(rng, 60.) for _ in range(40)], []
        crowns = []
        for _ in range(12):
            center = [rng.uniform(-60., 60.), rng.uniform(0., 3.), rng.uniform(-60., 60.)]
            half = [[rng.uniform(-6., 6.) for _ in range(3)] for _ in range(3)]
            crowns.append(dict(center=center, half_axes=half))
        field = foliage.FoliageMap(dict(map='synthetic', instances=rows))
        for index, crown in enumerate(crowns):
            row, bounds = foliage._dynamic_instance(crown['center'], crown['half_axes'])
            field.instances.append(row)
            for cell in foliage._bounds_cells(bounds, field.cell_size):
                field.cells.setdefault(cell, []).append(len(field.instances) - 1)
        for index, row in enumerate(rows):
            reach = max(abs(row[4] + s * row[6]) + abs(row[5] + s * row[7]) for s in (-1, 1))
            reach = row[9] + reach
            box = [row[0] - reach, row[2] - reach, row[0] + reach, row[2] + reach]
            for cell in foliage._bounds_cells(box, field.cell_size):
                field.cells.setdefault(cell, []).append(index)
        cases = []
        for _ in range(40):
            observer, target = [[rng.uniform(-70., 70.), rng.uniform(-1., 1.),
                                 rng.uniform(-70., 70.)] for _ in range(2)]
            fired = rng.random() < .4
            cases.append(dict(observer=observer, target=target, fired=fired,
                              bonus=field.camouflage_bonus(observer, target, fired)))
        scenes.append(dict(bushes=rows, crowns=crowns, cases=cases))
    return scenes


def ranges(rng):
    cases = []
    for _ in range(160):
        pair = [rng.uniform(0., .5), rng.uniform(0., .6)]
        view, factor = rng.uniform(40., 560.), rng.uniform(0., 1.)
        speed, bonus, fired = rng.choice((0., .4, .6, 5.)), rng.uniform(0., .7), rng.random() < .4
        cases.append(dict(
            view_range=view, camouflage=pair, shot_factor=factor, speed=speed, foliage=bonus,
            fired=fired, distance=spotting.detection_distance(
                view, spotting.effective_camouflage(
                    pair, moving=speed > spotting.MOVING_SPEED_EPSILON, shot_factor=factor,
                    fired_recently=fired, foliage_bonus=bonus))))
    return cases


def falls(archive, rng):
    pi = dict(PI=math.pi, PI_2=2. * math.pi)
    member = 'scripts/common/DestructiblesCache.pyc'
    try:
        encode = original(archive, AREA, 'encodeFallenTree', pi)
        decode = original(archive, AREA, 'decodeFallenTree', pi)
    except ValueError:
        encode = original(archive, member, 'encodeFallenTree', pi)
        decode = original(archive, member, 'decodeFallenTree', pi)
    placed, described = [], {}
    scope = dict(
        Math=Holder(Matrix=Matrix, Vector3=Vector), math=math,
        physics_shared=Holder(G=9.81),
        g_cache=Holder(getDestructibleDesc=lambda *unused: described),
        BigWorld=Holder(wg_setDestructibleMatrix=lambda space, chunk, index, matrix, wind: (
            placed.append(Matrix(matrix)))))
    show = original(archive, AREA, 'showFallTree', scope)
    move = original(archive, AREA, '__moveBody', scope)
    position = original(archive, AREA, '__positionBodyModel', scope)
    update = original(archive, AREA, '__update', scope)
    cases = []
    for _ in range(24):
        scale, turn = rng.uniform(.4, 1.6), Matrix()
        turn.setRotateY(rng.uniform(-3.1, 3.1))
        lean = Matrix()
        lean.setRotateX(rng.uniform(-.1, .1))
        turn.preMultiply(lean)
        turn.rows = [[value * scale for value in row[:3]] + [0.] for row in turn.rows[:3]] + [
            [rng.uniform(-90., 90.) for _ in range(3)] + [1.]]
        parameters = [rng.uniform(200., 4000.), rng.uniform(3., 14.), rng.uniform(.1, .6),
                      rng.uniform(1000., 9000.), rng.uniform(200., 1500.),
                      rng.uniform(20., 200.), rng.uniform(0., .5)]
        described.clear()
        described.update(zip(('mass', 'height', 'springAngle', 'springStiffnes', 'springResist',
                              'airResist', 'buryDepth'), parameters))
        low = [-rng.uniform(1., 5.) for _ in range(3)]
        high = [rng.uniform(1., 5.), rng.uniform(4., 14.), rng.uniform(1., 5.)]
        yaw, limit, speed = rng.uniform(-3.1, 3.1), rng.uniform(.4, 1.9), rng.uniform(0., 9.)
        wire = encode(5, yaw, limit, max(1, min(3, int(abs(speed)))))
        _, fall_yaw, constraint, fall_speed = decode(wire)
        animator = Holder(**{
            ANIMATOR + 'bodies': [], ANIMATOR + 'INIT_SPEED_NORMALISER': .45,
            ANIMATOR + 'MAX_PHYS_UPDATE_DELAY': .02,
            ANIMATOR + 'STOP_SIMULATION_EPSILON': math.pi / 500.,
            ANIMATOR + 'MAX_SIMULATION_DURATION': 8.,
            ANIMATOR + 'startUpdate': lambda: None, ANIMATOR + 'stopUpdate': lambda: None})
        setattr(animator, ANIMATOR + 'moveBody', types.MethodType(move, animator))
        setattr(animator, ANIMATOR + 'positionBodyModel', types.MethodType(position, animator))
        show(animator, 1, 2, 5, fall_yaw, constraint, fall_speed, True, turn, None)
        poses, frames = [], 0
        bodies = getattr(animator, ANIMATOR + 'bodies')
        while bodies:
            update(animator, 1. / 30.)
            frames += 1
            if frames in (10, 30, 75):
                poses.append(dict(frames=frames, corners=corners(placed[-1], low, high)))
        poses.append(dict(frames=frames, corners=corners(placed[-1], low, high)))
        cases.append(dict(
            position=turn.rows[3][:3], axes=[row[:3] for row in turn.rows[:3]], fall=parameters,
            bounds=[low, high], yaw=yaw, limit=limit, speed=speed, poses=poses))
    return cases


def corners(matrix, low, high):
    return [matrix.applyPoint(low), matrix.applyPoint(high)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', required=True)
    parser.add_argument('output')
    args = parser.parse_args()
    rng = random.Random(20261231)
    with zipfile.ZipFile(os.path.join(args.client, 'res', 'packages', 'scripts.pkg')) as archive:
        result = dict(source='working foliage/spotting laws and original #1513 tree fall; '
                             'synthetic inputs',
                      cover=cover(rng), ranges=ranges(rng), falls=falls(archive, rng))
    with open(args.output, 'wb') as stream:
        stream.write(json.dumps(result, separators=(',', ':'), sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
