"""Export module, crew, fire, consumable and interior-surface references from the
working critical_damage.py, equipment_mechanics.py and internal_mesh.py.

Synthetic surfaces, vehicles, rolls and strike orders exercise the existing laws
only. They are neither vehicle resources nor captures of retail damage.
"""
import argparse
import json
import math
from pathlib import Path
import random
import sys
import types
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / 'src/res/scripts/client')]
from gui.mods.offline_lan_0922 import (  # noqa: E402
    critical_damage, device_damage, equipment_mechanics, internal_geometry, internal_hit_layouts, internal_mesh)

STATS = ('reload', 'dispersion', 'aim_time', 'turret_speed', 'mobility', 'vision')
INTERIOR = ('ammoBayHealth', 'engineHealth', 'fuelTankHealth', 'radioHealth',
            'surveyingDeviceHealth', 'turretRotatorHealth', 'commanderHealth',
            'driverHealth', 'loader1Health')
CREW = (('commander', 'radioman'), ('driver',), ('loader', 'gunner'))
CREW_NAMES = ('commander', 'driver', 'loader1')
BOX = ((0, 1, 3), (0, 3, 2), (4, 5, 7), (4, 7, 6), (0, 1, 5), (0, 5, 4),
       (2, 3, 7), (2, 7, 6), (0, 2, 6), (0, 6, 4), (1, 3, 7), (1, 7, 5))


def surface(rng):
    """Boxes, skewed boxes, tetrahedra, open sheets and unions of them."""
    vertices, faces = [], []
    for _ in range(rng.choice((1, 1, 2, 3))):
        centre = [rng.uniform(-1., 1.) for _ in range(3)]
        half = [rng.uniform(.05, .5) for _ in range(3)]
        points = [tuple(centre[a] + half[a] * (1 if i >> a & 1 else -1)
                        for a in range(3)) for i in range(8)]
        kind = rng.randrange(4)
        if kind == 1:
            points = [(x + .3 * y, y, z + .2 * x) for x, y, z in points]
        shape = BOX
        if kind == 2:
            points = [points[i] for i in (0, 3, 5, 6)]
            shape = ((0, 1, 2), (0, 2, 3), (0, 3, 1), (1, 3, 2))
        elif kind == 3:
            shape = rng.choice((BOX[:2], BOX[:3], BOX[4:10]))
        faces.extend(tuple(i + len(vertices) for i in face) for face in shape)
        vertices.extend(points)
    return internal_mesh.prepare(vertices, faces)


def surfaces():
    rng, cases = random.Random(20261231), []
    for _ in range(30):
        pieces = surface(rng)
        target = dict(entity='engine', parent='hull', zone_id='z', primitives=pieces)
        rays, cones = [], []
        for _ in range(12):
            start = tuple(rng.uniform(-2., 2.) for _ in range(3))
            aim = rng.choice(rng.choice(pieces)['vertices'])
            end = tuple(start[a] + (aim[a] - start[a] + rng.uniform(-.4, .4)) *
                        rng.uniform(.4, 2.) for a in range(3))
            hit = internal_geometry.target_interval(start, end, target)
            rays.append(dict(start=start, end=end, entry=hit and hit[0]))
            apex = tuple(a + rng.uniform(-.6, .6) for a in aim)
            axis = [aim[a] - apex[a] + rng.uniform(-.5, .5) for a in range(3)]
            length = math.sqrt(sum(a * a for a in axis))
            axis, depth = tuple(a / length for a in axis), rng.uniform(.2, 1.2)
            found = internal_hit_layouts.resolve_explosion(
                dict(valid=True, targets=(target,)), {'hull': dict(point=apex, direction=axis)},
                depth * critical_damage._OFFH_HE_CONE_EDGE_FACTOR, mode='cone',
                cone_cos=critical_damage._OFFH_HE_CONE_COS, cone_depth_m=depth)
            cones.append(dict(apex=apex, axis=axis, depth=depth,
                              entry=found[0]['cone_entry_axial_m'] if found else None))
        cases.append(dict(rays=rays, cones=cones, zone=dict(
            extra='engineHealth', component='hull', chances=[1., 1.],
            pieces=[dict(vertices=p['vertices'], triangles=p['triangles'],
                         orientations=p['orientations']) for p in pieces])))
    return cases


