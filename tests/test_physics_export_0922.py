import math
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from bake_physics_0922 import default_dictionary


def row(op, value=None, arg=None):
    return dict(opname=op, value=value, argument=arg)


class PhysicsInitializerTests(unittest.TestCase):
    def evaluate(self, rows, globals_=None):
        with patch('bake_physics_0922._instructions', return_value=rows):
            return default_dictionary(None, globals_ or {})

    def test_only_literal_maps_tuples_and_reviewed_trig_calls_are_evaluated(self):
        trig = lambda angle: math.cos(math.radians(angle))
        rows = [row('BUILD_MAP', arg=43), row('LOAD_NAME', '_cosDeg'),
                row('LOAD_CONST', 60.0), row('CALL_FUNCTION', arg=1),
                row('LOAD_CONST', 'grip'), row('STORE_MAP'),
                row('LOAD_CONST', 1), row('LOAD_CONST', 2), row('BUILD_TUPLE', arg=2),
                row('LOAD_CONST', 'bounds'), row('STORE_MAP'),
                row('STORE_NAME', 'g_defaultTankXPhysicsCfg')]
        result = self.evaluate(rows, {'_cosDeg': trig, '_sinDeg': math.sin})
        self.assertEqual(result, {'grip': trig(60.0), 'bounds': (1, 2)})

    def test_an_unreviewed_function_is_rejected_before_it_can_run(self):
        calls = []
        def unexpected(unused):
            calls.append(True)
        rows = [row('BUILD_MAP', arg=43), row('LOAD_NAME', 'unexpected'),
                row('LOAD_CONST', 1), row('CALL_FUNCTION', arg=1),
                row('STORE_NAME', 'g_defaultTankXPhysicsCfg')]
        with self.assertRaises(ValueError):
            self.evaluate(rows, {'unexpected': unexpected, '_cosDeg': math.cos, '_sinDeg': math.sin})
        self.assertEqual(calls, [])
        rows[1] = row('IMPORT_NAME', 'os')
        with self.assertRaises(ValueError):
            self.evaluate(rows)

    def test_duplicate_dictionary_keys_and_changed_initializers_fail_closed(self):
        rows = [row('BUILD_MAP', arg=43)]
        rows += [row('LOAD_CONST', 1), row('LOAD_CONST', 'x'), row('STORE_MAP')] * 2
        rows += [row('STORE_NAME', 'g_defaultTankXPhysicsCfg')]
        with self.assertRaises(ValueError):
            self.evaluate(rows)
        rows[0]['argument'] = 42
        with self.assertRaises(ValueError):
            self.evaluate(rows)


if __name__ == '__main__':
    unittest.main()
