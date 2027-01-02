"""Main-thread input ownership and server-only pose presentation contracts."""
import importlib.util
import math
from pathlib import Path
import unittest
from unittest import mock

PATH = Path(__file__).resolve().parents[1] / 'src/res/scripts/client/gui/mods/offline_lan_0922/rust_tank.py'
SPEC = importlib.util.spec_from_file_location('rust_tank_under_test', PATH)
tank = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(tank)
MAP = dict(client_build='wot-0.9.22.0.1-cn-1513', map='38_mannerheim_line')

BATTLE = dict(generation=1, started=True, seconds_left=900.)


def vehicle(generation=1, time_us=0, owner=7, **changes):
    result = dict(id=1, generation=generation, physics_time_us=time_us,
                  input_sequence=0, owner_id=owner, map_identity=MAP,
                  aim_sequence=0, gun_angles=None,
                  engine_enabled=True, status='active', selection={'vehicle': 'ussr:R11_MS-1'},
                  center=[0., 2., 0.], basis=[[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                  presentation_basis=[[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                  model_origin_from_core=[0., -1., 0.],
                  track_scroll=[0., 0.],
                  linear_velocity=[0., 0., 0.], angular_velocity=[0., 0., 0.])
    result.update(changes)
    return result


class Connection:
    welcome = dict(player_id=7, capabilities=['tank_control_v2', 'tank_aim_v2', 'tank_gun_v19'], map_identity=MAP)
    closed = False

    def __init__(self):
        self.messages = []
        self.requests = []

    def request(self, kind, **fields):
        self.requests.append(dict(type=kind, **fields))
        return len(self.requests)

    def poll(self):
        messages, self.messages = self.messages, []
        return messages

    def close(self):
        self.closed = True


class Presentation:
    def __init__(self):
        self.updates, self.targets, self.ricochets, self.broken = [], [], [], []
        self.removed = 0

    def spawn(self, value):
        self.spawned = value

    def update(self, value, interval, now):
        self.updates.append((value, interval, now))

    def tracks_blocked(self, blocked):
        self.blocked = blocked

    def vehicles_updated(self, states, own_id, interval, now):
        self.targets.append((states, own_id))

    def projectile_ricocheted(self, ricochet):
        self.ricochets.append(ricochet)

    def scenery_broken(self, items):
        self.broken += items

    ray = None

    def burst_ray(self):
        return self.ray

    def bases_updated(self, value):
        self.bases = value

    def battle_finished(self, result):
        self.result = result

    def remove(self):
        self.removed += 1

    def poll(self, now):
        pass


class TankTests(unittest.TestCase):
    def test_fire_only_gate_preserves_other_avatars_and_later_wrappers(self):
        calls = []

        class Avatar:
            def shoot(self, isRepeat=False):
                calls.append((self, isRepeat))
                return True

        avatar, other = Avatar(), Avatar()
        original = Avatar.shoot
        gate = tank.AvatarFireLock(avatar)
        self.assertFalse(avatar.shoot(isRepeat=True))
        self.assertEqual(calls, [])
        self.assertTrue(other.shoot())
        wrapped = Avatar.shoot

        def later(instance, isRepeat=False):
            return wrapped(instance, isRepeat)

        Avatar.shoot = later
        gate.close()
        gate.close()
        self.assertIs(Avatar.shoot, later)
        self.assertTrue(avatar.shoot(True))
        self.assertEqual(calls, [(other, False), (avatar, True)])
        Avatar.shoot = original
        second = tank.AvatarFireLock(avatar)
        second.close()
        self.assertIs(Avatar.shoot, original)

    def test_broken_objects_belong_to_one_generation_and_are_checked(self):
        item = dict(kind='fragile', chunk_id=7, item_index=3, material_kind=None,
                    position=[1., 2., 3.], fall_yaw=.5, speed=4., shot=False)
        self.spawn(generation=2)
        for generation in (1, 2, None):
            self.connection.messages.append(dict(
                type='destructibles_broken', generation=generation, items=[item]))
        self.session.poll(11.)
        self.assertEqual(self.presentation.broken, [item])
        module = dict(item, kind='module', material_kind=73)
        self.assertEqual(tank.checked_broken([module]), [module])
        for changes in (dict(kind='wall'), dict(material_kind=73), dict(kind='module'),
                        dict(position=[1., 2.]), dict(speed=float('nan')), dict(shot=None),
                        dict(chunk_id=-1)):
            with self.assertRaises(ValueError):
                tank.checked_broken([dict(item, **changes)])

    def setUp(self):
        self.connection = Connection()
        self.presentation = Presentation()
        self.session = tank.TankSession(self.connection, MAP, self.presentation)

    def spawn(self, **changes):
        self.connection.messages.append(dict(type='tank_spawn', battle=BATTLE, vehicles=[], vehicle=vehicle(**changes)))
        self.session.poll(10.)

    def test_a_tank_is_taken_once_with_the_body_of_its_devices(self):
        body = dict(mass_kg=5059., health=dict(leftTrackHealth=1.2))
        self.assertEqual(self.session.take(body), self.session.take(body))
        self.assertEqual([request['build'] for request in self.connection.requests], [body])

    def test_only_after_the_result_may_the_server_go_away(self):
        for finished in (False, True):
            self.setUp()
            self.spawn()
            self.session.finished = finished
            self.connection.poll = mock.Mock(side_effect=ConnectionResetError('10054'))
            self.connection.closed = True
            removed = self.presentation.removed
            if finished:
                self.assertEqual(self.session.poll(11.), [])
                self.assertIsNone(self.session.change_gun_setting('reload_clip'))
            else:
                with self.assertRaises(ConnectionResetError):
                    self.session.poll(11.)
            self.assertEqual(self.session.closed, not finished)
            self.assertEqual(self.presentation.removed - removed, int(not finished))

    def test_latest_keyboard_state_is_sent_once_and_focus_loss_sends_neutral(self):
        self.session.take()
        self.session.set_controls(1)
        self.session.set_controls(5)
        self.spawn()
        self.assertEqual(self.connection.requests[-1]['signals'], 5)
        self.assertEqual(self.connection.requests[-1]['sequence'], 1)
        count = len(self.connection.requests)
        for _ in range(5):
            self.session.poll(11.)
        self.assertEqual(len(self.connection.requests), count)
        self.session.focus_lost()
        self.session.poll(12.)
        self.assertEqual(self.connection.requests[-1]['signals'], 0)
        self.assertEqual(self.connection.requests[-1]['sequence'], 2)

    def test_native_angles_coalesce_independently_of_movement_and_reset_on_respawn(self):
        self.spawn()
        self.session.set_aim(0.1, -0.2)
        self.session.set_aim(0.3, -0.1)
        self.session.poll(11.)
        aim = self.connection.requests[-1]
        self.assertEqual(aim, dict(type='tank_aim', generation=1, sequence=1,
                                   gun_angles=(0.3, -0.1)))
        count = len(self.connection.requests)
        self.session.poll(12.)
        self.assertEqual(len(self.connection.requests), count)
        self.session.set_movement(5)
        self.session.poll(13.)
        self.assertEqual(self.connection.requests[-1]['type'], 'tank_input')
        self.assertEqual(self.connection.requests[-1]['sequence'], 2)
        for invalid in [True, float('nan'), float('inf')]:
            with self.assertRaises(ValueError):
                self.session.set_aim(invalid, 0.)
        self.connection.messages = [dict(type='tank_removed', generation=1)]
        self.session.poll(14.)
        self.spawn(generation=2)
        self.session.set_aim(-0.2, 0.1)
        self.session.poll(15.)
        self.assertEqual(self.connection.requests[-1]['generation'], 2)
        self.assertEqual(self.connection.requests[-1]['sequence'], 1)

    def test_a_fast_client_sends_only_the_latest_angles_forty_times_a_second(self):
        self.spawn()
        for frame in range(301):
            self.session.set_aim(frame * 0.001, 0.)
            self.session.poll(11. + frame / 300.)
        aims = [value for value in self.connection.requests if value['type'] == 'tank_aim']
        self.assertTrue(30 <= len(aims) <= 41, len(aims))
        self.session.poll(13.)
        self.assertEqual(self.connection.requests[-1]['gun_angles'], (0.3, 0.))

    def test_running_burst_adds_the_present_gun_ray_until_it_ends(self):
        self.spawn()
        self.session.set_aim(0.1, -0.2)
        self.session.poll(11.)
        rays = [dict(origin=(0., 1., value)) for value in (1., 1., 2.)] + [None, None]
        for place, ray in enumerate(rays):
            self.presentation.ray = ray
            self.session.poll(12. + place)
        aims = [value for value in self.connection.requests if value['type'] == 'tank_aim']
        self.assertEqual([value.get('trigger') for value in aims], [None, rays[0], rays[2], None])
        self.assertEqual([value['sequence'] for value in aims], [1, 2, 3, 4])
        self.assertEqual([value['gun_angles'] for value in aims], [(0.1, -0.2)] * 4)

    def test_gun_state_and_launch_name_a_place_inside_the_burst(self):
        state = dict(selected=0, clip=2, remaining_us=0, reload_us=5, revision=1,
                     reload_cycle=1, ammunition=[2])
        for burst in (None, dict(next=1, count=3)):
            self.assertIs(tank.checked_gun_state(dict(state, burst=burst))['burst'], burst)
        for burst in (3, dict(next=3, count=3), dict(next=1), dict(next=-1, count=3)):
            with self.assertRaises(ValueError):
                tank.checked_gun_state(dict(state, burst=burst))
        self.spawn()
        self.connection.messages = [dict(type='projectile_launch', projectile=dict(
            owner_id=7, round=dict(generation=1)), burst_index=2, burst_count=2)]
        with self.assertRaisesRegex(ValueError, 'burst'):
            self.session.poll(12.)

    def test_aim_snapshot_requires_a_finite_sample_for_a_nonzero_sequence(self):
        for changes in [dict(aim_sequence=1), dict(gun_angles=[0., 0.]),
                        dict(aim_sequence=1, gun_angles=[0., float('nan')])]:
            with self.assertRaises(ValueError):
                tank.checked_vehicle(vehicle(**changes), MAP)

    def test_late_snapshots_and_old_generations_never_rewind_or_recreate_a_vehicle(self):
        self.spawn()
        self.connection.messages = [dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(time_us=100000)),
                                    dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(time_us=50000))]
        self.session.poll(10.1)
        self.assertEqual(self.presentation.updates[-1][1], 0.1)
        self.assertEqual(len(self.presentation.updates), 2)
        self.connection.messages = [dict(type='tank_removed', generation=1),
                                    dict(type='tank_spawn', battle=BATTLE, vehicles=[], vehicle=vehicle()),
                                    dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(time_us=200000))]
        self.session.poll(10.2)
        self.assertIsNone(self.session.vehicle)
        self.spawn(generation=2)
        self.assertEqual(self.session.vehicle['generation'], 2)
        self.assertEqual(self.connection.requests[-1]['sequence'], 1)

    def test_spectator_never_sends_input_and_closed_connection_releases_presentation(self):
        self.spawn(owner=8)
        self.session.set_controls(1)
        self.session.poll(11.)
        self.assertEqual(self.connection.requests, [])
        self.connection.closed = True
        self.session.poll(12.)
        self.assertTrue(self.session.closed)
        self.assertIsNone(self.session.vehicle)

    def test_non_finite_or_changed_identity_snapshot_is_rejected_before_presentation(self):
        for changes in [dict(center=[float('inf'), 0., 0.]), dict(basis=[]), dict(owner=9),
                        dict(model_origin_from_core=[0., float('nan'), 0.]),
                        dict(model_origin_from_core=[0., -2., 0.])]:
            self.setUp()
            self.spawn()
            self.connection.messages = [dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(time_us=1, **changes))]
            with self.assertRaises(ValueError):
                self.session.poll(11.)
            self.assertTrue(self.connection.closed)
            self.assertEqual(len(self.presentation.updates), 1)

    def test_avatar_input_bypasses_native_filter_and_mailbox_only_for_its_owner(self):
        calls = []

        class Avatar:
            _PlayerAvatar__isOnArena = True

            def moveVehicle(self, flags, down):
                calls.append((self, flags, down))

        self.spawn()
        avatar, other = Avatar(), Avatar()
        original = Avatar.moveVehicle
        hook = tank.AvatarInput(avatar, self.session)
        avatar.moveVehicle(5 | 16 | 64, True)
        self.assertIs(self.presentation.blocked, True)
        other.moveVehicle(2, True)
        self.session.poll(11.)
        self.assertEqual(calls, [(other, 2, True)])
        self.assertEqual(self.connection.requests[-1]['signals'], 5 | 16)
        hook.close()
        hook.close()
        self.assertIs(Avatar.moveVehicle, original)
        self.session.poll(12.)
        self.assertEqual(self.connection.requests[-1]['signals'], 0)

    def test_binding_presentation_uses_server_basis_and_explicit_model_origin(self):
        calls = []

        class Binding:
            def set_vehicle_pose(self, *args, **kwargs):
                calls.append((args, kwargs))

        presenter = tank.BindingPresentation(Binding(), 42, {'vehicle': 'ussr:R11_MS-1'}, [0., -1., 0.])
        snapshot = vehicle(presentation_basis=[[0., 0., -1.], [0., 1., 0.], [1., 0., 0.]])
        presenter.spawn(snapshot)
        presenter.update(snapshot, 0.05, 3.)
        args, kwargs = calls[-1]
        self.assertEqual(args[:2], (42, (0., 1., 0.)))
        self.assertAlmostEqual(args[2][2], math.pi / 2.)
        self.assertEqual(kwargs, dict(relax_time=0.05, now=3.))
        presenter.remove()
        presenter.update(snapshot, 0.05, 4.)
        self.assertEqual(len(calls), 1)

    def test_output_basis_rotates_origin_on_a_slope_without_replacing_physical_basis(self):
        physical = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
        output = [[0.8, 0.6, 0.], [-0.6, 0.8, 0.], [0., 0., 1.]]
        snapshot = vehicle(basis=physical, presentation_basis=output,
                           center=[10., 20., 30.], model_origin_from_core=[0., -2., 0.5])
        presenter = tank.BindingPresentation(None, 42, snapshot['selection'])
        presenter.spawn(snapshot)
        position, rotation = presenter.pose(snapshot)
        self.assertEqual(position, (11.2, 18.4, 30.5))
        self.assertAlmostEqual(rotation[0], math.atan2(0.6, 0.8))
        self.assertEqual(snapshot['basis'], physical)

    def test_output_basis_and_track_scroll_are_required_finite_contracts(self):
        for field, values in [('presentation_basis', [None, [], [[float('nan')]*3]*3]),
                              ('track_scroll', [None, [0.], [0., float('inf')]])]:
            for value in values:
                with self.subTest(field=field, value=value):
                    with self.assertRaises(ValueError):
                        tank.checked_vehicle(vehicle(**{field: value}), MAP)
            snapshot = vehicle()
            del snapshot[field]
            with self.assertRaises(ValueError):
                tank.checked_vehicle(snapshot, MAP)

    def test_presentation_uses_required_server_origin_and_checks_explicit_expectation(self):
        presenter = tank.BindingPresentation(None, 42, vehicle()['selection'])
        snapshot = vehicle(model_origin_from_core=[0., -2., 0.25])
        presenter.spawn(snapshot)
        self.assertEqual(presenter.pose(snapshot)[0], (0., 0., 0.25))
        del snapshot['model_origin_from_core']
        with self.assertRaisesRegex(ValueError, 'server model origin'):
            presenter.spawn(snapshot)
        presenter = tank.BindingPresentation(None, 42, vehicle()['selection'], [0., -1., 0.])
        with self.assertRaisesRegex(ValueError, 'differs from Rust tank'):
            presenter.spawn(vehicle(model_origin_from_core=[0., -2., 0.]))