class Rolls(object):
    """Replace the source's three random calls and record what they returned."""
    def __init__(self, rng):
        self.rng, self.uniforms, self.shells = rng, [], []

    def random(self):
        self.uniforms.append(self.rng.random())
        return self.uniforms[-1]

    def uniform(self, low, high):
        return low + (high - low) * self.random()

    def gauss(self, mean, unused_sigma):
        self.shells.append(self.rng.uniform(.76, 1.24))
        return mean * self.shells[-1]


def vehicle(rng):
    def health():
        maximum = rng.randrange(40, 200)
        return dict(max_health=maximum, regen_health=rng.randrange(maximum // 4, maximum * 4 // 5))
    names = sorted(device_damage._DEVICE_HP_SPEC)
    devices = {name: health() for name in names}
    devices['rightTrackHealth'] = devices['leftTrackHealth']
    internals = dict(
        devices=devices, zones=[],
        crew=[dict(name=name + 'Health', roles=roles) for name, roles in zip(CREW_NAMES, CREW)],
        fire_chance=rng.choice((0., .4, 1.)), minimum_fire_damage=rng.choice((10., 30.)),
        tracks=dict(front=1.2, rear=-1.4, bulk_factor=rng.choice((2., 3.))))

    def pool(name, **extra):
        row = devices[name]
        return dict(extra, maxHealth=row['max_health'], maxRegenHealth=row['regen_health'])
    descriptor = types.SimpleNamespace(
        name='test:box', miscAttrs={}, type=types.SimpleNamespace(crewRoles=CREW),
        engine=pool('engineHealth', fireStartingChance=internals['fire_chance'],
                    minFireStartingDamage=internals['minimum_fire_damage']),
        chassis=pool('leftTrackHealth', topRightCarryingPoint=(1., 2.),
                     drivingWheelsSizes=(.8, .6),
                     bulkHealthFactor=internals['tracks']['bulk_factor']),
        hull=dict(ammoBayHealth=pool('ammoBayHealth')), fuelTank=pool('fuelTankHealth'),
        radio=pool('radioHealth'), gun=pool('gunHealth'),
        turret=dict(turretRotatorHealth=pool('turretRotatorHealth'),
                    surveyingDeviceHealth=pool('surveyingDeviceHealth')))
    return internals, types.SimpleNamespace(
        id=7, health=1000, maxHealth=rng.randrange(90, 2000), typeDescriptor=descriptor)


def contacts(rng):
    """Ordered plates, exposed devices and interior contacts of one strike."""
    external, points, rows = [], [], []
    for _ in range(rng.randrange(1, 5)):
        distance, plate = rng.uniform(1., 3.), rng.random() < .5
        name = None if plate else rng.choice(('leftTrackHealth', 'rightTrackHealth', 'gunHealth'))
        chances, along = [rng.uniform(.3, 1.), rng.uniform(.3, 1.)], rng.uniform(-2., 2.)
        channel, track = rng.randrange(2), bool(name) and 'Track' in name
        external.append((distance, 1., types.SimpleNamespace(
            extra=name and types.SimpleNamespace(name=name), armor=20., damageKind=channel,
            vehicleDamageFactor=float(plate), chanceToHitByProjectile=chances[0],
            chanceToHitByExplosion=chances[1]), 'vehicleChassis' if track else 'vehicleGun'))
        if track:
            points.append(('vehicleChassis', distance, (0., 0., along)))
        rows.append(dict(distance=distance, plate=plate, along=along if track else None,
                         exposed=name and dict(extra=name, channel=channel, chances=chances)))
    order = sorted(range(len(external)), key=lambda i: external[i][0])
    return [external[i] for i in order], points, [rows[i] for i in order]


def interior(rng):
    names = rng.sample(INTERIOR, rng.randrange(0, 5))
    return sorted((rng.uniform(1.2, 3.2), name) for name in names)


def state(target):
    now = critical_damage._state(target)
    return dict(
        devices=now['devices'], destroyed=sorted(now['destroyed']),
        critical=sorted(now['critical']), burning=now['fire'], ammo_rack=now['ammo_rack_death'],
        crew_out=sorted(name + 'Health' for name in now['crew_ko']),
        factors=[device_damage.clamp_vision_factor(critical_damage.stat_factor(target, stat))
                 if stat == 'vision' else critical_damage.stat_factor(target, stat)
                 for stat in STATS])


def mount(rng):
    """One repair kit, one first aid kit and one extinguisher in any order."""
    states = []
    for identity, kind in enumerate(rng.sample(('repairkit', 'medkit', 'extinguisher'), 3), 11):
        state = equipment_mechanics.EquipmentState(equipment_mechanics.project_equipment(dict(
            name=kind, id=(11, identity), compactDescr=identity * 256 + 11, tags=(kind,),
            reuseCount=rng.choice((-1, 0, 1)), cooldownSeconds=rng.randrange(0, 12),
            autoactivate=kind == 'extinguisher' and rng.random() < .5,
            repairAll=rng.random() < .5, bonusValue=rng.choice((0., .1, .3)),
            fireStartingChanceFactor=rng.choice((1., .9, .5)))))
        states.append(state)
    return states


def kit(state):
    value = state.contract
    return dict(
        id=value['id'], kind=value['kind'], uses=None if state.uses_left < 0 else state.uses_left,
        cooldown_us=int(value['cooldownSeconds'] * 1e6), automatic=value['autoactivate'],
        whole=value['repairAll'], bonus=value['bonusValue'],
        fire_chance=value['fireStartingChanceFactor'], power=value['enginePowerFactor'],
        engine_wear=value['engineHpLossPerSecond'])


def damage(target):
    """The critical snapshot which the consumable policy reads."""
    now = critical_damage._state(target)
    devices = [dict(name=name, state=state) for state in ('critical', 'destroyed')
               for name in now[state]]
    return dict(fire=now['fire'], devices=devices, destroyed=now['destroyed'],
                crew_ko=now['crew_ko'])


def treat(target, effect):
    """player_critical_mechanics.apply_equipment on this same target."""
    if effect['action'] == 'extinguish_fire':
        payload = critical_damage.use_extinguisher(target)
    elif effect['action'] == 'repair_devices':
        payload = critical_damage.repair_device(target, effect['selected'], effect['repairAll'])
    else:
        payload = critical_damage.restore_crew(target, effect['selected'], effect['repairAll'])
    assert payload is not None


def carry(target, states):
    """Bind the live passives and return the repair factor and the ledger."""
    passives = equipment_mechanics.passive_effects(states)
    target._fire_starting_chance_factor = passives['fireStartingChanceFactor']
    target._medkit_bonus_value = passives['medkitBonusValue']
    return .57 * (1. + passives['repairkitBonusValue'])


def ledger(states, now):
    return [[None if state.uses_left < 0 else state.uses_left,
             int(round(max(0., state.ready_at - now) * 1e6))] for state in states]


def use(rng, target, states, now):
    state = rng.choice(states)
    names = sorted(device_damage._DEVICE_HP_SPEC)
    selected = rng.choice(CREW_NAMES if state.contract['kind'] == 'medkit' else names)
    current = damage(target)
    hurt = sorted(current['crew_ko'] if state.contract['kind'] == 'medkit' else
                  [row['name'] for row in current['devices']])
    if hurt and rng.random() < .8:
        selected = rng.choice(hurt)
    # The server refuses a command for an automatic extinguisher.
    effect = (None if state.contract['autoactivate'] else
              state.activate(now, current, selected=selected))
    if effect is not None:
        treat(target, effect)
    return dict(kit=state.contract['id'], used=effect is not None,
                selected=selected if selected.endswith('Health') else selected + 'Health')


def battles(seed=922, count=80, equipped=False):
    rng, cases = random.Random(seed), []
    for _ in range(count):
        internals, target = vehicle(rng)
        states = mount(rng) if equipped else []
        kits, crew = [kit(state) for state in states], equipped and rng.random() < .5
        shell = dict(kind='ARMOR_PIERCING', caliber=76., damage=(110., rng.uniform(12., 60.)))
        steps, now = [], 100.
        for _ in range(30 if equipped else 16):
            if states and not crew and rng.random() < .3:
                steps.append(dict(use(rng, target, states, now), equipment=ledger(states, now)))
                steps[-1]['state'] = state(target)
                continue
            if rng.random() < .45:
                elapsed = rng.choice((1 / 32., .5, 1.75, 6.))
                now += elapsed
                for item in states:
                    effect = (item.poll_bot if crew else item.poll_auto)(now, damage(target))
                    if effect is not None:
                        treat(target, effect)
                factor = carry(target, states)
                burned, unused = critical_damage.tick_fire(target, elapsed, now=now)
                critical_damage.tick_repair(target, elapsed, repair_factor=factor)
                steps.append(dict(elapsed_us=int(elapsed * 1e6), damage=burned,
                                  equipment=ledger(states, now), state=state(target)))
                continue
            external, points, rows = contacts(rng)
            reach = rng.choice(('through', 'stopped', 'blast'))
            inner = [] if reach == 'stopped' else interior(rng)
            blast, rolls = reach == 'blast', Rolls(rng)
            carry(target, states)
            burning = bool(getattr(target, 'is_on_fire', False))
            with mock.patch.object(random, 'random', rolls.random), \
                    mock.patch.object(random, 'uniform', rolls.uniform), \
                    mock.patch.object(random, 'gauss', rolls.gauss), \
                    mock.patch.object(critical_damage, '_offh_internal_ray_hits',
                                      lambda *unused: list(inner)), \
                    mock.patch.object(critical_damage, '_offh_internal_cone_hits',
                                      lambda *unused: list(inner)):
                if blast:
                    critical_damage.apply_explosion(
                        target, external, None, None, 0, shell, 1)
                else:
                    critical_damage.apply_direct(
                        target, external, None, None, 0, shell, 1,
                        penetrated=reach == 'through', collision_contacts=points)
            if not burning and getattr(target, 'is_on_fire', False):
                target._fire_started, target._fire_timer = now, 0.
            rows.extend(dict(distance=distance, plate=False, along=None, exposed=dict(
                extra=name, channel=1, chances=[
                    device_damage.fallback_chance(name, explosion)
                    for explosion in (False, True)])) for distance, name in inner)
            steps.append(dict(reach=reach, contacts=rows, uniforms=rolls.uniforms,
                              shells=rolls.shells, equipment=ledger(states, now),
                              state=state(target)))
            if steps[-1]['state']['ammo_rack']:
                break
        cases.append(dict(internals=internals, kits=kits, crew=crew, devices=shell['damage'][1],
                          max_health=target.maxHealth, steps=steps))
    return cases


def capture():
    world = types.ModuleType('BigWorld')
    world.player, world.time = lambda: None, lambda: 0.
    with mock.patch.dict(sys.modules, BigWorld=world, Math=types.ModuleType('Math')):
        return dict(source='existing Python module damage laws; synthetic inputs',
                    stats=STATS, surfaces=surfaces(), battles=battles() +
                    battles(1231, 45, True))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    with args.output.open('w', newline='\n', encoding='utf-8') as stream:
        json.dump(capture(), stream, separators=(',', ':'), allow_nan=False)
        stream.write('\n')
