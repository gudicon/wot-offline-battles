"""The development starter builds the profile which the client's garage asks for."""
import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
import garage_tank_profile_0922 as garage
import run_rust_development_0922 as starter_tool

SELECTION = dict(vehicle='ussr:R11_MS-1', chassis='chassis', engine='engine', fuel_tank='fuel',
                 radio='radio', turrets=[dict(turret='turret', gun='gun')])


class Process:
    """A starter which asks for a profile and ends after it has the answer."""
    pid = 1

    def __init__(self, log, name, exchange=None):
        self.log, self.name, self.exchange = log, name, exchange
        self.code = None
        log.append(name)
        if exchange is not None:
            (exchange / 'garage-selection.json').write_text(json.dumps(SELECTION))

    def poll(self):
        return self.code

    def wait(self, timeout=None):
        if self.exchange is not None:
            self.log.append(json.loads((self.exchange / 'garage-profile.json').read_text()))
        self.code = 0
        return 0

    def terminate(self):
        self.log.append('stop ' + self.name)


class GarageProfileTests(unittest.TestCase):
    def run_tool(self, build):
        log = []

        def prepare(args, exchange):
            self.exchange = exchange
            return Path('game'), {}, ['client'], {}

        def popen(command, **unused):
            if command == ['client']:
                return Process(log, 'client', self.exchange)
            log.append(command)
            return Process(log, 'server')

        with tempfile.TemporaryDirectory() as root, \
                mock.patch.object(starter_tool, 'ROOT', Path(root)), \
                mock.patch.object(starter_tool, 'prepare', prepare), \
                mock.patch.object(starter_tool, 'answer_garage', build), \
                mock.patch.object(starter_tool, 'server_command', lambda args: ['serve']), \
                mock.patch.object(starter_tool, 'await_server') as ready, \
                mock.patch.object(starter_tool.subprocess, 'Popen', popen), \
                contextlib.redirect_stderr(io.StringIO()) as errors:
            code = starter_tool.main(['--game-root', 'game', '--server', 's', '--collision', 'c',
                                      '--environment', 'e', '--runtime', 'r',
                                      '--garage-vehicle', 'ussr:R11_MS-1'])
        self.assertEqual(code, 0)
        self.assertFalse(self.exchange.exists())
        return log, ready, errors.getvalue()

    def test_the_server_starts_between_the_request_and_the_answer(self):
        scenario = dict(selection=SELECTION)
        log, ready, unused = self.run_tool(lambda *args: scenario)
        self.assertEqual(log, ['client', ['serve'], 'server', dict(selection=SELECTION),
                               'stop server'])
        self.assertIs(ready.call_args[0][1], scenario)

    def test_a_refused_profile_answers_the_client_and_starts_no_server(self):
        def refuse(*unused):
            raise ValueError('two turrets')
        log, ready, errors = self.run_tool(refuse)
        self.assertEqual(log, ['client', dict(error='two turrets')])
        self.assertIn('two turrets', errors)
        ready.assert_not_called()

    def test_the_generator_gets_this_vehicles_own_exports(self):
        calls = []

        def generate(command, **unused):
            calls.append([Path(part).name for part in command])
            return mock.Mock(returncode=0)
        with tempfile.TemporaryDirectory() as directory, \
                mock.patch.object(garage, 'Resources'), mock.patch.object(garage, 'zipfile'), \
                mock.patch.object(garage, 'descriptor_geometry', return_value=dict(a=1)) as geometry, \
                mock.patch.object(garage, 'export_hull_aiming', return_value=dict(b=2)), \
                mock.patch.object(garage.subprocess, 'run', generate):
            build = lambda: garage.build_profile(
                'game', 'exports', 'runtime.json', 'map.json', 'generator', SELECTION, directory)
            self.assertEqual(build().name, 'tank-profile.json')
            self.assertEqual(geometry.call_args[0][2:], ('ussr:R11_MS-1', 'chassis', 'turret'))
            self.assertEqual(json.loads(Path(directory, 'tank-descriptor-geometry.json').read_text()),
                             dict(a=1))
            self.assertEqual(calls, [['generator', 'exports', 'runtime.json', 'tank-profile.json',
                                      'tank-selection.json', 'tank', 'map.json']])
            failed = mock.Mock(returncode=1, stderr=b'no ground')
            with mock.patch.object(garage.subprocess, 'run', return_value=failed), \
                    self.assertRaisesRegex(ValueError, 'no ground'):
                build()
            two = dict(SELECTION, turrets=SELECTION['turrets'] * 2)
            with self.assertRaisesRegex(ValueError, 'one turret'):
                garage.build_profile('game', 'e', 'r', 'm', 'g', two, directory)

    def test_a_target_keeps_its_place_and_orders(self):
        template = dict(format='wot-development-target-v1', pose=dict(yaw=1), orders=dict(lane=[]),
                        selection='old', armor='old')
        with tempfile.TemporaryDirectory() as directory, \
                mock.patch.multiple(garage, Resources=mock.DEFAULT, zipfile=mock.DEFAULT,
                                    read_packed_xml=mock.DEFAULT, material_kind_ids=mock.DEFAULT,
                                    section=mock.DEFAULT, number=mock.DEFAULT), \
                mock.patch.object(garage, 'export_armor', return_value='new') as armor:
            path = Path(directory, 'template.json')
            path.write_text(json.dumps(template))
            result = json.loads(garage.retarget('game', path, SELECTION, directory).read_text())
        self.assertEqual(result, dict(template, selection=SELECTION, armor='new'))
        self.assertEqual(armor.call_args[0][4:11], (
            'ussr:R11_MS-1', 'chassis', 'turret', 'gun', 'engine', 'fuel', 'radio'))


if __name__ == '__main__':
    unittest.main()
