"""Server destructions replayed through the working native controller adapter."""
from pathlib import Path
import sys
import types
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'src/res/scripts/client'))
from gui.mods import offline_lan_0922
from gui.mods.offline_lan_0922.rust_scenery import DestructibleScenery


def item(kind, index, **changes):
    result = dict(kind=kind, chunk_id=7, item_index=index, material_kind=None,
                  position=[1., 2., 3.], fall_yaw=.5, speed=4., shot=False)
    result.update(changes)
    return result


class SceneryTests(unittest.TestCase):
    def setUp(self):
        self.calls, self.refused, self.tree_state = [], set(), 'presented'
        authority = types.SimpleNamespace(
            ensure_tree_presentation=lambda *unused: self.tree_state,
            is_destroyed=lambda *unused: False)
        for name in ('destroy_validated_tree', 'destroy_column', 'destroy_fragile',
                     'destroy_module'):
            setattr(authority, name, self.order(name))
        compat = types.SimpleNamespace(
            install=lambda *modules: self.calls.append(('install',) + modules))
        sensor = types.SimpleNamespace(
            set_catalog=lambda value: self.calls.append(('catalog', value)),
            reset=lambda space=None: self.calls.append(('reset', space)))
        self.catalogs = {'06_ensk': 'catalog of 06_ensk'}
        prebaked = types.SimpleNamespace(load_catalog=lambda name: self.catalogs.get(name))
        for name, module in (('destructibles_authority', authority),
                             ('destructibles_sensor', sensor),
                             ('prebaked_destructibles', prebaked),
                             ('destructibles_compat', compat)):
            for patch in (mock.patch.object(offline_lan_0922, name, module, create=True),
                          mock.patch.dict(sys.modules, {offline_lan_0922.__name__ + '.' + name: module})):
                patch.start()
                self.addCleanup(patch.stop)
        self.authority = authority
        runtime = types.SimpleNamespace(
            area_destructibles='area', destructibles_cache='cache',
            math=types.SimpleNamespace(Vector3=lambda *values: values))
        self.scenery = DestructibleScenery(runtime, '06_ensk')
        self.scenery.start()
        self.scenery.bind(types.SimpleNamespace(spaceID=5))
        self.runtime = runtime

    def order(self, name):
        def call(space, chunk, index, *rest):
            self.calls.append((name, space, chunk, index) + rest)
            if index in self.refused:
                return False
            return True
        return call

    def test_guards_precede_ordered_native_orders_of_every_kind(self):
        # The tree guard needs the catalog before any chunk or order arrives.
        self.assertEqual(self.calls, [
            ('install', 'area', 'cache'), ('catalog', 'catalog of 06_ensk'), ('reset', 5)])
        self.calls[:] = []
        self.scenery.broken([item('fragile', 1, shot=True), item('tree', 2)])
        self.scenery.broken([item('falling', 3), item('module', 4, material_kind=73)])
        self.scenery.poll()
        self.scenery.poll()
        point = (1., 2., 3.)
        self.assertEqual(self.calls, [
            ('destroy_fragile', 5, 7, 1, point, True),
            ('destroy_validated_tree', 5, 7, 2, .5, 4., point),
            ('destroy_column', 5, 7, 3, .5, 4., point),
            ('destroy_module', 5, 7, 4, 73, point, False)])
        self.assertEqual(self.scenery.failures, 0)
        self.calls[:] = []
        self.scenery.stop()
        self.scenery.stop()
        self.assertEqual(self.calls, [('reset', None), ('catalog', None)])

    def test_a_missing_catalog_and_a_standing_tree_are_reported(self):
        with self.assertRaisesRegex(ValueError, 'lacks this map'):
            DestructibleScenery(self.runtime, '00_unknown').start()
        self.tree_state = 'pending'
        self.scenery.broken([item('tree', 2)])
        with mock.patch('builtins.print') as report:
            self.scenery.poll()
        self.assertIn('animation did not start', report.call_args[0][0])

    def test_one_refused_object_never_stops_the_others(self):
        self.refused = {1}
        self.scenery.broken([item('fragile', 1), item('fragile', 2)])
        with mock.patch('builtins.print') as report:
            self.scenery.poll()
        self.assertEqual(self.scenery.failures, 1)
        self.assertIn('7/1', report.call_args[0][0])
        self.assertEqual(self.calls[-1][3], 2)
        self.authority.is_destroyed = lambda *unused: True  # Already gone here.
        self.scenery.broken([item('fragile', 1)])
        self.scenery.poll()
        self.assertEqual(self.scenery.failures, 1)


if __name__ == '__main__':
    unittest.main()
