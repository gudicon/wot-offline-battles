"""The waiting room starts, ends and hears about battles of the Rust viewer."""
from pathlib import Path
import re
import sys
from types import SimpleNamespace as Object
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'src/res/scripts/client'))
from gui.mods.offline_lan_0922 import (
    lan_session, rust_development, rust_lan, rust_paint, rust_viewer)
import test_rust_viewer
from test_rust_loadout import SEASONS
from test_rust_viewer import SCENARIO, Binding, Connection, Presentation, Session


def paint_rows():
    return [dict(id=7, outfits={'2': 'd2ludGVy', '1': 'c3VtbWVy'}, marks_on_gun=3),
            dict(id=8, outfits={'2': u'\u0436'}), dict(id=9)]


def message():
    return dict(
        type='battle_start', round_id=4, map='01_karelia',
        players=[dict(id=7, name='Driver', team=2, slot=0, vehicle='ussr:R11_MS-1',
                      marks_on_gun=2)],
        rust=dict(port=28783, map_identity=SCENARIO['map_identity'], vehicles={'7': 16, '8': 17}, bots={'3': 18, '4': 2}))


class PaintTests(unittest.TestCase):
    def test_each_player_wears_the_paint_of_the_arenas_season(self):
        with SEASONS:
            paints = rust_paint.room_paints(
                paint_rows(), {'7': 16, '8': 17, '9': 18}, Object(vehicleCamouflageKind=1))
        self.assertEqual(paints, {16: (b'winter', 3), 17: ('', 0), 18: ('', 0)})


