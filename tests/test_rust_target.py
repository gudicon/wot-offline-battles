"""Server-owned target state behind stock health, hit and kill callbacks."""
from types import SimpleNamespace as Object
import unittest
from unittest import mock

import test_rust_own_vehicle  # noqa: F401  Installs the client import path.
from gui.mods.offline_lan_0922 import rust_target
from gui.mods.offline_lan_0922.rust_target import Roster, TargetVehicle
from test_rust_critical import crew, device, modules, native_vehicle

FLAGS = Object(VEHICLE_KILLED=1, RICOCHET=2, ATTACK_IS_DIRECT_PROJECTILE=4,
               ATTACK_IS_EXTERNAL_EXPLOSION=8,
               MATERIAL_WITH_POSITIVE_DF_PIERCED_BY_PROJECTILE=16,
               MATERIAL_WITH_POSITIVE_DF_NOT_PIERCED_BY_PROJECTILE=32,
               MATERIAL_WITH_POSITIVE_DF_PIERCED_BY_EXPLOSION=64, FIRE_STARTED=128,
               DEVICE_PIERCED_BY_PROJECTILE=256, DEVICE_DAMAGED_BY_PROJECTILE=512,
               GUN_DAMAGED_BY_PROJECTILE=1024)
SHOT = Object(shell=Object(effectsIndex=1, kind='ARMOR_PIERCING'))


class Vector(tuple):
    def __new__(cls, *values):
        return tuple.__new__(cls, values)

    def __add__(self, other):
        return Vector(*[a + b for a, b in zip(self, other)])

    def __sub__(self, other):
        return Vector(*[a - b for a, b in zip(self, other)])

    def scale(self, factor):
        return Vector(*[a * factor for a in self])


def state(health=100, revision=0, **changes):
    return dict(dict(id=2, team=2, name='Bot', player=False,
                     selection={'vehicle': 'ussr:R11_MS-1'}, max_health=100,
                     health=health, alive=health > 0, revision=revision, spotted=True,
                     critical=modules(),
                     pose=dict(position=[1., 2., 3.], yaw=.5, pitch=.1, roll=.2,
                               turret_yaw=.25, gun_pitch=-.05),
                     motion=dict(track_scroll=[0., 0.], engine_enabled=True)), **changes)


def impact(verdict='pierced', damage=30, health=70, revision=1, **changes):
    return dict(dict(vehicle_id=2, verdict=verdict, component_name='vehicleHull',
                     position=[1., 2., 3.], direction=[0., 0., 1.], splash=False,
                     damage=damage, health=health, revision=revision, wreck=False,
                     critical=[]), **changes)


