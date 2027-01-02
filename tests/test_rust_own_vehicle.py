"""Deferred native own-Vehicle entry, Rust pose ownership and teardown."""
from pathlib import Path
import sys
from types import SimpleNamespace as Object
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'src/res/scripts/client'))
from gui.mods.offline_lan_0922 import rust_tank as tank
from gui.mods.offline_lan_0922.rust_own_vehicle import OwnVehiclePresentation
from gui.mods.offline_lan_0922.entities.avatar_server import AvatarServerBridge
from gui.mods.offline_lan_0922.entities.runtime import EntityPropertyBuilder
from test_rust_tank import BATTLE, Connection, MAP, vehicle


class Matrix:
    def setRotateYPR(self, angles):
        self.angles = tuple(angles)

    def setIdentity(self):
        self.identity = True


class Event:
    def __init__(self):
        self.handlers = []

    def __iadd__(self, handler):
        self.handlers.append(handler)
        return self

    def __isub__(self, handler):
        self.handlers.remove(handler)
        return self

    def __call__(self):
        for handler in self.handlers[:]:
            handler()


class Rotator:
    """Match #1513 start's missing-targeting and arena guards."""
    def __init__(self, avatar, log):
        self.avatar, self.log = avatar, log
        self.turretYaw = self.gunPitch = 0.
        self.max_turret = self.max_gun = None
        self.started = False

    def lock(self, flag):
        self.log.append(('gun_lock', flag))

    def reset(self):
        self.log.append(('gun_reset',))

    def start(self):
        if self.max_turret is None or not self.avatar._PlayerAvatar__isOnArena:
            return
        self.started = True


class Avatar:
    def __init__(self, log):
        self.spaceID, self.playerVehicleID = 7, 0
        self._PlayerAvatar__isOnArena = False
        self.isGunLocked = False
        self.native_moves = []
        self.native_shots = []
        self.gunRotator = Rotator(self, log)
        self.log = log
        self.makeVehicleMovementCommandByKeys = lambda: 9
        camera = Object(vehicleMProv=object(),
                        setToVehicleDirection=lambda: log.append(('camera_align',)))
        self.inputHandler = Object(
            _AvatarInputHandler__ctrlModeName='arcade',
            _AvatarInputHandler__curCtrl=Object(camera=camera))

    def moveVehicle(self, flags, down):
        self.native_moves.append((flags, down))

    def shoot(self, isRepeat=False):
        self.native_shots.append(isRepeat)
        return True

    def updateVehicleSetting(self, vehicle_id, code, value):
        self.last_setting = (vehicle_id, code, value)

    def updateTargetingInfo(self, *values):
        self.log.append(('targeting', values))
        self.gunRotator.max_turret, self.gunRotator.max_gun = values[2:4]
        self.gunRotator.start()


class World:
    def __init__(self, avatar):
        self.current = avatar
        self.registry, self.pending = {}, {}

    def player(self):
        return self.current

    def entity(self, entity_id):
        return self.registry.get(entity_id)


class Compatibility:
    """Native guards relevant to the pose/claim/init ordering under test."""
    def __init__(self, world, log):
        self.world, self.log = world, log
        self.overlay = None
        self._external_vehicle_motion = None
        self.fail_restore = False

    def attach_avatar_server(self, avatar, bridge):
        avatar.bridge = bridge

    def native_vehicle_attribute(self, entity, name):
        return getattr(entity, name)

    def set_vehicle_pose_overlay(self, entity, position, yaw, matrix, speed, turn,
                                 velocity, acceleration):
        self.overlay = Object(entity=entity, matrix=matrix, position=position, yaw=yaw,
                              speed=speed, turn=turn, velocity=velocity, acceleration=acceleration)
        self.log.append(('overlay',))

    def claim_external_vehicle_motion(self, avatar, entity):
        if self.world.player() is not avatar or avatar.playerVehicleID != entity.id:
            raise RuntimeError('claim identity changed')
        if self.overlay is None or self.overlay.entity is not entity:
            raise RuntimeError('claim requires pose before body creation')
        claim = self._external_vehicle_motion
        if claim is not None:
            if claim['entity'] is not entity:
                raise RuntimeError('claim owner changed')
            return claim['token']
        if entity.isStarted:
            raise RuntimeError('claim is too late')
        self._external_vehicle_motion = dict(token=object(), entity=entity, entered=False)
        self.log.append(('claim',))
        return self._external_vehicle_motion['token']

    def native_start(self, entity):
        claim = self._external_vehicle_motion
        if claim is None or claim['entity'] is not entity or self.overlay is None:
            raise AssertionError('native body would be created')
        claim['entered'] = True
        self.log.append(('native_body_skipped',))

    def release_external_vehicle_motion(self, token):
        claim = self._external_vehicle_motion
        if claim is None or claim['token'] is not token:
            return False
        if not claim['entered']:
            raise RuntimeError('claim entry is still pending')
        if self.world.entity(claim['entity'].id) is not None:
            raise RuntimeError('claim entity still exists')
        self.log.append(('release_claim',))
        self._external_vehicle_motion = None
        return True

    def bind_vehicle_pose_sources(self, avatar, entity):
        if not entity.isStarted or self.overlay is None or entity.model.matrix is not self.overlay.matrix:
            raise AssertionError('native providers bound before readiness/model')
        self.sources = (self.overlay.matrix,) * 4
        self.log.append(('bind_sources',))

    def clear_target_focus(self):
        self.log.append(('clear_focus',))

    def clear_vehicle_pose_overlay(self, entity):
        self.overlay = None
        self.log.append(('clear_overlay',))

    def restore_vehicle_pose_sources(self, avatar, entity, matrix, stabilised):
        if self.overlay is not None:
            raise AssertionError('restore before overlay clear')
        if self.fail_restore:
            raise RuntimeError('source restore failed')
        self.log.append(('restore_sources', matrix, stabilised))


