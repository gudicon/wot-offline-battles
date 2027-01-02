"""Export crew movement references from the working Bot navigation sources.

A small synthetic graph, steering sequences and engagements exercise the
existing path, driver and tactical laws. They are not map data or captures.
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
sys.path.insert(0, str(ROOT / 'server'))
from gui.mods.offline_lan_0922 import prebaked_navigation  # noqa: E402
from gui.mods.offline_lan_0922.ai.driver import LocalDriver  # noqa: E402
from gui.mods.offline_lan_0922.ai.navigation import TerrainGrid, TerrainNavigator  # noqa: E402
from gui.mods.offline_lan_0922.bot_runtime import BotRuntime  # noqa: E402
import server_bot_ai  # noqa: E402

SIZE, CELL = 36, 4.
LANE = [[8., 8., False], [60., 20., False], [70., 70., False], [110., 60., False],
        [130., 130., False]]


def make_graph(rng):
    """Rolling ground with scattered buildings, one river and two fords."""
    def height(x, z):
        return int(1000 * (3 * math.sin(x / 5.) + 2 * math.cos(z / 4.) + .06 * x))
    heights = [height(x, z) for z in range(SIZE) for x in range(SIZE)]
    hazards = [0] * len(heights)
    for _ in range(26):
        x, z = rng.randrange(SIZE), rng.randrange(SIZE)
        for dz in range(rng.randint(1, 4)):
            for dx in range(rng.randint(1, 4)):
                if x + dx < SIZE and z + dz < SIZE and min(x, z) > 3 and not 13 < x + dx < 25:
                    heights[(z + dz) * SIZE + x + dx] = None
    for z in range(SIZE):
        for x in (18, 19):
            index = z * SIZE + x
            hazards[index] = 4 if z in (9, 10, 27, 28) else 1
            if hazards[index] == 1:
                heights[index] = None
        for x in (17, 20):
            if hazards[z * SIZE + 18] == 1:
                hazards[z * SIZE + x] |= 2
    links = []
    for z in range(SIZE):
        for x in range(SIZE):
            mask, own = 0, heights[z * SIZE + x]
            for index, (dx, dz, length) in enumerate(TerrainGrid._NEIGHBOURS):
                other = None
                if own is not None and 0 <= x + dx < SIZE and 0 <= z + dz < SIZE:
                    corners = heights[z * SIZE + x + dx], heights[(z + dz) * SIZE + x]
                    other = heights[(z + dz) * SIZE + x + dx] if None not in corners else None
                if other is not None and abs(other - own) <= 380 * CELL * length:
                    mask |= 1 << index
            links.append(mask)
    edge = CELL * (SIZE - 1) + CELL / 2
    return dict(
        format='offline-lan-0922-navgraph', version=2, game_version='0.9.22.0.1-cn-1513',
        map='38_mannerheim_line', width=SIZE, height=SIZE, cell_size=CELL, origin=[0., 0.],
        bounds=[-CELL / 2, -CELL / 2, edge, edge], heights_mm=heights, links=links,
        hazards=hazards, routes={'2': [dict(id='lane', waypoints=LANE)]},
        bake=dict(max_grade=.38, vehicle_half_width=2.15, edge_clearance_radii=[3., 6.]))


def flat(points):
    return [[point[0], point[2]] for point in points]


def paths(rng, grid):
    result = []

    def point():
        return [round(rng.uniform(-6., 146.), 3), 0., round(rng.uniform(-6., 146.), 3)]
    for index in range(60):
        start, goal = point(), point()
        edges = {}
        if index % 3 == 0:
            free = grid.plan(start, goal)
            for first, second in zip(free[1:], free[2:]):
                edges.update((key, 240.) for key in
                             list(grid._edge_keys_for_segment(first, second))[:1])
        centred = bool(index % 2)
        path = grid.plan(start, goal, max_expansions=4096, prefer_clearance=centred,
                         hard_edge_penalties=edges or None)
        detour = grid.safe_local_target(
            start, goal, 0., None, 1. if index % 2 else -1., edges or None, .42 * (index % 4 == 0))
        yaw, near = rng.uniform(-3., 3.), [start[0] + rng.uniform(-14., 14.), 0.,
                                           start[2] + rng.uniform(-14., 14.)]
        result.append(dict(
            start=start, goal=goal, vetoed=sorted(edges), centred=centred,
            path=[list(value) for value in path],
            detour=None if detour is None else list(detour), side=1. if index % 2 else -1.,
            minimum=.42 * (index % 4 == 0), near=near, yaw=yaw,
            clear=grid.segment_clear(start, near), dry=grid.dry_segment_clear(start, near, 0.),
            hazard=grid.segment_has_motion_hazard(start, near, 1 | 8),
            fits=grid.hull_pose_clear(start, yaw, 3.5, 1.7)))
    return result


class InstantNavigator(TerrainNavigator):
    """Finish a search in place, as the single server crew does."""
    def _advance_searches(self, now):
        for key, search in list(self.searches.items()):
            while not search.step(256):
                pass
            self._finish_search(key, search, now)


def walks(rng, graph):
    result = []
    for index in range(8):
        navigator = InstantNavigator(None, baked_graph=graph)
        runtime = Object(
            navigator=navigator, adapter=None, states={2: dict(team=2)},
            _artillery_intents={}, _artillery_reproofs={},
            _route_lane_goal=lambda bot, position, goal, *args: (goal, (0, 0)),
            _route_lane_target=lambda bot, position, goal, target, *args: target)
        grid = navigator.grid
        while True:
            position = [round(rng.uniform(0., 140.), 3), 0., round(rng.uniform(0., 140.), 3)]
            if grid.near_baked_navigation(position, 0):
                break
        anchor, gate, now, steps, speed = list(position), 1, 0., [], 0.
        for step in range(200):
            now += .25
            local = index % 4 == 3
            goal = [LANE[gate][0], 0., LANE[gate][1]]
            order = dict(combat_mode='route', route_index=gate, route_id='lane',
                         route_anchor=anchor, route_join=gate == 1)
            if local:
                # A drifting enemy, with a commanded pause on the way.
                goal = [round(100. + step * .05, 3), 0., round(110. - step * .1, 3)]
                order = dict(combat_mode='advance_contact', target_id=1,
                             throttle_override=0. if 60 <= step < 130 else .72)
            state = dict(now=now, speed=speed)
            contact = None
            if index % 3 == 1 and 40 <= step < 60 and steps:
                contact = steps[-1]['target']
                navigator.report_blocked_step(2, position, contact, now)
            target = BotRuntime._navigation_target(runtime, 2, position, goal, order, state)
            admits = navigator.controlled_shallow_step(
                2, position, math.atan2(target[0] - position[0], target[2] - position[2]))
            moving = order.get('throttle_override') != 0.
            steps.append(dict(target=target, row=[
                position[0], position[2], goal[0], goal[2], -1 if local else gate, moving,
                contact and [contact[0], contact[2]], speed, target[0], target[2], admits]))
            # Hold twice longer than the stall lease, then drive on.
            frozen = (index % 3 == 2 and 30 <= step < 130) or not moving or contact
            distance = math.hypot(target[0] - position[0], target[2] - position[2])
            speed = 0. if frozen else 5.
            if not frozen and distance > .01:
                part = min(1., speed * .25 / distance)
                for axis in (0, 2):
                    position[axis] = round(
                        position[axis] + (target[axis] - position[axis]) * part, 3)
            if not local and gate + 1 < len(LANE) and math.hypot(
                    LANE[gate][0] - position[0], LANE[gate][1] - position[2]) < 13.:
                gate += 1
        result.append(dict(anchor=[anchor[0], anchor[2]], steps=[step['row'] for step in steps]))
    return result


def drives(rng):
    result = []
    for index in range(20):
        driver = LocalDriver()
        position, yaw = [0., 0., 0.], round(rng.uniform(-3., 3.), 6)
        walls = [[rng.uniform(-3.1, 3.1), rng.uniform(.2, 1.2)] for _ in range(index % 4)]
        tight = index % 5 == 4
        if tight:
            walls = [[rng.uniform(-3.1, 3.1), 2.9]]
        other = dict(id=1, yaw=rng.uniform(-3., 3.), half_length=3.5, half_width=1.7,
                     position=[rng.uniform(-7., 7.) * (1 + index % 2 * 9), 0.,
                               rng.uniform(-7., 7.) * (1 + index % 2 * 9)])
        target = [rng.uniform(-30., 30.), rng.uniform(-1., 6.), rng.uniform(-30., 30.)]

        def blocked(sample, spread=1.):
            return any(abs((sample - centre + math.pi) % (2 * math.pi) - math.pi) < width * spread
                       for centre, width in walls)
        steps = []
        for step in range(60):
            grip = 0. if index % 3 == 1 and step > 8 else 1.
            moving = not 40 <= step < 44
            command = driver.drive(
                2, 0, position, yaw, 0., .15, target, [other],
                lambda sample, distance=None: not blocked(sample, 1. if distance is None else .5),
                movement_intent=moving, stop_at_target=False,
                pose_clear=lambda sample: not (tight and blocked(sample)))
            steps.append([position[0], position[2], yaw, moving, command['recovery_mode'],
                          command['throttle'], command['turn'], command['target_yaw']])
            direction = -1. if command['throttle'] < 0. else 1.
            yaw = round(yaw + direction * command['turn'] * .09 * grip, 6)
            for axis, part in ((0, math.sin(yaw)), (2, math.cos(yaw))):
                position[axis] = round(
                    position[axis] + part * command['throttle'] * .7 * grip, 4)
        result.append(dict(walls=walls, tight=tight, target=target, steps=steps, other=[
            other['position'], other['yaw']]))
    return result


PROFILES = [
    dict(class_tag='lightTank', dominant_role='scout', desired_range=175., fire_range=320.,
         armor=18., roles=dict(brawler=.1, support=.45, flanker=.56, sniper=.28, scout=.96)),
    dict(class_tag='heavyTank', dominant_role='brawler', desired_range=72., fire_range=260.,
         armor=130., roles=dict(brawler=1., support=.55, flanker=.02, sniper=.12, scout=.05)),
    dict(class_tag='mediumTank', dominant_role='flanker', desired_range=135., fire_range=340.,
         armor=80., roles=dict(brawler=.46, support=.76, flanker=.86, sniper=.48, scout=.42)),
]

ARTILLERY = dict(class_tag='SPG', dominant_role='artillery', desired_range=650., fire_range=1250.,
                 armor=20., roles=dict(brawler=0., support=.1, flanker=0., sniper=.16, scout=0.))


BASES = [[40., 40.], [650., 650.]]


def hiding_places(rng, position):
    """One client survey of places around a vehicle, none of them real."""
    def near(point, reach):
        return [round(value + rng.uniform(-reach, reach), 3) for value in point]
    result = []
    for place in [near(position, 28.) for _ in range(rng.randint(1, 4))]:
        result.append(dict(
            id=rng.randint(1000, 9999), place=place, peek=near(place, 9.),
            travel=round(math.hypot(*[a - b for a, b in zip(place, position)]), 3),
            alignment=round(rng.random(), 4), occlusion=round(rng.uniform(.3, 1.), 4),
            exposure=round(rng.random(), 4), slope=round(rng.uniform(0., 27.), 3),
            congestion=rng.choice([0., .3333, .6667])))
    return result


def engagements(rng, count=24, profiles=PROFILES, objectives=False, covers=False):
    result = []
    for index in range(count):
        planner = server_bot_ai.BotPlanner()
        withdraws, angles = bool(index % 2), bool(index % 4 < 2)
        allowed = dict(withdraw=withdraws, hull_angling=angles)
        if covers:
            allowed.update(urgent_cover=True, tactical_cover=True, cover_peek=True)
        known, fired, clip = [], 0, 3 if index % 3 == 0 else 1
        planner._capable = lambda bot, capability, *args: allowed.get(capability, False)
        bot_id, profile = rng.randint(1, 30), profiles[index % len(profiles)]
        route = dict(id='lane', waypoints=[dict(x=x * 5, y=0., z=z * 5) for x, z, _ in LANE])
        manifest = [dict(id=bot_id, team=2, slot=0, profile=profile, route=route)]
        base = None
        if profile is ARTILLERY and index % 2:
            base = [rng.uniform(300., 900.), rng.uniform(300., 900.)]
            manifest.append(dict(id=31, team=1, slot=0, profile=PROFILES[0], route=dict(
                id='other', waypoints=[dict(x=x, y=0., z=z) for x, z in (base, (40., 40.))])))
        position = [rng.uniform(0., 300.), rng.uniform(0., 300.)]
        enemy = [rng.uniform(100., 600.), rng.uniform(100., 600.)]
        health, now, steps = 100, 0., []
        invaded, mobile, defence = False, True, None
        if objectives:
            # Late on the lane, so that the crew reaches the enemy base.
            position = [rng.uniform(450., 620.), rng.uniform(250., 520.)]
            enemy = [rng.uniform(40., 700.), rng.uniform(40., 700.)]
        for step in range(90 if objectives else 60):
            now += 1.
            if step % 9 == 0:
                speed, yaw = rng.uniform(-2., 8.), rng.uniform(-3., 3.)
                visible = rng.random() < (.3 if objectives else .75)
                shootable = rng.random() < .7
                if objectives:
                    invaded, mobile = rng.random() < .25, rng.random() < .85
                drift = [rng.uniform(-9., 9.), rng.uniform(-9., 9.)]
            hit = rng.random() < .05
            if hit:
                damage = rng.choice([5, 25])
                health = max(10, health - damage)
                planner.report_damage(bot_id, 'human', 99, damage, now)
            ready = rng.random() < .6
            state = dict(id=bot_id, team=2, alive=True, x=position[0], y=0., z=position[1],
                         yaw=yaw, speed=speed, health=health, max_health=100, shell_index=0,
                         ammo_remaining=[10], reload_time=0. if ready else 2.)
            if covers:
                fired += bool(step and steps[-1][13] and rng.random() < .6)
                state.update(fire_seq=fired, clip_size=clip, clip=int(ready or rng.random() < .5),
                             burst_active=False)
            if objectives:
                state['world_pose'] = True
                state['critical'] = dict(destroyed=[] if mobile else ['leftTrackHealth'])
                own, other = [[dict(id='%d:0' % team, x=x, y=0., z=z)]
                              for team, (x, z) in zip((2, 1), BASES)]
                defence = dict(
                    bases={'1': [], '2': own if invaded else []},
                    states={'1': {}, '2': dict(points=5, invaders=int(invaded), time_left=90.)},
                    contributors={'1': [], '2': [dict(kind='human', id=99)] if invaded else []},
                    capture_bases={'1': other, '2': own}, arena_bounds=None)
            players = [dict(id=99, team=1, alive=True)]
            planner.report_contacts([dict(
                observing_team=2, target_id=99, target_kind='human', target_team=1,
                visible=visible, x=enemy[0], y=0., z=enemy[1], health=100, max_health=100,
                shootable_by_bot_ids=[bot_id] if visible and shootable else [])],
                planner.known_targets([state], players), now)
            extra = []
            if covers:
                if step % 15 == 0 or not known:
                    known = hiding_places(rng, position)
                surveyed = step % 3 == 0 and visible
                if surveyed:
                    planner.report_affordances([dict(
                        bot_id=bot_id, target_kind='human', target_id=99, candidates=[dict(
                            id=value['id'], position=[value['place'][0], 0., value['place'][1]],
                            peek_position=[value['peek'][0], 0., value['peek'][1]],
                            travel_distance=value['travel'], route_alignment=value['alignment'],
                            enemy_occlusion=value['occlusion'], exposure=value['exposure'],
                            slope=value['slope'], water=0., ally_congestion=value['congestion'],
                            peek_feasible=True, escape_feasible=True) for value in known])],
                        {bot_id: state}, planner.known_targets([state], players), now)
                extra = [dict(places=known if surveyed else [], shots=fired,
                              follows=clip > 1 and state['clip'] > 0)]
            order, = [value for value in planner.build_orders(
                manifest, [state], players, now, defence)['orders'] if value['id'] == bot_id]
            face = order['face_position']
            steps.append([
                list(position), yaw, speed, health, ready, list(enemy), visible,
                visible and shootable, damage if hit else 0, order['combat_mode'],
                [order['move_position'][k] for k in 'xz'], face and [face[k] for k in 'xz'],
                order['throttle_override'] == 0., order['fire_allowed']] +
                ([invaded, mobile] if objectives else []) + extra)
            if order['throttle_override'] != 0.:
                delta = [order['move_position'][k] - position[i] for i, k in enumerate('xz')]
                part = min(1., 7. / max(.1, math.hypot(*delta)))
                position = [round(position[i] + delta[i] * part, 3) for i in (0, 1)]
            enemy = [round(enemy[i] + drift[i], 3) for i in (0, 1)]
        result.append(dict(id=bot_id, profile=profile, withdraws=withdraws, angles=angles,
                           enemy_base=base, objectives=BASES if objectives else None,
                           lane=[[x * 5, z * 5] for x, z, _ in LANE], steps=steps))
    return result


READS = ('target_nearest', 'target_priority', 'target_retaliation', 'target_human', 'crossfire',
         'flank')


def squads(rng, count=14):
    """Several crews against several enemies: every team decision at once."""
    lanes = [
        dict(id='east', capacity=3, risk=.6, role_weights=dict(brawler=1., flanker=.3, scout=.2),
             class_weights=dict(heavyTank=1., mediumTank=.5, lightTank=.1),
             waypoints=[dict(x=x * 5, y=0., z=z * 5) for x, z, _ in LANE]),
        dict(id='west', capacity=4, risk=.3, role_weights=dict(flanker=1., scout=.9, sniper=.6),
             waypoints=[dict(x=z * 5, y=0., z=x * 5) for x, z, _ in LANE])]
    speeds, result = (18., 7., 13.), []
    for index in range(count):
        planner, now = server_bot_ai.BotPlanner(), 0.
        ids = sorted(rng.sample(range(1, 30), 5))
        reads = dict((bot, [rng.random() < .5 for _ in READS]) for bot in ids)
        planner._capable = lambda bot, capability, *args: (
            capability in READS and reads[bot['id']][READS.index(capability)])
        crews = []
        for slot, bot in enumerate(ids):
            kind = ARTILLERY if slot == 4 and index % 3 == 0 else PROFILES[rng.randrange(3)]
            damage = rng.choice([40., 90., 220.])
            profile = dict(kind, speed=speeds[PROFILES.index(kind)] if kind in PROFILES else 9.,
                           shells=[dict(index=0, damage=damage, kind='ARMOR_PIERCING',
                                        piercing=[100., 90.], caliber=75.)])
            crews.append(dict(id=bot, team=2, slot=slot, profile=profile,
                              route=lanes[rng.randrange(2)]))
        enemies = [dict(id=40 + slot, human=slot == 0, max=rng.choice([200, 900, 1900]),
                        tag=rng.choice(['heavyTank', 'mediumTank', 'AT-SPG']))
                   for slot in range(4)]
        for enemy in enemies:
            enemy['health'] = enemy['max']
            enemy['at'] = [round(rng.uniform(150., 500.), 3) for _ in 'xz']
            enemy['drift'] = [round(rng.uniform(-6., 6.), 3) for _ in 'xz']
        # Some teams start late on their lanes, so that they reach the enemy base.
        low, high = (420., 640.) if index % 4 == 3 else (40., 400.)
        at = dict((bot, [round(rng.uniform(low, high), 3) for _ in 'xz']) for bot in ids)
        health, steps = dict((bot, 100) for bot in ids), []
        alive = list(ids)
        for step in range(50):
            now += 1.
            if step % 6 == 0:
                # Long spells without any contact let the team go for the base.
                quiet = index % 4 == 3 and step >= 12
                seen = [not quiet and rng.random() < .7 for _ in enemies]
                fire = [[bot for bot in ids if rng.random() < .65] for _ in enemies]
                threat = [[bot for bot in ids if rng.random() < .5] for _ in enemies]
                mobile = dict((bot, rng.random() < .85) for bot in ids)
                inside = [index % 2 == 1 and rng.random() < .3 for _ in enemies]
            hits = []
            for bot in alive:
                if rng.random() < .06:
                    attacker = rng.randrange(4)
                    if enemies[attacker]['health'] > 0:
                        kind = 'human' if enemies[attacker]['human'] else 'bot'
                        planner.report_damage(bot, kind, 40 + attacker, 9, now)
                        hits.append([bot, 40 + attacker])
                        health[bot] -= 9
            if step == 20:
                enemies[1]['health'] = 0
            if step == 30:
                alive = alive[1:]
            for enemy in enemies:
                if enemy['health'] > 0 and rng.random() < .2:
                    enemy['health'] = max(1, enemy['health'] - rng.choice([30, 150]))
            ready = dict((bot, rng.random() < .6) for bot in ids)
            states = [dict(
                id=bot, team=2, alive=bot in alive, x=at[bot][0], y=0., z=at[bot][1], yaw=.3,
                speed=3., health=health[bot], max_health=100, shell_index=0, ammo_remaining=[10],
                reload_time=0. if ready[bot] else 2., world_pose=True,
                critical=dict(destroyed=[] if mobile[bot] else ['leftTrackHealth']))
                for bot in ids]
            living = [enemy for enemy in enemies if enemy['health'] > 0]
            states += [dict(id=enemy['id'], team=1, alive=True) for enemy in living
                       if not enemy['human']]
            players = [dict(id=40, team=1, alive=True)]
            known = planner.known_targets(states, players)
            invaders = [enemy for enemy, value in zip(enemies, inside)
                        if value and enemy['health'] > 0]
            planner.report_contacts([dict(
                observing_team=2, target_id=enemy['id'], target_team=1, visible=seen[slot],
                target_kind='human' if enemy['human'] else 'bot', x=enemy['at'][0], y=0.,
                z=enemy['at'][1], health=enemy['health'], max_health=enemy['max'],
                class_tag=enemy['tag'], armor=50.,
                shootable_by_bot_ids=fire[slot] if seen[slot] else [],
                threatened_bot_ids=threat[slot] if seen[slot] else [])
                for slot, enemy in enumerate(enemies) if enemy['health'] > 0], known, now)
            own, other = [[dict(id='%d:0' % team, x=x, y=0., z=z)]
                          for team, (x, z) in zip((2, 1), BASES)]
            defence = dict(
                bases={'1': [], '2': own if invaders else []},
                states={'1': {}, '2': dict(points=5, invaders=len(invaders), time_left=60.)},
                contributors={'1': [], '2': [dict(kind='human' if enemy['human'] else 'bot',
                                                  id=enemy['id']) for enemy in invaders]},
                capture_bases={'1': other, '2': own}, arena_bounds=None)
            orders = dict((value['id'], value) for value in planner.build_orders(
                crews, states, players, now, defence)['orders'])
            steps.append(dict(
                hits=hits, crews=[[
                    bot, at[bot], health[bot], ready[bot], mobile[bot], orders[bot]['target_id'],
                    orders[bot]['combat_mode'], orders[bot]['throttle_override'] == 0.,
                    [orders[bot]['move_position'][k] for k in 'xz'], orders[bot]['route_id']]
                    for bot in alive],
                enemies=[[enemy['id'], list(enemy['at']), enemy['health'], enemy['max'],
                          seen[slot], fire[slot], threat[slot], inside[slot]]
                         for slot, enemy in enumerate(enemies) if enemy['health'] > 0]))
            steps[-1]['crews'] = json.loads(json.dumps(steps[-1]['crews']))
            for bot in alive:
                order = orders[bot]
                if order['throttle_override'] == 0. or not mobile[bot]:
                    continue
                delta = [order['move_position'][k] - at[bot][i] for i, k in enumerate('xz')]
                part = min(1., 7. / max(.1, math.hypot(*delta)))
                at[bot] = [round(at[bot][i] + delta[i] * part, 3) for i in (0, 1)]
            for enemy in enemies:
                enemy['at'] = [round(enemy['at'][i] + enemy['drift'][i], 3) for i in (0, 1)]
        result.append(dict(
            reads=[[bot] + reads[bot] for bot in ids], bases=BASES, tags=[v['tag'] for v in enemies],
            crews=[dict(id=crew['id'], lane=lanes.index(crew['route']),
                        speed=crew['profile']['speed'],
                        damage=crew['profile']['shells'][0]['damage'],
                        profile=dict((key, crew['profile'][key]) for key in ARTILLERY))
                   for crew in crews], steps=steps))
    return dict(lanes=lanes, battles=result)


def compact(value):
    if isinstance(value, float):
        return round(value, 6)
    if isinstance(value, dict):
        return dict((key, compact(item)) for key, item in value.items())
    return [compact(item) for item in value] if isinstance(value, (list, tuple)) else value


def capture():
    rng = random.Random(20270101)
    graph = make_graph(rng)
    wet = prebaked_navigation.with_shore_hazards(graph)
    grid = TerrainGrid(None, baked_graph=wet)
    return compact(dict(
        source='existing Python Bot navigation, driver and tactics; synthetic inputs',
        graph=graph, shore=[index for index, value in enumerate(wet['hazards']) if value & 8],
        paths=paths(rng, grid), walks=walks(rng, wet), drives=drives(rng),
        engagements=engagements(rng) + engagements(rng, 8, [ARTILLERY]) +
        engagements(rng, 20, PROFILES + [ARTILLERY], True),
        covers=engagements(random.Random(20270102), 24, covers=True),
        squads=squads(rng)))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    args.output.write_text(json.dumps(capture(), separators=(',', ':')) + '\n', newline='\n')
