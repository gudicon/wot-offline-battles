import json
import unittest
from unittest import mock

import core


class RustDevelopmentLauncherTests(unittest.TestCase):
    def test_explicit_helper_selects_single_visible_rust_entry_and_detaches_environment(self):
        inherited = {core.CLIENT_MODE_ENV_0922: 'simulation_worker',
                     core.HIDDEN_DESKTOP_ENV_0922: '1',
                     core.ALLOW_MULTIPLE_CLIENTS_ENV_0922: '1'}
        scenario = dict(map_identity={'map': '01_karelia'}, selection={'vehicle': 'MS-1'})
        with mock.patch.object(core, 'bundled_payload_identity', return_value=None):
            result = core.rust_development_environment(scenario, port=28793, environment=inherited)
        self.assertEqual(result[core.CLIENT_MODE_ENV_0922], 'rust_development')
        self.assertEqual(json.loads(result[core.RUST_SCENARIO_ENV_0922]), scenario)
        self.assertEqual(result[core.CLIENT_SERVER_PORT_ENV_0922], '28793')
        self.assertNotIn(core.HIDDEN_DESKTOP_ENV_0922, result)
        self.assertNotIn(core.ALLOW_MULTIPLE_CLIENTS_ENV_0922, result)
        self.assertEqual(inherited[core.CLIENT_MODE_ENV_0922], 'simulation_worker')
        self.assertEqual(core.rust_development_command('game')[-1], '--rust-development')

    def test_ordinary_visible_launch_clears_inherited_rust_selection(self):
        with mock.patch.object(core, 'bundled_payload_identity', return_value=None):
            result = core.visible_client_environment(
                core.PORT_0_9_22, environment={core.RUST_SCENARIO_ENV_0922: 'stale',
                                             core.CLIENT_MODE_ENV_0922: 'rust_development'})
        self.assertEqual(result[core.CLIENT_MODE_ENV_0922], 'player')
        self.assertNotIn(core.RUST_SCENARIO_ENV_0922, result)
