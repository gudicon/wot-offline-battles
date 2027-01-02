"""Present server-owned module, crew and fire state of the two Rust tanks.

Ordered changes feed the stock damage panel, voices and hit feedback once.
Snapshots own the lasting visuals: fire, thrown tracks and repair progress.
"""
from __future__ import print_function

from gui.mods.offline_lan_0922.rust_tank import _integer, _vector

DEVICES = ('engineHealth', 'ammoBayHealth', 'fuelTankHealth', 'radioHealth',
           'leftTrackHealth', 'rightTrackHealth', 'gunHealth', 'turretRotatorHealth',
           'surveyingDeviceHealth')
TRACKS = (('leftTrackHealth', True), ('rightTrackHealth', False))
CREW = ('commander', 'driver', 'radioman', 'gunner', 'loader')
CONDITIONS = ('normal', 'critical', 'destroyed')
FACTORS = ('reload', 'dispersion', 'aiming_time', 'turret_speed', 'mobility', 'vision',
           'gun_speed', 'speed', 'traverse', 'bloom_movement', 'bloom_rotation', 'bloom_turret')
# DamagePanel bit of each device; both tracks share the chassis bit.
DEVICE_BITS = dict((name, bit) for bit, names in enumerate((
    ('engineHealth',), ('ammoBayHealth',), ('fuelTankHealth',), ('radioHealth',),
    ('leftTrackHealth', 'rightTrackHealth'), ('gunHealth',), ('turretRotatorHealth',),
    ('surveyingDeviceHealth',))) for name in names)


def _role(name):
    """The crew role of an extra such as gunner1Health, or None."""
    if not isinstance(name, str) and not hasattr(name, 'encode'):
        return None
    role = str(name)
    if not role.endswith('Health'):
        return None
    role = role[:-len('Health')].rstrip('0123456789')
    return role if role in CREW else None


def checked_critical(value):
    """Validate one vehicle's module and crew state."""
    if not isinstance(value, dict):
        raise ValueError('invalid Rust module state')
    factors, repairs = value.get('factors'), value.get('repairs')
    devices = (value.get('destroyed'), value.get('critical'))
    if (not isinstance(value.get('burning'), bool) or
            not isinstance(value.get('ammo_rack'), bool) or
            not all(isinstance(names, list) and all(name in DEVICES for name in names)
                    for names in devices) or
            not isinstance(value.get('crew_out'), list) or
            not all(_role(name) for name in value['crew_out']) or
            not isinstance(factors, dict) or
            not _vector([factors.get(name) for name in FACTORS], len(FACTORS)) or
            any(factors[name] < 0. for name in FACTORS) or factors['aiming_time'] <= 0. or
            not isinstance(repairs, dict) or
            not all(name in DEVICES and _vector(row, 2) for name, row in repairs.items())):
        raise ValueError('invalid Rust module state')
    return value


def checked_stun(value):
    """Validate the present stun of one vehicle, or None."""
    if value is not None and (
            not isinstance(value, dict) or not _integer(value.get('id')) or
            not _integer(value.get('remaining_us'))):
        raise ValueError('invalid Rust stun')
    return value


class StunTimer(object):
    """Give one native Vehicle the absolute end time which stock presents.

    Stock Vehicle.updateStunInfo owns the own countdown and the enemy marker.
    """
    def __init__(self, runtime, label):
        self._world, self._label = runtime.bigworld, label
        self._shown = None  # Number of the stun which stock counts down.

    def show(self, vehicle, stun):
        number = None if stun is None else stun['id']
        if number == self._shown:
            return
        self._shown = number
        seconds = 0. if stun is None else stun['remaining_us'] / 1000000.
        print('[Offline Rust] %s stun: %s' % (
            self._label, 'over' if stun is None else '%.1f s' % seconds))
        try:
            previous = vehicle.stunInfo
            vehicle.stunInfo = 0. if stun is None else self._world.serverTime() + seconds
            vehicle.set_stunInfo(previous)
        except Exception as error:
            print('[Offline Rust] %s stun failed: %s' % (self._label, error))


def checked_changes(changes):
    """Validate one ordered batch of module, crew and fire changes."""
    if not isinstance(changes, list):
        raise ValueError('invalid Rust module changes')
    for change in changes:
        kind = change.get('kind') if isinstance(change, dict) else None
        if not (kind == 'ammo_rack' or
                (kind == 'crew' and _role(change.get('name')) and
                 isinstance(change.get('out'), bool)) or
                (kind == 'fire' and isinstance(change.get('burning'), bool)) or
                (kind == 'device' and change.get('name') in DEVICES and
                 change.get('old_state') in CONDITIONS and
                 change.get('state') in CONDITIONS)):
            raise ValueError('invalid Rust module change')
    return changes