class Binding:
    def __init__(self, world, avatar, log):
        self.world, self.avatar, self.log = world, avatar, log
        self.fail_destroy = self.reentrant = False

    def update_vehicle_aim(self, entity_id, hull_yaw, aim_yaw, gun_pitch):
        self.log.append(('aim_echo', entity_id, hull_yaw, aim_yaw, gun_pitch))

    def create_vehicle(self, properties, position, rotation):
        entity = Object(id=91, spaceID=7, isStarted=False, inWorld=False,
                        typeDescriptor=Object(makeCompactDescr=lambda: b'complete-mounted-ms1',
                            turret=Object(rotationSpeed=0.7),
                            gun=Object(rotationSpeed=0.6, aimingTime=2.3,
                                shotDispersionFactors={'turretRotation': 0.11}),
                            chassis=Object(shotDispersionFactors=(0.12, 0.13))),
                        matrix=Matrix(), filter=Object(stabilisedMatrix=object()),
                        model=None, appearance=Object(
                            onModelChanged=Event(),
                            changeEngineMode=lambda mode, force: self.log.append(('engine_mode', mode, force)),
                            updateTracksScroll=lambda left, right: self.log.append(('tracks', left, right))))
        self.world.pending[91] = entity
        self.log.append(('create', position, rotation))
        if self.reentrant:
            self.avatar.bridge.acceptVehicleEnter(91)
            self.avatar.bridge.prepareVehicleEnter(entity)
        return 91

    def arena_vehicle_added(self, entity_id, snapshot):
        self.log.append(('arena_add', entity_id))

    def arena_vehicle_removed(self, entity_id):
        self.log.append(('arena_remove', entity_id))

    def avatar_select_vehicle(self, entity_id):
        self.avatar.playerVehicleID = entity_id
        self.log.append(('select', entity_id))

    def is_vehicle_ready(self, entity_id):
        entity = self.world.entity(entity_id)
        return bool(entity and entity.isStarted and entity.inWorld and entity.typeDescriptor)

    def avatar_vehicle_entered(self):
        self.log.append(('avatar_entered',))

    def avatar_client_ready(self):
        self.avatar.isGunLocked = False
        self.log.append(('native_unlock',))
        # Match stock InputHandler.start's synchronous UI preference mailbox.
        self.avatar.bridge.vehicle_changeSetting(2, True)

    def avatar_ready(self):
        self.log.append(('avatar_ready',))

    def arena_period(self, period, duration):
        if self.avatar.shoot() is not False or self.avatar.native_shots:
            raise AssertionError('PERIOD before scoped shooting gate')
        self.log.append(('period', period))
        self.avatar._PlayerAvatar__isOnArena = True
        self.avatar.moveVehicle(5, False)

    def destroy_entity(self, entity_id):
        self.log.append(('destroy', entity_id))
        if self.fail_destroy:
            raise RuntimeError('native destroy failed')
        self.world.registry.pop(entity_id, None)
        self.world.pending.pop(entity_id, None)


