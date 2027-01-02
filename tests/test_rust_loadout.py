"""Devices and crew change the Rust tank through the client's own factors."""
from pathlib import Path
import sys
from types import SimpleNamespace as Object
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'src/res/scripts/client'))
from gui.mods.offline_lan_0922 import loadout, rust_equipment, rust_garage, rust_loadout
from gui.mods.offline_lan_0922.rust_loadout import mounted_loadout


def device(name, tag, compact, **misc):
    return Object(name=name, tags=frozenset((tag,)), compactDescr=compact, misc=misc)


DEVICES = {1: device('mediumCaliberTankRammer', 'rammer', 11, gunReloadTimeFactor=.9),
           2: device('improvedVentilation_class2', 'ventilation', 12, crewLevelIncrease=5.),
           3: device('coatedOptics', 'coatedOptics', 13, circularVisionRadiusFactor=1.1),
           4: device('largeCaliberTankRammer', 'rammer', 14),
           5: device('grousers', 'grousers', 15),
           6: device('enhancedAimDrives', 'enhancedAimDrives', 16, gunAimingTimeFactor=.91),
           7: device('stereoscope', None, 17),
           8: device('camouflageNet', None, 18),
           9: device('toolbox', 'toolbox', 19, repairSpeedFactor=1.25),
           10: device('wetCombatPack_class1', None, 20, ammoBayHealthFactor=1.5)}


class EnhancedSuspension(Object):
    pass


DEVICES[11] = EnhancedSuspension(
    name='enhancedTorsions1t', compactDescr=21,
    misc=dict(chassisHealthFactor=1.2, vehicleByChassisDamageFactor=.5))
WEIGHTS = {11: 200., 12: 150., 19: 100.}
for still in (DEVICES[7], DEVICES[8], DEVICES[10], DEVICES[11]):
    still.tags, still.activateWhenStillSec = frozenset(), 3.
DEVICES[7].circularVisionRadiusFactor = 1.25


def consumable(name, key, nation=None, tags=(), **misc):
    return Object(
        name=name, id=(15, key), compactDescr=key, tags=frozenset(tags), **dict(
            misc, checkCompatibilityWithVehicle=lambda descriptor: (nation in (None, 0), None),
            checkCompatibilityWithOther=lambda other: not set(tags) & set(other.tags)))


CONSUMABLES = dict((value.id[1], value) for value in (
    consumable('smallRepairkit', 1, tags=('repairkit',)),
    consumable('smallMedkit', 2, tags=('medkit',)),
    consumable('handExtinguishers', 3, tags=('extinguisher',)),
    consumable('lendLeaseOil', 4, 0, ('fuel',), enginePowerFactor=1.05,
               turretRotationSpeedFactor=1.),
    consumable('gasoline105', 5, 1, ('fuel',), enginePowerFactor=1.1),
    consumable('secondOil', 6, 0, ('fuel',), enginePowerFactor=1.05),
    consumable('removedRpmLimiter', 7, 0, ('trigger',), enginePowerFactor=1.1,
               engineHpLossPerSecond=1.5),
    consumable('ration', 8, 0, ('stimulator',), crewLevelIncrease=10.)))