# What no shell caused, with its constants.ATTACK_REASON_INDICES. Repairs and
# consumables take no health, so theirs is never shown.
CAUSES = dict(fire=1, repair=1, equipment=1, fall=3, drowning=5)
DROWNING_SECONDS = 10.


class WaterWarning(object):
    """The stock warning of the own tank in water and its drowning clock.

    The server alone decides who drowns; a wet but safe tank is known to the
    client's own water sensor only.
    """
    def __init__(self, runtime, avatar):
        self._runtime, self._avatar, self._level = runtime, avatar, 'SAFE'

    def show(self, vehicle, drowning_us):
        level = 'DANGER' if drowning_us is not None else (
            'CAUTION' if getattr(vehicle.appearance, 'isInWater', False) else 'SAFE')
        if level == self._level:
            return
        self._level = level
        constants = self._runtime.constants
        period = (0., 0.) if drowning_us is None else (
            self._runtime.bigworld.serverTime() - drowning_us / 1000000., DROWNING_SECONDS)
        print('[Offline Rust] own tank water: %s' % level)
        try:
            self._avatar.updateVehicleMiscStatus(
                vehicle.id, int(constants.VEHICLE_MISC_STATUS.VEHICLE_DROWN_WARNING),
                int(getattr(constants.DROWN_WARNING_LEVEL, level)), period)
        except Exception as error:
            print('[Offline Rust] own water warning failed: %s' % error)


def checked_aftermath(value):
    """Validate damage, repairs or consumables which no shell caused."""
    if (not isinstance(value, dict) or
            value.get('cause') not in CAUSES or
            any(not _integer(value.get(name))
                for name in ('vehicle_id', 'damage', 'health', 'revision'))):
        raise ValueError('invalid Rust aftermath')
    checked_changes(value.get('critical'))
    return value


def _worsened(change):
    return (change['kind'] == 'device' and change['old_state'] != 'destroyed' and
            change['state'] != 'normal')


def new_losses(changes):
    """Devices and crew which stock counts as critical hits."""
    return [change for change in changes
            if _worsened(change) or change['kind'] == 'crew' and change['out']]


def hit_mask(changes):
    """Device, destroyed-device and crew bits of the stock hit direction."""
    mask = 0
    for change in new_losses(changes):
        if change['kind'] == 'crew':
            mask |= 1 << (24 + CREW.index(_role(change['name'])))
        else:
            shift = 12 if change['state'] == 'destroyed' else 0
            mask |= 1 << (shift + DEVICE_BITS[change['name']])
    return mask


def hit_flags(hits, changes, splash):
    """Commander-voice flags of the damage done by the own round."""
    suffix = 'EXPLOSION' if splash else 'PROJECTILE'
    flags = 0
    for change in new_losses(changes):
        flags |= int(getattr(hits, 'DEVICE_PIERCED_BY_' + suffix))
        if change['kind'] != 'device':
            continue
        flags |= int(getattr(hits, 'DEVICE_DAMAGED_BY_' + suffix))
        if change['name'] in ('leftTrackHealth', 'rightTrackHealth'):
            flags |= int(getattr(hits, 'CHASSIS_DAMAGED_BY_' + suffix))
        elif change['name'] == 'gunHealth':
            flags |= int(getattr(hits, 'GUN_DAMAGED_BY_' + suffix))
    if any(change['kind'] == 'fire' and change['burning'] for change in changes):
        flags |= int(hits.FIRE_STARTED)
    return flags


def crit_event(kinds, received, changes, target_id, reason, shell):
    """The damage-log row counting critical hits, or None without any."""
    count = len(new_losses(changes))
    if not count:
        return None
    return dict(eventType=int(kinds.RECEIVED_CRIT if received else kinds.CRIT),
                targetID=target_id, count=1,
                details=int(kinds.packCrits(count, reason, shell, False)))


def extra_index(descriptor, name):
    """Index of one device or crewman in the exact mounted descriptor."""
    extra = descriptor.extrasDict[name]
    for index, candidate in enumerate(descriptor.extras):
        if candidate is extra:
            return index
    raise RuntimeError('mounted descriptor has no extra %s' % name)


