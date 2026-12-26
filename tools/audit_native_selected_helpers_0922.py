#!/usr/bin/env python3
"""Join original helper admission and initial callbacks with explicit snapshots.

The component oracles execute fenced original instructions. Registration,
allocators, solving and the game process do not run. This tests the selected
owner's bindings/order in addition to the independently audited arithmetic.
"""
import argparse
import json
from pathlib import Path
import random
import struct

from audit_native_helper_rows_0922 import HelperRows
from audit_native_gimlet_row_0922 import GimletRow
from audit_native_helpers_0922 import NativeHelpers
from audit_native_gimlet_0922 import NativeGimlet
from audit_native_rail_0922 import NativeRail
from inspect_client import inspect_client

COEFFICIENTS = ['pushInContact', 'pushHB', 'pushStop', 'pushRotOnSpotFixedPeriod',
                'pushRotOnSpotGrowPeriod', 'pushRotOnMoveFixedPeriod', 'pushRotOnMoveGrowPeriod',
                'gimletPushOnSpotInit', 'gimletPushOnSpotFinal', 'gimletPushOnMoveInit',
                'gimletPushOnMoveFinal', 'gimletVelScaleMin', 'gimletVelScaleMax']


def f32(x):
    return struct.unpack('<f', struct.pack('<f', x))[0]


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('--client', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    inspect_client(args.client)
    root = Path(__file__).resolve().parents[1]
    mode = json.loads((root / 'server-rust/tests/fixtures/vehicle-modes-golden.json').read_text())['modes'][0]['result']
    # Explicit synthetic settings; the configured-mode reader performs all narrowing.
    mode['gimlet'].update({key: (i + 1) * .1 for i, key in enumerate(COEFFICIENTS)})
    mode['gimlet']['wPushedDiag'] = .3
    mode['gimlet']['wPushedRot'] = .5
    mode['comSideFriction'] = 2.
    mode['anchor'] = dict(anchorVelFactor=.2, anchorConstFraction=.1, anchorMaxReactionFactor=2.)
    yaw = mode['chassis']['hullAiming']['yaw']
    rows, grows = HelperRows(args.client), GimletRow(args.client)
    anchors, gimlets, rails = NativeHelpers(args.client), NativeGimlet(args.client), NativeRail(args.client)
    rng = random.Random(1513)
    cases = []
    for i in range(192):
        requested, core_mode = rng.randrange(16), i % 3
        up = [0., [1., .25, -.5][(i // 5) % 3], 0.]
        basis = [[1., 0., 0.], up, [0., 0., 1.]]
        control = dict(requested=requested, core_mode=core_mode, motor_enabled=i % 5 != 0,
                       power_factor=[0., .0001, 1.][i % 3], any_brake=i % 11 == 0,
                       idle_predicate=i % 7 == 0, flag_610=bool(i & 4), flag_730=bool(i & 8),
                       yaw_active=bool(i & 1), yaw=[0., .01, .1][(i // 3) % 3], turn_time=f32(rng.uniform(0, 5)))
        velocity = [0., 0., f32(rng.uniform(-5, 5))]
        loads = [f32(rng.uniform(0, 20)) for _ in range(10)]
        factors = [f32(rng.uniform(.1, 1)) for _ in range(10)]
        friction = [[f32(rng.uniform(0, 3)), f32(rng.uniform(0, 3))] for _ in range(10)]
        contacts = [bool(i & 16), bool(i & 32)]
        ground = [0., 1., 4., 3., .5, 1., 1., .1, 0., 1.2]
        category_factor, dt, cache = .7, .02, .25
        base = dict(core_mode=core_mode, requested=requested, motor_enabled=control['motor_enabled'],
                    power_factor=control['power_factor'], idle_predicate=control['idle_predicate'],
                    velocity=velocity, basis=basis, com=[1., 2., 3.], cache=cache,
                    flag_610=control['flag_610'], clearance=mode['chassis']['clearance'],
                    penetration=mode['chassis']['wheelPenetration'], offset=mode['comFrictionYOffs'])
        descriptors = rows.capture(base)
        limits = []
        if descriptors['anchor'] is not None:
            limits.append(anchors.evaluate(dict(active=True, bound=True, factor=abs(velocity[2]),
                gain=mode['anchor']['anchorVelFactor'], offset=mode['anchor']['anchorConstFraction'],
                cap=mode['anchor']['anchorMaxReactionFactor'], loads=loads)))
        grow = grows.capture(dict(core_mode=core_mode, requested=requested,
            motor_enabled=control['motor_enabled'], any_brake=control['any_brake'],
            idle_predicate=control['idle_predicate'], vehicle_flag_730=control['flag_730'],
            chassis_flag_111=control['yaw_active'], chassis_yaw=control['yaw'],
            full_mass=mode['fullMass'], up=up, dt=dt, cache=cache,
            stiffness=yaw['stiffness'], damping=yaw['damping'], restitution=yaw['preciseRestitution'],
            engagement_threshold=yaw['dampingYawDist'], direct_threshold=yaw['preciseYawDist'],
            push_when_moving=mode['gimlet']['wPushedDiag'], push_on_spot=mode['gimlet']['wPushedRot'],
            category_factor=category_factor, rotation_factor=ground[9]))
        if grow is not None:
            limits.append(gimlets.evaluate(dict(bound=True, coefficients=[mode['gimlet'][k] for k in COEFFICIENTS],
                vehicle_flags=[bool(requested & 2), bool(requested & 8), bool(requested & 12), control['flag_610'], control['flag_730']],
                vehicle_word_04=core_mode, vehicle_scalar_08=control['turn_time'],
                projection_vector=velocity, projection_axis=basis[2], owner_mode_3c=mode['centerRotationFwdSpeed'],
                chassis_flag_111=control['yaw_active'], chassis_scalar_118=control['yaw'],
                chassis_mode_1cc=yaw['dampingYawDist'], chassis_mode_1bc=yaw['gimletForce'],
                loads=loads, track_factors=factors, control_bits=contacts))['limit_bits'])
        limits.append(rails.evaluate(dict(blend_start=.5, blend_end=0., vehicle_scalar_31c=up[1],
            vehicle_word_04=core_mode, vehicle_flag_20=core_mode == 0 and bool(requested & 3) and not requested & 12,
            vehicle_flag_610=control['flag_610'], projection_vector=velocity, projection_axis=basis[2],
            owner_mode_44=mode['comSideFriction'], helper_factor_10=mode['rail']['railFactorInContact'],
            control_bits=contacts, track_values=[v[1] for v in friction], mapped_index=0,
            material_id=0, category=1, materials=[[ground[:5], ground[:5], ground[:5]]])))
        cases.append(dict(control=control, velocity=velocity, basis=basis, com=base['com'],
                          loads=loads, factors=factors, friction=friction, contacts=contacts,
                          ground=ground, category_factor=category_factor, dt=dt, cache=cache,
                          limits=limits, anchor=descriptors['anchor'], gimlet=grow, rail=descriptors['rail']))
    args.output.write_text(json.dumps(dict(format='wot-selected-helpers-v1', mode=mode, cases=cases)), encoding='utf-8')
    print('Captured %d original helper admission/initial-callback compositions' % len(cases))


if __name__ == '__main__':
    main()