class Descriptor:
    def __init__(self):
        self.type = Object(id=(0, 4), crewRoles=(
            ('commander',), ('gunner',), ('driver',), ('radioman', 'loader'), ('loader',)),
            invisibilityDeltas=dict(camouflageNetBonus=.1))
        self.miscAttrs = dict(circularVisionRadiusFactor=1.)
        self.physics = dict(weight=8000.)
        self.optionalDevices = [None, None, None]
        self.turret = Object(circularVisionRadius=300.)
        self.gun = Object(invisibilityFactorAtShot=.25)

    def computeBaseInvisibility(self, crew, camouflage):
        paint = .04 if camouflage == 7 else 0.
        return (.2 * crew + paint, .3 * crew + paint)

    def mayInstallOptionalDevice(self, compact, slot):
        return (compact != 14, 'not for current vehicle')

    def installOptionalDevice(self, compact, slot):
        self.optionalDevices[slot] = mounted = [
            value for value in DEVICES.values() if value.compactDescr == compact][0]
        self.miscAttrs.update(mounted.misc)
        self.physics['weight'] += WEIGHTS.get(compact, 0.)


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
            loader_intuition=Object(chance=.17), brotherhood=Object(crewLevelIncrease=5.),
            gunner_smoothTurret=Object(shotDispersionFactorPerLevel=.00075),
            driver_smoothDriving=Object(shotDispersionFactorPerLevel=.0004),
            gunner_gunsmith=Object(shotDispersionFactorPerLevel=.002),
            commander_eagleEye=Object(distanceFactorPerLevelWhenDeviceWorking=.0002,
                                      distanceFactorPerLevelWhenDeviceDestroyed=.002),
            loader_pedant=Object(ammoBayHealthFactor=1.125),
            commander_sixthSense=Object(delay=3.), commander_expert=Object(delay=4.),
            driver_rammingMaster=Object(rammingBonusFactorPerLevel=.0015),
            driver_tidyPerson=Object(fireStartingChanceFactor=.75),
            gunner_sniper=Object(deviceChanceToHitBoost=.03),
            gunner_rancorous=Object(duration=2., sectorHalfAngle=.0873),
            radioman_lastEffort=Object(duration=2),
            loader_desperado=Object(vehicleHealthFraction=.1, gunReloadTimeFactor=.909))[name])


SELECTION = dict(vehicle='ussr:R11_MS-1', engine='GAZ-M1')


def tankman(*skills, **changes):
    return Object(descriptor=Object(**dict(dict(
        roleLevel=100, vehicleTypeID=4, skills=list(skills), lastSkillLevel=100), **changes)))


def garage_item(crew, devices=(), consumables=(), shells=(), vehicle='ussr:R11_MS-1',
                paint=None):
    descriptor = Descriptor()
    descriptor.type.name = vehicle
    for slot, compact in enumerate(devices):
        if compact is not None:
            descriptor.installOptionalDevice(compact, slot)
    return Object(
        getBonusCamo=lambda: paint,
        getOutfit=lambda season: Object(strCompactDescr='outfit %d' % season),
        descriptor=descriptor, crew=list(reversed(list(enumerate(crew)))),
        shells=[Object(intCD=key, count=count) for key, count in shells],
        equipment=Object(regularConsumables=Object(getIntCDs=lambda default: [
            default if key is None else key for key in consumables])))


def member(*skills, **changes):
    return dict(dict(level=100, skills=list(skills)), **changes)


# The client's own seasons by the kind of an arena.
SEASONS = mock.patch.dict(sys.modules, {
    'items': Object(), 'items.components': Object(),
    'items.components.c11n_constants': Object(SeasonType=Object(
        fromArenaKind={0: 1, 1: 2, 2: 4}.__getitem__))})