def damage_code(change, worn=False):
    """Stock DAMAGE_INFO code of one change of the own tank.

    ``worn`` marks a consumable's work: only an RPM limiter can do harm there.
    """
    kind = change['kind']
    if kind == 'crew':
        return 'TANKMAN_HIT_AT_SHOT' if change['out'] else 'TANKMAN_RESTORED'
    if kind == 'fire':
        return 'DEVICE_STARTED_FIRE_AT_SHOT' if change['burning'] else 'FIRE_STOPPED'
    if change['state'] == 'normal':
        return 'DEVICE_REPAIRED'
    if change['old_state'] == 'destroyed':
        return 'DEVICE_REPAIRED_TO_CRITICAL'
    if worn:
        return 'ENGINE_%s_AT_UNLIMITED_RPM' % change['state'].upper()
    return ('DEVICE_DESTROYED_AT_SHOT' if change['state'] == 'destroyed' else
            'DEVICE_CRITICAL_AT_SHOT')


class ModuleVisuals(object):
    """Fire and thrown tracks drawn on one native Vehicle."""
    def __init__(self, label):
        self._label = label
        self._thrown = set()
        self._failed = set()

    def _attempt(self, what, action):
        try:
            action()
        except Exception as error:
            if what not in self._failed:
                self._failed.add(what)
                print('[Offline Rust] %s %s failed: %s' % (self._label, what, error))

    def show(self, vehicle, state, drawn, alive):
        """Match one snapshot; a hidden vehicle keeps neither visual."""
        self._attempt('fire', lambda: self._fire(vehicle, drawn and state['burning']))
        if alive:
            # A wreck model has no track assemblies to exchange.
            self._attempt('tracks', lambda: self._tracks(
                vehicle, set(state['destroyed']) if drawn else set()))

    def _fire(self, vehicle, burning):
        extra = vehicle.typeDescriptor.extrasDict['fire']
        if burning == bool(extra.isRunningFor(vehicle)):
            return
        if not burning:
            extra.stopFor(vehicle)
        elif vehicle.appearance.compoundModel is not None:
            extra.startFor(vehicle)

    def _tracks(self, vehicle, destroyed):
        for name, left in TRACKS:
            if (name in destroyed) == (name in self._thrown):
                continue
            if name in destroyed:
                self._thrown.add(name)
                vehicle.appearance.addCrashedTrack(left)
            else:
                self._thrown.discard(name)
                vehicle.appearance.delCrashedTrack(left)

    def rack(self, constants, vehicle):
        self._attempt('ammunition rack', lambda: vehicle.showAmmoBayEffect(
            int(constants.AMMOBAY_DESTRUCTION_MODE.HE_DETONATION), 0., 0.))


class OwnModules(ModuleVisuals):
    """The player's damage panel, crew voices and repair countdown."""
    def __init__(self, runtime, avatar):
        ModuleVisuals.__init__(self, 'own')
        self.constants, self.avatar = runtime.constants, avatar
        self._repairs = {}

    def changed(self, vehicle, changes, attacker_id, worn=False):
        """Publish ordered changes while the stock damage panel is alive."""
        for change in changes:
            if change['kind'] == 'ammo_rack':
                self.rack(self.constants, vehicle)
            else:
                code = damage_code(change, worn)
                self._attempt(code, lambda: self._publish(vehicle, change, code, attacker_id))

    def _publish(self, vehicle, change, code, attacker_id):
        name = change.get('name')
        if name in self._repairs:
            self._close_repair(vehicle, name)
        index = 0 if name is None else extra_index(vehicle.typeDescriptor, name)
        self.avatar.showVehicleDamageInfo(
            vehicle.id, int(self.constants.DAMAGE_INFO_INDICES[code]),
            index, attacker_id, 0)

    def _status(self, vehicle, name, progress, seconds):
        self.avatar.updateVehicleMiscStatus(
            vehicle.id,
            int(self.constants.VEHICLE_MISC_STATUS.DESTROYED_DEVICE_IS_REPAIRING),
            extra_index(vehicle.typeDescriptor, name) | progress << 8, (seconds,))

    def _close_repair(self, vehicle, name):
        self._repairs.pop(name, None)
        self._status(vehicle, name, 0, 0.)

    def repairing(self, vehicle, state):
        self._attempt('repair progress', lambda: self._repairing(vehicle, state['repairs']))

    def _repairing(self, vehicle, repairs):
        for name in [name for name in self._repairs if name not in repairs]:
            self._close_repair(vehicle, name)
        for name, (done, seconds) in sorted(repairs.items()):
            progress = max(0, min(int(round(100. * done)), 100))
            if self._repairs.get(name) != progress:
                self._repairs[name] = progress
                self._status(vehicle, name, progress, seconds)
