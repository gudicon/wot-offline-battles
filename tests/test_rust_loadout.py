"""Devices and crew change the Rust reload through the client's own factors."""
from pathlib import Path
import sys
from types import SimpleNamespace as Object
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'src/res/scripts/client'))
from gui.mods.offline_lan_0922 import loadout, rust_loadout
from gui.mods.offline_lan_0922.rust_loadout import reload_loadout


def device(name, tag, compact, **misc):
    return Object(name=name, tags=frozenset((tag,)), compactDescr=compact, misc=misc)


DEVICES = {1: device('mediumCaliberTankRammer', 'rammer', 11, gunReloadTimeFactor=.9),
           2: device('improvedVentilation_class2', 'ventilation', 12, crewLevelIncrease=5.),
           3: device('coatedOptics', 'opticDevice', 13),
           4: device('largeCaliberTankRammer', 'rammer', 14)}


class Descriptor:
    def __init__(self):
        self.type = Object(id=(0, 4), crewRoles=(
            ('commander',), ('gunner',), ('driver',), ('radioman', 'loader'), ('loader',)))
        self.miscAttrs, self.optionalDevices = {}, [None, None, None]

    def mayInstallOptionalDevice(self, compact, slot):
        return (compact != 14, 'not for current vehicle')

    def installOptionalDevice(self, compact, slot):
        self.optionalDevices[slot] = mounted = [
            value for value in DEVICES.values() if value.compactDescr == compact][0]
        self.miscAttrs.update(mounted.misc)


class Tankmen:
    MAX_SKILL_LEVEL = 100

    def __init__(self):
        self.made = []

    def generateCompactDescr(self, *args):
        self.made.append(args)
        return args

    def stripNonBattle(self, compact):
        return compact

    def getSkillsConfig(self):
        return Object(getSkill=lambda name: dict(
            loader_intuition=Object(chance=.17),
            loader_desperado=Object(vehicleHealthFraction=.1, gunReloadTimeFactor=.909))[name])


def member(*skills, **changes):
    return dict(dict(level=100, skills=list(skills)), **changes)


class LoadoutTests(unittest.TestCase):
    def setUp(self):
        self.tankmen, self.crews = Tankmen(), []
        self.vehicles = Object(g_cache=Object(optionalDevices=lambda: DEVICES))
        patches = [mock.patch.object(rust_loadout, 'selected_descriptor',
                                     lambda vehicles, selection: Descriptor()),
                   mock.patch.object(loadout, 'attribute_factors', self.factors)]
        for patch in patches:
            patch.start()
            self.addCleanup(patch.stop)

    def factors(self, descriptor, crew=None):
        """VehicleDescrCrew's loader law for a uniform crew."""
        self.crews.append(crew)
        level = 100. + descriptor.miscAttrs.get('crewLevelIncrease', 0.)
        if crew is not None and all('brotherhood' in man.strCD[4] for man in crew):
            level += 5.
        return {'gun/reloadTime': 1. / (.57 + .0043 * level * 1.1)}

    def load(self, devices=(), crew=None):
        value = dict(devices=list(devices), crew=crew or [member() for _ in range(5)])
        return reload_loadout(self.vehicles, self.tankmen, {}, value)

    def test_without_a_loadout_both_tanks_have_the_default_full_crew(self):
        value = reload_loadout(self.vehicles, self.tankmen, {})
        self.assertAlmostEqual(value['factor'], 1. / 1.043)
        self.assertEqual(value['crew_factor'], value['factor'])
        self.assertEqual((value['perks'], self.crews), ({}, [None]))

    def test_devices_and_brotherhood_shorten_only_the_own_reload(self):
        value = self.load(('mediumCaliberTankRammer', 'improvedVentilation_class2'),
                          [member('brotherhood') for _ in range(5)])
        self.assertAlmostEqual(value['factor'], .9 / (.57 + .0043 * 110. * 1.1))
        self.assertAlmostEqual(value['crew_factor'], 1. / 1.043)
        self.assertEqual(self.tankmen.made[3], (
            (0, False, False, 0, 0, 0), 4, 'radioman', 100, ['brotherhood'], 100))

    def test_perks_name_the_loaders_who_carry_them_with_client_numbers(self):
        crew = [member(), member(), member(), member('loader_intuition'),
                member('loader_intuition', 'loader_desperado')]
        self.assertEqual(self.load(crew=crew)['perks'], dict(
            intuition=dict(carriers=['radioman1Health', 'loader1Health'], chance=.17),
            desperado=dict(carriers=['loader1Health'], health_share=.1, reload_factor=.909)))

    def test_what_has_no_effect_or_does_not_fit_is_refused(self):
        crew = [member() for _ in range(5)]
        for devices, members in (
                (('coatedOptics',), crew), (('unknown',), crew),
                (('largeCaliberTankRammer',), crew), ((), crew[:4]),
                ((), [member('loader_intuition')] + crew[1:]),
                ((), crew[:4] + [member('loader_pedant')]),
                ((), crew[:4] + [member('brotherhood', level=90)])):
            with self.subTest(devices=devices, members=members), self.assertRaises(ValueError):
                self.load(devices, members)
        with mock.patch.object(loadout, 'attribute_factors', lambda *args: None):
            with self.assertRaises(ValueError):
                self.load()


if __name__ == '__main__':
    unittest.main()
