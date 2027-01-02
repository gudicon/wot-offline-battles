"""Own native gun UI, trigger and shot visuals driven by the Rust server.

The exact client supplies its mounted descriptor and gun ray. Rust owns
ammunition, reload, dispersion and flight; stock HUD, muzzle effect and
ProjectileMover only present its answers, for every gun of the battle. Hit
vehicles belong to rust_target.
"""
from __future__ import print_function

from gui.mods.offline_lan_0922 import combat_rules
from gui.mods.offline_lan_0922.ai.planner import build_vehicle_profile
from gui.mods.offline_lan_0922.burst_mechanics import (
    after_shot_factor, descriptor_burst)
from gui.mods.offline_lan_0922.entities.remote_vehicle import (
    _RemoteShotPresenter, shot_visual_start, surface_effect_material)
from gui.mods.offline_lan_0922.gun_mechanics import GunState, _field
from gui.mods.offline_lan_0922.rust_equipment import OwnEquipment, crew_kits
from gui.mods.offline_lan_0922.rust_loadout import bare_loadout
from gui.mods.offline_lan_0922.rust_siege import modes, siege_definition, yaw_limits
from gui.mods.offline_lan_0922.rust_sight import OwnSight, checked_sight
from gui.mods.offline_lan_0922.rust_tank import _vector


def _microseconds(seconds):
    return int(round(float(seconds) * 1000000.0))


# Rust effect: its key in the client's items/stun configuration.
STUN_EFFECTS = dict(
    mobility='stunFactorEnginePower', speed='stunFactorMaxSpeed',
    traverse='stunFactorVehicleRotationSpeed', turret_speed='stunFactorTurretTraverse',
    vision='stunFactorViewDistance', reload='stunFactorReloadTime',
    aiming_time='stunFactorAimingTime', dispersion='stunFactorMinShotDispersion',
    bloom_movement='stunFactorVehicleMovementShotDispersion',
    bloom_rotation='stunFactorVehicleRotationShotDispersion',
    bloom_turret='stunFactorTurretRotationShotDispersion')
STUN_SHELL = dict(
    radius='stunRadius', duration='stunDuration', strength='stunFactor',
    guaranteed_duration='guaranteedStunDuration', damage_duration='damageDurationCoeff',
    guaranteed_effect='guaranteedStunEffect', damage_effect='damageEffectCoeff')


def _stun(component):
    """Project the stun component which the client gave an artillery shell."""
    from items.stun import g_cfg
    result = dict((name, float(_field(component, field)))
                  for name, field in STUN_SHELL.items())
    result['minimum'] = float(g_cfg['minStunDuration'])
    result['effects'] = dict((name, float(g_cfg[key])) for name, key in STUN_EFFECTS.items())
    return result


def _impact(shot):
    """Project one descriptor shot's armour data through the shared law reader."""
    legacy = combat_rules.legacy_shot(shot)
    shell = legacy['shell']
    result = dict(kind=shell['kind'], caliber=float(shell['caliber']),
                  damage=float(shell['damage'][0]), devices=float(shell['damage'][1]),
                  piercing=[float(value) for value in tuple(_field(shot, 'piercingPower'))[:2]])
    if combat_rules.is_he(shot):
        damage, absorption, edge = combat_rules.he_factors(shot)
        result['explosion'] = dict(radius=combat_rules.he_radius(shot), damage_factor=damage,
                                   absorption_factor=absorption, edge_damage_factor=edge)
        stun = _field(_field(shot, 'shell'), 'stun', None)
        if stun is not None:
            result['stun'] = _stun(stun)
    return result


