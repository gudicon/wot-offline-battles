"""The waiting room hands its battle to a Rust server and settles it afterwards."""
import json
import os
from pathlib import Path
import socket
import sys
import tempfile
import threading
import time
import types
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'server'))

import lan_battle_server as lan  # noqa: E402
import rust_battle  # noqa: E402
from gui.mods.offline_lan_0922 import bot_gunnery  # noqa: E402
from test_port_0922_server_team_size import _Connection, _hello  # noqa: E402


def selection(vehicle='ussr:R11_MS-1'):
    return dict(vehicle=vehicle, chassis='chassis', engine='engine', fuel_tank='fuel',
                radio='radio', turrets=[dict(turret='turret', gun='gun')])


class Process:
    """A Rust server which tells whatever the test wrote."""
    made = []

    def __init__(self, command, port):
        self.command, self.port = command, port
        self.ready, self.told, self.stopped, self.error = False, None, False, None
        self.calls, self.refused = [], None
        self.made.append(self)

    def poll(self):
        if self.error:
            raise RuntimeError(self.error)
        self.ready = True

    def stop(self):
        self.stopped = True


class Workshop:
    root = None
    error = None

    def prepare(self, map_name, places, folder, log):
        self.places = places
        if self.error:
            raise ValueError(self.error)
        return dict.fromkeys(('battle', 'collision', 'environment', 'destructibles',
                              'navigation', 'foliage'), 'file')


def told(started=True, result=None, **rows):
    row = dict(shots=0, shells={}, equipment=[], received=0, potential=0, capture_points=0,
               dropped_points=0, ally_damage=0, ally_kills=0, killer=0, death=None, targets={})
    return dict(battle=dict(started=started, countdown=None), result=result,
                bases=[[0., -90.], [0., 90.]],
                vehicles={str(index): dict(x=10. * index, z=0., yaw=0., mobile=True, mode='route',
                                           spotted=index == 3) for index in range(1, 5)},
                health={str(index): [100, 100] for index in range(1, 5)},
                statistics={key[1:]: dict(row, **value) for key, value in rows.items()})


class RustLobbyTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        Process.made = []
        settings = mock.Mock(server='server.exe')
        kind = type('State', (rust_battle.RustLobby, lan.BattleState), dict(
            rust_settings=settings, rust_authority=lan.SIMULATION_WORKER_AUTHORITY_ID,
            rust_devices=lan.CRIT_DEVICE_INDICES, rust_crew=lan.CRIT_TANKMAN_INDICES,
            rust_log=staticmethod(lambda *unused: None), rust_process=Process))
        self.state = kind(team_size=2, receipt_state_path=os.path.join(folder.name, 'receipts'))
        self.state.rust_workshop = self.workshop = Workshop()
        self.workshop.root = folder.name
        self.players = [self.join(index) for index in (1, 2)]

    def join(self, index, *dropped):
        hello = _hello(index, team=index)
        hello['account_key'] = 'account-%d' % index
        hello['capabilities'] = [name for name in hello['capabilities'] + [
            rust_battle.CAPABILITY] if name not in dropped]
        player, error = self.state.add_player(_Connection(), ('10.0.0.%d' % index, 1000), hello)
        self.assertIsNone(error)
        player.offer_reliable = mock.Mock(return_value=True)
        return player

    def sent(self, player, kind):
        return [call.args[0] for call in player.offer_reliable.call_args_list
                if call.args[0]['type'] == kind]

    def start(self):
        message, error = self.state.request_start(self.players[0].player_id, '01_karelia', 600)
        self.assertIsNone(error)
        self.state.publish_start(message)
        return message

    def fit(self, player, message, **changes):
        answer = dict(round_id=message['round_id'], selection=selection(), shells=[11, 22])
        if player is self.players[0]:
            answer['bots'] = [dict(id=bot['id'], selection=selection('ussr:R04_T-34'))
                              for bot in message['bots']]
        return self.state.accept_rust_fit(player.player_id, dict(answer, **changes))

    def advance(self, until):
        deadline = time.monotonic() + 5.
        while not until():
            self.assertLess(time.monotonic(), deadline)
            self.state.tick_once(1. / 30.)
            time.sleep(.001)

    def run_battle(self):
        message = self.start()
        for player in self.players:
            self.assertTrue(self.fit(player, message))
        self.advance(lambda: self.sent(self.players[1], 'battle_start'))
        return Process.made[0]

    def test_a_battle_waits_for_every_client_and_names_each_seat(self):
        self.state.bot_skill_mode = 'hard'
        message = self.start()
        self.assertEqual(message['type'], 'rust_prepare')
        self.assertEqual(self.sent(self.players[1], 'rust_prepare'), [message])
        self.assertTrue(self.fit(self.players[0], message))
        self.state.tick_once(1. / 30.)
        self.assertEqual(self.state.rust_round.stage, 'fitting')
        self.assertTrue(self.fit(self.players[1], message))
        self.advance(lambda: self.sent(self.players[1], 'battle_start'))
        start = self.sent(self.players[1], 'battle_start')[0]
        self.assertEqual(start['rust']['map_identity']['map'], '01_karelia')
        self.assertEqual(start['rust']['vehicles'],
                         {str(player.player_id): 1 + 2 * index
                          for index, player in enumerate(self.players)})
        self.assertEqual(start['bot_authority_id'], lan.SIMULATION_WORKER_AUTHORITY_ID)
        self.assertEqual([(place['team'], place['player']) for place in self.workshop.places],
                         [(1, True), (1, False), (2, True), (2, False)])
        # The worker's crews have the same ratings in this round and these slots.
        bots = self.state.rust_round.message['bots']
        self.assertEqual([place.get('rating') for place in self.workshop.places], [
            rating for bot in sorted(bots, key=lambda bot: bot['team']) for rating in (
                None, bot_gunnery.resolve_rating(
                    'hard', message['round_id'], bot['team'], bot['slot']))])
        command = Process.made[0].command
        self.assertEqual(command[command.index('--battle-seconds') + 1], '600')
        self.assertIn('--until-stdin-closes', command)
        # The lobby admits chat and calls by the same countdown.
        self.assertEqual(command[command.index('--countdown-seconds') + 1],
                         str(int(lan.PREBATTLE_SECONDS)))

    def test_an_answer_reaches_the_room_through_its_real_connection(self):
        for player in self.players:
            self.state.remove_player(player.player_id)
        server = lan.ThreadedTCPServer(('127.0.0.1', 0), lan.ClientHandler)
        server.game_server = types.SimpleNamespace(state=self.state)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        peer = socket.create_connection(server.server_address, 5.)
        self.addCleanup(peer.close)
        stream = peer.makefile('rwb')
        self.addCleanup(stream.close)

        def send(**message):
            stream.write(json.dumps(message).encode() + b'\n')
            stream.flush()

        def receive(kind):
            while True:
                message = json.loads(stream.readline())
                if message['type'] == kind:
                    return message

        hello = _hello(1, team=1)
        send(**dict(hello, type='hello', protocol=lan.PROTOCOL_VERSION,
                    capabilities=hello['capabilities'] + [rust_battle.CAPABILITY]))
        receive('welcome')
        send(type='start_battle', round_id=self.state.round_id, map='01_karelia')
        message = receive('rust_prepare')
        send(type='rust_fit', round_id=message['round_id'], selection=selection(), shells=[11],
             bots=[dict(id=bot['id'], selection=selection()) for bot in message['bots']])
        self.advance(lambda: self.state.rust_round.stage == 'running')
        self.assertEqual(receive('battle_start')['rust']['vehicles'],
                         {str(message['host_player_id']): 1})

    def call(self, command, sequence, **fields):
        return self.state.submit_team_command(self.players[0].player_id, dict(
            type='team_command', round_id=self.state.round_id, command_seq=sequence,
            command=command, **fields))

    def test_crews_answer_the_radio_of_living_players_through_the_rust_server(self):
        process = self.run_battle()
        bots = [actor[1] for actor in self.state.rust_round.actors if actor[0] == 'bot']
        self.assertEqual(self.sent(self.players[0], 'battle_start')[0]['rust']['bots'],
                         {str(bots[0]): 2, str(bots[1]): 4})
        process.told = told(started=False)
        process.told['battle']['countdown'] = 9.5
        self.advance(lambda: self.state.phase == 'battle')
        chat = self.state.submit_team_chat(self.players[0].player_id, dict(
            type='team_chat', round_id=self.state.round_id, chat_seq=1, text='hello'))
        self.assertTrue(chat['accepted'])
        # Nobody obeys before the battle has begun.
        self.assertEqual(self.call('ATTACK', 1)['recipient_bot_ids'], [])
        self.state.tick = int(lan.PREBATTLE_SECONDS * lan.TICK_HZ)
        enemy = dict(target_kind='human', target_id=self.players[1].player_id)
        self.assertEqual(self.call('BACKTOBASE', 2)['recipient_bot_ids'], [bots[0]])
        self.assertEqual(self.call('ATTENTIONTOCELL', 3, cell_index=37)[
            'recipient_bot_ids'], [bots[0]])
        self.assertEqual(self.call('ATTACKENEMY', 4, **enemy)['recipient_bot_ids'], [bots[0]])
        unseen = dict(target_kind='bot', target_id=bots[1])
        self.assertEqual(self.call('ATTACKENEMY', 5, **unseen)['recipient_bot_ids'], [])
        self.state.tick_once(1. / 30.)
        self.assertEqual(process.calls, [
            dict(command='BACKTOBASE', issuer=1, crews=[2]),
            dict(command='ATTENTIONTOCELL', issuer=1, crews=[2], cell=37),
            dict(command='ATTACKENEMY', issuer=1, crews=[2], target=3)])
        dead = told()
        dead['health']['1'] = [0, 100]
        process.told = dead
        self.state.tick_once(1. / 30.)
        self.assertEqual(process.calls, [])
        ends = self.sent(self.players[0], 'team_command_terminal')
        self.assertEqual([end['code'] for end in ends], ['issuer_dead'] * 3)

    def test_the_result_pays_by_the_rows_of_the_rust_server(self):
        process = self.run_battle()
        process.told = told()
        self.advance(lambda: self.state.phase == 'battle')
        deed = dict(hits=3, pierced=2, resisted=1, damage=90, killed='fire', spotted=True,
                    crits=[['engineHealth', 'destroyed'], ['driverHealth', 'out']])
        end = told(result=dict(winner=1, reason='team_eliminated', base_team=0),
                   v1=dict(shots=4, shells={'22': 4}, equipment=[77], targets={'3': deed}),
                   v3=dict(received=90, killer=1, death='fire'))
        end['health']['3'] = [0, 100]
        process.told = end
        self.advance(lambda: self.state.battle_result is not None)
        receipts = [self.sent(player, 'battle_receipt')[0] for player in self.players]
        self.assertEqual([receipt['finish_reason'] for receipt in receipts], [1, 1])
        stats = receipts[0]['stats']
        self.assertEqual([stats[name] for name in ('shots', 'direct_hits', 'damage', 'kills')],
                         [4, 3, 90, 1])
        self.assertEqual(receipts[0]['shells_fired'], {'1': 4})
        self.assertEqual(receipts[0]['equipment_used'], [77])
        row = receipts[0]['interactions'][0]
        self.assertEqual((row['crits'], row['target_kills'], row['death_reason']),
                         (1 << 12 | 1 << 25, 1, 1))
        self.assertEqual(receipts[1]['death_reason'], 1)
        self.assertEqual(receipts[1]['stats']['damage_received'], 90)
        self.assertGreater(receipts[0]['rewards']['xp'], receipts[1]['rewards']['xp'])
        self.advance(lambda: self.state.phase == 'waiting')
        self.assertTrue(process.stopped)
        self.assertEqual(self.sent(self.players[0], 'roster')[-1]['phase'], 'waiting')

    def test_medals_get_what_only_the_rust_server_saw(self):
        process = self.run_battle()
        process.told = told()
        self.advance(lambda: self.state.phase == 'battle')
        kill = dict(distance=12.5, defended_base=True, actor_speed=1., victim_speed=9.)
        end = told(result=dict(winner=1, reason='base captured', base_team=2),
                   v1=dict(feats=dict(last_round=True, lucky=True, best_bounces=10, weak_bounces=1,
                                      lone_stand=5, best_shot_kills=2, damaging_hits=3,
                                      sniper_damage=70),
                           targets={'3': dict(hits=2, harmful=1, harmless=1, damage=90,
                                              killed='ram', kill=kill),
                                    '4': dict(sole_spotter=True, crits=[
                                        ['leftTrackHealth', 'destroyed']])}))
        end['capturers'] = [[], [1]]
        process.told = end
        frozen = []
        real = self.state._achievement_actor_rows
        with mock.patch.object(self.state, '_achievement_actor_rows', lambda *args: (
                frozen.extend(real(*args)) or frozen)):
            self.advance(lambda: self.state.battle_result is not None)
        rows = {(row['actor_kind'], row['actor_id']): row for row in frozen}
        row = rows['player', self.players[0].player_id]
        self.assertEqual({name: row[name] for name in (
            'last_shell_finisher', 'lucky_devil', 'solo_capture', 'best_deflection_streak',
            'lone_stand_enemies', 'best_multi_kill_shot', 'sniper_damage', 'hits_with_damage',
            'support_targets', 'exclusive_spot_assists')}, dict(
                last_shell_finisher=True, lucky_devil=True, solo_capture=True,
                best_deflection_streak=10, lone_stand_enemies=5, best_multi_kill_shot=2,
                sniper_damage=70, hits_with_damage=3, support_targets=2,
                exclusive_spot_assists=1))
        self.assertEqual({name: row['kills'][0][name] for name in kill}, kill)
        struck = rows['player', self.players[1].player_id]
        self.assertEqual((struck['hits_received'], struck['damaging_hits_received'],
                          struck['deflected_hits_received'], struck['solo_capture']),
                         (2, 1, 1, False))

    def test_the_last_leaving_player_ends_and_settles_the_battle(self):
        process = self.run_battle()
        process.told = told(v2=dict(shots=1))
        process.told['health']['2'] = [0, 100]
        self.advance(lambda: self.state.phase == 'battle')
        for player in self.players:
            self.assertIsNone(self.state.battle_result)
            self.state.leave_battle(player.player_id, dict(round_id=self.state.round_id))
        self.assertEqual(self.state.battle_result['winner'], 2)
        receipt = self.sent(self.players[1], 'battle_receipt')[0]
        self.assertTrue(receipt['premature_leave'])

    def test_a_failure_returns_the_room_without_a_receipt(self):
        for stage in ('client', 'vehicle', 'server'):
            with self.subTest(stage):
                message = self.start()
                round_id = message['round_id']
                if stage == 'client':
                    self.fit(self.players[0], message, error='no such vehicle')
                else:
                    self.workshop.error = 'no profile' if stage == 'vehicle' else None
                    for player in self.players:
                        self.fit(player, message)
                if stage == 'server':
                    self.advance(lambda: self.sent(self.players[0], 'battle_start'))
                    Process.made[-1].error = 'the Rust server exited'
                self.advance(lambda: self.state.phase == 'waiting')
                denied = self.sent(self.players[1], 'start_denied')[-1]
                self.assertEqual((denied['round_id'], denied['code']),
                                 (round_id, 'rust_battle_failed'))
                self.assertEqual(self.sent(self.players[0], 'battle_receipt'), [])
        self.assertTrue(Process.made[-1].stopped)

    def test_an_answer_must_describe_the_players_own_vehicle_and_all_crews(self):
        message = self.start()
        other = selection('ussr:R04_T-34')
        for changes in (dict(selection=other), dict(shells=[]), dict(bots=[])):
            self.state.rust_round.error = None
            self.assertFalse(self.fit(self.players[0], message, **changes))
            self.assertTrue(self.state.rust_round.error)
        self.assertFalse(self.fit(self.players[0], dict(message, round_id=99)))

    def test_an_older_client_cannot_start(self):
        self.players[1].capabilities = frozenset()
        message, error = self.state.request_start(self.players[0].player_id)
        self.assertEqual((message, error), (None, 'missing_rust_battle_capability'))


class WorkshopTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = folder.name
        self.calls = []

        class Now:
            """An executor which works at once in this process."""
            def submit(self, function, *args):
                job = types.SimpleNamespace(result=lambda unused: function(*args))
                return job

        settings = mock.Mock(cache=folder.name, navigation='navgraphs', foliage='foliage')
        settings.version.return_value = '0' * 16
        os.makedirs(os.path.join(folder.name, 'f' * 16))
        self.workshop = rust_battle.Workshop(settings, Now())
        for name in ('build_map', 'build_template', 'build_vehicle'):
            patch = mock.patch.object(rust_battle, name, side_effect=getattr(self, name))
            patch.start()
            self.addCleanup(patch.stop)

    def build_map(self, settings, map_name, folder):
        self.calls.append(map_name)
        os.makedirs(folder, exist_ok=True)

    def build_template(self, settings, folder):
        self.calls.append('template')
        os.makedirs(folder, exist_ok=True)

    def build_vehicle(self, settings, value, template, folder):
        self.calls.append(value['vehicle'])
        if value['vehicle'] == 'usa:broken':
            raise ValueError('no armour')
        os.makedirs(folder)
        for name in ('tank-profile', 'target'):
            Path(folder, name + '.json').write_text(json.dumps(dict(map_identity='old', name=name)))

    def prepare(self, *vehicles):
        places = [dict(team=1 + index % 2, player=not index, name='N%d' % index,
                       selection=selection(name), **({'rating': .5} if index else {}))
                  for index, name in enumerate(vehicles)]
        return self.workshop.prepare('01_karelia', places, os.path.join(self.folder, 'battle'),
                                     lambda *unused: None)

    def test_files_are_built_once_and_name_the_battles_map(self):
        self.assertFalse(os.path.exists(os.path.join(self.folder, 'f' * 16)))
        files = self.prepare('ussr:A', 'ussr:B', 'ussr:A')
        self.assertEqual(sorted(self.calls),
                         ['01_karelia', 'template', 'ussr:A', 'ussr:B'])
        manifest = json.loads(Path(files['battle']).read_text())
        self.assertEqual([row.get('rating') for row in manifest['vehicles']], [None, .5, .5])
        self.assertEqual([row['player'] for row in manifest['vehicles']], [True, False, False])
        profile = Path(files['battle']).parent / manifest['vehicles'][0]['profile']
        self.assertEqual(json.loads(profile.read_text())['map_identity']['map'], '01_karelia')
        self.prepare('ussr:B', 'ussr:A')
        self.assertEqual(len(self.calls), 4)

    def test_a_crew_changes_an_unusable_vehicle_but_a_player_cannot(self):
        files = self.prepare('ussr:A', 'usa:broken', 'ussr:B')
        names = [row['target'] for row in json.loads(Path(files['battle']).read_text())['vehicles']]
        self.assertEqual(names[1], names[2])
        with self.assertRaisesRegex(ValueError, 'usa:broken'):
            self.prepare('usa:broken', 'ussr:A')


