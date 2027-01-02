"""Server-owned modules, crew and fire behind the stock client callbacks."""
from types import SimpleNamespace as Object
import unittest

import test_rust_own_vehicle  # noqa: F401  Installs the client import path.
from gui.mods.offline_lan_0922 import rust_critical as critical


def modules(**changes):
    """One undamaged server module state."""
    return dict(dict(destroyed=[], critical=[], crew_out=[], burning=False, repairs={}, ammo_rack=False,
                     factors=dict((name, 1.) for name in critical.FACTORS)), **changes)


def device(name, state, old_state='normal'):
    return dict(kind='device', name=name, old_state=old_state, state=state)


def crew(name, out=True):
    return dict(kind='crew', name=name, out=out)


class Extra:
    def __init__(self, name, log):
        self.name, self.log, self.running = name, log, False

    def isRunningFor(self, vehicle):
        return self.running

    def startFor(self, vehicle):
        self.running = True
        self.log.append(('burns',))

    def stopFor(self, vehicle):
        self.running = False
        self.log.append(('extinguished',))


def native_vehicle(log, vehicle_id=91):
    names = ('none', 'fire') + critical.DEVICES + ('gunner1Health', 'driverHealth')
    extras = [Extra(name, log) for name in names]
    return Object(
        id=vehicle_id, showAmmoBayEffect=lambda *args: log.append(('rack',) + args),
        typeDescriptor=Object(extras=extras, extrasDict=dict((e.name, e) for e in extras)),
        appearance=Object(
            compoundModel=object(), addCrashedTrack=lambda left: log.append(('thrown', left)),
            delCrashedTrack=lambda left: log.append(('mended', left))))


def constants():
    codes = ('DEVICE_CRITICAL_AT_SHOT', 'DEVICE_DESTROYED_AT_SHOT', 'TANKMAN_HIT_AT_SHOT',
             'DEVICE_STARTED_FIRE_AT_SHOT', 'FIRE_STOPPED', 'DEVICE_REPAIRED',
             'DEVICE_REPAIRED_TO_CRITICAL')
    return Object(DAMAGE_INFO_INDICES=dict((code, code) for code in codes),
                  VEHICLE_MISC_STATUS=Object(DESTROYED_DEVICE_IS_REPAIRING=3),
                  AMMOBAY_DESTRUCTION_MODE=Object(HE_DETONATION=2))


class Codes(dict):
    """Keep the readable name of each index."""
    def __getitem__(self, name):
        return tuple(dict.__iter__(self)).index(name)


class StunTests(unittest.TestCase):
    def test_stock_counts_each_new_stun_once_and_its_early_end(self):
        log, clock = [], [100.]
        vehicle = Object(stunInfo=0.)
        vehicle.set_stunInfo = lambda previous: log.append((vehicle.stunInfo, previous))
        timer = critical.StunTimer(
            Object(bigworld=Object(serverTime=lambda: clock[0])), 'own')
        stun = lambda number, seconds: critical.checked_stun(
            dict(id=number, remaining_us=int(seconds * 1000000)))
        timer.show(vehicle, None)
        self.assertEqual(log, [])
        timer.show(vehicle, stun(1, 12.5))
        clock[0] = 101.
        timer.show(vehicle, stun(1, 11.5))
        self.assertEqual(log, [(112.5, 0.)])
        timer.show(vehicle, stun(2, 20.))
        timer.show(vehicle, None)
        timer.show(vehicle, None)
        self.assertEqual(log[1:], [(121., 112.5), (0., 121.)])
        # A native failure stays a missing countdown.
        del vehicle.set_stunInfo
        timer.show(vehicle, stun(3, 5.))
        for wrong in ({}, dict(id=1, remaining_us=.5), [], dict(id=True, remaining_us=1)):
            with self.subTest(wrong=wrong), self.assertRaises(ValueError):
                critical.checked_stun(wrong)