def gun_definition(descriptor, reload_factor, garage=None):
    """Project one mounted gun.

    reload_factor is the complete multiplier of devices and crew on the full
    reload; the interval inside a clip has none. garage maps shells to their
    loaded counts; without it ammunition uses GunState's maxAmmo split.
    """
    gun = descriptor.gun
    shots = tuple(gun.shots)
    ammunition = GunState._distribute_ammo(int(gun.maxAmmo), len(shots))
    shells = [dict(id=int(_field(_field(shot, 'shell'), 'compactDescr')),
                   ammunition=count, speed=float(_field(shot, 'speed')),
                   gravity=float(_field(shot, 'gravity')),
                   max_distance=float(_field(shot, 'maxDistance')), impact=_impact(shot))
              for shot, count in zip(shots, ammunition)]
    selected = int(descriptor.activeGunShotIndex)
    if not 0 <= selected < len(shells):
        raise ValueError('mounted gun has no active shell')
    if garage is not None:
        for shell in shells:
            shell['ammunition'] = garage.get(shell['id'], 0)
        if not shells[selected]['ammunition']:  # The first shell which is carried.
            selected = ([index for index, shell in enumerate(shells)
                         if shell['ammunition']] or [selected])[0]
    count, interval = descriptor_burst(gun)
    return dict(shells=shells, selected=selected, clip_size=int(gun.clip[0]),
                reload_us=_microseconds(gun.reloadTime * reload_factor),
                clip_reload_us=_microseconds(gun.clip[1]),
                burst=dict(count=count, interval_us=_microseconds(interval)))


def _pitch_curves(gun):
    return [[[float(node[0]), float(node[1])] for node in gun.pitchLimits[name]]
            for name in ('minPitch', 'maxPitch')]


def gunnery_definition(descriptor, crew):
    """Project the mounted laying data a server crew of this vehicle needs.

    These are the fields of the own targeting publication plus the gun's
    angular limits; a missing one is an error, never a default. crew holds
    this crew's own factors; a target mounts no stabiliser.
    """
    gun, turret, chassis = descriptor.gun, descriptor.turret, descriptor.chassis
    limits, rest = gun.turretYawLimits, _field(gun, 'staticPitch')
    factors, movement = gun.shotDispersionFactors, chassis.shotDispersionFactors
    curves = _pitch_curves(gun)
    siege = modes(descriptor)[1]
    return dict(
        turret_speed=turret.rotationSpeed * crew['turret_speed'],
        gun_speed=gun.rotationSpeed * crew['gun_speed'],
        yaw_limits=None if limits is None else [float(value) for value in tuple(limits)[:2]],
        minimum_pitch=curves[0], maximum_pitch=curves[1],
        static_pitch=None if rest is None else float(rest),
        dispersion_angle=gun.shotDispersionAngle * crew['dispersion'],
        after_shot=float(factors['afterShot']),
        after_shot_in_burst=after_shot_factor(gun, False),
        turret_factor=float(factors['turretRotation']), movement_factor=float(movement[0]),
        rotation_factor=float(movement[1]), aiming_time=gun.aimingTime * crew['aiming_time'],
        siege=None if siege is None else dict(
            zip(('minimum_pitch', 'maximum_pitch'), _pitch_curves(siege.gun)),
            dispersion_angle=siege.gun.shotDispersionAngle * crew['dispersion'],
            aiming_time=siege.gun.aimingTime * crew['aiming_time']))


def crew_profile(descriptor):
    """Tactical traits which the working Bot planner reads from this vehicle."""
    profile = build_vehicle_profile(descriptor)
    return dict((name, profile[name]) for name in (
        'class_tag', 'dominant_role', 'roles', 'desired_range', 'fire_range', 'armor'))


def _fit(descriptor, selection, definition, loadout, kits, class_tag):
    """What the server needs to know of one mounted vehicle."""
    return dict(selection=selection, definition=definition, spotting=loadout['spotting'],
                equipment=list(kits), loader=loadout['perks'],
                talents=loadout['talents'], mobility=loadout['mobility'],
                repair=loadout['repair'], level_increase=loadout['level_increase'],
                stun_resistance=list(loadout['stun_resistance']), class_tag=class_tag,
                yaw_limits=yaw_limits(descriptor), siege=siege_definition(descriptor))


