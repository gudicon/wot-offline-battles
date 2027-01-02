"""Standalone startup uses the established native map lifecycle without simulation."""
from pathlib import Path
import copy
import json
import sys
import tempfile
from types import SimpleNamespace as Object
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'src/res/scripts/client'))
from gui.mods.offline_lan_0922 import rust_development as development
from gui.mods.offline_lan_0922 import rust_garage, rust_viewer
from test_port_0922_battle_runtime import _runtime


SCENARIO = dict(map_identity=dict(client_build='wot-0.9.22.0.1-cn-1513', map='01_karelia'),
                selection=dict(vehicle='ussr:R11_MS-1', chassis='chassis', engine='engine',
                               fuel_tank='fuel', radio='radio',
                               turrets=[dict(turret='turret', gun='gun')]))


class Connection:
    def __init__(self):
        self.welcome = dict(player_id=1, capabilities=['tank_control_v2', 'tank_aim_v2', 'tank_gun_v19'],
                            map_identity=SCENARIO['map_identity'])
        self.messages = [dict(type='lobby', host_player_id=1, players=[dict(id=1, team=1)])]
        self.closed, self.measured = False, []

    def measure(self, now):
        self.measured.append(now)

    def poll(self):
        result, self.messages = self.messages, []
        return result

    def close(self):
        self.closed = True


class Binding:
    PROPERTY_NAMES = ('publicInfo',)

    def __init__(self, *args, **kwargs):
        pass

    def properties_from_compact_descr(self, compact, team, name):
        return dict(publicInfo=dict(compDescr=compact, team=team, name=name))


class Presentation:
    def __init__(self, world, math, compatibility, avatar, binding, selection, timeout, mode, autorotation, gun, roster, condition, scenery, loadout, constants, reticle, radio, turrets, insight):
        self.world, self.compatibility, self.avatar = world, compatibility, avatar
        self.binding, self.selection, self.gun = binding, selection, gun
        self.roster, self.condition, self.loadout = roster, condition, loadout
        self.entity_id = None
        self.reticle, self.radio = reticle, radio
        self.turrets, self.insight = turrets, insight
        self.ready = self.live = self.active = False
        self.retired = False
        self.finished = False

    def prepare(self, entity):
        pass

    def attach(self, bridge, session, spawn):
        self.bridge, self.session, self.spawn = bridge, session, spawn

    def start_controls(self, engine):
        self.live = engine

    def finish_retired_map(self):
        if self.world.player() is self.avatar or not self.compatibility.deactivated:
            raise AssertionError('presentation released before native map retirement')
        self.finished = True


class Session:
    def __init__(self, connection, map_identity, presentation):
        self.connection, self.presentation = connection, presentation
        self.errors = []
        self.closed = self.finished = False
        self.vehicle = None
        self.taken = False

    def take(self, build, vehicle_id=None):
        self.taken, self.vehicle_id = build, vehicle_id

    def poll(self, now):
        pass

    def close(self):
        self.closed = True
        self.connection.close()


