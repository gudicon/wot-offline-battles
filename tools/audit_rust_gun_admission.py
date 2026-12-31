"""Capture gun transitions, bursts and scatter from the working Python GunState.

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
from gui.mods.offline_lan_0922.burst_mechanics import BurstClock, planned_count
from gui.mods.offline_lan_0922.gun_mechanics import GunState

# Admission never reads armour data; the contract still requires it.
IMPACT = dict(kind='ARMOR_PIERCING', caliber=37., damage=30., devices=20., piercing=[34., 27.])


class Vector:
    def __init__(self, x, y, z):
        self.x, self.y, self.z = x, y, z

    def normalise(self):
        length = math.sqrt(self.x ** 2 + self.y ** 2 + self.z ** 2)
        self.x, self.y, self.z = self.x / length, self.y / length, self.z / length


def gun_state(clip_size, ids, ammunition, burst=(1, 0.)):
    gun = Object(shots=[{'shell': {'compactDescr': key}} for key in ids],
                 reloadTime=2., clip=(clip_size, .5), burst=burst,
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


def intuition_scripts():
    """Shell changes for which the loaders' roll already succeeded."""
    yield [('tick', 500000), ('intuition', 1), ('fire', 0), ('tick', 2000000),
           ('intuition', 1), ('intuition', 0), ('fire', 0), ('next_shell', 1),
           ('tick', 900000), ('intuition', 1), ('fire', 0), ('tick', 2000000)]


def burst_scripts():
    """Actions on a gun of three rounds per trigger every 0.2 seconds."""
    frames = [('tick', 33333)] * 14
    # Ordinary cadence, a queued shell inside a group, a short last group.
    yield [('tick', 2000000), ('fire', 0), ('fire', 0)] + frames + [
        ('tick', 500000), ('fire', 0), ('next_shell', 1)] + frames + [
        ('tick', 2000000), ('fire', 0)] + frames + [
        ('tick', 500000), ('fire', 0), ('tick', 2000000), ('fire', 0)] + frames
    # One late tick owes several rounds and part of the following reload.
    yield [('tick', 2000000), ('fire', 0), ('tick', 250000), ('tick', 300000),
           ('tick', 351000), ('fire', 0), ('tick', 450000), ('tick', 1950000),
           ('fire', 0), ('tick', 1000000)]
    # A gun broken inside the group keeps its remaining rounds.
    yield [('tick', 2000000), ('fire', 0), ('tick', 200000), ('broken', 1),
           ('tick', 100000), ('tick', 100000), ('broken', 0), ('tick', 500000),
           ('fire', 0), ('tick', 200000), ('tick', 200000), ('tick', 2000000)]


class Burst(object):
    """Join GunState and BurstClock as bot_runtime does, edge by edge."""
    def __init__(self, state, descriptor):
        self.state, self.descriptor = state, descriptor
        self.clock, self.sequence, self.broken = BurstClock(), 0, False

    def _launch(self, edges):
        rounds = 0
        for edge in edges:
            if self.broken or not self.state.commit_burst_round(edge['final']):
                self.state.cancel_burst()
                self.clock.cancel(edge['burst_index'])
                break
            self.sequence += 1
            rounds += 1
        return rounds

    def fire(self):
        if self.broken or not self.state.can_fire():
            return 0
        count, interval = planned_count(
            self.descriptor.gun, self.state.ammo[self.state.shot_index], self.state.clip)
        started = (self.state.begin_burst(count) and
                   self.clock.start(self.sequence + 1, count, interval, self.state.shot_index))
        assert started
        return self._launch(self.clock.advance(0.))

    def tick(self, seconds):
        rounds = 0
        while seconds > 1e-9:
            # BotRuntime._bounded_burst_step ends a slice at the next round.
            step = min(seconds, self.clock.time_left) if self.clock.active else seconds
            self.state.tick(step, True, 0., 0., 0., self.descriptor)
            rounds += self._launch(self.clock.advance(step))
            seconds -= step
        return rounds


def capture():
    cases = []
    single = [(clip, [2, 3], (1, 0.), actions) for clip in (1, 3) for actions in scripts()]
    single += [(clip, [2, 3], (1, 0.), actions)
               for clip in (1, 3) for actions in intuition_scripts()]
    single += [(1, [2, 3], (3, .2), actions) for actions in intuition_scripts()]
    # A gun of one round has no clip: its loaded round is the whole group.
    groups = [(clip, [8, 4], (3, .2), actions)
              for clip in (5, 1) for actions in burst_scripts()]
    for clip_size, ammunition, burst, actions in single + groups:
        ids = [101, 102]
        state, descriptor = gun_state(clip_size, ids, ammunition, burst)
        group = Burst(state, descriptor)
        definition = dict(
            shells=[dict(id=key, ammunition=count, speed=100., gravity=9.81,
                         max_distance=1., impact=IMPACT) for key, count in zip(ids, ammunition)],
            selected=0, clip_size=clip_size,
            reload_us=round(state.reload * 1000000),
            clip_reload_us=round(state.clip_reload * 1000000),
            burst=dict(count=burst[0], interval_us=round(burst[1] * 1000000)))
        trace = []
        for kind, value in actions:
            rounds, instant = 0, False
            if kind == 'tick':
                rounds = group.tick(value / 1000000.)
            elif kind == 'fire':
                rounds = group.fire()
            elif kind == 'broken':
                group.broken = bool(value)
            elif kind == 'reload_clip':
                state.reload_partial_clip()
            elif state.ammo[value] <= 0:
                continue  # The stock ammo panel never requests these.
            elif kind == 'next_shell':
                state.request_shell_index(value)
            elif kind == 'intuition':
                # BattleRuntime._switch_current_shell owns the clip exclusion.
                instant = state.clip_size <= 1 and state.burst_count <= 1
                instant = state.sync_shell_index(value, instant=instant) and instant
            else:
                state.sync_shell_index(value)
            trace.append(dict(
                kind=kind, value=value, rounds=rounds, instant=instant,
                burst=[group.clock.next_index, group.clock.count] if group.clock.active else None,
                ammunition=list(state.ammo),
                selected=state.shot_index, pending=state.pending_index, clip=state.clip,
                remaining_us=round(state.reload_time * 1000000),
                reload_us=round(state.reload_duration * 1000000)))
        cases.append(dict(definition=definition, trace=trace))
    return dict(source='existing Python GunState and BurstClock; synthetic inputs', cases=cases,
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