class TargetTests(unittest.TestCase):
    def setUp(self):
        self.log = log = []
        self.vehicle = vehicle = Object(
            id=92, health=100, isCrewActive=True, targetCaps=[],
            typeDescriptor=native_vehicle(log).typeDescriptor,
            showAmmoBayEffect=lambda *args: log.append(('rack',) + args))
        vehicle.update_tracks = lambda *args: log.append(('tracks',) + args)
        vehicle.onHealthChanged = lambda *args: log.append(('health', vehicle.health) + args)
        vehicle.set_isCrewActive = lambda old: log.append(('crew', vehicle.isCrewActive, old))
        vehicle.showVehicleCollisionEffect = lambda *args: log.append(('collision',) + args)
        vehicle.appearance = Object(compoundModel=object(), addCrashedTrack=lambda left: log.append(
            ('thrown', left)), boundEffects=Object(
            addNewToNode=lambda *args, **kw: log.append(('splash', kw['damageFactor']))))
        self.is_ready, self.destroy_error = False, None
        case = self

        class Factory:
            def __init__(self, *args, **kwargs):
                pass

            def create(self, descriptor, properties, position, rotation):
                log.append(('create', properties['health'], tuple(position), rotation))
                return 92

            def is_ready(self, entity_id):
                return case.is_ready

            def get(self, entity_id):
                return vehicle

            def projectile_collision_matrix(self, entity_id):
                return None

            def present_hit_impulse(self, entity_id, direction, impulse):
                log.append(('impulse', impulse))

            def destroy_all(self):
                log.append(('destroy',))
                if case.destroy_error:
                    raise case.destroy_error

        effects = dict((name, ('stages', name, None)) for name in (
            'armorRicochet', 'armorResisted', 'armorHit', 'armorSplashHit'))
        effects.update(targetImpulse=8., targetStickers={})
        self.effects = effects
        runtime = Object(
            bigworld=Object(), math=Object(Vector3=Vector, Matrix=lambda: Object(
                setTranslate=lambda value: None)),
            compatibility=Object(), tank_part_names=Object(HULL='hull'),
            vehicles=Object(g_cache=Object(shotEffects={1: effects})),
            constants=Object(VEHICLE_HIT_FLAGS=FLAGS, SHELL_TYPES_INDICES={'ARMOR_PIERCING': 3},
                             AMMOBAY_DESTRUCTION_MODE=Object(HE_DETONATION=2),
                             SPECIAL_VEHICLE_HEALTH=Object(TURRET_DETACHED=-13)),
            battle_feedback_common=Object(BATTLE_EVENT_TYPE=Object(
                DAMAGE=1, KILL=2, SPOTTED=3, TARGET_VISIBILITY=4, CRIT=5,
                RADIO_ASSIST=6, TRACK_ASSIST=7, STUN_ASSIST=8,
                packCrits=lambda count, reason, shell, gold: count + 100 * shell,
                packVisibility=lambda *args: 9, packDamage=lambda damage, reason, burst, shell, gold: (
                    damage + 1000 * reason + (10000 * shell if reason else 0))), NONE_SHELL_TYPE=7))
        avatar = Object(
            spaceID=7, terrainEffects=Object(addNew=lambda position, group, *args, **kw: log.append(
                ('effect', group, kw['attackerID'], kw['damageFactor']))),
            guiSessionProvider=Object(setVehicleHealth=lambda *args: log.append(('marker',) + args)),
            showShotResults=lambda rows: log.append(('voice', rows[0] >> 32, rows[0] & 0xffffffff)),
            onBattleEvents=lambda rows: log.append(
                ('ribbons', [(row['eventType'], row['details']) for row in rows])))
        binding = Object(
            properties_from_compact_descr=lambda *args: dict(publicInfo={}),
            set_vehicle_pose=lambda *args: log.append(('pose',) + args[2:]),
            update_vehicle_aim=lambda *args: log.append(('aim',) + args[1:]),
            start_vehicle_visual=lambda *args: log.append(('visible',) + args),
            stop_vehicle_visual=lambda *args: log.append(('unmarked',) + args),
            arena_vehicle_killed=lambda *args: log.append(('killed',) + args))
        descriptor = Object(maxHealth=100, makeCompactDescr=lambda: b'ms1')
        for name, value in (('selected_descriptor', lambda *args: descriptor),
                            ('set_draw_visibility', lambda *args: log.append(('draw', args[1])))):
            patch = mock.patch.object(rust_target, name, value)
            patch.start()
            self.addCleanup(patch.stop)
        self.descriptor = descriptor
        self.target = TargetVehicle(runtime, avatar, binding, 5., Factory)

    def ready(self, **kwargs):
        self.target.update(state(**kwargs))
        self.target.poll(1.)
        self.is_ready = True
        self.target.poll(2.)
        self.assertTrue(self.target.ready)
        del self.log[:]

    def names(self):
        return [row[0] for row in self.log]

    def test_no_target_creates_nothing_and_a_target_is_revealed_after_native_entry(self):
        self.target.poll(1.)
        self.assertEqual(self.log, [])
        self.target.update(state())
        self.target.poll(1.)
        self.target.poll(1.5)
        self.assertEqual(self.log, [('create', 100, (1., 2., 3.), (.2, .1, .5))])
        self.is_ready = True
        self.target.poll(2.)
        self.assertEqual(self.log[1:], [
            ('draw', True), ('visible', 92, True),
            ('pose', (.2, .1, .5), 0., None), ('aim', .5, .75, -.05), ('tracks', 0., 0., (1, 0))])
        self.assertTrue(self.vehicle._offlineNativeMarkerVisible)
        self.assertEqual(self.vehicle.targetCaps, [1])

    def test_a_lost_enemy_disappears_completely_and_returns_with_its_health(self):
        self.ready()
        self.target.update(state(spotted=False), .05, 3.)
        self.assertEqual(self.log[:3], [
            ('draw', False), ('tracks', 0., 0., (1, 0)), ('unmarked', 92, False)])
        self.assertEqual(self.names()[3:], ['pose', 'aim'])
        self.assertFalse(self.vehicle._spot_visible or self.vehicle._offlineNativeMarkerVisible)
        self.assertEqual(self.vehicle.targetCaps, [])
        del self.log[:]
        # A blind hit still damages; its marker learns that on return.
        self.target.struck(impact(), SHOT, 91)
        self.assertNotIn('marker', self.names())
        self.target.update(state(health=70, revision=1), .05, 3.1)
        self.assertIn(('marker', False, 92, 70, 0, 0), self.log)
        self.assertEqual(self.vehicle.targetCaps, [1])
        # Only the server knows who found it.
        self.assertNotIn(('ribbons', [(3, 0), (4, 9)]), self.log)

    def test_ribbons_show_what_the_server_credits(self):
        self.ready()
        for merit, damage in (('spotted', 0), ('radio', 40), ('track', 30), ('stun', 20)):
            self.target.credited(merit, damage)
        self.assertEqual(self.log, [('ribbons', [(3, 0), (4, 9)]), ('ribbons', [(6, 40)]),
                                    ('ribbons', [(7, 30)]), ('ribbons', [(8, 20)])])

    def test_an_unseen_enemy_starts_hidden_and_its_wreck_is_drawn_without_a_marker(self):
        self.ready(spotted=False)
        self.assertFalse(self.vehicle._offlineNativeDrawVisible)
        self.target.struck(impact(damage=100, health=0), SHOT, 91)
        self.target.update(state(health=0, revision=1, spotted=False), .05, 3.)
        self.assertIn(('draw', True), self.log)
        self.assertNotIn('visible', self.names())

    def test_a_stun_counts_down_only_over_a_shown_marker(self):
        self.ready()
        self.vehicle.stunInfo, ends = 0., []
        self.vehicle.set_stunInfo = lambda previous: ends.append(self.vehicle.stunInfo)
        self.target.runtime.bigworld.serverTime = lambda: 50.
        stun = lambda seconds: dict(id=1, remaining_us=seconds * 1000000)
        self.target.update(state(stun=stun(10)), .05, 3.)
        self.target.update(state(stun=stun(9), spotted=False), .05, 4.)
        self.target.update(state(stun=stun(7)), .05, 6.)
        self.target.update(state(), .05, 13.)
        self.assertEqual(ends, [60., 0., 57., 0.])

    def test_a_wreck_keeps_the_marker_it_had(self):
        self.ready()
        self.target.struck(impact(damage=100, health=0), SHOT, 91)
        self.target.update(state(health=0, revision=1, spotted=False), .05, 3.)
        self.assertNotIn('unmarked', self.names())
        self.assertNotIn('draw', self.names())

    def test_penetration_publishes_health_voice_and_damage_once(self):
        self.ready()
        self.target.struck(impact(), SHOT, 91)
        self.assertEqual(self.log, [
            ('impulse', 8.), ('effect', 'armorHit', 91, 30.), ('health', 70, 70, 91, 0),
            ('marker', False, 92, 70, 91, 0), ('voice', 4 | 16, 92), ('ribbons', [(1, 30)])])
        del self.log[:]
        self.target.update(state(health=70, revision=1))
        self.target.update(state(health=100, revision=0))  # Older coalesced frame.
        self.assertEqual((self.names(), self.vehicle.health),
                         (['pose', 'aim', 'tracks'] * 2, 70))

    def test_physical_motion_is_drawn_over_its_interval_with_running_tracks(self):
        self.ready()
        moved = state(motion=dict(track_scroll=[1.5, -1.], engine_enabled=True))
        self.target.update(moved, .05, 3.)
        self.target.update(state(motion=dict(track_scroll=[0., 0.], engine_enabled=False)), .05, 3.1)
        self.assertEqual([row for row in self.log if row[0] != 'aim'], [
            ('pose', (.2, .1, .5), .05, 3.), ('tracks', 1.5, -1., (2, 0)),
            ('pose', (.2, .1, .5), .05, 3.1), ('tracks', 0., 0., (0, 0))])

    def test_failed_motion_stops_only_the_moving_presentation(self):
        self.ready()
        del self.vehicle.update_tracks
        self.target.update(state(), .05, 3.)
        self.assertTrue(self.target.failed)
        del self.log[:]
        self.target.update(state(health=60, revision=1), .05, 3.1)
        self.assertEqual(self.names(), ['health', 'marker'])

    def test_ricochet_and_resisted_hits_change_no_health(self):
        self.ready()
        self.target.struck(impact('ricochet', 0, 100, 0), SHOT, 91)
        self.target.struck(impact('resisted', 0, 100, 0), SHOT, 91)
        self.assertEqual(self.log, [
            ('impulse', 8.), ('effect', 'armorRicochet', 91, 0.), ('voice', 4 | 2, 92),
            ('impulse', 8.), ('effect', 'armorResisted', 91, 0.), ('voice', 4 | 32, 92)])

    def test_kill_is_one_ordered_edge_and_a_wreck_only_shows_later_hits(self):
        self.ready(health=30)
        self.target.struck(impact(health=0), SHOT, 91)
        self.assertEqual(self.names(), ['impulse', 'effect', 'health', 'crew', 'marker',
                                        'killed', 'voice', 'ribbons'])
        self.assertEqual(self.log[-3:], [
            ('killed', 92, 91, 0), ('voice', 1 | 4 | 16, 92), ('ribbons', [(1, 30), (2, 0)])])
        self.assertEqual(self.vehicle.targetCaps, [])
        del self.log[:]
        self.target.struck(impact(damage=0, health=0, wreck=True), SHOT, 91)
        self.assertEqual(self.names(), ['effect'])

    def test_ram_shows_the_collision_and_packs_no_shell(self):
        self.ready(health=30)
        loss = dict(vehicle_id=2, damage=12, health=18, revision=1)
        self.target.rammed(loss, [1., 2., 3.], 8., 91)
        self.assertEqual(self.log, [
            ('collision', (1., 2., 3.), 8.), ('health', 18, 18, 91, 2),
            ('marker', False, 92, 18, 91, 2), ('ribbons', [(1, 72012)])])
        del self.log[:]
        # The other side alone was hurt: the contact is still seen.
        self.target.rammed(dict(loss, damage=0), [1., 2., 3.], 4., 91)
        self.assertEqual(self.names(), ['collision'])
        del self.log[:]
        self.target.rammed(dict(loss, damage=18, health=0, revision=2), [1., 2., 3.], 9., 91)
        self.assertIn(('killed', 92, 91, 2), self.log)
        self.assertEqual(self.log[-1], ('ribbons', [(1, 72018), (2, 0)]))
        # An older snapshot cannot heal the wreck.
        self.target.update(state(health=18, revision=1))
        self.assertEqual(self.vehicle.health, 0)

    def test_splash_uses_the_hull_effect_and_quarter_impulse(self):
        self.ready()
        self.target.struck(impact('resisted', 10, 90, splash=True), SHOT, 91)
        self.assertEqual(self.log[:2], [('impulse', 2.), ('splash', 10.)])
        self.assertEqual(self.log[-2:], [('voice', 8 | 64, 92), ('ribbons', [(1, 10)])])

    def test_only_components_with_stock_sticker_models_are_marked(self):
        self.effects['targetStickers'] = {'armorPierced': 4, 'armorResisted': 5}
        self.ready()
        marked = []
        with mock.patch.object(rust_target, 'encode_damage_sticker',
                               lambda *args: marked.append(args[4:6])):
            self.target.struck(impact('resisted', 0, 100, component_name='vehicleChassis'), SHOT, 91)
            self.target.struck(impact(revision=2), SHOT, 91)
        self.assertEqual(marked, [('vehicleHull', 4)])

    def test_missing_effect_does_not_lose_damage(self):
        self.ready()
        del self.effects['armorHit']
        self.target.struck(impact(), SHOT, 91)
        self.assertEqual(self.names(), ['impulse', 'health', 'marker', 'voice', 'ribbons'])

    def test_damage_taken_while_loading_is_published_on_readiness(self):
        self.target.update(state())
        self.target.poll(1.)
        self.target.struck(impact(), SHOT, 91)
        self.is_ready = True
        self.target.poll(2.)
        self.assertEqual(self.log[-2:], [('health', 70, 70, 0, 0), ('marker', False, 92, 70, 0, 0)])

    def test_health_mismatch_and_timeout_disable_only_the_presentation(self):
        self.descriptor.maxHealth = 90
        self.target.update(state())
        self.target.poll(1.)
        self.assertTrue(self.target.failed)
        self.assertEqual(self.log, [])
        self.target.struck(impact(), SHOT, 91)

    def test_loading_timeout_is_reported_and_still_cleaned_up(self):
        self.target.update(state())
        self.target.poll(1.)
        self.target.poll(6.)
        self.assertTrue(self.target.failed)
        self.destroy_error = RuntimeError('native deletion failed')
        self.target.close()
        self.target.close()
        self.assertEqual(self.names().count('destroy'), 1)
        self.target.update(state(health=1, revision=5))
        self.target.struck(impact(), SHOT, 91)
        self.assertNotIn('health', self.names())

    def test_module_and_crew_losses_reach_the_voice_and_the_damage_log(self):
        self.ready()
        self.target.struck(impact(critical=[
            device('gunHealth', 'destroyed'), crew('driverHealth'),
            dict(kind='fire', burning=True)]), SHOT, 91)
        rows = dict((row[0], row[1:]) for row in self.log)
        self.assertEqual(rows['voice'][0], 4 | 16 | 128 | 256 | 512 | 1024)
        self.assertEqual(rows['ribbons'], ([(1, 30), (5, 302)],))

    def test_fire_burns_the_drawn_target_and_can_destroy_it(self):
        self.ready()
        self.target.update(state(critical=modules(burning=True, destroyed=['leftTrackHealth'])))
        self.assertIn(('burns',), self.log)
        self.assertIn(('thrown', True), self.log)
        del self.log[:]
        loss = dict(vehicle_id=2, cause='fire', damage=100, health=0, revision=3, critical=[])
        self.target.suffered(loss, 91)
        self.assertIn(('health', 0, 0, 91, 1), self.log)
        self.assertIn(('killed', 92, 91, 1), self.log)
        self.assertEqual(self.log[-1][1][0], (1, 100 + 1000 + 10000 * 7))
        self.target.update(state(health=0, revision=3))
        self.assertIn(('extinguished',), self.log)

    def test_a_drowned_enemy_dies_by_nobody(self):
        self.ready()
        del self.log[:]
        self.target.suffered(dict(vehicle_id=2, cause='drowning', damage=100, health=0,
                                  revision=3, critical=[]), 0, False)
        self.assertIn(('killed', 92, 0, 5), self.log)
        self.assertNotIn('events', self.names())

    def test_a_detonated_rack_is_shown_before_the_wreck(self):
        self.ready()
        self.target.struck(impact(damage=100, health=0, critical=[dict(kind='ammo_rack')]),
                           SHOT, 91)
        self.assertLess(self.names().index('rack'), self.names().index('killed'))
        # Stock assembles the wreck without its turret from this health.
        self.assertIn(('health', -13, -13, 91, 0), self.log)
        self.assertTrue(self.vehicle._Vehicle__turretDetachmentConfirmed)
        self.assertEqual([row for row in self.log if row[0] == 'marker'],
                         [('marker', False, 92, -13, 91, 0)])
        self.target.update(state(health=0, revision=2, critical=modules(ammo_rack=True)))
        self.assertEqual(self.names().count('health'), 1)

    def test_a_rack_known_from_a_snapshot_alone_takes_the_turret_too(self):
        self.ready()
        self.target.update(state(health=0, revision=2, critical=modules(ammo_rack=True)))
        self.assertIn(('health', -13, -13, 0, 0), self.log)

    def test_malformed_wire_data_is_rejected(self):
        for bad in (state(health=101), state(max_health=0), state(pose={}), state(motion=None), state(spotted=None), state(revision=True)):
            with self.assertRaises(ValueError):
                self.target.update(bad)
        self.target.update(state())
        for bad in (impact('through'), impact(direction=[0., 0.]), impact(damage=-1),
                    impact(vehicle_id=3)):
            with self.assertRaises(ValueError):
                self.target.struck(bad, SHOT, 91)

    def test_a_hit_by_somebody_else_or_on_an_ally_has_no_feedback_for_the_player(self):
        self.ready()
        self.target.struck(impact(), SHOT, 93, False)
        self.target.rammed(dict(vehicle_id=2, damage=12, health=58, revision=2),
                           [1., 2., 3.], 8., 93, False)
        self.assertEqual(self.names(), ['impulse', 'effect', 'health', 'marker', 'collision',
                                        'health', 'marker'])
        del self.log[:]
        self.target.ally = True
        self.target.struck(impact(damage=58, health=0, revision=3), SHOT, 91)
        self.assertEqual(self.names(), ['impulse', 'effect', 'health', 'crew', 'marker', 'killed'])