class ViewerTests(unittest.TestCase):
    def test_production_runtime_resolves_stock_browser_owner(self):
        modules = {}

        def import_module(name, *args, **kwargs):
            return modules.setdefault(name, mock.Mock(name=name))

        with mock.patch('builtins.__import__', side_effect=import_module):
            runtime = rust_viewer._runtime()
        dependency = modules['helpers'].dependency
        dependency.instance.assert_called_once_with(
            modules['skeletons.gui.game_control'].IBrowserController)
        self.assertIs(dependency.instance.return_value, runtime.browser_controller)

    def setUp(self):
        self.runtime = _runtime()
        self.runtime.arena_cache[1].id = 1
        self.runtime.arcade_mode = 'arcade'
        self.runtime.constants.VEHICLE_SETTING.AUTOROTATION_ENABLED = 2
        self.connection = Connection()
        self.viewer = rust_viewer.RustViewer(
            dict(host='127.0.0.1', port=28783, name='Rust driver', startupTimeoutSeconds=30.),
            SCENARIO, runtime=self.runtime, clock=lambda: self.runtime.bigworld.now,
            connect=lambda *args: self.connection, presentation_type=Presentation,
            session_type=Session, binding_type=Binding)
        self.runtime.tankmen = object()
        mounting = mock.patch.object(rust_viewer, 'mounted_loadout', return_value=dict(
            build=dict(mass_kg=4759., health={}), warnings={},
            descriptor=Object(makeCompactDescr=lambda: b'exact')))
        self.mounted_loadout = mounting.start()
        self.addCleanup(mounting.stop)

    def tearDown(self):
        self.viewer.stop(restore_account=False)

    def open_map(self):
        self.viewer.start()
        self.viewer.poll()
        self.assertEqual(self.viewer.state, 'loading')

    def test_map_joins_existing_retirement_mapping_and_own_vehicle_readiness(self):
        self.open_map()
        self.assertEqual(self.viewer.session.taken, dict(mass_kg=4759., health={}))
        self.assertIs(self.viewer.presentation.gun.avatar, self.viewer.presentation.avatar)
        self.assertEqual(self.runtime.offline_map_creator.viewer_camera_calls, 0)
        self.assertEqual(self.runtime.bigworld.mapped_visibility_masks, [1])
        self.assertFalse(self.runtime.offline_map_creator.Active())
        self.assertEqual(self.runtime.app_loader.getSpaceID(),
                         self.runtime.gui_global_space_id.BATTLE_LOADING)
        self.assertIn(('account_retire',), self.runtime.bigworld.operations)
        self.assertEqual(self.viewer.presentation.spawn['properties']['publicInfo']['compDescr'], b'exact')
        self.viewer.presentation.ready = True
        self.runtime.bigworld.space_status = .5
        self.viewer.poll()
        self.assertFalse(self.viewer.presentation.live)
        self.runtime.bigworld.space_status = 1.
        self.viewer.poll()
        self.assertTrue(self.viewer.presentation.live)
        self.assertEqual(self.viewer.state, 'live')

    def test_loadout_reaches_the_gun_and_a_refused_one_keeps_the_lobby(self):
        self.viewer.scenario['loadout'] = 'mounted'
        self.mounted_loadout.side_effect = ValueError('client refuses device')
        self.viewer.start()
        with self.assertRaises(ValueError):
            self.viewer.poll()
        self.assertNotIn(('account_retire',), self.runtime.bigworld.operations)
        self.mounted_loadout.side_effect = None
        self.viewer.poll()
        self.mounted_loadout.assert_called_with(
            self.runtime.vehicles, self.runtime.tankmen, SCENARIO['selection'], 'mounted')
        for owner in (self.viewer.presentation, self.viewer.presentation.gun):
            self.assertIs(owner.loadout, self.mounted_loadout.return_value)

    def test_the_garage_is_read_before_the_lobby_retires(self):
        self.viewer.scenario['garage'] = True
        self.runtime.garage_vehicles = lambda: ['vehicles']
        with mock.patch.object(rust_viewer, 'garage_loadout',
                               side_effect=ValueError('other modules')) as read:
            self.viewer.start()
            with self.assertRaises(ValueError):
                self.viewer.poll()
            self.assertNotIn(('account_retire',), self.runtime.bigworld.operations)
            read.side_effect, read.return_value = None, dict(outfit='own paint', crew=[])
            self.viewer.poll()
        read.assert_called_with(['vehicles'], self.runtime.vehicles, SCENARIO['selection'],
                                self.runtime.arena_cache[1])
        self.assertEqual(self.mounted_loadout.call_args[0][3], dict(crew=[]))
        self.assertEqual(self.viewer.presentation.spawn['properties']['publicInfo']['outfit'],
                         'own paint')

    def test_the_server_joins_after_the_garage_modules_have_a_profile(self):
        calls = []
        with tempfile.TemporaryDirectory() as directory:
            viewer = rust_viewer.RustViewer(
                dict(host='127.0.0.1', port=28783, name='Rust driver', startupTimeoutSeconds=30.),
                dict(map_identity=SCENARIO['map_identity'], vehicle='ussr:R11_MS-1',
                     exchange=directory),
                runtime=self.runtime, clock=lambda: self.runtime.bigworld.now,
                connect=lambda *args: calls.append(args) or self.connection,
                presentation_type=Presentation, session_type=Session, binding_type=Binding)
            self.viewer = viewer
            self.runtime.garage_vehicles = lambda: [Object(descriptor=Object(
                type=Object(name='ussr:R11_MS-1')))]
            with mock.patch.object(rust_garage, 'descriptor_selection',
                                   return_value=SCENARIO['selection']):
                viewer.start()
            request = Path(directory, 'garage-selection.json')
            self.assertEqual(json.loads(request.read_text()), SCENARIO['selection'])
            self.assertEqual([path.name for path in Path(directory).iterdir()], [request.name])
            viewer.poll()
            self.assertEqual((viewer.state, calls), ('profiling', []))
            reply = Path(directory, 'garage-profile.json')
            reply.write_text(json.dumps(dict(error='no such tank')))
            with self.assertRaisesRegex(ValueError, 'no such tank'):
                viewer.poll()
            self.assertEqual(calls, [])
            self.runtime.bigworld.now += 20.
            reply.write_text(json.dumps(dict(selection=SCENARIO['selection'])))
            viewer.poll()
            self.assertEqual((viewer.state, len(calls)), ('connecting', 1))
            self.assertEqual(viewer._deadline, self.runtime.bigworld.now + 30.)
            self.assertEqual(viewer.scenario, dict(SCENARIO, garage=True))

    def test_a_vehicle_outside_the_garage_asks_for_nothing(self):
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaisesRegex(ValueError, 'the garage has no'):
                rust_garage.ProfileRequest(dict(
                    map_identity={}, vehicle='ussr:R11_MS-1', exchange=directory), [])
            self.assertEqual(list(Path(directory).iterdir()), [])

    def test_a_lobby_with_this_player_is_required_before_destructive_native_startup(self):
        self.connection.messages = []
        self.viewer.start()
        self.viewer.poll()
        self.assertEqual(self.viewer.state, 'connecting')
        self.connection.messages = [dict(type='lobby', host_player_id=2)]
        with self.assertRaisesRegex(ValueError, 'names no team'):
            self.viewer.poll()
        self.assertNotIn(('account_retire',), self.runtime.bigworld.operations)

    def test_server_terminal_reason_is_preserved_in_the_native_session_error(self):
        self.open_map()
        self.viewer.session.errors = [dict(type='tank_fault', code='frame_budget_exceeded')]
        with self.assertRaisesRegex(RuntimeError, 'frame_budget_exceeded'):
            self.viewer.poll()

    def test_wrong_map_or_existing_tank_never_retires_account(self):
        self.connection.messages = [dict(type='tank_spawn', vehicle={})]
        self.viewer.start()
        with self.assertRaisesRegex(RuntimeError, 'already owns'):
            self.viewer.poll()
        self.assertNotIn(('account_retire',), self.runtime.bigworld.operations)

    def test_fitting_failure_precedes_configuration_and_lobby_retirement(self):
        self.mounted_loadout.side_effect = ValueError('invalid mounted modules')
        self.viewer.start()
        with self.assertRaisesRegex(ValueError, 'mounted modules'):
            self.viewer.poll()
        self.assertEqual(self.runtime.compatibility.configured, [])
        self.assertNotIn(('account_retire',), self.runtime.bigworld.operations)

    def test_leave_is_deferred_and_lobby_restore_is_fenced_on_shutdown(self):
        self.open_map()
        avatar = self.runtime.bigworld.player()
        self.viewer._request_leave()
        self.assertIs(self.runtime.bigworld.player(), avatar)
        self.viewer.poll()
        self.assertIsNone(self.runtime.bigworld.player())
        self.assertTrue(self.viewer.presentation.finished)
        restore = self.runtime.bigworld.callbacks[-1]
        self.viewer.stop(restore_account=False)
        restore()
        self.assertIsNone(self.runtime.bigworld.player())

    def test_a_finished_battle_returns_to_the_garage_after_its_result(self):
        self.open_map()
        self.viewer.presentation.ready = True
        self.viewer.poll()
        self.viewer.session.finished = True
        self.viewer.poll()
        self.runtime.bigworld.now += rust_viewer.RESULT_SECONDS - .1
        self.viewer.poll()
        self.viewer._deadline = self.runtime.bigworld.now  # A long battle outlives the startup.
        self.assertEqual(self.viewer.state, 'live')
        self.runtime.bigworld.now += .2
        self.viewer.poll()
        self.assertEqual(self.viewer.state, 'leaving')
        self.viewer.poll()
        self.assertIsNone(self.runtime.bigworld.player())

    def test_both_vehicles_take_the_sides_of_the_server(self):
        self.connection.messages[0]['players'][0]['team'] = 2
        self.open_map()
        self.assertEqual(self.viewer.presentation.spawn['properties']['publicInfo']['team'], 2)
        self.assertEqual(self.viewer.presentation.roster.team, 2)
        self.assertEqual(self.viewer.presentation.condition._on_kill,
                         self.viewer.presentation.roster.killed)

    def test_stale_frame_callback_cannot_start_a_map_after_stop(self):
        self.viewer.start()
        callback = self.runtime.bigworld.callbacks[-1]
        self.viewer.stop(restore_account=False)
        callback()
        self.assertNotIn(('account_retire',), self.runtime.bigworld.operations)

    def test_deferred_account_restore_failure_retains_retry_ownership(self):
        self.open_map()
        restore = self.runtime.compatibility.restore_lobby_account
        self.runtime.compatibility.restore_lobby_account = mock.Mock(side_effect=RuntimeError('restore failed'))
        self.viewer.stop()
        self.runtime.bigworld.callbacks[-1]()
        self.assertTrue(self.viewer._restore_needed)
        self.assertEqual(self.viewer.state, 'failed')
        self.runtime.compatibility.restore_lobby_account = restore
        self.viewer.stop()
        self.runtime.bigworld.callbacks[-1]()
        self.assertFalse(self.viewer._restore_needed)
        self.assertIsNone(self.viewer._retired_owners)
        account = self.runtime.bigworld.player()
        self.viewer.stop(restore_account=False)
        self.assertIs(self.runtime.bigworld.player(), account)

    def test_teardown_does_not_retire_a_replacement_native_player(self):
        self.open_map()
        avatar = self.runtime.bigworld.avatar
        replacement = Object()
        self.runtime.bigworld.avatar = replacement
        count = len(self.runtime.bigworld.operations)
        with self.assertRaisesRegex(RuntimeError, 'replacement native player'):
            self.viewer.stop()
        self.assertIs(self.runtime.bigworld.player(), replacement)
        self.assertEqual(len(self.runtime.bigworld.operations), count)
        self.runtime.bigworld.avatar = avatar

    def test_native_space_cleanup_failure_retains_ids_and_prevents_lobby_restore(self):
        self.open_map()
        creator = self.runtime.offline_map_creator
        creator._OfflineMapCreator__spaceId = 7
        creator._OfflineMapCreator__spaceMappingId = 19
        world = self.runtime.bigworld
        world.isClientSpace = mock.Mock(return_value=True)
        world.clearSpace = mock.Mock()
        world.releaseSpace = mock.Mock()

        def destroy_loses_ids():
            creator._OfflineMapCreator__spaceId = 0
            creator._OfflineMapCreator__spaceMappingId = 0
            world.clearEntitiesAndSpaces()

        creator.destroy = destroy_loses_ids
        with self.assertRaisesRegex(RuntimeError, 'space retirement is incomplete'):
            self.viewer.stop()
        self.assertEqual(self.viewer._retained_space, 7)
        self.assertFalse(self.viewer.presentation.finished)
        world.isClientSpace.return_value = False
        self.viewer.stop()
        self.assertEqual(self.viewer._retained_space, 0)
        self.assertTrue(self.viewer.presentation.finished)

    def test_handshake_timeout_closes_only_its_connection(self):
        self.connection.welcome = None
        self.connection.messages = []
        self.viewer.start()
        self.runtime.bigworld.now += 31.
        self.runtime.bigworld.callbacks[-1]()
        self.assertTrue(self.connection.closed)
        self.assertEqual(self.viewer.state, 'stopped')
        self.assertIn('timed out', self.viewer.error)