def crew_arms(vehicles, selection, descriptor, level=None):
    """Fit, laying data and traits of a server crew in this vehicle."""
    loadout, profile = bare_loadout(vehicles, descriptor, level), crew_profile(descriptor)
    definition = gun_definition(descriptor, loadout['own']['reload'])
    return (_fit(descriptor, selection, definition, loadout, crew_kits(vehicles.g_cache),
                 profile['class_tag']),
            gunnery_definition(descriptor, loadout['own']), profile)


class OwnGun(object):
    """One generation of native gun presentation for one own Vehicle.

    armed becomes true only after the server's first gun state reached the
    stock HUD. Until then the presentation keeps its fire gate installed.
    """
    def __init__(self, runtime, avatar, loadout, presenter_type=_RemoteShotPresenter):
        self.runtime, self.avatar = runtime, avatar
        self.loadout = loadout  # See rust_loadout.mounted_loadout.
        self.settings = runtime.constants.VEHICLE_SETTING
        self._presenter_type = presenter_type
        self.session = self.entity = self.presenter = self.equipment = None
        self.sight = None
        self.definition = None
        self.armed = self.closed = False
        self._state = self._ammo = self._cycle = None
        self._reload = (0., 0.)
        self._trigger = None  # The one request awaiting its server answer.
        self._flights = {}

    def configure(self, session, entity, selection):
        if self.session is not None or self.closed:
            raise RuntimeError('Rust own gun is already configured')
        self.session, self.entity = session, entity
        descriptor, loadout = entity.typeDescriptor, self.loadout
        self.definition = gun_definition(
            descriptor, loadout['own']['reload'], loadout['ammunition'])
        self.presenter = self._presenter_type(
            self.runtime.bigworld, self.runtime.math, None, self.avatar.spaceID)
        self.equipment = OwnEquipment(
            self.runtime, self.avatar, entity, session, loadout['consumables'])
        self.sight = OwnSight(self.avatar, entity)
        session.configure_gun(_fit(
            descriptor, selection, self.definition, loadout, self.equipment.kits,
            crew_profile(descriptor)['class_tag']))
        print('[Offline Rust] own reload: %.3f s, crew and devices %.4f, perks %s' % (
            self.definition['reload_us'] / 1000000.0, loadout['own']['reload'],
            sorted(loadout['perks'])))
        print('[Offline Rust] own driving: %s' % (loadout['mobility'],))
        print('[Offline Rust] own repair: %s' % (loadout['repair'],))
        print('[Offline Rust] own crew levels: +%.1f' % loadout['level_increase'])
        return True

    # HUD: #1513 interpolates one reload from its start and completion edges.

    def present(self, state, force=False):
        """Publish one newer server state; older coalesced ones are ignored."""
        if (self.closed or self.presenter is None or state is None or
                (self._state is not None and
                 state['revision'] < self._state['revision'])):
            return
        self._state = state
        started = state['reload_cycle'] != self._cycle
        remaining = state['remaining_us'] / 1000000.0
        if started and self._reload[0] > 0.:
            # ReloadingTimeState keeps the old start time until this edge.
            self._publish_reload(0., self._reload[1])
        ammo = (state['selected'], state['clip'], tuple(state['ammunition']))
        if force or ammo != self._ammo:
            self._publish_ammo(*ammo)
        # The clip interval lookup reads the current shell published above.
        if force or started or (remaining == 0. and self._reload[0] > 0.):
            self._publish_reload(remaining, state['reload_us'] / 1000000.0)
        self._cycle = state['reload_cycle']
        if not self.armed:
            self.armed = True
            print('[Offline Rust] native gun armed: shells=%s reload=%.3f' % (
                list(state['ammunition']), state['reload_us'] / 1000000.0))

    def present_equipment(self, rows):
        if self.armed and not self.closed:
            self.equipment.present(rows)

    def present_sight(self, value):
        if self.armed and not self.closed and value is not None:
            self.sight.present(checked_sight(value))

    def _publish_ammo(self, selected, clip, ammunition):
        for index, shell in enumerate(self.definition['shells']):
            self.avatar.updateVehicleAmmo(
                self.entity.id, shell['id'], min(ammunition[index], 65535),
                min(clip, 255) if index == selected else 0, 0)
        self.avatar.updateVehicleSetting(
            self.entity.id, self.settings.CURRENT_SHELLS,
            self.definition['shells'][selected]['id'])
        self._ammo = (selected, clip, ammunition)

    def _publish_reload(self, remaining, duration):
        self.avatar.updateVehicleGunReloadTime(self.entity.id, remaining, duration)
        self._reload = (remaining, duration)

    # Native commands.

    def change_setting(self, code, value):
        """Forward a stock shell key; return False for unrelated settings."""
        settings = self.settings
        if code == settings.ACTIVATE_EQUIPMENT and self.equipment is not None:
            self.equipment.activate(value)
            return True
        if code == settings.RELOAD_PARTIAL_CLIP:
            setting = dict(kind='reload_clip')
        elif code in (settings.CURRENT_SHELLS, settings.NEXT_SHELLS):
            selected = [index for index, shell in enumerate(
                self.definition['shells'] if self.armed else ())
                        if shell['id'] == value]
            if not selected:
                raise ValueError('native shell is not in the mounted Rust gun')
            setting = dict(selected=selected[0], kind=(
                'next_shell' if code == settings.NEXT_SHELLS else 'current_shell'))
        else:
            return False
        if self.armed:
            self.session.change_gun_setting(setting)
        return True

    def shoot(self):
        """Freeze the native gun ray; False makes the mailbox cancel its wait."""
        if (not self.armed or self.closed or self._trigger is not None or
                self._state.get('burst') is not None):
            return False
        self._trigger = self.session.fire(self._state['selected'], self._ray())
        return self._trigger is not None

    def burst_ray(self):
        """Return the present gun ray while rounds of one trigger remain."""
        if not self.armed or self.closed or self._state.get('burst') is None:
            return None
        return self._ray()

    def _ray(self):
        rotator = self.avatar.gunRotator
        origin, direction = [tuple(float(vector[axis]) for axis in range(3))
                             for vector in rotator.getCurShotPosition()]
        angle = float(rotator.dispersionAngle)
        if not _vector(origin) or not _vector(direction) or not _vector((angle,), 1):
            raise ValueError('invalid native gun ray')
        return dict(origin=origin, direction=direction, dispersion_angle=angle)

    def reject_native_shot_wait(self):
        # Stock starts waiting only after its rejected mailbox returned.
        def cancel():
            if not self.closed and self._trigger is None:
                self._release_trigger()
        self.runtime.bigworld.callback(0., cancel)

    def _release_trigger(self):
        self.avatar.cancelWaitingForShot()
        if self.armed:
            # The reload edge also clears stock's two-second refire guard.
            self._publish_reload(self._state['remaining_us'] / 1000000.0,
                                 self._state['reload_us'] / 1000000.0)

    def replied(self, kind, message):
        """Settle one command. Only a failed configuration is a session error."""
        if self.closed:
            return True
        accepted = message.get('ok') is True
        if kind == 'tank_fire' and message.get('request_id') == self._trigger:
            self._trigger = None
            if not accepted:
                self._release_trigger()
        if accepted:
            self.present(message.get('gun_state'))
            if message.get('intuition') is True:
                self._present_intuition()
        elif kind not in ('tank_gun', 'crew_gun'):
            print('[Offline Rust] %s rejected: %s' % (kind, message.get('code')))
            if kind == 'tank_gun_setting' and self._state is not None:
                # Stock already selected the refused shell in its own HUD.
                self.present(self._state, force=True)
        return accepted or kind not in ('tank_gun', 'crew_gun')

    def _present_intuition(self):
        """Play the stock notification of a shell which was already loaded."""
        try:
            # #1513 indexes floatArgs[0] before it dispatches this status.
            self.avatar.updateVehicleMiscStatus(
                self.entity.id,
                self.runtime.constants.VEHICLE_MISC_STATUS.LOADER_INTUITION_WAS_USED, 0, (0.,))
        except Exception as error:
            print('[Offline Rust] loader intuition notification failed: %s' % error)

    # Admitted projectile presentation. Rust keeps every collision verdict.

    def launched(self, message, shooter=None):
        """Start one round of the own gun, or of another drawn vehicle.

        shooter is None for the own Vehicle. Retail draws the tracer of an
        unseen vehicle, but none of its muzzle effects.
        """
        if self.closed or self.presenter is None:
            return
        flight = message['projectile']
        entity = self.entity if shooter is None else shooter.vehicle
        descriptor = self.entity.typeDescriptor if shooter is None else shooter.descriptor
        shots = tuple(descriptor.gun.shots)
        index = [int(_field(_field(shot, 'shell'), 'compactDescr')) for shot in shots].index(
            message['shell_id'])
        self._flights[flight['id']] = (
            descriptor, index, flight, entity.id, message['vehicle_id'])
        self.presenter.play_canonical(
            descriptor, index, flight['position'],
            flight['velocity'], -flight['acceleration'][1],
            float(_field(shots[index], 'maxDistance')), entity.id,
            flight['id'], visual_start=shot_visual_start(
                getattr(self.runtime, 'cameras', None), self.runtime.math,
                entity, flight['position']))
        # One native call presents the muzzle of the whole group.
        if message['burst_index'] or not getattr(entity, '_spot_visible', True):
            return
        try:
            # Owns muzzle flash, sound, recoil, bloom and the shot-wait end.
            entity.showShooting(message['burst_count'], False)
        except Exception as error:
            print('[Offline Rust] muzzle presentation failed: %s' % error)
            if shooter is None:
                self.avatar.cancelWaitingForShot()

    def ricocheted(self, ricochet):
        """Replace the first tracer by its reflection.

        Return the native shot and the server id of its shooter.
        """
        flight = ricochet['projectile']
        admitted = self._flights.get(flight['id'])
        if self.closed or admitted is None:
            return None
        descriptor, index, unused, attacker_id, shooter = admitted
        self._flights[flight['id']] = (descriptor, index, flight, attacker_id, shooter)
        shot = tuple(descriptor.gun.shots)[index]
        self.presenter.stop_canonical(flight['id'], ricochet['impact']['position'])
        self.presenter.play_canonical(
            descriptor, index, flight['position'],
            flight['velocity'], -flight['acceleration'][1],
            float(_field(shot, 'maxDistance')), attacker_id,
            flight['id'], is_ricochet=True)
        return shot, shooter

    def ended(self, terminal):
        """Retire the tracer; return its native shot and its shooter."""
        admitted = self._flights.pop(terminal['id'], None)
        if self.closed or admitted is None:
            return None
        descriptor, index, flight, unused, shooter = admitted
        shot = tuple(descriptor.gun.shots)[index]
        self.presenter.stop_canonical(
            terminal['id'], terminal['position'],
            explosion=(self._explosion(terminal, shot, flight)
                       if terminal['outcome'] == 'hit' else None),
            missed=(terminal['outcome'] in ('hit', 'expired') and
                    terminal.get('impact') is None))
        return shot, shooter

    def _explosion(self, terminal, shot, flight):
        vector = self.runtime.math.Vector3
        effects = _field(_field(shot, 'shell'), 'effectsIndex')
        material = surface_effect_material(
            getattr(self.runtime, 'effect_material_calculation', None),
            getattr(self.runtime, 'material_kinds', None),
            vector, terminal['position'], self.avatar.spaceID)
        if effects is None or material is None:
            return None
        # A reflected segment restarts at its own age and velocity.
        seconds = (terminal['age_us'] - flight['age_us']) / 1000000.0
        return (self.runtime.vehicles.g_cache.shotEffects[effects], material,
                [flight['velocity'][axis] + flight['acceleration'][axis] * seconds
                 for axis in range(3)])

    def close(self):
        """Retire native visuals before their Avatar and space disappear."""
        if self.closed:
            return
        self.closed, self.armed = True, False
        self._trigger = None
        self._flights = {}
        if self.presenter is not None:
            try:
                self.presenter.destroy()
            except Exception as error:
                print('[Offline Rust] shot visual cleanup failed: %s' % error)
