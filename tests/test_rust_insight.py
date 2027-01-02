"""Sixth Sense and Expert of the own Rust tank's commander."""
from pathlib import Path
import sys
from types import SimpleNamespace as Object
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'src/res/scripts/client'))
from gui.mods.offline_lan_0922.rust_insight import OwnInsight

PERKS = dict(sixth_sense=dict(carriers=['commanderHealth'], delay=3.),
             expert=dict(carriers=['commanderHealth'], delay=4.))


class InsightTests(unittest.TestCase):
    def setUp(self):
        self.callbacks, self.told, self.devices = {}, [], []
        world = Object(callback=self.schedule, cancelCallback=self.callbacks.pop)
        shared = Object(
            vehicleState=Object(notifyStateChanged=lambda *args: self.told.append(args)),
            feedback=Object(hideVehicleDamagedDevices=lambda key: self.devices.append(key)))
        self.avatar = Object(
            guiSessionProvider=Object(shared=shared), updateVehicleMiscStatus=mock.Mock(),
            showOtherVehicleDamagedDevices=lambda *args: self.devices.append(args))
        runtime = Object(bigworld=world, vehicle_view_state=Object(OBSERVED_BY_ENEMY='seen'),
                         constants=Object(VEHICLE_MISC_STATUS=Object(
                             OTHER_VEHICLE_DAMAGED_DEVICES_VISIBLE=9)))
        extras = [Object(name=name) for name in ('none', 'engineHealth', 'gunHealth', 'fire')]
        descriptor = Object(extras=extras, extrasDict=dict((item.name, item) for item in extras))
        self.enemy = Object(
            engine_id=52, ally=False, vehicle=Object(typeDescriptor=descriptor),
            state=dict(health=80, critical=dict(
                critical=['gunHealth'], destroyed=['engineHealth'], burning=True)))
        self.friend = Object(engine_id=53, ally=True)
        self.entity = Object(id=7)
        self.make = lambda perks: OwnInsight(
            runtime, self.avatar, perks, Object(vehicles={2: self.enemy, 3: self.friend}))
        self.insight = self.make(PERKS)

    def schedule(self, delay, action):
        self.assertEqual(delay, 3.)
        key = len(self.callbacks) + 1
        self.callbacks[key] = action
        return key

    def update(self, now, observed=False, alive=True, out=()):
        self.insight.update(self.entity, observed, alive, out, now)

    def fire(self):
        for key in list(self.callbacks):
            self.callbacks.pop(key)()

    def test_the_lamp_lights_once_per_sighting_three_seconds_later(self):
        self.update(1.)
        self.assertFalse(self.callbacks)
        self.update(2., True)
        self.update(3., True)
        self.assertEqual(len(self.callbacks), 1)
        self.fire()
        self.assertEqual(self.told, [('seen', True)])
        self.update(12.9, True)
        self.assertFalse(self.callbacks)
        self.update(30., True)
        self.assertEqual(len(self.callbacks), 1)

    def test_no_lamp_without_a_conscious_commander_or_after_the_end(self):
        self.update(1., True, out=('commanderHealth',))
        self.assertFalse(self.callbacks)
        self.update(20., True)
        self.update(21., True, alive=False)
        self.fire()
        self.update(40., True)
        self.insight.close()
        self.assertEqual((self.callbacks, self.told), ({}, []))
        self.insight = self.make({})
        self.update(50., True)
        self.assertEqual((self.callbacks, self.avatar.updateVehicleMiscStatus.call_count), ({}, 1))

    def test_an_expert_reads_the_enemy_under_the_sight_after_four_seconds(self):
        self.update(1.)
        self.update(2.)
        self.avatar.updateVehicleMiscStatus.assert_called_once_with(7, 9, 1, (0.,))
        self.assertFalse(self.insight.monitor(53))
        self.assertTrue(self.insight.monitor(52))
        self.update(5.9)
        self.assertEqual(self.devices, [])
        self.update(6.)
        self.update(7.)
        self.assertEqual(self.devices, [(52, (2, 3), (1,))])
        self.enemy.state['critical']['burning'] = False
        self.update(8.)
        self.assertEqual(self.devices[1:], [(52, (2,), (1,))])
        self.insight.monitor(0)
        self.assertEqual(self.devices[2:], [52])
        self.update(20.)
        self.assertEqual(len(self.devices), 3)

    def test_a_lost_commander_or_target_hides_the_list(self):
        for change in (lambda: self.update(9., out=('commanderHealth',)),
                       lambda: self.enemy.state.update(health=0)):
            self.devices[:] = []
            self.update(1.)
            self.assertTrue(self.insight.monitor(52))
            change()
            self.update(10.)
            self.assertEqual(self.devices, [52])


if __name__ == '__main__':
    unittest.main()