class WaterTests(unittest.TestCase):
    def test_the_warning_follows_the_server_and_starts_its_clock_at_the_dive(self):
        log = []
        runtime = Object(bigworld=Object(serverTime=lambda: 100.), constants=Object(
            VEHICLE_MISC_STATUS=Object(VEHICLE_DROWN_WARNING=4),
            DROWN_WARNING_LEVEL=Object(SAFE=0, CAUTION=1, DANGER=2)))
        avatar = Object(updateVehicleMiscStatus=lambda *args: log.append(args))
        vehicle = Object(id=91, appearance=Object(isInWater=False))
        warning = critical.WaterWarning(runtime, avatar)
        warning.show(vehicle, None)
        self.assertEqual(log, [])
        vehicle.appearance.isInWater = True
        for drowning_us in (None, None, 500000, 600000, None):
            warning.show(vehicle, drowning_us)
        vehicle.appearance = Object()
        warning.show(vehicle, None)
        self.assertEqual(log, [
            (91, 4, 1, (0., 0.)), (91, 4, 2, (99.5, 10.)), (91, 4, 1, (0., 0.)),
            (91, 4, 0, (0., 0.))])
        del avatar.updateVehicleMiscStatus
        warning.show(vehicle, 1)  # A failed warning never ends the battle.

    def test_every_cause_has_its_stock_reason(self):
        loss = dict(vehicle_id=1, damage=1, health=0, revision=2, critical=[])
        for cause in ('fire', 'fall', 'drowning', 'repair', 'equipment'):
            critical.checked_aftermath(dict(loss, cause=cause))
        self.assertRaises(ValueError, critical.checked_aftermath, dict(loss, cause='flood'))
        self.assertEqual((critical.CAUSES['fall'], critical.CAUSES['drowning']), (3, 5))