class ProcessTests(unittest.TestCase):
    def test_statistics_of_a_battle_outlive_its_last_player(self):
        connection = mock.Mock(closed=False, welcome={})
        connection.request.side_effect = range(1, 9)
        owned = mock.Mock()
        owned.poll.return_value = None
        clock = mock.Mock(side_effect=[0., 1., 2., 3.])
        process = rust_battle.Process(['server'], 1, popen=lambda *a, **k: owned,
                                      connect=lambda *a, **k: connection, clock=clock)
        for index, started in enumerate((None, False, True, False)):
            connection.poll.return_value = [] if started is None else [
                dict(type='reply', request_id=index, battle=dict(started=started))]
            process.poll()
        self.assertEqual(process.told['request_id'], 2)
        owned.poll.return_value = 1
        with self.assertRaisesRegex(RuntimeError, 'exited'):
            process.poll()

    def test_settings_name_the_missing_file(self):
        names = [field.name for field in rust_battle.fields(rust_battle.Settings)]
        raw = json.dumps(dict.fromkeys(names, 'nowhere'))
        settings = rust_battle.Settings.from_environment({rust_battle.SETTINGS_ENV: raw})
        with self.assertRaisesRegex(ValueError, 'nowhere'):
            settings.check()
        self.assertIsNone(rust_battle.Settings.from_environment({}))
        with self.assertRaises(ValueError):
            rust_battle.Settings.from_environment({rust_battle.SETTINGS_ENV: '{}'})


if __name__ == '__main__':
    unittest.main()