class ScenarioTests(unittest.TestCase):
    def test_rust_mode_requires_process_environment_and_is_never_a_saved_default(self):
        from gui.mods.offline_lan_0922 import config
        self.assertEqual(config.client_mode(
            {'client_mode': 'player'}, {config.CLIENT_MODE_ENV: development.MODE}), development.MODE)
        with self.assertRaises(ValueError):
            config.client_mode({'client_mode': development.MODE}, {})

    def descriptor_factory(self, reject=None):
        components = [Object(name=name, compactDescr=i + 1)
                      for i, name in enumerate(('chassis', 'engine', 'fuel', 'radio', 'turret', 'gun'))]
        chassis, engine, fuel, radio, turret, gun = components
        turret.guns = [gun]
        vehicle_type = Object(name=SCENARIO['selection']['vehicle'], tags=set(),
                              chassis=[chassis], engines=[engine], fuelTanks=[fuel],
                              radios=[radio], turrets=[[turret]])

        def factory(**kwargs):
            descriptor = Object(type=vehicle_type, turrets=[(Object(name='old'), Object(name='old'))])

            def install(compact, position):
                component = components[compact - 1]
                mounted = {1: 'chassis', 2: 'engine', 3: 'fuelTank', 4: 'radio'}[compact]
                if reject != component.name:
                    setattr(descriptor, mounted, component)

            def install_turret(turret_cd, gun_cd, position):
                if reject != 'turret':
                    descriptor.turrets[position] = (turret, gun)

            descriptor.installComponent, descriptor.installTurret = install, install_turret
            return descriptor
        return Object(VehicleDescr=factory)

    def test_selected_fitting_uses_exact_components_and_rejects_silent_native_refusal(self):
        descriptor = development.selected_descriptor(self.descriptor_factory(), SCENARIO['selection'])
        self.assertEqual(descriptor.engine.name, 'engine')
        self.assertEqual(descriptor.turrets[0][1].name, 'gun')
        for refused in ('chassis', 'engine', 'fuel', 'radio', 'turret'):
            with self.subTest(refused=refused), self.assertRaises(ValueError):
                development.selected_descriptor(self.descriptor_factory(refused), SCENARIO['selection'])

    def test_profile_requires_explicit_development_labels_and_complete_selection(self):
        profile = dict(format='wot-selected-tank-profile-v1',
                       client_build='wot-0.9.22.0.1-cn-1513',
                       state_scope='controlled_development_scenario', **SCENARIO)
        self.assertEqual(SCENARIO, development.scenario_from_profile(profile))
        profile['state_scope'] = 'retail'
        with self.assertRaises(ValueError):
            development.scenario_from_profile(profile)
        invalid = copy.deepcopy(SCENARIO)
        invalid['selection'].pop('fuel_tank')
        with self.assertRaises(ValueError):
            development.checked_scenario(invalid)

    def test_loadout_is_optional_and_checked_before_the_client_starts(self):
        crew = [dict(level=100, skills=['brotherhood']), dict(level=50, skills=[])]
        value = dict(SCENARIO, loadout=dict(devices=['deluxRammer'], crew=crew))
        self.assertEqual(development.checked_scenario(value), value)
        garage = dict(SCENARIO, garage=True)
        self.assertEqual(development.checked_scenario(garage), garage)
        for wrong in (dict(value, garage=True), dict(SCENARIO, garage=1)):
            with self.assertRaises(ValueError):
                development.checked_scenario(wrong)
        request = dict(map_identity=SCENARIO['map_identity'], vehicle='ussr:R11_MS-1',
                       exchange='C:/run')
        self.assertEqual(development.checked_scenario(request), request)
        for change in (dict(garage=True), dict(vehicle=''), dict(exchange=1),
                       dict(selection=SCENARIO['selection'])):
            with self.subTest(change=change), self.assertRaises(ValueError):
                development.checked_scenario(dict(request, **change))
        value['loadout']['consumables'] = ['lendLeaseOil']
        self.assertEqual(development.checked_scenario(value), value)
        for change in (dict(consumables=['a'] * 2), dict(consumables='a'),
                       dict(devices=['a'] * 2), dict(devices=['a', 'b', 'c', 'd']),
                       dict(devices='a'), dict(crew=[]), dict(crew=[dict(level=100)]),
                       dict(crew=[dict(level=49, skills=[])]),
                       dict(crew=[dict(level=True, skills=[])]), dict(extra=1)):
            with self.subTest(change=change), self.assertRaises(ValueError):
                development.checked_scenario(dict(
                    SCENARIO, loadout=dict(value['loadout'], **change)))

    def test_scenario_is_process_local_bounded_and_detached(self):
        value = development.load_scenario({development.SCENARIO_ENV: json.dumps(SCENARIO)})
        value['selection']['turrets'][0]['gun'] = 'changed'
        self.assertEqual(SCENARIO['selection']['turrets'][0]['gun'], 'gun')
        for raw in ('', 'x' * 16385):
            with self.assertRaises(ValueError):
                development.load_scenario({development.SCENARIO_ENV: raw})


if __name__ == '__main__':
    unittest.main()
