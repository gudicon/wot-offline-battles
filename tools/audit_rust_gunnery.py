"""Export gun-laying references from the working Bot gunner sources.

Synthetic descriptors exercise the existing ballistic, slew, dispersion and
gunner laws. They are not vehicle resources or native #1513 captures.
"""
import argparse
import json
import math
from pathlib import Path
import random
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'src/res/scripts/client'))
from gui.mods.offline_lan_0922 import (  # noqa: E402
    ballistics, bot_gunnery, gun_pitch_limits, hull_aiming)
from gui.mods.offline_lan_0922.bot_runtime import (  # noqa: E402
    _angle_delta, _BotGunState, _wrapped)

from gui.mods.offline_lan_0922.ai.driver import combat_hull_aim  # noqa: E402

RATINGS = (0., .1, .34, .5, .505, .67, .8, 1.)


def slew(definition, current, wanted, seconds):
    """BotRuntime._update_gun_aim's turret and gun step on plain angles."""
    limits = definition['yaw_limits']
    goal = wanted[0] if limits is None else max(limits[0], min(limits[1], wanted[0]))
    step = definition['turret_speed'] * seconds
    yaw = _wrapped(current[0] + max(-step, min(step, _angle_delta(goal, current[0]))))
    if limits is not None:
        yaw = max(limits[0], min(limits[1], yaw))
    turning = abs(yaw - wanted[0]) / definition['turret_speed']
    return [yaw, hull_aiming.gun_pitch_step(
        current[1], wanted[1], definition['static_pitch'], definition['gun_speed'],
        seconds, turning, gun_pitch_limits.calc_pitch_limits(yaw, dict(
            minPitch=definition['minimum_pitch'], maxPitch=definition['maximum_pitch'])))]


def capture():
    rng = random.Random(20261230)
    result = dict(source='existing Python Bot gunner laws; synthetic inputs')
    result['intercepts'] = []
    for _ in range(80):
        case = dict(origin=[rng.uniform(-50, 50) for _ in range(3)],
                    target=[rng.uniform(-400, 400) for _ in range(3)],
                    velocity=[rng.uniform(-12, 12) for _ in range(3)],
                    speed=rng.choice([60., 420., 900.]), gravity=rng.uniform(5., 60.))
        found = ballistics.ballistic_intercept(*case.values())
        high = ballistics.ballistic_intercept(*case.values(), prefer_high=True)
        result['intercepts'].append(dict(
            case, expected=found and [list(found[0]), found[1], found[2]],
            high=high and [list(high[0]), high[1], high[2]]))
    result['guns'] = []
    for index in range(6):
        definition = dict(
            turret_speed=rng.uniform(.2, 1.), gun_speed=rng.uniform(.1, .6),
            yaw_limits=[-.3, .4] if index % 2 else None,
            minimum_pitch=[[0., -.4], [1.5, -.35], [3.2, -.1], [6.2831855, -.4]],
            maximum_pitch=[[0., .1], [2.8, .02], [6.2831855, .1]],
            static_pitch=-.05 if index % 3 == 0 else None,
            dispersion_angle=rng.uniform(.003, .01), after_shot=rng.uniform(1.5, 4.),
            after_shot_in_burst=rng.uniform(.5, 1.5),
            turret_factor=rng.uniform(.03, .2), movement_factor=rng.uniform(.1, .4),
            rotation_factor=rng.uniform(.1, .4), aiming_time=rng.uniform(1., 3.))
        gun = _BotGunState.__new__(_BotGunState)
        gun.fully_aimed_dispersion = definition['dispersion_angle']
        gun.after_shot, gun.aiming_time = definition['after_shot'], definition['aiming_time']
        gun.after_shot_in_burst = definition['after_shot_in_burst']
        gun.turret_dispersion_factor = definition['turret_factor']
        gun.movement_dispersion_factor = definition['movement_factor']
        gun.rotation_dispersion_factor = definition['rotation_factor']
        gun.current_dispersion_factor = gun.aiming_start_factor = 1.
        gun.aiming_elapsed = gun.motion_dispersion_squared = 0.
        steps, angles, wanted, rates = [], [0., 0.], [0., 0.], [0., 0., 0.]
        for tick in range(60):
            if tick % 10 == 0:
                wanted = [rng.uniform(-3.1, 3.1), rng.uniform(-.5, .2)]
                rates = [rng.choice([0., rng.uniform(0, 12)]), rng.choice([0., rng.uniform(0, 1)]),
                         rng.choice([0., rng.uniform(0, 1)])]
            angles = slew(definition, angles, wanted, 1 / 30.)
            gun.tick_dispersion(1 / 30., *rates)
            # Every second group ends with its last round four ticks later.
            shot = {22: 'last', 41: 'burst', 45: 'last'}.get(tick)
            if shot:
                gun.commit_shot_bloom(final_round=shot == 'last')
            steps.append(dict(wanted=wanted, rates=rates, shot=shot, angles=angles,
                              factor=gun.current_dispersion_factor))
        result['guns'].append(dict(definition=definition, steps=steps))
    result['gunner'] = []
    for index in range(60):
        rating = RATINGS[index % len(RATINGS)]
        error = dict(radius=rng.random(), azimuth=rng.uniform(0, 2 * math.pi), lead_scale=1.)
        angle, distance = rng.uniform(.002, .02), rng.uniform(5, 700)
        hold = [rng.uniform(0, 3), rng.uniform(0, 2), rng.uniform(1, 4), rng.random() < .5]
        result['gunner'].append(dict(
            rating=rating, error=error, dispersion=angle, distance=distance, hold=hold,
            epoch=bot_gunnery.bias_epoch(hold[0]),
            offset=bot_gunnery.aim_offset_metres(rating, error, angle, distance),
            lead_error=bot_gunnery.rating_parameters(rating)['lead_error'],
            crew_level=bot_gunnery.rating_crew_level(rating),
            human=bot_gunnery.capability_probability(
                rating, bot_gunnery.CAPABILITY_TARGET_HUMAN),
            fires=bot_gunnery.may_fire(rating, *hold)))
    result['hull_turns'] = []
    for limits in ([-.1, .1], [-.35, .2], [0., 0.], [-math.pi, math.pi], [-3.1, 3.1], [-2., 2.]):
        for _ in range(20):
            wanted = rng.choice([1., .2]) * rng.uniform(-math.pi, math.pi)
            turn, throttle, aiming = combat_hull_aim(
                0., wanted, limits[0], limits[1], .25, 1., 'drive')
            result['hull_turns'].append(dict(
                limits=limits, wanted=wanted, expected=turn if aiming else None))
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    with args.output.open('w', newline='\n', encoding='utf-8') as stream:
        json.dump(capture(), stream, separators=(',', ':'), allow_nan=False)
        stream.write('\n')