class CriticalTests(unittest.TestCase):
    def setUp(self):
        self.log = log = []
        self.vehicle = native_vehicle(log)
        self.constants = constants()
        self.codes = list(self.constants.DAMAGE_INFO_INDICES)
        self.constants.DAMAGE_INFO_INDICES = Codes(self.constants.DAMAGE_INFO_INDICES)
        avatar = Object(
            showVehicleDamageInfo=lambda vehicle, code, extra, attacker, equipment: log.append(
                (self.codes[code], self.vehicle.typeDescriptor.extras[extra].name, attacker)),
            updateVehicleMiscStatus=lambda vehicle, status, code, values: log.append(
                ('repair', self.vehicle.typeDescriptor.extras[code & 0xff].name, code >> 8,
                 values)))
        self.own = critical.OwnModules(Object(constants=self.constants), avatar)

    def take(self):
        rows = list(self.log)
        del self.log[:]
        return rows

    def test_ordered_changes_use_their_stock_messages_and_extras(self):
        self.own.changed(self.vehicle, [
            device('engineHealth', 'critical'), device('gunHealth', 'destroyed'),
            crew('gunner1Health'), dict(kind='fire', burning=True),
            dict(kind='fire', burning=False), device('gunHealth', 'critical', 'destroyed'),
            device('radioHealth', 'normal', 'critical'), dict(kind='ammo_rack')], 92)
        self.assertEqual(self.take(), [
            ('DEVICE_CRITICAL_AT_SHOT', 'engineHealth', 92),
            ('DEVICE_DESTROYED_AT_SHOT', 'gunHealth', 92),
            ('TANKMAN_HIT_AT_SHOT', 'gunner1Health', 92),
            ('DEVICE_STARTED_FIRE_AT_SHOT', 'none', 92), ('FIRE_STOPPED', 'none', 92),
            ('DEVICE_REPAIRED_TO_CRITICAL', 'gunHealth', 92),
            ('DEVICE_REPAIRED', 'radioHealth', 92), ('rack', 2, 0., 0.)])

    def test_repair_progress_is_sent_on_change_and_closed_before_its_message(self):
        repairing = lambda done, left: modules(
            destroyed=['leftTrackHealth'], repairs={'leftTrackHealth': [done, left]})
        self.own.repairing(self.vehicle, repairing(.5, 5.))
        self.own.repairing(self.vehicle, repairing(.501, 4.99))
        self.own.repairing(self.vehicle, repairing(.52, 4.8))
        self.assertEqual(self.take(), [('repair', 'leftTrackHealth', 50, (5.,)),
                                       ('repair', 'leftTrackHealth', 52, (4.8,))])
        self.own.changed(self.vehicle, [device('leftTrackHealth', 'critical', 'destroyed')], 0)
        self.own.repairing(self.vehicle, modules(critical=['leftTrackHealth']))
        self.assertEqual(self.take(), [
            ('repair', 'leftTrackHealth', 0, (0.,)),
            ('DEVICE_REPAIRED_TO_CRITICAL', 'leftTrackHealth', 0)])

    def test_fire_and_tracks_follow_snapshots_and_disappear_with_the_vehicle(self):
        visuals = critical.ModuleVisuals('target')
        broken = modules(burning=True, destroyed=['leftTrackHealth', 'engineHealth'])
        for unused in range(2):
            visuals.show(self.vehicle, broken, True, True)
        self.assertEqual(self.take(), [('burns',), ('thrown', True)])
        visuals.show(self.vehicle, broken, False, True)
        self.assertEqual(self.take(), [('extinguished',), ('mended', True)])
        visuals.show(self.vehicle, broken, True, True)
        self.take()
        # A wreck stops burning; its replaced model has no track to mend.
        visuals.show(self.vehicle, modules(), True, False)
        self.assertEqual(self.take(), [('extinguished',)])

    def test_one_broken_visual_does_not_stop_the_others(self):
        del self.vehicle.typeDescriptor.extrasDict['fire']
        self.own.show(self.vehicle, modules(burning=True, destroyed=['rightTrackHealth']),
                      True, True)
        self.own.changed(self.vehicle, [crew('loader2Health'), crew('driverHealth')], 0)
        self.assertEqual(self.take(), [
            ('thrown', False), ('TANKMAN_HIT_AT_SHOT', 'driverHealth', 0)])

    def test_feedback_counts_new_damage_only(self):
        changes = [device('rightTrackHealth', 'destroyed'),
                   device('engineHealth', 'critical', 'destroyed'), crew('loader2Health'),
                   device('radioHealth', 'normal', 'critical'), dict(kind='fire', burning=True)]
        self.assertEqual(critical.hit_mask(changes), 1 << 16 | 1 << 28)
        treated = [crew('loader2Health', False), device('radioHealth', 'normal', 'critical')]
        self.assertEqual(critical.new_losses(treated), [])
        self.assertEqual([critical.damage_code(change, True) for change in (
            device('engineHealth', 'critical', 'normal'),
            device('engineHealth', 'destroyed', 'critical'),
            device('engineHealth', 'critical', 'destroyed'))],
            ['ENGINE_CRITICAL_AT_UNLIMITED_RPM', 'ENGINE_DESTROYED_AT_UNLIMITED_RPM',
             'DEVICE_REPAIRED_TO_CRITICAL'])
        self.assertEqual([critical.damage_code(change) for change in treated],
                         ['TANKMAN_RESTORED', 'DEVICE_REPAIRED'])
        names = ('DEVICE_PIERCED_BY_PROJECTILE', 'DEVICE_DAMAGED_BY_PROJECTILE',
                 'CHASSIS_DAMAGED_BY_PROJECTILE', 'GUN_DAMAGED_BY_PROJECTILE', 'FIRE_STARTED')
        hits = Object(**dict((name, 1 << bit) for bit, name in enumerate(names)))
        self.assertEqual(critical.hit_flags(hits, changes, False), 0b10111)
        kinds = Object(CRIT=1, RECEIVED_CRIT=2, packCrits=lambda count, reason, shell, gold: count + 100 * shell)
        self.assertEqual(critical.crit_event(kinds, True, changes, 92, 0, 3), dict(
            eventType=2, targetID=92, count=1, details=302))
        self.assertIsNone(critical.crit_event(kinds, False, changes[1:2], 92, 0, 3))

    def test_malformed_state_and_changes_are_rejected(self):
        critical.checked_critical(modules(crew_out=['radioman1Health']))
        for bad in (None, modules(burning=1), modules(destroyed=['wheel']),
                    modules(crew_out=['engineHealth']), modules(factors={}),
                    modules(repairs={'gunHealth': [1.]})):
            with self.assertRaises(ValueError):
                critical.checked_critical(bad)
        for bad in (None, [None], [device('gunHealth', 'gone')], [crew('cook')], [crew('driverHealth', None)],
                    [dict(kind='fire')]):
            with self.assertRaises(ValueError):
                critical.checked_changes(bad)
        good = dict(vehicle_id=1, cause='fire', damage=5, health=1, revision=2, critical=[])
        critical.checked_aftermath(good)
        critical.checked_aftermath(dict(good, cause='equipment'))
        for change in (dict(cause='flood'), dict(damage=-1), dict(critical=None)):
            with self.assertRaises(ValueError):
                critical.checked_aftermath(dict(good, **change))


if __name__ == '__main__':
    unittest.main()