class Factory:
    """A model remains unavailable until explicit resource completion."""
    def __init__(self):
        self.actors = {}
        self.next_id = 1000
        self.destroy_failure = False
        self.synchronous = False

    def create(self, descriptor, properties, position, rotation):
        entity_id = self.next_id
        self.next_id += 1
        self.actors[entity_id] = dict(ready=False, error=None,
                                      position=position, rotation=rotation)
        if self.synchronous:
            self.complete(entity_id)
        return entity_id

    def complete(self, entity_id):
        if entity_id in self.actors:
            class Entity:
                class model:
                    matrix = object()
            self.actors[entity_id].update(ready=True, entity=Entity())

    def is_ready(self, entity_id):
        return self.actors.get(entity_id, {}).get('ready', False)

    def error(self, entity_id):
        return self.actors.get(entity_id, {}).get('error')

    def get(self, entity_id):
        return self.actors[entity_id]['entity']

    def destroy(self, entity_id):
        if self.destroy_failure:
            raise RuntimeError('native teardown failed')
        self.actors.pop(entity_id, None)

    def test_a_battle_result_ends_input_of_its_own_generation(self):
        connection, presentation = Connection(), Presentation()
        session = tank.TankSession(connection, MAP, presentation)
        connection.messages = [
            dict(type='tank_spawn', battle=BATTLE, vehicles=[], vehicle=vehicle()),
            dict(type='battle_result', generation=9, result='stale'),
            dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(time_us=1), bases='circles')]
        session.poll(0.)
        self.assertEqual(presentation.bases, 'circles')
        self.assertFalse(session.finished)
        connection.messages = [dict(type='battle_result', generation=1, result='captured')]
        session.poll(.1)
        self.assertEqual(presentation.result, 'captured')
        sent = len(connection.requests)
        session.set_movement(1)
        session.poll(.2)
        self.assertEqual(len(connection.requests), sent)
        connection.messages = [dict(type='tank_spawn', battle=BATTLE, vehicles=[], vehicle=vehicle(2))]
        session.poll(.3)
        self.assertFalse(session.finished)