class RuntimeTests(unittest.TestCase):
    def setUp(self):
        self.runtime = test_rust_viewer._runtime()
        self.runtime.arena_cache[1].id = 1
        self.runtime.arcade_mode, self.runtime.tankmen = 'arcade', object()
        self.runtime.constants.VEHICLE_SETTING.AUTOROTATION_ENABLED = 2
        item = Object(descriptor=Object(type=Object(name='ussr:R11_MS-1')))
        self.runtime.garage_vehicles = lambda: [item]
        self.connection = Connection()
        self.connection.messages = [dict(type='lobby', host_player_id=1, players=[])]
        self.addresses = []

        def viewer(config, scenario, runtime, owner):
            return rust_viewer.RustViewer(
                config, scenario, runtime=runtime, clock=lambda: runtime.bigworld.now,
                connect=lambda *args: self.addresses.append(args) or self.connection,
                presentation_type=Presentation, session_type=Session, binding_type=Binding,
                owner=owner)
        self.battles = rust_lan.RustBattleRuntime(self.runtime, viewer)
        self.client = Object(player_id=7, on_event=mock.Mock())
        self.left = mock.Mock()
        loadout = dict(build=dict(mass_kg=4759., health={}), warnings={},
                       descriptor=Object(makeCompactDescr=lambda: b'exact'))
        for target, name, value in (
                (rust_viewer, 'mounted_loadout', loadout), 
                (rust_viewer, 'garage_loadout', dict(outfit='own paint')),
                (rust_lan, 'descriptor_selection', SCENARIO['selection'])):
            patch = mock.patch.object(target, name, return_value=value)
            patch.start()
            self.addCleanup(patch.stop)
        self.assertTrue(self.battles.start(
            dict(host='10.0.0.1', port=28782, name='ignored', startupTimeoutSeconds=30.),
            message=message(), lan_client=self.client, on_local_leave=self.left))
        self.viewer = self.battles._viewer
        self.addCleanup(lambda: self.battles.stop(restore_account=False))

    def frame(self):
        """Run the viewer's own callback like one rendered frame."""
        self.runtime.bigworld.callbacks[-1]()

    def test_the_named_seat_and_team_come_from_the_room(self):
        self.viewer.poll()
        self.assertEqual(self.addresses, [(('10.0.0.1', 28783), 'Driver')])
        self.assertEqual(self.viewer.session.vehicle_id, 16)
        # The stock latency panel reads this connection, not the room's.
        self.assertIs(self.runtime.compatibility.network_client, self.connection)
        self.viewer.poll()
        self.assertEqual(self.connection.measured, [self.runtime.bigworld.now])
        self.assertEqual(self.viewer.presentation.spawn['properties']['publicInfo']['team'], 2)
        worn = self.viewer.presentation.spawn['properties']['publicInfo']
        self.assertEqual((worn['outfit'], worn['marksOnGun']), ('own paint', 2))

    def test_the_room_carries_talk_and_orders_by_its_own_names(self):
        heard = []
        bridge = Object(**{name: lambda *args, name=name: heard.append((name,) + args) for name in (
            'start_team_chat', 'close_team_chat', 'receive_team_chat', 'receive_team_chat_ack',
            'receive_team_command', 'receive_team_command_ack')})
        allies = [1]
        avatar = Object(guiSessionProvider=Object(getArenaDP=lambda: Object(
            getAlliesVehiclesNumber=lambda: allies[0])))
        radio = self.battles.radio
        self.assertFalse(radio.send_team_chat(dict(text='early')))
        radio.attach(bridge, avatar, Object(engine_id=lambda place: {
            16: 50, 17: 51, 18: 52, 2: 53}.get(place, 0)))
        radio.poll()
        self.assertEqual(heard, [])
        allies[0] = 2
        radio.poll()
        radio.poll()
        said = dict(round_id=4, team=2, issuer_id=8, chat_seq=1, text='hello')
        for message in (said, said, dict(said, chat_seq=2, team=1), dict(said, round_id=3)):
            self.battles.on_team_chat(message)
        self.battles.on_team_chat_ack(dict(round_id=4, chat_seq=5, accepted=True))
        self.battles.on_team_command(dict(
            round_id=4, team=2, issuer_id=8, command_seq=1, command='ATTACKENEMY',
            target_kind='bot', target_id=4, reload_time=3.))
        self.battles.on_team_command_ack(dict(
            round_id=4, command_seq=6, accepted=True, recipient_bot_ids=[3]))
        self.battles.on_team_command_terminal(dict(round_id=4, command='STOP', code='expired'))
        self.assertEqual(heard, [
            ('start_team_chat',), ('receive_team_chat', 'hello', 51),
            ('receive_team_chat_ack', 5, True),
            ('receive_team_command', 'ATTACKENEMY', 51, 53, None, dict(reload_time=3.)),
            ('receive_team_command_ack', 6, True, [52])])
        self.client.send_team_command, self.client.send_team_chat = mock.Mock(), mock.Mock()
        radio.send_team_chat(dict(text='hi'))
        self.client.send_team_chat.assert_called_once_with('hi')
        radio.send_team_command(dict(command='FOLLOWME', stock_target_id=52, cell_index=None))
        self.client.send_team_command.assert_called_once_with(
            'FOLLOWME', target_kind='bot', target_id=3, cell_index=None, details=None)
        self.assertFalse(radio.send_team_command(dict(command='FOLLOWME', stock_target_id=99)))
        self.battles.stop(restore_account=False)
        self.assertEqual(heard[-1], ('close_team_chat',))

    def test_the_room_keeps_the_result_and_hears_about_a_leave_first(self):
        self.viewer.poll()
        self.viewer.state = 'live'
        self.viewer.session.finished = True
        self.runtime.bigworld.now += 60.
        self.viewer.poll()
        self.assertEqual(self.viewer.state, 'live')
        self.viewer._request_leave()
        self.viewer.poll()
        self.left.assert_called_once_with()
        self.assertIsNotNone(self.runtime.bigworld.player())
        self.battles.stop()
        self.assertTrue(self.battles.lobby_restore_pending())
        self.assertFalse(self.battles.start({}, message=message(), lan_client=self.client))
        self.runtime.bigworld.callbacks[-1]()
        self.assertFalse(self.battles.lobby_restore_pending())
        self.client.on_event.assert_not_called()

    def test_a_battle_which_cannot_be_prepared_returns_the_room(self):
        battles = rust_lan.RustBattleRuntime(
            self.runtime, mock.Mock(side_effect=ValueError('no such module')))
        self.assertFalse(battles.start({}, message=message(), lan_client=self.client))
        self.client.on_event.assert_called_once_with('battle_failed', dict(
            message='no such module', round_id=4, lobby_restored=True))

    def test_a_failure_is_told_after_the_lobby_is_back(self):
        self.viewer.poll()
        self.viewer.session.errors = [dict(code='frame_budget_exceeded')]
        self.viewer.error = 'broken'
        self.viewer._fail()
        self.client.on_event.assert_not_called()
        self.runtime.bigworld.callbacks[-1]()
        kind, told = self.client.on_event.call_args[0]
        self.assertEqual((kind, told), ('battle_failed', dict(
            message='broken', round_id=4, lobby_restored=True)))

    def test_a_failure_before_the_map_keeps_the_intact_lobby(self):
        self.viewer.error = 'no server'
        self.viewer._fail()
        self.assertTrue(self.client.on_event.call_args[0][1]['lobby_restored'])