class LoadoutTests(unittest.TestCase):
    def setUp(self):
        self.tankmen, self.crews = Tankmen(), []
        self.vehicles = Object(g_cache=Object(
            optionalDevices=lambda: DEVICES, equipments=lambda: CONSUMABLES),
            getItemByCompactDescr=lambda key: CONSUMABLES[key])
        patches = [mock.patch.object(rust_loadout, 'selected_descriptor',
                                     lambda vehicles, selection: Descriptor()),
                   mock.patch.object(loadout, 'attribute_factors', self.factors)]
        for patch in patches:
            patch.start()
            self.addCleanup(patch.stop)

    def factors(self, descriptor, crew=None, equipments=(), crew_level=None):
        """VehicleDescrCrew's laws for a crew at 100% and #1513's still devices."""
        self.crews.append(crew)
        self.fed = [value.name for value in equipments]
        # The client's own factor holds food only, never the ventilation.
        food = sum(getattr(value, 'crewLevelIncrease', 0.) for value in equipments)
        added = descriptor.miscAttrs.get('crewLevelIncrease', 0.) + food
        skills = [man.strCD[4] for man in crew] if crew is not None else []
        if skills and all('brotherhood' in names for names in skills):
            added += 5.
        role = .57 + .0043 * (100. + added) * 1.1
        carried = lambda name: any(name in names for names in skills)
        names = [value.name for value in descriptor.optionalDevices if value is not None]
        vision = .57 + .0043 * (100. + added)
        vision *= 1. + (.02 if carried('commander_eagleEye') else 0.)
        vision *= 1. + (.03 if carried('radioman_finder') else 0.)
        if 'stereoscope' in names:
            vision *= 1.25 / descriptor.miscAttrs['circularVisionRadiusFactor']
        hidden = sum('camouflage' in names for names in skills)
        # Averaged over the whole crew; the commander gets no bonus of his own.
        repair = sum((100. + added) * (1. if index == 0 else 1.1) for index, names in
                     enumerate(skills) if 'repair' in names) / 500.
        turning = 1. + (.0005 * (100. + added) if carried('driver_virtuoso') else 0.)
        return {'crewLevelIncrease': food, 'chassis/terrainResistance': [1. / role] * 3, 'vehicle/rotationSpeed': turning,
                'repairSpeed': .57 + .43 * repair,
                'gun/reloadTime': 1. / role, 'gun/aimingTime': 1. / role,
                'turret/rotationSpeed': role, 'gun/rotationSpeed': role,
                'shotDispersion': [1. / role, 0.], 'circularVisionRadius': vision,
                'camouflage': .57 + .43 * hidden / 5., '_aspects': (0, 1),
                'invisibility': {0: [0., 1.],
                                 1: [.1 if 'camouflageNet' in names else 0., 1.]}}

    def load(self, devices=(), crew=None):
        value = dict(devices=list(devices), crew=crew or [member() for _ in range(5)])
        return mounted_loadout(self.vehicles, self.tankmen, {}, value)

    def test_without_a_loadout_the_tank_has_the_default_full_crew(self):
        value = mounted_loadout(self.vehicles, self.tankmen, {})
        for name in ('reload', 'dispersion', 'aiming_time'):
            self.assertAlmostEqual(value['own'][name], 1. / 1.043)
        for name in ('turret_speed', 'gun_speed'):
            self.assertAlmostEqual(value['own'][name], 1.043)
        self.assertEqual(list(value['mobility']), ['resistance'])
        self.assertAlmostEqual(value['mobility']['resistance'], 1. / 1.043)
        self.assertEqual((value['perks'], value['smoothing'], self.crews), ({}, {}, [None]))
        self.assertAlmostEqual(value['spotting']['view_range'], 300.)
        for actual, base in zip(value['spotting']['camouflage'], (.2, .3)):
            self.assertAlmostEqual(actual, base * .57)
        self.assertEqual(sorted(value['spotting']), ['camouflage', 'paint', 'shot_factor', 'view_range'])

    def test_devices_and_brotherhood_change_the_own_tank(self):
        value = self.load(('mediumCaliberTankRammer', 'improvedVentilation_class2',
                           'enhancedAimDrives'), [member('brotherhood') for _ in range(5)])
        role = .57 + .0043 * 110. * 1.1
        self.assertAlmostEqual(value['own']['reload'], .9 / role)
        self.assertAlmostEqual(value['own']['aiming_time'], .91 / role)
        self.assertAlmostEqual(value['own']['dispersion'], 1. / role)
        self.assertAlmostEqual(value['own']['turret_speed'], role)
        self.assertEqual([device.name for device in value['descriptor'].optionalDevices], [
            'mediumCaliberTankRammer', 'improvedVentilation_class2', 'enhancedAimDrives'])
        self.assertEqual(self.tankmen.made[3], (
            (0, False, False, 0, 0, 0), 4, 'radioman', 100, ['brotherhood'], 100))

    def test_consumables_are_what_the_garage_would_mount(self):
        names = lambda value: [item.name for item in value['consumables']]
        default = ['smallRepairkit', 'smallMedkit', 'handExtinguishers']
        self.assertEqual(names(mounted_loadout(self.vehicles, self.tankmen, {})), default)
        self.assertEqual(names(self.load()), default)
        chosen = ['removedRpmLimiter', 'lendLeaseOil']
        value = dict(devices=[], crew=[member() for _ in range(5)], consumables=chosen)
        loaded = mounted_loadout(self.vehicles, self.tankmen, {}, value)
        self.assertEqual(names(loaded), chosen)
        # A limiter in the client's factors would work without being switched on.
        self.assertEqual(self.fed, ['lendLeaseOil'])
        for wrong in ('gasoline105', 'nothing'):
            with self.subTest(wrong=wrong), self.assertRaises(ValueError):
                mounted_loadout(self.vehicles, self.tankmen, {}, dict(value, consumables=[wrong]))
        with self.assertRaises(ValueError):
            mounted_loadout(self.vehicles, self.tankmen, {}, dict(
                value, consumables=['lendLeaseOil', 'secondOil']))

    def test_food_raises_the_own_crew_like_ventilation_and_brotherhood(self):
        crew = [member('brotherhood', 'repair') for _ in range(5)]
        value = dict(devices=['improvedVentilation_class2'], crew=crew, consumables=['ration'])
        fed = mounted_loadout(self.vehicles, self.tankmen, {}, value)
        self.assertEqual((fed['level_increase'], self.fed), (20., ['ration']))
        self.assertAlmostEqual(fed['own']['reload'], 1. / (.57 + .0043 * 120. * 1.1))
        # Each carrier's share is measured with the same food.
        self.assertAlmostEqual(fed['repair']['skill']['commanderHealth'], .43 * 1.2 / 5. / .57)
        self.assertEqual(rust_equipment.kit_definition(
            rust_equipment.project_equipment(fed['consumables'][0]), fed['consumables'][0])['kind'], 'stimulator')
        levels = lambda *names, **changes: mounted_loadout(self.vehicles, self.tankmen, {}, dict(
            dict(devices=[], crew=crew[:4] + [member(*names)]), **changes))['level_increase']
        self.assertEqual((levels(), levels('brotherhood')), (0., 5.))
        self.assertEqual(mounted_loadout(self.vehicles, self.tankmen, {})['level_increase'], 0.)

    def test_the_own_body_carries_its_devices_and_stronger_modules(self):
        bare = mounted_loadout(self.vehicles, self.tankmen, {})['build']
        self.assertEqual(bare, dict(mass_kg=8000., health={}))
        body = self.load(('toolbox', 'improvedVentilation_class2', 'mediumCaliberTankRammer'))
        self.assertEqual(body['build'], dict(mass_kg=8450., health={}))
        body = self.load(('enhancedTorsions1t', 'wetCombatPack_class1'))
        self.assertEqual(body['build'], dict(mass_kg=8000., health=dict(
            leftTrackHealth=1.2, rightTrackHealth=1.2, ammoBayHealth=1.5)))

    def test_a_lining_and_a_large_first_aid_kit_resist_a_stun(self):
        lining = device('antifragmentationLining', 'x', 99, stunResistanceDuration=.1)
        descriptor = Object(miscAttrs=dict(lining.misc))
        self.assertEqual(rust_loadout._stun_resistance(descriptor), [.1, 0.])
        bare = mounted_loadout(self.vehicles, self.tankmen, {})
        self.assertEqual(bare['stun_resistance'], [0., 0.])
        contract = rust_equipment.project_equipment(bare['consumables'][1])
        for values, pair in ((dict(), [0., 0.]), (dict(
                stunResistanceDuration=.05, stunResistanceEffect=.02), [.05, .02])):
            self.assertEqual(rust_equipment.kit_definition(
                contract, Object(**values))['stun_resistance'], pair)

    def test_event_skills_name_their_carriers_and_client_numbers(self):
        bare = self.load()
        self.assertEqual((bare['talents'], bare['warnings']),
                         (dict(spall=1., crew_hit=1.), {}))
        crew = [member('commander_sixthSense', 'commander_expert'),
                member('gunner_sniper', 'gunner_rancorous'),
                member('driver_tidyPerson', 'driver_rammingMaster'),
                member('radioman_lastEffort'), member('loader_pedant')]
        value = self.load(('wetCombatPack_class1',), crew)
        self.assertEqual(value['warnings'], dict(
            sixth_sense=dict(carriers=['commanderHealth'], delay=3.),
            expert=dict(carriers=['commanderHealth'], delay=4.)))
        self.assertAlmostEqual(value['build']['health']['ammoBayHealth'], 1.5 * 1.125)
        talents = value['talents']
        self.assertAlmostEqual(talents.pop('ramming')['driverHealth'], .15)
        self.assertEqual(talents, dict(
            spall=1., crew_hit=1., sniper=dict(carriers=['gunner1Health'], value=.03),
            tidy=dict(carriers=['driverHealth'], value=.75),
            last_effort=dict(carriers=['radioman1Health'], value=2.),
            designation=dict(carriers=['gunner1Health'], seconds=2., half_angle=.0873)))
        crew = [member('commander_eagleEye'), member('gunner_gunsmith'), member(),
                member('radioman_finder'), member()]
        talents = self.load(crew=crew)['talents']
        self.assertAlmostEqual(talents['gunsmith']['gunner1Health'], .8)
        # The working optics' 1.02 already counts in the sight.
        self.assertAlmostEqual(talents['optics']['commanderHealth'] * 1.02, 1.2)
        lining = Object(miscAttrs=dict(
            antifragmentationLiningFactor=1.3, crewChanceToHitFactor=.7))
        with mock.patch.object(rust_loadout, '_carriers', lambda *args: []):
            self.assertEqual(rust_loadout._talents(lining), dict(spall=1.3, crew_hit=.7))

    def test_still_devices_keep_their_own_delayed_values(self):
        value = self.load(('coatedOptics', 'stereoscope', 'camouflageNet'))
        sight = value['spotting']
        self.assertAlmostEqual(sight['view_range'], 330.)
        self.assertAlmostEqual(sight['stereoscope']['value'], 375.)  # Replaces the optics.
        self.assertAlmostEqual(sight['camouflage'][1], .3 * .57)
        self.assertAlmostEqual(sight['net']['value'], .1)
        self.assertEqual([sight[name]['delay_seconds'] for name in ('stereoscope', 'net')], [3., 3.])

    def test_every_carrier_owns_a_share_of_the_spotting_skills(self):
        crew = [member('commander_eagleEye', 'camouflage'), member('camouflage'), member(),
                member('radioman_finder'), member()]
        sight = self.load(crew=crew)['spotting']
        self.assertAlmostEqual(sight['view_range'], 300. * 1.02 * 1.03)
        (eagle, finder), shares = sight['view_skills'], sight['camouflage_skill']
        self.assertEqual((list(eagle), list(finder)), (['commanderHealth'], ['radioman1Health']))
        self.assertAlmostEqual(eagle['commanderHealth'], 1.02)
        self.assertAlmostEqual(finder['radioman1Health'], 1.03)
        self.assertEqual(sorted(shares), ['commanderHealth', 'gunner1Health'])
        self.assertAlmostEqual((1. - sum(shares.values())) * sight['camouflage'][0], .2 * .57)

    def test_bloom_skills_use_client_numbers(self):
        crew = [member(), member('gunner_smoothTurret'), member('driver_smoothDriving'),
                member(), member()]
        smoothing = self.load(crew=crew)['smoothing']
        self.assertEqual([smoothing[name]['carriers'] for name in ('turret', 'movement')],
                         [['gunner1Health'], ['driverHealth']])
        # The working adapter's own two constants.
        self.assertAlmostEqual(smoothing['turret']['factor'], loadout.SNAP_SHOT_TURRET_FACTOR)
        self.assertAlmostEqual(smoothing['movement']['factor'], loadout.SMOOTH_RIDE_MOVE_FACTOR)

    def test_a_driver_changes_resistance_and_traverse_of_the_own_tank(self):
        crew = [member(), member(), member('driver_virtuoso'), member(), member()]
        value = self.load(('improvedVentilation_class2',), crew)
        turning = value['mobility']['turning']
        self.assertAlmostEqual(value['mobility']['resistance'], 1. / (.57 + .0043 * 105. * 1.1))
        self.assertEqual(turning['carriers'], ['driverHealth'])
        self.assertAlmostEqual(turning['factor'], 1.0525)

    def test_every_repairman_owns_a_share_and_a_toolbox_multiplies(self):
        crew = [member('repair'), member('repair'), member(), member(), member('repair')]
        value = self.load(('toolbox',), crew)['repair']
        self.assertEqual((value['device'], sorted(value['skill'])),
                         (1.25, ['commanderHealth', 'gunner1Health', 'loader1Health']))
        self.assertAlmostEqual(value['skill']['commanderHealth'], .43 / 5. / .57)
        self.assertAlmostEqual(value['skill']['loader1Health'], .43 * 1.1 / 5. / .57)
        self.assertEqual(self.load()['repair'], dict(device=1.))
        self.assertEqual(mounted_loadout(self.vehicles, self.tankmen, {})['repair'],
                         dict(device=1.))

    def test_perks_name_the_loaders_who_carry_them_with_client_numbers(self):
        crew = [member(), member(), member(), member('loader_intuition'),
                member('loader_intuition', 'loader_desperado')]
        self.assertEqual(self.load(crew=crew)['perks'], dict(
            intuition=dict(carriers=['radioman1Health', 'loader1Health'], chance=.17),
            desperado=dict(carriers=['loader1Health'], health_share=.1, reload_factor=.909)))

    def test_paint_hides_the_tank_apart_from_its_crew_and_its_net(self):
        with SEASONS:
            value = self.garage(garage_item([tankman()] * 5, (18,), paint=Object(id=7)))
        self.assertEqual((value['outfit'], value['camouflage_id']), ('outfit 2', 7))
        bare = dict(value, camouflage_id=None)
        painted, bare = (mounted_loadout(self.vehicles, self.tankmen, {}, row)['spotting']
                         for row in (value, bare))
        self.assertAlmostEqual(painted['paint'], .04)
        self.assertEqual(dict(painted, paint=0.), bare)

    def garage(self, item, mounted=SELECTION):
        other = garage_item([], vehicle='ussr:R19_IS-3')
        with mock.patch.object(rust_garage, 'descriptor_selection', lambda unused: mounted):
            return rust_garage.garage_loadout(
                [other, item], self.vehicles, SELECTION, Object(vehicleCamouflageKind=1))

    def test_the_garage_vehicle_brings_its_crew_devices_consumables_and_shells(self):
        value = self.garage(garage_item(
            [tankman('commander_sixthSense', 'repair', lastSkillLevel=40), tankman(),
             tankman(vehicleTypeID=9, roleLevel=75), tankman(), tankman('repair')],
            devices=(None, 12, 15), consumables=(8, None, 1), shells=((101, 20), (102, 0))))
        self.assertEqual(value['crew'][0], dict(
            level=100, vehicle=4, skills=['commander_sixthSense', 'repair'], last_level=40))
        self.assertEqual(value['devices'], [None, 'improvedVentilation_class2', 'grousers'])
        self.assertEqual(value['consumables'], ['ration', None, 'smallRepairkit'])
        self.assertEqual(value['ammunition'], {101: 20, 102: 0})
        self.assertEqual(value['ignored'], ['grousers'])
        mounted = mounted_loadout(self.vehicles, self.tankmen, {}, value)
        self.assertEqual([device and device.name for device in mounted['descriptor'].optionalDevices],
                         value['devices'])
        self.assertEqual([item and item.name for item in mounted['consumables']],
                         value['consumables'])
        self.assertEqual((mounted['level_increase'], mounted['ammunition']),
                         (15., {101: 20, 102: 0}))
        # The client gets every crewman as trained, for the vehicle he knows.
        self.assertEqual(self.tankmen.made[0][1:], (
            4, 'commander', 100, ['commander_sixthSense', 'repair'], 40))
        self.assertEqual(self.tankmen.made[2][1:4], (9, 'driver', 75))
        self.assertEqual(sorted(mounted['repair']['skill']), ['commanderHealth', 'loader1Health'])
        # Without repair his other skill is complete.
        self.assertIn(['commander_sixthSense'], [made[4] for made in self.tankmen.made
                                                 if made[2] == 'commander' and made[5] == 100])

    def test_incomplete_perks_wait_and_skills_work_at_their_level(self):
        value = self.garage(garage_item([
            tankman('brotherhood'), tankman('brotherhood', 'gunner_smoothTurret', lastSkillLevel=50),
            tankman('brotherhood', 'loader_intuition'), tankman('brotherhood', 'loader_intuition'),
            tankman('loader_desperado', 'brotherhood', lastSkillLevel=99)]))
        mounted = mounted_loadout(self.vehicles, self.tankmen, {}, value)
        self.assertEqual(mounted['level_increase'], 0.)
        # A driver cannot use a loader's perk.
        self.assertEqual(mounted['perks']['intuition']['carriers'], ['radioman1Health'])
        self.assertEqual(mounted['perks']['desperado']['carriers'], ['loader1Health'])
        self.assertAlmostEqual(mounted['smoothing']['turret']['factor'], 1. - 50 * .00075)

    def test_a_garage_vehicle_which_differs_from_the_profile_is_refused(self):
        crew = [tankman() for _ in range(5)]
        for item, mounted, message in (
                (garage_item(crew, vehicle='ussr:R03_BT-7'), SELECTION, 'no ussr:R11_MS-1'),
                (garage_item(crew), dict(SELECTION, engine='old'), "engine 'old' instead of 'GAZ-M1'"),
                (garage_item(crew[:4] + [None]), SELECTION, 'complete crew'),
                (garage_item(crew[:4]), SELECTION, 'complete crew')):
            with self.subTest(message=message), self.assertRaisesRegex(ValueError, message):
                self.garage(item, mounted)

    def test_what_has_no_effect_or_does_not_fit_is_refused(self):
        crew = [member() for _ in range(5)]
        for devices, members in (
                (('grousers',), crew), (('unknown',), crew),
                (('largeCaliberTankRammer',), crew), ((), crew[:4]),
                ((), [member('loader_intuition')] + crew[1:]),
                ((), [member('gunner_smoothTurret')] + crew[1:]),
                ((), crew[:4] + [member('radioman_inventor')]),
                ((), crew[:2] + [member('driver_badRoadsKing')] + crew[3:]),
                ((), crew[:4] + [member('brotherhood', level=90)])):
            with self.subTest(devices=devices, members=members), self.assertRaises(ValueError):
                self.load(devices, members)
        with mock.patch.object(loadout, 'attribute_factors', lambda *args, **level: None):
            with self.assertRaises(ValueError):
                self.load()


if __name__ == '__main__':
    unittest.main()