class RosterTests(unittest.TestCase):
    def setUp(self):
        self.log = log = []

        class Vehicle:
            def __init__(self, runtime, avatar, binding, timeout, ally, label, describe, on_kill,
                         paint):
                self.ally, self.label, self.describe = ally, label, describe
                self.paint = paint
                self.on_kill = on_kill
                self.ready = self.failed = False
                self.engine_id = self.state = None

            def update(self, state, interval, now):
                self.state = state

            def poll(self, now):
                log.append(self.state['id'])
                self.engine_id = 90 + self.state['id']

            def close(self):
                log.append(('close', self.state['id']))

            def credited(self, *args):
                log.append(('credit', self.state['id']) + args)

        patch = mock.patch.object(
            rust_target, 'selected_descriptor',
            lambda vehicles, selection: log.append(('describe', selection['vehicle'])) or Object())
        patch.start()
        self.addCleanup(patch.stop)
        self.binding = Object(arena_vehicle_statistics=lambda *args: log.append(('frags',) + args))
        self.roster = Roster(Object(vehicles=None), None, self.binding, 5., 1,
                             lambda selection, descriptor, level: (
                                 selection['vehicle'], 'laying', level),
                             Vehicle, paints={3: ('paint', 2)})
        self.session = Object(configure_crews=lambda *args: log.append(('crews',) + args))

    def states(self, count):
        return [state(id=index, team=1 + index % 2, player=index == 3,
                      selection={'vehicle': 'ab'[index // 5]},
                      crew_level=None if index == 3 else 90 if index == 6 else 100) for index in range(1, count + 1)]

    def test_a_ribbon_waits_for_its_vehicle(self):
        self.roster.update(self.states(4), 1, 0., 1.)
        self.assertEqual([self.roster.vehicles[key].paint for key in (2, 3)],
                         [('', 0), ('paint', 2)])
        self.roster.begin(self.session, 50)
        self.roster.vehicles[4].failed = True
        for target in (2, 4):
            self.roster.credited(dict(target_id=target, merit='radio', damage=40))
        self.roster.poll(1.)
        self.assertNotIn(('credit', 2, 'radio', 40), self.log)
        self.roster.vehicles[2].ready = True
        self.roster.poll(2.)
        self.roster.poll(3.)
        self.assertEqual(self.log.count(('credit', 2, 'radio', 40)), 1)
        self.assertNotIn(('credit', 4, 'radio', 40), self.log)

    def test_vehicles_load_a_few_at_a_time_and_crews_are_armed_when_all_are_drawn(self):
        self.roster.update(self.states(8), 1, 0., 1.)
        self.roster.poll(1.)
        self.assertEqual(self.log, [])  # The own Vehicle comes first.
        self.roster.begin(self.session, 50)
        self.roster.poll(1.)
        self.assertEqual(self.log, [2, 3, 4, 5])
        self.assertEqual([self.roster.vehicles[index].ally for index in (2, 3)], [True, False])
        self.assertEqual([self.roster.engine_id(index) for index in (1, 2, 8, 99)], [50, 92, 0, 0])
        for vehicle in self.roster.vehicles.values():
            vehicle.ready = True
        self.roster.vehicles[8].ready, self.roster.vehicles[8].failed = False, True
        del self.log[:]
        for unused in range(4):
            self.roster.poll(2.)
        # A player brings the own gun; one request covers every equal crew.
        self.assertEqual(self.log, [
            ('describe', 'a'), ('describe', 'b'),
            ('crews', [2, 4], 'a', 'laying', 100),
            ('crews', [5, 7, 8], 'b', 'laying', 100), ('crews', [6], 'b', 'laying', 90)])

    def test_kills_are_counted_for_their_vehicle(self):
        for attacker in (92, 0, 92):
            self.roster.killed(attacker)
        self.assertEqual(self.log, [('frags', 92, 1), ('frags', 92, 2)])

    def test_a_malformed_roster_is_refused_and_a_closed_one_stays_closed(self):
        with self.assertRaises(ValueError):
            self.roster.update(None, 1, 0., 1.)
        self.roster.update(self.states(2), 1, 0., 1.)
        self.roster.close()
        self.roster.close()
        self.assertEqual(self.log, [('close', 2)])


if __name__ == '__main__':
    unittest.main()
