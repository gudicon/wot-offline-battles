"""The hull behind the sight: client limits, the wanted shot and siege mode."""
import math
from types import SimpleNamespace as Object
import unittest

from test_rust_gun import GunTests
from test_rust_tank import BATTLE, vehicle
from gui.mods.offline_lan_0922.rust_gun import gunnery_definition
from gui.mods.offline_lan_0922.rust_siege import (
    SiegePresenter, SightFollower, checked_siege, siege_definition, yaw_limits)


def gun(low, high, reload_time, dispersion=.004):
    return Object(
        turretYawLimits=(-.05, .05), staticPitch=None, reloadTime=reload_time,
        rotationSpeed=.5, aimingTime=3., shotDispersionAngle=dispersion, burst=(1, 0.),
        shotDispersionFactors=dict(afterShot=3., afterShotInBurst=3., turretRotation=.1),
        pitchLimits=dict(absolute=(low, high), minPitch=((0., low), (6.28, low)),
                         maxPitch=((0., high), (6.28, high))))


def udes():
    """The numbers of UDES 03, as the exact client returned them."""
    travel = Object(gun=gun(-.349, 0., 7.1), physics=dict(speedLimits=(19.4446, 13.889)))
    siege = Object(gun=gun(-.349, 0., 6.4, .0025), physics=dict(speedLimits=(1.3889, 1.3889)))
    return Object(
        hasSiegeMode=True, defaultVehicleDescr=travel, siegeVehicleDescr=siege, gun=travel.gun,
        turret=Object(rotationSpeed=.7),
        chassis=Object(shotDispersionFactors=(.1, .1)),
        type=Object(
            siegeModeParams=dict(switchOnTime=2., switchOffTime=1.3, engineDamageCoeff=2.),
            hullAimingParams=dict(pitch=dict(
                wheelsCorrectionAngles=dict(pitchMin=0., pitchMax=.244)))))


class SiegeTests(unittest.TestCase):
    def test_the_siege_descriptor_is_named_as_shares_of_the_travel_one(self):
        value = siege_definition(udes())
        self.assertEqual((value['switch_on_us'], value['switch_off_us']), (2000000, 1300000))
        self.assertAlmostEqual(value['speed'][0], 1.3889 / 19.4446)
        self.assertAlmostEqual(value['reload'], 6.4 / 7.1)
        self.assertEqual((value['gun_pitch'], value['lean']), ([-.349, 0.], [0., .244]))
        self.assertIsNone(siege_definition(Object(hasSiegeMode=False)))
        self.assertEqual(yaw_limits(udes()), [-.05, .05])

    def test_a_crew_lays_its_gun_by_both_descriptors(self):
        crew = dict(turret_speed=1., gun_speed=1., dispersion=.5, aiming_time=1.)
        value = gunnery_definition(udes(), crew)
        self.assertEqual(value['dispersion_angle'], .002)
        self.assertEqual(value['siege']['dispersion_angle'], .00125)
        self.assertEqual(value['siege']['maximum_pitch'], [[0., 0.], [6.28, 0.]])

    def test_each_change_of_the_mode_is_published_once(self):
        calls = []
        shown = SiegePresenter(Object(
            update_vehicle_siege_state=lambda *value: calls.append(value)))
        states = [None, [0, 0], [1, 2000000], [1, 900000], [2, 0], [2, 0], [3, 1300000], [0, 0]]
        self.assertEqual([shown.show(5, state) for state in states],
                         [False, False, True, False, True, False, True, True])
        self.assertEqual(calls, [(5, 1, 2.), (5, 2, 0.), (5, 3, 1.3), (5, 0, 0.)])
        for bad in ([1, 0], [2, 5], [4, 0], [0], 3):
            with self.assertRaises(ValueError):
                checked_siege(bad)

    def follower(self, angles):
        runtime = Object(
            math=Object(Matrix=lambda value: value, Vector3=lambda *value: value),
            get_shot_angles=lambda *arguments: angles)
        avatar = Object(gunRotator=Object(turretYaw=0., gunPitch=0.),
                        inputHandler=Object(getAutorotation=lambda: True))
        return SightFollower(runtime, avatar)

    def test_the_wanted_shot_is_turned_out_of_the_hull(self):
        sight, entity = self.follower((.3, -.1)), Object(typeDescriptor=udes())
        self.assertIsNone(sight.laying(entity, 'matrix', (0., 0., 0.)))
        sight.track((1., 2., 3.))
        value = sight.laying(entity, 'matrix', (0., 0., 1.))
        self.assertIs(value['turns'], True)
        for got, wanted in zip(value['direction'], (
                math.sin(1.3) * math.cos(.1), math.sin(.1), math.cos(1.3) * math.cos(.1))):
            self.assertAlmostEqual(got, wanted)
        # A nose which is lowered by the same angle points the raised gun level.
        sight = self.follower((0., -.2))
        sight.track((1., 2., 3.))
        sight.blocked = True
        value = sight.laying(entity, 'matrix', (0., .2, 0.))
        self.assertIs(value['turns'], False)
        self.assertAlmostEqual(value['direction'][1], 0.)
        entity.typeDescriptor = Object(gun=Object(turretYawLimits=None), hasSiegeMode=False)
        self.assertIsNone(sight.laying(entity, 'matrix', (0., 0., 0.)))


class OwnSiegeTests(GunTests):
    """The same on the own Vehicle; the inherited tests run elsewhere."""
    def test_the_key_asks_the_server_and_its_answer_changes_the_gun(self):
        entity = self.armed()
        self.presenter.siege_setting = 77
        calls = []
        self.binding.update_vehicle_siege_state = lambda *value: calls.append(value)
        self.presenter.change_vehicle_setting(91, 77, 1)
        self.session.poll(21.)
        self.assertIs(self.requests('tank_siege')[-1][1]['enabled'], True)
        self.answer('tank_siege', ok=False, code='siege_mode_is_switching')
        for time_us, siege in ((2, [1, 2000000]), (3, [2, 0])):
            self.connection.messages.append(dict(
                type='snapshot', battle=BATTLE, vehicles=[],
                vehicle=dict(vehicle(time_us=time_us), siege=siege)))
            entity.typeDescriptor.gun.aimingTime = float(time_us)
            self.session.poll(22. + time_us)
        self.assertEqual(calls, [(91, 1, 2.), (91, 2, 0.)])
        published = [values for name, *rest in self.log if name == 'targeting' for values in rest]
        self.assertEqual(published[-1][8], 3.)


def load_tests(loader, unused_tests, unused_pattern):
    suite = loader.loadTestsFromTestCase(SiegeTests)
    suite.addTest(OwnSiegeTests('test_the_key_asks_the_server_and_its_answer_changes_the_gun'))
    return suite


if __name__ == '__main__':
    unittest.main()