class OwnVehicleTests(unittest.TestCase):
    def setUp(self):
        self.log = []
        self.avatar = Avatar(self.log)
        self.world = World(self.avatar)
        self.compat = Compatibility(self.world, self.log)
        self.binding = Binding(self.world, self.avatar, self.log)
        self.presenter = OwnVehiclePresentation(
            self.world, Object(Matrix=Matrix, Vector3=tuple), self.compat,
            self.avatar, self.binding, vehicle()['selection'], 5., 'arcade', 2)
        self.connection = Connection()
        self.session = tank.TankSession(self.connection, MAP, self.presenter)
        self.bridge = AvatarServerBridge(
            self.avatar, self.binding, EntityPropertyBuilder(('publicInfo',)),
            self.presenter, on_vehicle_enter=self.presenter.prepare, initial_period=None)
        self.presenter.attach(self.bridge, self.session, dict(properties={
            'publicInfo': {'compDescr': b'complete-mounted-ms1'}}))

    def tearDown(self):
        # Model the enclosing map owner's forced cleanup, including partial
        # entry that never reached the native physics seam.
        self.presenter.active = False
        self.world.current = None
        self.world.registry.clear()
        self.world.pending.clear()
        self.compat._external_vehicle_motion = None
        self.presenter.finish_retired_map()

    def spawn(self):
        self.connection.messages = [dict(type='tank_spawn', battle=BATTLE, vehicles=[], vehicle=vehicle())]
        self.session.poll(10.)
        return self.world.pending[91]

    def enter(self, entity):
        self.bridge.acceptVehicleEnter(entity.id)
        self.bridge.prepareVehicleEnter(entity)
        # Stock own entry observes the overlay before startVisual installs a
        # new presentation filter and reaches the native-physics seam.
        self.assertIs(self.compat.overlay.matrix, self.presenter.matrix)
        entity.model = Object(matrix=entity.matrix)
        entity.filter = Object(stabilisedMatrix=object())
        entity.isStarted = entity.inWorld = True
        self.compat.native_start(entity)
        self.bridge.setClientReady()
        self.bridge.completeVehicleEnter(entity.id)
        self.world.registry[entity.id] = self.world.pending.pop(entity.id)

    def ready(self):
        entity = self.spawn()
        self.enter(entity)
        self.session.poll(11.)
        self.assertTrue(self.presenter.ready)
        return entity

    def test_deferred_entry_owns_pose_before_native_start_and_period_after_readiness(self):
        entity = self.spawn()
        self.assertFalse(self.presenter.ready)
        self.assertEqual(self.log[0], ('create', (0., 1., 0.), (0., -0., 0.)))
        with self.assertRaisesRegex(RuntimeError, 'not ready'):
            self.presenter.start_controls(True)
        self.enter(entity)
        self.assertNotIn(('avatar_ready',), self.log)
        self.session.poll(11.)
        self.assertTrue(self.presenter.ready)
        self.assertTrue(self.avatar.isGunLocked)
        self.assertIs(entity.model.matrix, self.presenter.matrix)
        self.assertIs(self.avatar.inputHandler._AvatarInputHandler__curCtrl.camera.vehicleMProv,
                      self.presenter.matrix)
        self.assertEqual(self.compat.sources, (self.presenter.matrix,) * 4)
        self.presenter.start_controls(True)
        self.session.poll(12.)
        self.assertEqual(self.avatar.native_moves, [])
        movement = [m for m in self.connection.requests if m['type'] == 'tank_input']
        self.assertEqual(movement[-1]['signals'], 5)
        self.assertLess(self.log.index(('native_unlock',)), self.log.index(('gun_lock', True)))
        self.assertLess(self.log.index(('gun_lock', True)), self.log.index(('period', 'battle')))

    def test_snapshots_received_during_loading_prepare_latest_pose(self):
        entity = self.spawn()
        self.connection.messages = [dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(
            time_us=100000, center=[3., 4., 5.], linear_velocity=[0., 0., 2.]))]
        self.session.poll(10.1)
        self.enter(entity)
        self.assertEqual(self.compat.overlay.position, (3., 3., 5.))
        self.assertEqual(self.compat.overlay.speed, 2.)
        self.assertEqual(self.compat.overlay.acceleration, (0., 0., 20.))

    def test_guns_and_the_clock_wait_until_the_server_starts_the_battle(self):
        begun = []
        self.presenter.roster = Object(
            update=lambda *args: None, poll=lambda now: None, close=lambda: None,
            begin=lambda session, engine_id: begun.append(engine_id))
        waiting = dict(started=False, seconds_left=None)
        entity = self.ready()
        self.connection.messages = [dict(
            type='snapshot', battle=waiting, vehicles=[], vehicle=vehicle(time_us=1))]
        self.session.poll(11.5)
        self.presenter.start_controls(True)
        self.session.poll(12.)
        self.assertEqual(begun, [entity.id])
        self.assertTrue(self.avatar.isGunLocked and self.presenter.fire_lock.locked)
        self.assertFalse([row for row in self.log if row[0] in ('period', 'targeting')])
        self.connection.messages = [dict(
            type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(time_us=2))]
        self.session.poll(13.)
        self.session.poll(14.)
        self.assertEqual([row[0] for row in self.log if row[0] in ('period', 'targeting')],
                         ['period', 'targeting'])
        self.assertFalse(self.avatar.isGunLocked)

    def test_a_countdown_shows_the_clock_and_an_aim_but_keeps_everything_locked(self):
        control, handler = self.avatar.inputHandler._AvatarInputHandler__curCtrl, self.avatar.inputHandler
        shown = []
        control.setGunMarkerFlag = lambda *args: shown.append(args)
        handler.showGunMarker = handler.showGunMarker2 = shown.append
        self.presenter.reticle = (Object(CONTROL_ENABLED=1), Object(
            useServerGunMarker=lambda: False, useClientGunMarker=lambda: True))
        self.ready()
        counting = dict(started=False, seconds_left=None, countdown=9.5)
        self.connection.messages = [dict(
            type='snapshot', battle=counting, vehicles=[], vehicle=vehicle(time_us=1))]
        self.session.poll(11.5)
        self.presenter.start_controls(True)
        self.session.poll(12.)
        self.assertEqual([row for row in self.log if row[0] == 'period'], [('period', 'prebattle')])
        self.assertEqual(shown, [(True, 1), False, True])
        self.assertTrue(self.avatar.isGunLocked and self.presenter.fire_lock.locked)
        self.connection.messages = [dict(
            type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(time_us=2))]
        # Keys held since the countdown drive at once.
        held = []
        self.avatar.moveVehicle = lambda *args: held.append(args)
        self.session.poll(13.)
        self.assertEqual(held[-1], (9, False))
        self.assertEqual([row for row in self.log if row[0] == 'period'][1:], [('period', 'battle')])
        self.assertFalse(self.avatar.isGunLocked)

    def test_only_own_merits_become_ribbons(self):
        told = []
        self.presenter.roster = Object(
            update=lambda *args: None, poll=lambda now: None, close=lambda: None,
            vehicles={2: None}, credited=told.append)
        self.ready()
        own = self.presenter._snapshot['id']
        credit = dict(vehicle_id=own, target_id=2, merit='track', damage=5)
        for value in (credit, dict(credit, vehicle_id=own + 7)):
            self.presenter.vehicle_credited(value)
        self.assertEqual(told, [credit])
        for bad in (dict(credit, merit='luck'), dict(credit, damage=-1), dict(credit, target_id=9)):
            with self.assertRaises(ValueError):
                self.presenter.vehicle_credited(bad)

    def test_broken_objects_wait_for_the_live_native_space(self):
        log = []
        self.presenter.scenery = Object(broken=lambda items: log.append(('broken', items)),
                                        poll=lambda: log.append('poll'))
        self.ready()
        self.presenter.scenery_broken(['fence'])
        self.session.poll(11.5)
        self.assertEqual(log, [('broken', ['fence'])])
        self.presenter.start_controls(True)
        self.session.poll(12.)
        self.assertEqual(log[1:], ['poll'])

    def test_synchronous_period_movement_preserves_pending_engine_start(self):
        self.connection.messages = [dict(type='tank_spawn', battle=BATTLE, vehicles=[], vehicle=vehicle(engine_enabled=False))]
        self.session.poll(10.)
        self.enter(self.world.pending[91])
        self.session.poll(11.)
        self.presenter.start_controls(True)
        self.session.poll(12.)
        movement = [m for m in self.connection.requests if m['type'] == 'tank_input']
        self.assertEqual(movement[-1]['signals'], 5)
        self.assertTrue(movement[-1]['engine_enabled'])

    def test_track_speeds_use_server_wheel_motion_and_engine_gate_before_scroll(self):
        entity = self.ready()
        self.assertEqual(entity.engineMode, (1, 0))
        self.connection.messages = [dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(
            time_us=100000, track_scroll=[4., -2.]))]
        self.session.poll(11.1)
        self.assertEqual(self.log[-2:], [('engine_mode', (2, 0), True), ('tracks', 4., -2.)])
        self.assertEqual(self.compat.overlay.speed, 0.)
        self.connection.messages = [dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(
            time_us=200000, track_scroll=[-1., 3.]))]
        count = self.log.count(('engine_mode', (2, 0), True))
        self.session.poll(11.2)
        self.assertEqual(self.log[-1], ('tracks', -1., 3.))
        self.assertEqual(self.log.count(('engine_mode', (2, 0), True)), count)
        self.connection.messages = [dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(
            time_us=300000, engine_enabled=False))]
        self.session.poll(11.3)
        self.assertEqual(self.log[-2:], [('engine_mode', (0, 0), True), ('tracks', 0., 0.)])

    def test_loading_and_model_refresh_apply_latest_track_state(self):
        entity = self.spawn()
        self.connection.messages = [dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(
            time_us=100000, track_scroll=[-3., 4.]))]
        self.session.poll(10.1)
        self.assertFalse(any(row[0] == 'tracks' for row in self.log))
        self.enter(entity)
        self.session.poll(10.2)
        self.assertIn(('tracks', -3., 4.), self.log)
        self.log[:] = []
        entity.appearance.onModelChanged()
        self.session.poll(10.3)
        self.assertIn(('engine_mode', (2, 0), True), self.log)
        self.assertIn(('tracks', -3., 4.), self.log)

    def test_core_speed_projections_are_separate_from_model_point_velocity(self):
        self.ready()
        self.connection.messages = [dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(
            time_us=100000, linear_velocity=[3., 0., 5.], angular_velocity=[2., 4., 6.]))]
        self.session.poll(11.1)
        self.assertEqual(self.compat.overlay.speed, 5.)
        self.assertEqual(self.compat.overlay.turn, 4.)
        self.assertEqual(self.compat.overlay.velocity, (3., 0., 5.))
        self.assertEqual(self.compat.overlay.acceleration, (30., 0., 50.))

    def test_camera_point_velocity_follows_changed_output_offset_and_resets_history(self):
        self.ready()
        for time_us, output, expected in [
                (100000, [[0.8, 0.6, 0.], [-0.6, 0.8, 0.], [0., 0., 1.]], (9., 2., 5.)),
                (200000, [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], (-3., -2., 5.))]:
            self.connection.messages = [dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(
                time_us=time_us, presentation_basis=output,
                linear_velocity=[3., 0., 5.], angular_velocity=[0., 4., 0.]))]
            self.session.poll(11. + time_us / 1000000.)
            for actual, wanted in zip(self.compat.overlay.velocity, expected):
                self.assertAlmostEqual(actual, wanted)
            self.assertEqual(self.compat.overlay.speed, 5.)
            self.assertEqual(self.compat.overlay.turn, 4.)
        self.session.close()
        self.assertIsNone(self.presenter._previous_time_us)
        self.assertIsNone(self.presenter._previous_velocity)
        self.assertIsNone(self.presenter._previous_origin_offset)
        self.assertIsNone(self.presenter._camera_acceleration)

    def test_idle_frames_do_not_rebind_sources_or_reset_camera(self):
        self.ready()
        count = len(self.log)
        self.session.poll(12.)
        self.session.poll(13.)
        self.assertEqual(len(self.log), count)

    def test_frame_interpolation_uses_existing_snapshots_without_prediction(self):
        self.ready()
        self.connection.messages = [dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(
            time_us=100000, center=[10., 2., 0.]))]
        self.session.poll(11.)
        self.assertEqual(self.compat.overlay.position, (0., 1., 0.))
        self.session.poll(11.05)
        self.assertAlmostEqual(self.compat.overlay.position[0], 5., places=4)
        self.assertIs(self.compat.overlay.matrix, self.presenter.matrix)
        self.session.poll(11.2)
        self.assertEqual(self.compat.overlay.position, (10., 1., 0.))
        self.session.poll(12.)
        self.assertEqual(self.compat.overlay.position, (10., 1., 0.))

    def test_mode_changes_rebind_once_and_keep_initial_camera_alignment_single(self):
        self.ready()
        handler = self.avatar.inputHandler
        first = handler._AvatarInputHandler__curCtrl.camera
        handler._AvatarInputHandler__ctrlModeName = 'sniper'
        self.session.poll(12.)
        self.assertIs(first.vehicleMProv, self.presenter.native_matrix)
        count = self.log.count(('bind_sources',))
        self.session.poll(12.1)
        self.assertEqual(self.log.count(('bind_sources',)), count)
        next_camera = Object(vehicleMProv=object(), setToVehicleDirection=lambda: None)
        handler._AvatarInputHandler__ctrlModeName = 'arcade'
        handler._AvatarInputHandler__curCtrl.camera = next_camera
        self.session.poll(13.)
        self.assertIs(next_camera.vehicleMProv, self.presenter.matrix)
        self.assertEqual(self.log.count(('camera_align',)), 1)

    def test_registry_identity_change_closes_session_without_updating_replacement(self):
        self.ready()
        replacement = Object(id=91, spaceID=7, model=Object(matrix=object()))
        previous = replacement.model.matrix
        self.world.registry[91] = replacement
        with self.assertRaisesRegex(RuntimeError, 'replacement registry identity'):
            self.session.poll(12.)
        self.assertIs(replacement.model.matrix, previous)
        self.assertIs(self.world.entity(91), replacement)
        self.assertNotIn(('destroy', 91), self.log)

    def test_avatar_drift_never_restores_sources_on_another_native_player(self):
        self.ready()
        count = len(self.log)
        self.world.current = Avatar(self.log)
        with self.assertRaisesRegex(RuntimeError, 'map retirement after identity drift'):
            self.session.poll(12.)
        self.assertEqual(len(self.log), count)
        self.assertTrue(self.connection.closed)

    def test_retired_map_cleanup_cannot_clear_a_new_maps_motion_claim(self):
        self.ready()
        self.session.close()
        self.world.current = Avatar(self.log)
        new_claim = self.compat._external_vehicle_motion = dict(token=object())
        self.presenter.finish_retired_map()
        self.assertIs(self.compat._external_vehicle_motion, new_claim)

    def test_generation_replacement_requires_new_native_avatar(self):
        self.ready()
        self.connection.messages = [dict(type='tank_spawn', battle=BATTLE, vehicles=[], vehicle=vehicle(generation=2))]
        with self.assertRaisesRegex(RuntimeError, 'fresh native Avatar'):
            self.session.poll(12.)
        self.assertTrue(self.session.closed)
        self.assertEqual(self.world.registry, {})

    def test_reentrant_native_entry_cannot_claim_or_create_a_second_body(self):
        self.binding.reentrant = True
        with self.assertRaisesRegex(RuntimeError, 'before creation returned'):
            self.spawn()
        self.assertEqual(self.world.pending, {})
        self.assertIsNone(self.compat._external_vehicle_motion)
        self.assertTrue(self.connection.closed)

    def test_native_descriptor_mismatch_fails_before_claim(self):
        entity = self.spawn()
        entity.typeDescriptor.makeCompactDescr = lambda: b'different-modules'
        self.bridge.acceptVehicleEnter(91)
        with self.assertRaisesRegex(ValueError, 'mounted descriptor differs'):
            self.bridge.prepareVehicleEnter(entity)
        self.session.close()
        self.assertIsNone(self.compat._external_vehicle_motion)

    def test_spectator_cannot_create_the_native_own_vehicle(self):
        self.connection.messages = [dict(type='tank_spawn', battle=BATTLE, vehicles=[], vehicle=vehicle(owner=8))]
        with self.assertRaisesRegex(RuntimeError, 'admitted Rust owner'):
            self.session.poll(10.)
        self.assertEqual(self.world.pending, {})

    def test_camera_restore_rejection_preserves_the_native_actor_for_retry(self):
        class Camera:
            reject_restore = False

            def __init__(self):
                self.value = object()

            def get(self):
                return self.value

            def set(self, value):
                if not self.reject_restore:
                    self.value = value

            vehicleMProv = property(get, set)

            def setToVehicleDirection(self):
                pass

        camera = self.avatar.inputHandler._AvatarInputHandler__curCtrl.camera = Camera()
        entity = self.ready()
        self.assertIs(self.presenter.native_stabilised, entity.filter.stabilisedMatrix)
        camera.reject_restore = True
        with self.assertRaisesRegex(RuntimeError, 'rejected provider restoration'):
            self.session.close()
        self.assertIs(self.world.entity(91), entity)
        camera.reject_restore = False
        self.session.close()
        self.assertIsNone(self.world.entity(91))

    def test_model_refresh_rebinds_before_activation_finishes_and_stale_callback_is_fenced(self):
        entity = self.ready()
        callback = entity.appearance.onModelChanged.handlers[0]
        entity.model = Object(matrix=entity.matrix)
        entity.appearance.onModelChanged()
        self.assertIs(entity.model.matrix, self.presenter.matrix)
        self.session.poll(12.)
        self.assertEqual(self.log.count(('camera_align',)), 1)
        self.session.close()
        count = len(self.log)
        callback()
        self.assertEqual(len(self.log), count)
        self.assertEqual(entity.appearance.onModelChanged.handlers, [])

    def test_own_hull_rocks_only_through_the_animator_bound_to_its_drawn_pose(self):
        entity = self.ready()
        rocked, stock = [], [object(), object()]
        appearance = entity.appearance
        appearance.receiveShotImpulse = lambda direction, impulse: rocked.append(
            (direction, impulse))
        animator = Object(placingCompensationMatrix=stock[0], worldMatrix=stock[1])
        swinging = self.presenter.swinging
        swinging.math = Object(Matrix=Matrix, Vector3=lambda *values: values)
        self.assertFalse(swinging.rock(entity, [0., 0., 2.], 8.))
        appearance.swingingAnimator = animator
        # An animator still linked to the native filter would swing elsewhere.
        self.assertFalse(swinging.rock(entity, [0., 0., 2.], 8.))
        entity.model = Object(matrix=entity.matrix)
        appearance.onModelChanged()
        self.assertTrue(animator.placingCompensationMatrix.identity)
        self.assertIs(animator.worldMatrix, self.presenter.matrix)
        self.assertTrue(swinging.rock(entity, [0., 0., 2.], 8.))
        self.assertEqual(rocked, [((0., 0., 1.), 8.)])
        self.session.close()
        self.assertEqual([animator.placingCompensationMatrix, animator.worldMatrix], stock)

    def test_failed_swinging_binding_keeps_the_battle_and_stock_values(self):
        class Animator:
            placingCompensationMatrix = 'stock'

            @property
            def worldMatrix(self):
                return 'native'

        entity = self.ready()
        entity.appearance.swingingAnimator = Animator()
        entity.model = Object(matrix=entity.matrix)
        entity.appearance.onModelChanged()
        self.session.poll(12.)
        self.assertIs(entity.model.matrix, self.presenter.matrix)
        self.session.close()
        self.assertEqual(entity.appearance.swingingAnimator.placingCompensationMatrix, 'stock')

    def test_own_gun_rotator_contract_is_retained_and_legacy_commands_rejected(self):
        entity = self.ready()
        self.assertFalse(hasattr(entity.appearance, 'setupGunMatrixTargets'))
        for kind in ('move', 'shoot', 'cruise'):
            with self.assertRaisesRegex(RuntimeError, 'unsupported native command'):
                self.presenter.send_avatar_input(91, kind, {})
        with self.assertRaisesRegex(RuntimeError, 'settings cannot change'):
            self.bridge.vehicle_changeSetting(1, 2)
        self.assertEqual(self.avatar.native_moves, [])

    def test_native_aim_remains_unlocked_but_firing_locked_and_old_snapshots_do_not_rewind(self):
        self.ready()
        self.presenter.start_controls(True)
        self.assertFalse(self.avatar.isGunLocked)
        self.assertTrue(self.avatar.gunRotator.started)
        self.assertIn(('gun_lock', False), self.log)
        self.avatar.gunRotator.turretYaw = 0.4
        self.avatar.gunRotator.gunPitch = -0.2
        self.bridge.trackRelativePointWithGun((1., 2., 30.))
        self.session.poll(12.)
        self.assertEqual(self.connection.requests[-1]['gun_angles'], (0.4, -0.2))
        echoes = [v for v in self.log if v[0] == 'aim_echo']
        self.assertEqual(echoes[-1][1:], (91, 0., 0.4, -0.2))
        self.connection.messages = [dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(
            time_us=100000, aim_sequence=1, gun_angles=[0.1, 0.]))]
        self.session.poll(13.)
        self.assertEqual(self.avatar.gunRotator.turretYaw, 0.4)
        self.assertEqual([v for v in self.log if v[0] == 'aim_echo'], echoes)
        with self.assertRaisesRegex(RuntimeError, 'owner changed'):
            self.presenter.send_avatar_input(92, 'track_world', {'point': (1., 2., 3.)})
        with self.assertRaises(ValueError):
            self.bridge.trackRelativePointWithGun((float('nan'), 0., 0.))
        with self.assertRaisesRegex(RuntimeError, 'unsupported native command'):
            self.bridge.vehicle_shoot()
        self.session.close()
        self.assertLess(self.log.index(('gun_lock', True), self.log.index(('gun_lock', False))),
                        self.log.index(('destroy', 91)))

    def test_rotator_requires_targeting_parameters_after_arena_entry(self):
        self.ready()
        self.avatar.gunRotator.lock(False)
        self.avatar.gunRotator.start()
        self.assertFalse(self.avatar.gunRotator.started)
        self.presenter.start_controls(True)
        self.assertTrue(self.avatar.gunRotator.started)
        expected = (0., 0., 0.7, 0.6, 1., 0.11, 0.12, 0.13, 2.3)
        self.assertEqual(self.log[-1], ('targeting', expected))
        self.assertLess(self.log.index(('period', 'battle')), self.log.index(('targeting', expected)))

    def test_missing_targeting_data_does_not_invent_rotation_speeds(self):
        entity = self.ready()
        entity.typeDescriptor.gun.rotationSpeed = float('nan')
        with self.assertRaisesRegex(ValueError, 'targeting parameters'):
            self.presenter.start_controls(True)
        self.assertFalse(self.avatar.gunRotator.started)

    def test_native_autorotation_preference_echoes_without_changing_rust_resources(self):
        self.ready()
        self.assertEqual(self.avatar.last_setting, (91, 2, True))
        self.bridge.vehicle_changeSetting(2, False)
        self.assertEqual(self.avatar.last_setting, (91, 2, False))
        with self.assertRaisesRegex(ValueError, 'must be boolean'):
            self.bridge.vehicle_changeSetting(2, 3)
        with self.assertRaisesRegex(RuntimeError, 'owner changed'):
            self.presenter.change_vehicle_setting(92, 2, True)
        self.assertTrue(self.avatar.isGunLocked)
        self.assertFalse(self.presenter.live)

    def test_native_destroy_failure_preserves_claim_and_retry_identity(self):
        entity = self.ready()
        token = self.presenter.claim
        self.binding.fail_destroy = True
        with self.assertRaisesRegex(RuntimeError, 'native destroy failed'):
            self.session.close()
        self.assertEqual(self.presenter.entity_id, 91)
        self.assertIs(self.compat._external_vehicle_motion['token'], token)
        self.assertIs(self.world.entity(91), entity)
        self.assertTrue(self.connection.closed)
        self.binding.fail_destroy = False
        self.session.close()
        self.assertIsNone(self.presenter.claim)
        self.assertIsNone(self.world.entity(91))
        self.assertLess(self.log.index(('restore_sources', self.presenter.native_matrix,
                                        self.presenter.native_stabilised)),
                        self.log.index(('destroy', 91)))

    def test_source_restore_failure_keeps_actor_and_can_retry(self):
        entity = self.ready()
        self.compat.fail_restore = True
        with self.assertRaisesRegex(RuntimeError, 'source restore failed'):
            self.session.close()
        self.assertIs(self.world.entity(91), entity)
        self.assertNotIn(('destroy', 91), self.log)
        self.compat.fail_restore = False
        self.session.close()
        self.assertIsNone(self.world.entity(91))

    def test_partial_source_binding_failure_restores_before_native_destruction(self):
        entity = self.spawn()
        self.enter(entity)
        bind = self.compat.bind_vehicle_pose_sources

        def fail_after_binding(avatar, vehicle):
            bind(avatar, vehicle)
            raise RuntimeError('partial source binding failed')

        self.compat.bind_vehicle_pose_sources = fail_after_binding
        with self.assertRaisesRegex(RuntimeError, 'partial source binding failed'):
            self.session.poll(11.)
        self.assertTrue(self.connection.closed)
        self.assertIsNone(self.world.entity(91))
        self.assertIsNone(self.compat._external_vehicle_motion)
        restore = ('restore_sources', self.presenter.native_matrix,
                   self.presenter.native_stabilised)
        self.assertLess(self.log.index(restore), self.log.index(('destroy', 91)))
        self.assertEqual(entity.appearance.onModelChanged.handlers, [])

    def test_period_failure_closes_rust_owner_and_native_presentation(self):
        self.ready()

        def fail_period(period, duration):
            self.avatar.moveVehicle(5, False)
            raise RuntimeError('native period failed')

        self.binding.arena_period = fail_period
        with self.assertRaisesRegex(RuntimeError, 'native period failed'):
            self.presenter.start_controls(True)
        self.assertTrue(self.connection.closed)
        self.assertIsNone(self.world.entity(91))
        self.assertIsNone(self.compat._external_vehicle_motion)
        self.assertEqual(self.avatar.native_moves, [])
        self.assertFalse(self.presenter.live)

    def test_loading_timeout_destroys_pending_entity_and_restores_input(self):
        self.spawn()
        with self.assertRaisesRegex(RuntimeError, 'loading timed out'):
            self.session.poll(15.)
        self.assertEqual(self.world.pending, {})
        self.assertTrue(self.session.closed)
        self.avatar.moveVehicle(1, True)
        self.assertEqual(self.avatar.native_moves, [(1, True)])

    def test_partial_native_entry_requires_complete_map_retirement_for_pending_claim(self):
        entity = self.spawn()
        self.bridge.acceptVehicleEnter(91)
        self.bridge.prepareVehicleEnter(entity)
        with self.assertRaisesRegex(RuntimeError, 'entry is still pending'):
            self.session.close()
        self.assertIsNotNone(self.presenter.claim)
        with self.assertRaisesRegex(RuntimeError, 'Avatar has not retired'):
            self.presenter.finish_retired_map()
        self.world.current = None
        with self.assertRaisesRegex(RuntimeError, 'claim has not retired'):
            self.presenter.finish_retired_map()
        self.compat._external_vehicle_motion = None
        self.presenter.finish_retired_map()
        self.assertIsNone(self.presenter.matrix)


if __name__ == '__main__':
    unittest.main()