class DescriptionTests(unittest.TestCase):
    def test_only_the_host_describes_the_crews(self):
        gun = Object(shots=[Object(shell=Object(compactDescr=value)) for value in (30, 20)])
        descriptor = Object(type=Object(name='ussr:R11_MS-1'), gun=gun)
        runtime = Object(garage_vehicles=lambda: [Object(descriptor=descriptor)])
        prepared = dict(message(), host_player_id=7, bots=[dict(id=1, team=1, slot=0)])
        with mock.patch.object(rust_lan, 'descriptor_selection', return_value='modules'), \
                mock.patch.object(rust_lan._Lineup, 'selections', return_value='crews'):
            self.assertEqual(
                rust_lan.describe_battle(prepared, Object(player_id=7), runtime),
                dict(selection='modules', shells=[30, 20], bots='crews'))
            prepared['host_player_id'] = 8
            self.assertNotIn('bots', rust_lan.describe_battle(
                prepared, Object(player_id=7), runtime))

    def test_every_crew_gets_a_vehicle_with_its_top_modules(self):
        made = []

        def describe(typeName):
            made.append(typeName)
            return Object(type=Object(name=typeName))
        runtime = Object(vehicles=Object(VehicleDescr=describe))
        bots = [dict(id=index, team=1, slot=index) for index in (1, 2, 3)]
        lineup = rust_lan._Lineup(runtime, None, dict(bots=bots))

        def assign(own):
            lineup._bot_vehicle_assignments = {(1, 1): 'ussr:T-34', (1, 2): 'ussr:T-34'}
            return True
        lineup._prepare_bot_vehicle_assignments = assign
        with mock.patch.object(rust_lan.vehicle_configuration, 'install_top_modules') as fit, \
                mock.patch.object(rust_lan, 'descriptor_selection',
                                  side_effect=lambda value: value.type.name):
            rows = lineup.selections(Object(type=Object(name='ussr:R11_MS-1')))
        self.assertEqual([row['selection'] for row in rows],
                         ['ussr:T-34', 'ussr:T-34', 'ussr:R11_MS-1'])
        self.assertEqual((made, fit.call_count), (['ussr:T-34', 'ussr:R11_MS-1'], 2))
        # A line-up which could not be chosen must not copy the player's tank to everybody.
        del lineup._prepare_bot_vehicle_assignments
        with self.assertRaisesRegex(ValueError, 'could not be chosen'):
            lineup.selections(Object(type=Object(name='ussr:R11_MS-1')))

    def test_the_named_modules_are_text_as_in_a_selection_from_json(self):
        class Native(str):
            '''Python 2's byte string, which is no text either.'''
        part = Object(name=Native('part'))
        descriptor = Object(type=Object(name=Native('ussr:R11_MS-1'), turrets=[()]),
                            chassis=part, engine=part, fuelTank=part, radio=part)
        with mock.patch.object(rust_development, '_mounted_component', return_value=part):
            selection = rust_development.descriptor_selection(descriptor)
        turret = selection.pop('turrets')[0]
        self.assertEqual({type(name) for name in (*selection.values(), *turret.values())}, {str})

    def test_the_rust_runtime_has_every_service_of_the_shared_code(self):
        folder = Path(rust_lan.__file__).parent
        given = set(re.findall(r'\bresult\.(\w+)', (folder / 'rust_viewer.py').read_text('utf-8')))
        for path in [folder / 'bot_lineup.py', folder / 'native_battle_lifecycle.py',
                     *folder.glob('rust_*.py')]:
            used = set(re.findall(r'\b_?runtime\.(\w+)', path.read_text('utf-8')))
            self.assertEqual(used - given, set(), path.name)


class SessionTests(unittest.TestCase):
    def test_the_session_answers_with_modules_or_with_the_reason(self):
        session = lan_session.LANSession.__new__(lan_session.LANSession)
        session._stopped, session._on_event_callback = False, None
        session._status_notifier, session.client = mock.Mock(), mock.Mock()
        with mock.patch.object(lan_session, '_load_rust_battle_runtime') as load:
            load.return_value.describe.return_value = dict(shells=[1])
            session._on_event('rust_prepare', dict(round_id=3))
            session.client.send_rust_fit.assert_called_with(3, shells=[1])
            load.return_value.describe.side_effect = ValueError('no such vehicle')
            session._on_event('rust_prepare', dict(round_id=3))
            session.client.send_rust_fit.assert_called_with(3, error='no such vehicle')


if __name__ == '__main__':
    unittest.main()