class FactoryPresentationTests(unittest.TestCase):
    def setUp(self):
        self.factory = Factory()
        self.camera = type('Camera', (), {})()
        self.previous = self.camera.vehicleMProv = object()
        self.poses = []

        class Binding:
            def set_vehicle_pose(unused_self, *args, **kwargs):
                self.poses.append((args, kwargs))

        self.presentation = tank.FactoryPresentation(
            Binding(), self.factory, object(), {}, vehicle()['selection'],
            [0., -1., 0.], load_timeout=5., camera=self.camera)
        self.connection = Connection()
        self.session = tank.TankSession(self.connection, MAP, self.presentation)

    def spawn(self, generation=1):
        self.connection.messages = [dict(type='tank_spawn', battle=BATTLE, vehicles=[], vehicle=vehicle(generation))]
        self.session.poll(10.)
        return self.presentation.entity_id

    def test_async_completion_without_new_snapshot_attaches_camera_then_restores(self):
        entity_id = self.spawn()
        self.assertFalse(self.presentation.ready)
        self.assertIs(self.camera.vehicleMProv, self.previous)
        self.assertEqual(self.factory.actors[entity_id]['position'], (0., 1., 0.))
        self.factory.complete(entity_id)
        self.session.poll(11.)
        self.assertTrue(self.presentation.ready)
        provider = self.factory.get(entity_id).model.matrix
        self.assertIs(self.camera.vehicleMProv, provider)
        self.session.close()
        self.session.close()
        self.assertEqual(self.factory.actors, {})
        self.assertIs(self.camera.vehicleMProv, self.previous)

    def test_synchronous_completion_and_generation_replacement_release_old_actor(self):
        self.factory.synchronous = True
        old_id = self.spawn()
        self.assertTrue(self.presentation.ready)
        new_id = self.spawn(2)
        self.assertNotEqual(new_id, old_id)
        self.assertNotIn(old_id, self.factory.actors)
        self.assertIs(self.camera.vehicleMProv, self.factory.get(new_id).model.matrix)

    def test_late_completion_after_remove_cannot_attach_old_generation(self):
        old_id = self.spawn()
        self.connection.messages = [dict(type='tank_removed', generation=1)]
        self.session.poll(11.)
        self.factory.complete(old_id)
        self.session.poll(12.)
        self.assertEqual(self.factory.actors, {})
        self.assertIs(self.camera.vehicleMProv, self.previous)
        self.assertFalse(self.presentation.ready)

    def test_load_failure_and_timeout_close_connection_and_remove_actor(self):
        for fail in (True, False):
            self.setUp()
            entity_id = self.spawn()
            if fail:
                self.factory.actors[entity_id]['error'] = 'missing compound'
            with self.assertRaisesRegex(RuntimeError, 'load failed|timed out'):
                self.session.poll(15.)
            self.assertTrue(self.session.closed)
            self.assertTrue(self.connection.closed)
            self.assertEqual(self.factory.actors, {})

    def test_failed_teardown_retains_identity_for_retry_after_session_closed(self):
        entity_id = self.spawn()
        self.factory.complete(entity_id)
        self.session.poll(11.)
        self.factory.destroy_failure = True
        with self.assertRaisesRegex(RuntimeError, 'native teardown failed'):
            self.session.close()
        self.assertTrue(self.connection.closed)
        self.assertEqual(self.presentation.entity_id, entity_id)
        self.assertIs(self.camera.vehicleMProv, self.previous)
        self.factory.destroy_failure = False
        self.session.close()
        self.assertEqual(self.factory.actors, {})

    def test_camera_taken_by_another_owner_is_preserved_on_close(self):
        self.factory.synchronous = True
        self.spawn()
        other = self.camera.vehicleMProv = object()
        self.session.close()
        self.assertIs(self.camera.vehicleMProv, other)

    def test_camera_rejection_restores_previous_provider_and_releases_actor(self):
        previous = self.previous

        class RejectingCamera:
            def get(self):
                return previous

            def set(self, value):
                pass

            vehicleMProv = property(get, set)

        self.presentation.camera = RejectingCamera()
        self.factory.synchronous = True
        with self.assertRaisesRegex(RuntimeError, 'camera rejected'):
            self.spawn()
        self.assertEqual(self.factory.actors, {})
        self.assertTrue(self.connection.closed)

    def test_ready_actor_losing_model_closes_session(self):
        self.factory.synchronous = True
        entity_id = self.spawn()
        self.factory.actors[entity_id]['ready'] = False
        with self.assertRaisesRegex(RuntimeError, 'lost its native model'):
            self.session.poll(11.)
        self.assertEqual(self.factory.actors, {})

    def test_failed_camera_restore_retains_model_until_retry(self):
        class Camera:
            fail_restore = False

            def __init__(self, previous):
                self.previous = self.value = previous

            def get(self):
                return self.value

            def set(self, value):
                if value is self.previous and self.fail_restore:
                    raise RuntimeError('camera restore failed')
                self.value = value

            vehicleMProv = property(get, set)

        camera = self.presentation.camera = Camera(self.previous)
        self.factory.synchronous = True
        entity_id = self.spawn()
        camera.fail_restore = True
        with self.assertRaisesRegex(RuntimeError, 'camera restore failed'):
            self.session.close()
        self.assertEqual(self.presentation.entity_id, entity_id)
        self.assertIn(entity_id, self.factory.actors)
        camera.fail_restore = False
        self.session.close()
        self.assertIs(camera.vehicleMProv, self.previous)
        self.assertEqual(self.factory.actors, {})

    def test_camera_setter_raising_after_assignment_still_restores_before_destroy(self):
        class Camera:
            def __init__(self, previous):
                self.previous = self.value = previous

            def get(self):
                return self.value

            def set(self, value):
                self.value = value
                if value is not self.previous:
                    raise RuntimeError('setter failed after assignment')

            vehicleMProv = property(get, set)

        camera = self.presentation.camera = Camera(self.previous)
        self.factory.synchronous = True
        with self.assertRaisesRegex(RuntimeError, 'setter failed after assignment'):
            self.spawn()
        self.assertIs(camera.vehicleMProv, self.previous)
        self.assertEqual(self.factory.actors, {})

    def test_silently_rejected_camera_restore_preserves_actor_for_retry(self):
        class Camera:
            reject_restore = False

            def __init__(self, previous):
                self.previous = self.value = previous

            def get(self):
                return self.value

            def set(self, value):
                if value is not self.previous or not self.reject_restore:
                    self.value = value

            vehicleMProv = property(get, set)

        camera = self.presentation.camera = Camera(self.previous)
        self.factory.synchronous = True
        entity_id = self.spawn()
        camera.reject_restore = True
        with self.assertRaisesRegex(RuntimeError, 'rejected provider restoration'):
            self.session.close()
        self.assertIn(entity_id, self.factory.actors)
        camera.reject_restore = False
        self.session.close()
        self.assertIs(camera.vehicleMProv, self.previous)
        self.assertEqual(self.factory.actors, {})


    def test_vehicles_and_ricochets_reach_only_the_current_generation(self):
        presentation, connection = Presentation(), Connection()
        session = tank.TankSession(connection, MAP, presentation)
        current = dict(owner_id=7, round=dict(generation=1))
        stale = dict(owner_id=7, round=dict(generation=9))
        connection.messages = [
            dict(type='tank_spawn', battle=BATTLE, vehicles=['full'], vehicle=vehicle()),
            dict(type='snapshot', battle=BATTLE, vehicles=['hurt'], vehicle=vehicle(time_us=1)),
            dict(type='snapshot', battle=BATTLE, vehicles=['late'], vehicle=vehicle(time_us=1)),
            dict(type='projectile_ricochet', ricochet=dict(projectile=stale)),
            dict(type='projectile_ricochet', ricochet=dict(projectile=current))]
        session.poll(1.)
        self.assertEqual(presentation.targets, [(['full'], 1), (['hurt'], 1)])
        self.assertEqual(presentation.ricochets, [dict(projectile=current)])

    def test_a_battle_runs_with_its_remaining_time_or_waits_without_one(self):
        for good in (BATTLE, dict(started=False, seconds_left=None)):
            self.assertIs(tank.checked_battle(good), good)
        for bad in (None, dict(started=True), dict(started=False, seconds_left=3.),
                    dict(started=True, seconds_left=-1.), dict(started=1, seconds_left=3.)):
            with self.assertRaises(ValueError):
                tank.checked_battle(bad)


if __name__ == '__main__':
    unittest.main()
