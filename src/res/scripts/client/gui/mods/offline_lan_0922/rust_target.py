"""Present the Rust server's armoured vehicles: the others and own damage.

Rust owns its motion, armour verdicts and health. This adapter reuses the native
remote Vehicle factory and the stock hit, health, marker and kill boundaries;
a presentation failure never changes a server result.
"""
from __future__ import print_function
import math

from gui.mods.offline_lan_0922 import combat_rules
from gui.mods.offline_lan_0922.entities.native_remote_vehicle import (
    NativeRemoteVehicleFactory, set_draw_visibility)
from gui.mods.offline_lan_0922.entities.remote_vehicle import encode_damage_sticker
from gui.mods.offline_lan_0922.gun_mechanics import _field
from gui.mods.offline_lan_0922.rust_critical import (
    CAUSES, ModuleVisuals, OwnModules, StunTimer, WaterWarning, checked_changes,
    checked_critical, checked_stun, crit_event, hit_flags, hit_mask)
from gui.mods.offline_lan_0922.rust_development import selected_descriptor
from gui.mods.offline_lan_0922.rust_paint import wear
from gui.mods.offline_lan_0922.rust_siege import SiegePresenter
from gui.mods.offline_lan_0922.rust_tank import _integer, _vector
from gui.mods.offline_lan_0922.rust_turret import torn_health

VERDICTS = ('ricochet', 'resisted', 'pierced')
EFFECT_GROUPS = ('armorRicochet', 'armorResisted', 'armorHit')
SHOT_REASON = 0  # constants.ATTACK_REASON_INDICES['shot'].
RAM_REASON = 2  # constants.ATTACK_REASON_INDICES['ramming'].

CREW_LEVELS = (None, 75, 90, 100)  # None: a player or no crew at all.


def checked_target(value):
    if not isinstance(value, dict):
        raise ValueError('invalid Rust target')
    pose, motion = value.get('pose'), value.get('motion')
    if (not _integer(value.get('id'), 1) or not isinstance(value.get('selection'), dict) or
            value.get('team') not in (1, 2) or not isinstance(value.get('player'), bool) or
            value.get('crew_level') not in CREW_LEVELS or
            not isinstance(value.get('name'), type(u'')) or
            not isinstance(pose, dict) or not _vector(pose.get('position')) or
            not _vector([pose.get(name) for name in (
                'yaw', 'pitch', 'roll', 'turret_yaw', 'gun_pitch')], 5) or
            not isinstance(motion, dict) or not _vector(motion.get('track_scroll'), 2) or
            not isinstance(motion.get('engine_enabled'), bool) or
            not isinstance(value.get('spotted'), bool) or
            not _integer(value.get('health')) or not _integer(value.get('max_health')) or
            not _integer(value.get('revision')) or
            not 0 <= value['health'] <= value['max_health'] or not value['max_health']):
        raise ValueError('invalid Rust target state')
    checked_critical(value.get('critical'))
    checked_stun(value.get('stun'))
    return value


def checked_impact(value):
    if (not isinstance(value, dict) or value.get('verdict') not in VERDICTS or
            not _vector(value.get('position')) or not _vector(value.get('direction')) or
            any(not _integer(value.get(name)) or value[name] < 0
                for name in ('vehicle_id', 'damage', 'health', 'revision'))):
        raise ValueError('invalid Rust vehicle impact')
    checked_changes(value.get('critical'))
    return value


def explodes(impact):
    return any(change['kind'] == 'ammo_rack' for change in impact['critical'])


def loss_details(runtime, damage, reason):
    """Pack ram or fire damage; only a shot names a shell type."""
    common = runtime.battle_feedback_common
    return int(common.BATTLE_EVENT_TYPE.packDamage(
        damage, reason, False, int(common.NONE_SHELL_TYPE), False))


def shell_type(constants, shot):
    shell = _field(shot, 'shell')
    return constants.SHELL_TYPES_INDICES[
        _field(shell, 'kind') or _field(_field(shell, 'type'), 'name')]


def present_sticker(runtime, vehicle, matrix, impact, effects):
    """Mark one live hull through the stock damage-sticker decoder."""
    stickers = _field(effects, 'targetStickers', None) or {}
    sticker = stickers.get('armorPierced' if impact['verdict'] == 'pierced'
                           else 'armorResisted')
    # #1513 VehicleStickers owns hull, turret and gun models, never the chassis.
    if (sticker is None or impact.get('splash') or
            impact['component_name'] == 'vehicleChassis'):
        return
    vector = runtime.math.Vector3
    start, end = [vector(*[impact['position'][i] + impact['direction'][i] * offset
                           for i in range(3)]) for offset in (-.1, .3)]
    code = encode_damage_sticker(
        vehicle, matrix, start, end, impact['component_name'], sticker, runtime.math)
    if code is None:
        return
    from VehicleEffects import DamageFromShotDecoder
    component, sticker, start, end = DamageFromShotDecoder.decodeSegment(
        code, vehicle.typeDescriptor)
    if component and start is not None and end is not None and start != end:
        vehicle.appearance.addDamageSticker(code, component, sticker, start, end)


def present_armor_effect(runtime, avatar, vehicle, vehicle_id, impact, effects,
                         attacker_id, max_health, own):
    """Play one stock armour or splash effect with its impact identities."""
    vector = runtime.math.Vector3
    direction = vector(*impact['direction'])
    factor = 100. * impact['damage'] / max_health
    if impact.get('splash'):
        stages, group, unused = effects['armorSplashHit']
        matrix = runtime.math.Matrix()
        matrix.setTranslate((0., 0., 0.))
        vehicle.appearance.boundEffects.addNewToNode(
            runtime.tank_part_names.HULL, matrix, group, stages,
            entity=vehicle, damageFactor=factor)
        return
    stages, group, unused = effects[EFFECT_GROUPS[VERDICTS.index(impact['verdict'])]]
    position = vector(*impact['position'])
    avatar.terrainEffects.addNew(
        position, group, stages, None, dir=direction,
        start=position - direction.scale(.4), end=position + direction.scale(.4),
        showShockWave=own, showFlashBang=own,
        # The identities select the player's own impact sound.
        isPlayerVehicle=own, entity_id=vehicle_id, attackerID=attacker_id,
        damageFactor=factor, hitdir=direction)


def shot_impulse(impact, effects):
    """Stock hull impulse of one shot effect group; a splash rocks a quarter."""
    impulse = float(_field(effects, 'targetImpulse', 0.) or 0.)
    return impulse / 4. if impact.get('splash') else impulse


class OwnCondition(object):
    """Present the controlled tank's server-owned health and received hits.

    Reuses the working adapter's stock order: Vehicle health callbacks, then
    PlayerAvatar.updateVehicleHealth, which also starts postmortem, then the
    arena kill. A failed effect never changes the server result.
    """
    def __init__(self, runtime, avatar, binding, on_kill=None):
        self.runtime, self.avatar, self.binding = runtime, avatar, binding
        self._on_kill = on_kill  # Told the killer's engine id.
        self.entity = self.matrix = self.swinging = self._state = None
        self.modules = OwnModules(runtime, avatar)
        self.stun = StunTimer(runtime, 'own')
        self.water = WaterWarning(runtime, avatar)
        self._health = None
        self._racked = False  # An exploded rack takes the turret along.
        self.destroyed = self.closed = False

    def bind(self, entity, matrix, swinging=None):
        self.entity, self.matrix, self.swinging = entity, matrix, swinging

    @property
    def critical(self):
        """The last accepted module and crew state, if any."""
        return None if self._state is None else self._state['critical']

    def update(self, state):
        """Accept one ordered snapshot condition; older coalesced ones lose."""
        if self.closed or self.entity is None or state is None:
            return
        checked_critical(state.get('critical'))
        checked_stun(state.get('stun'))
        if self._state is None:
            if int(self.entity.typeDescriptor.maxHealth) != state['max_health']:
                raise ValueError('client and server own maximum health differ')
            self._health = state['max_health']
        elif state['revision'] < self._state['revision']:
            return
        self._state = state
        self._racked = self._racked or state['critical']['ammo_rack']
        self.stun.show(self.entity, state.get('stun'))  # Before a death ends the HUD.
        self._publish_health(0)
        alive = self._health > 0
        self.modules.show(self.entity, state['critical'], True, alive)
        if alive:
            self.modules.repairing(self.entity, state['critical'])
            self.water.show(self.entity, state.get('drowning_us'))

    def struck(self, impact, shot, attacker_id, attacker_position, own_position):
        """Present one received round. attacker_id is zero while it loads."""
        if self.closed or self._state is None:
            return
        checked_impact(impact)
        if impact['vehicle_id'] != self._state['id']:
            raise ValueError('Rust impact names another vehicle')
        print('[Offline Rust] own tank hit: %s component=%s damage=%d health=%d splash=%s '
              'modules=%s stun_us=%s' % (
            impact['verdict'], impact.get('component_name'), impact['damage'],
            impact['health'], impact.get('splash'), impact['critical'], impact.get('stun_us')))
        self._racked = self._racked or explodes(impact)
        alive = self._health > 0
        effects = self.runtime.vehicles.g_cache.shotEffects[
            _field(_field(shot, 'shell'), 'effectsIndex')]
        steps = [('hit effect', lambda: present_armor_effect(
            self.runtime, self.avatar, self.entity, self.entity.id, impact, effects,
            attacker_id, self._state['max_health'], True))]
        if alive:
            # Stock drops both of these for a vehicle which is already dead.
            steps[:0] = [
                ('impulse', lambda: self._present_impulse(impact, effects)),
                ('hit direction', lambda: self._present_direction(
                    impact, shot, attacker_id, attacker_position, own_position)),
                ('sticker', lambda: present_sticker(
                    self.runtime, self.entity, self.matrix, impact, effects))]
            steps += [
                ('module damage', lambda: self.modules.changed(
                    self.entity, impact['critical'], attacker_id)),
                ('damage log', lambda: self._present_event(impact, shot, attacker_id))]
        for what, present in steps:
            try:
                present()
            except Exception as error:
                print('[Offline Rust] own %s failed: %s' % (what, error))
        if impact['revision'] > self._state['revision']:
            self._state = dict(self._state, health=impact['health'],
                               revision=impact['revision'])
            self._publish_health(attacker_id)

    def _present_impulse(self, impact, effects):
        impulse = shot_impulse(impact, effects)
        if self.swinging is not None and impulse > 0.:
            self.swinging.rock(self.entity, impact['direction'], impulse)

    def _blocked(self, impact, shot):
        """Published damage of a round the armour stopped, else zero."""
        if (impact['damage'] > 0 or impact.get('splash') or
                impact['verdict'] == 'pierced' or combat_rules.is_he(shot)):
            return 0
        return max(0, int(combat_rules.shell_nominal_damage(shot)))

    def _present_direction(self, impact, shot, attacker_id, attacker, own):
        if attacker is None:
            return
        blocked = self._blocked(impact, shot)
        self.avatar.showOwnVehicleHitDirection(
            math.atan2(-(attacker[0] - own[0]), -(attacker[2] - own[2])), attacker_id,
            blocked or impact['damage'], hit_mask(impact['critical']), bool(blocked), combat_rules.is_he(shot),
            self.entity.id)

    def _present_event(self, impact, shot, attacker_id):
        kinds = self.runtime.battle_feedback_common.BATTLE_EVENT_TYPE
        blocked = self._blocked(impact, shot)
        damage = blocked or impact['damage']
        if not attacker_id:
            return
        kind = shell_type(self.runtime.constants, shot)
        events = []
        if damage > 0:
            events.append(dict(
                eventType=int(kinds.TANKING if blocked else kinds.RECEIVED_DAMAGE),
                targetID=attacker_id, count=1, details=int(kinds.packDamage(
                    damage, SHOT_REASON, False, kind, False))))
        crits = crit_event(kinds, True, impact['critical'], attacker_id, SHOT_REASON, kind)
        if crits is not None:
            events.append(crits)
        if events:
            self.avatar.onBattleEvents(events)

    def rammed(self, loss, attacker_id):
        """Present the own share of one ram."""
        self._lose('rammed', loss, attacker_id, RAM_REASON)

    def suffered(self, aftermath, attacker_id):
        """Present fire, a fall, drowning, repairs or a used consumable."""
        if self.closed or self._state is None:
            return
        if self._health > 0 and aftermath['critical']:
            self.modules.changed(self.entity, aftermath['critical'], attacker_id,
                                 aftermath['cause'] == 'equipment')
        self._lose('%s %s' % (aftermath['cause'], aftermath['critical']),
                   aftermath, attacker_id, CAUSES[aftermath['cause']])

    def _lose(self, what, loss, attacker_id, reason):
        if self.closed or self._state is None:
            return
        if loss['vehicle_id'] != self._state['id']:
            raise ValueError('Rust loss names another vehicle')
        print('[Offline Rust] own tank %s: damage=%d health=%d' % (
            what, loss['damage'], loss['health']))
        if self._health > 0 and loss['damage'] > 0 and attacker_id:
            try:
                kinds = self.runtime.battle_feedback_common.BATTLE_EVENT_TYPE
                self.avatar.onBattleEvents([dict(
                    eventType=int(kinds.RECEIVED_DAMAGE), targetID=attacker_id, count=1,
                    details=loss_details(self.runtime, loss['damage'], reason))])
            except Exception as error:
                print('[Offline Rust] own damage log failed: %s' % error)
        if loss['revision'] > self._state['revision']:
            self._state = dict(self._state, health=loss['health'],
                               revision=loss['revision'])
            self._publish_health(attacker_id, reason)

    def _publish_health(self, attacker_id, reason=SHOT_REASON):
        health, previous = self._state['health'], self._health
        if health == previous:
            return
        self._health = health
        killed = health <= 0 < previous
        # The input and gun gates must be shut before stock enters postmortem.
        self.destroyed = health <= 0
        vehicle = self.entity
        shown = (torn_health(self.runtime.constants, vehicle)
                 if killed and self._racked else health)
        vehicle.health = shown
        vehicle.onHealthChanged(shown, attacker_id, reason)
        if killed:
            crew, vehicle.isCrewActive = vehicle.isCrewActive, False
            vehicle.set_isCrewActive(crew)
        self.avatar.updateVehicleHealth(vehicle.id, shown, reason, not killed, False)
        if killed:
            print('[Offline Rust] own tank destroyed by vehicle=%s' % attacker_id)
            self.binding.arena_vehicle_killed(vehicle.id, attacker_id, reason)
            if self._on_kill is not None:
                self._on_kill(attacker_id)

    def close(self):
        self.closed = True
        self.entity = self.matrix = None


class TargetVehicle(object):
    """One other vehicle for one own-Avatar generation.

    The native Vehicle is created only after the own Vehicle is live, so its
    asynchronous entry can never be mistaken for the player's vehicle.
    """
    def __init__(self, runtime, avatar, binding, load_timeout,
                 factory_type=NativeRemoteVehicleFactory, ally=False, label='target',
                 describe=None, on_kill=None, paint=('', 0)):
        self._paint = paint
        self.ally, self._label = ally, label
        self._describe = describe or (
            lambda selection: selected_descriptor(runtime.vehicles, selection))
        self._on_kill = on_kill
        self.descriptor = None
        self.runtime, self.avatar, self.binding = runtime, avatar, binding
        self._load_timeout = float(load_timeout)
        self._factory_type = factory_type
        self._factory = None
        self.engine_id = self._state = self._deadline = None
        self._revision = 0
        self._health = None  # Last health given to the native Vehicle.
        self._racked = False  # An exploded rack takes the turret along.
        self.modules = ModuleVisuals(label)
        self.stun = StunTimer(runtime, label)
        self._siege = SiegePresenter(binding)
        self._shown = None  # Last (model, marker) given to the client.
        self._health_deferred = False
        self.ready = self.failed = self.closed = False

    @property
    def vehicle(self):
        """The drawn native Vehicle, or None while it loads or after a failure."""
        return self._factory.get(self.engine_id) if self.ready and not self.closed else None

    @property
    def state(self):
        return self._state

    @property
    def position(self):
        return None if self._state is None else self._state['pose']['position']

    def _report(self, what, error):
        print('[Offline Rust] %s %s: %s' % (self._label, what, error))

    def _fail(self, what, error):
        """Keep playing without this presentation; Rust keeps the vehicle."""
        self.failed = True
        self._report(what, error)

    def update(self, state, interval=0., now=None):
        """Accept one ordered snapshot, drawn over its physical interval.

        A coalesced frame older than a struck impact cannot restore health.
        """
        if self.closed:
            return
        checked_target(state)
        if state['revision'] < self._revision:
            state = dict(state, health=self._state['health'], revision=self._revision)
        self._state, self._revision = state, state['revision']
        self._racked = self._racked or state['critical']['ammo_rack']
        if self.ready:
            self._publish_health(0)
            if not self.failed:
                try:
                    self._show()
                    self._siege.show(self.engine_id, self._state['motion'].get('siege'))
                    self._move(interval, now)
                    self._show_modules()
                except Exception as error:
                    self._fail('motion failed', error)

    def _show_modules(self):
        # Only a shown marker can carry the countdown; a new one starts without.
        self.stun.show(self._factory.get(self.engine_id),
                       self._state.get('stun') if self._shown[1] else None)
        self.modules.show(self._factory.get(self.engine_id), self._state['critical'],
                          self._shown[0], self._health > 0)

    def _move(self, interval=0., now=None):
        pose, motion = self._state['pose'], self._state['motion']
        self.binding.set_vehicle_pose(
            self.engine_id, self.runtime.math.Vector3(*pose['position']),
            (pose['roll'], pose['pitch'], pose['yaw']), interval, now)
        self.binding.update_vehicle_aim(
            self.engine_id, pose['yaw'], pose['yaw'] + pose['turret_yaw'], pose['gun_pitch'])
        if not self._shown[0]:
            return
        left, right = motion['track_scroll']
        # Stock engine modes: stopped, idle, moving; as for the own Vehicle.
        mode = (0 if not motion['engine_enabled'] else 2 if left or right else 1)
        self._factory.get(self.engine_id).update_tracks(left, right, (mode, 0))

    def poll(self, now):
        if self.closed or self.failed or self.ready or self._state is None:
            return
        try:
            if self.engine_id is None:
                self._create(now)
            elif self._factory.is_ready(self.engine_id):
                self._reveal()
            elif now >= self._deadline:
                raise RuntimeError('native Vehicle loading timed out')
        except Exception as error:
            self._fail('creation failed', error)

    def _create(self, now):
        state = self._state
        self.descriptor = descriptor = self._describe(state['selection'])
        if int(descriptor.maxHealth) != state['max_health']:
            raise ValueError('client and server maximum health differ')
        properties = wear(self.binding.properties_from_compact_descr(
            descriptor.makeCompactDescr(), state['team'], state['name']), self._paint)
        properties['health'] = state['health']
        self._health = state['health']
        world = self.runtime.bigworld
        self._factory = self._factory_type(
            world, self.runtime.math, None, self.avatar.spaceID,
            binding=self.binding, compatibility=self.runtime.compatibility,
            interpolate_motion=True)
        self._deadline = now + self._load_timeout
        pose = state['pose']
        self.engine_id = self._factory.create(
            descriptor, properties, self.runtime.math.Vector3(*pose['position']),
            (pose['roll'], pose['pitch'], pose['yaw']))

    def _reveal(self):
        """The native Vehicle exists; Rust decides when it is seen."""
        self._show()
        self._move()
        self._show_modules()
        self.ready = True
        print('[Offline Rust] %s ready: vehicle=%s health=%s position=%s spotted=%s' % (
            self._label, self.engine_id, self._health, tuple(self._state['pose']['position']),
            self._state['spotted']))
        self._publish_health(0)

    def _show(self):
        """Hide or show the complete presentation of the spotting state.

        A wreck is a world object and stays drawn; its marker stays once shown.
        """
        spotted, alive = self._state['spotted'], self._health > 0
        marked = self._shown is not None and self._shown[1]
        shown = (spotted or not alive, spotted or (marked and not alive))
        vehicle = self._factory.get(self.engine_id)
        vehicle._spot_visible = shown[0]
        if shown == self._shown:
            return
        if self._shown is None or shown[0] != self._shown[0]:
            vehicle._offlineNativeDrawVisible = shown[0]
            set_draw_visibility(vehicle, shown[0])
            if not shown[0]:
                vehicle.update_tracks(0., 0., (1, 0))
        vehicle.targetCaps = [1] if spotted and alive else []
        if shown[1] and not marked:
            self.binding.start_vehicle_visual(self.engine_id, True)
        elif marked and not shown[1]:
            self.binding.stop_vehicle_visual(self.engine_id, False)
        vehicle._offlineNativeMarkerVisible = shown[1]
        if self._shown is not None:
            print('[Offline Rust] %s %s' % (
                self._label, 'spotted' if spotted else 'lost from sight'))
        self._shown = shown
        if shown[1] and self._health_deferred:
            self._health_deferred = False
            self.avatar.guiSessionProvider.setVehicleHealth(
                False, self.engine_id, vehicle.health, 0, SHOT_REASON)

    def credited(self, merit, damage):
        """The stock ribbon and sound for finding this enemy or helping to hurt it."""
        try:
            kinds = self.runtime.battle_feedback_common.BATTLE_EVENT_TYPE
            if merit != 'spotted':
                kind = dict(track=kinds.TRACK_ASSIST, stun=kinds.STUN_ASSIST,
                            radio=kinds.RADIO_ASSIST)[merit]
                self.avatar.onBattleEvents([dict(
                    eventType=int(kind), targetID=self.engine_id, count=1,
                    details=loss_details(self.runtime, damage, SHOT_REASON))])
                return
            self.avatar.onBattleEvents([
                dict(eventType=int(kinds.SPOTTED), targetID=self.engine_id, count=1, details=0),
                dict(eventType=int(kinds.TARGET_VISIBILITY), targetID=self.engine_id, count=1,
                     details=int(kinds.packVisibility(True, True)))])
        except Exception as error:
            self._report('%s feedback failed' % merit, error)

    def struck(self, impact, shot, attacker_id, mine=True):
        """Present one ordered direct hit, ricochet or splash.

        mine says that the own gun fired it and deserves its feedback.
        """
        if self.closed:
            return
        checked_impact(impact)
        if self._state is None or impact['vehicle_id'] != self._state['id']:
            raise ValueError('Rust impact names another vehicle')
        print('[Offline Rust] %s hit: %s component=%s armor=%s effective=%s '
              'piercing=%s damage=%d health=%d splash=%s modules=%s stun_us=%s' % (
                  self._label, impact['verdict'], impact.get('component_name'), impact.get('armor'),
                  impact.get('effective_armor'), impact.get('piercing'),
                  impact['damage'], impact['health'], impact.get('splash'),
                  impact['critical'], impact.get('stun_us')))
        if impact['revision'] > self._revision:
            self._state = dict(self._state, health=impact['health'],
                               revision=impact['revision'])
            self._revision = impact['revision']
        self._racked = self._racked or explodes(impact)
        if not self.ready:
            return
        effects = self.runtime.vehicles.g_cache.shotEffects[
            _field(_field(shot, 'shell'), 'effectsIndex')]
        # Retail rocks and marks the hull before a kill replaces its model.
        for what, present in (('impulse', self._present_impulse),
                              ('sticker', self._present_sticker),
                              ('hit effect', self._present_effect)):
            try:
                present(impact, effects, attacker_id)
            except Exception as error:
                self._report('%s failed' % what, error)
        if impact.get('wreck'):
            return
        self._present_rack(impact)
        killed = self._health > 0 and impact['health'] == 0
        self._publish_health(attacker_id)
        if not mine or self.ally:
            return
        try:
            self._present_feedback(impact, shot, killed)
        except Exception as error:
            self._report('hit feedback failed', error)

    def _present_rack(self, impact):
        if self._shown[0] and explodes(impact):
            self.modules.rack(self.runtime.constants, self._factory.get(self.engine_id))

    def suffered(self, aftermath, attacker_id, mine=True):
        """Present fire, a fall, drowning, repairs or a used consumable."""
        if self._accept('%s %s' % (aftermath['cause'], aftermath['critical']), aftermath):
            self._present_loss(aftermath, attacker_id, CAUSES[aftermath['cause']], mine)

    def rammed(self, loss, position, closing_speed, attacker_id, mine=True):
        """Present this vehicle's share of one ram and the collision itself."""
        if not self._accept('rammed at %.1f m/s' % closing_speed, loss):
            return
        try:
            # The effect of stock PlayerAvatar.handleVehicleCollidedVehicle.
            self.vehicle.showVehicleCollisionEffect(
                self.runtime.math.Vector3(*position), closing_speed)
        except Exception as error:
            self._report('ram effect failed', error)
        self._present_loss(loss, attacker_id, RAM_REASON, mine)

    def _accept(self, what, loss):
        """Take one ordered loss; return whether the client can show it."""
        if self.closed:
            return False
        if self._state is None or loss['vehicle_id'] != self._state['id']:
            raise ValueError('Rust loss names another vehicle')
        print('[Offline Rust] %s %s: damage=%d health=%d' % (
            self._label, what, loss['damage'], loss['health']))
        if loss['revision'] > self._revision:
            self._state = dict(self._state, health=loss['health'],
                               revision=loss['revision'])
            self._revision = loss['revision']
        return self.ready

    def _present_loss(self, loss, attacker_id, reason, mine):
        killed = self._health > 0 and loss['health'] == 0
        self._publish_health(attacker_id, reason)
        if not mine or self.ally:
            return
        try:
            kinds, events = self.runtime.battle_feedback_common.BATTLE_EVENT_TYPE, []
            if loss['damage'] > 0:
                events.append(dict(
                    eventType=int(kinds.DAMAGE), targetID=self.engine_id, count=1,
                    details=loss_details(self.runtime, loss['damage'], reason)))
            if killed:
                events.append(dict(eventType=int(kinds.KILL), targetID=self.engine_id,
                                   count=1, details=0))
            if events:
                self.avatar.onBattleEvents(events)
        except Exception as error:
            self._report('loss feedback failed', error)

    def _present_impulse(self, impact, effects, unused_attacker):
        impulse = shot_impulse(impact, effects)
        if impulse > 0. and self._health > 0:
            self._factory.present_hit_impulse(
                self.engine_id, self.runtime.math.Vector3(*impact['direction']),
                impulse)

    def _present_sticker(self, impact, effects, unused_attacker):
        if self._health > 0:
            present_sticker(self.runtime, self._factory.get(self.engine_id),
                            self._factory.projectile_collision_matrix(self.engine_id),
                            impact, effects)

    def _present_effect(self, impact, effects, attacker_id):
        present_armor_effect(self.runtime, self.avatar, self._factory.get(self.engine_id),
                             self.engine_id, impact, effects, attacker_id,
                             self._state['max_health'], False)

    def _publish_health(self, attacker_id, reason=SHOT_REASON):
        """Feed one server health change through the stock Vehicle callbacks."""
        health, previous = self._state['health'], self._health
        if health == previous:
            return
        self._health = health
        vehicle = self._factory.get(self.engine_id)
        shown = (torn_health(self.runtime.constants, vehicle)
                 if health <= 0 and self._racked else health)
        vehicle.health = shown
        vehicle.onHealthChanged(shown, attacker_id, reason)
        if health <= 0 < previous:
            # A wreck stays drawn and collidable but is no longer a target.
            vehicle.targetCaps = []
            crew, vehicle.isCrewActive = vehicle.isCrewActive, False
            vehicle.set_isCrewActive(crew)
        if self._shown is not None and self._shown[1]:
            self.avatar.guiSessionProvider.setVehicleHealth(
                False, self.engine_id, shown, attacker_id, reason)
        else:
            self._health_deferred = True  # No marker can take it yet.
        if health <= 0 < previous:
            self.binding.arena_vehicle_killed(self.engine_id, attacker_id, reason)
            if self._on_kill is not None:
                self._on_kill(attacker_id)

    def _present_feedback(self, impact, shot, killed):
        """Commander voice, damage log and ribbons for the own hit."""
        constants, damage = self.runtime.constants, impact['damage']
        hits = constants.VEHICLE_HIT_FLAGS
        if impact.get('splash'):
            flags = hits.ATTACK_IS_EXTERNAL_EXPLOSION
            if damage > 0:
                flags |= hits.MATERIAL_WITH_POSITIVE_DF_PIERCED_BY_EXPLOSION
        else:
            flags = hits.ATTACK_IS_DIRECT_PROJECTILE | dict(
                ricochet=hits.RICOCHET,
                resisted=hits.MATERIAL_WITH_POSITIVE_DF_NOT_PIERCED_BY_PROJECTILE,
                pierced=hits.MATERIAL_WITH_POSITIVE_DF_PIERCED_BY_PROJECTILE,
            )[impact['verdict']]
        flags |= hit_flags(hits, impact['critical'], impact.get('splash'))
        if killed:
            flags |= hits.VEHICLE_KILLED
        self.avatar.showShotResults([(int(flags) << 32) | self.engine_id])
        kinds, events = self.runtime.battle_feedback_common.BATTLE_EVENT_TYPE, []
        if damage > 0:
            events.append(dict(eventType=int(kinds.DAMAGE), targetID=self.engine_id, count=1,
                               details=int(kinds.packDamage(
                                   damage, SHOT_REASON, False,
                                   shell_type(constants, shot), False))))
        crits = crit_event(kinds, False, impact['critical'], self.engine_id, SHOT_REASON,
                           shell_type(constants, shot))
        if crits is not None:
            events.append(crits)
        if killed:
            events.append(dict(eventType=int(kinds.KILL), targetID=self.engine_id,
                               count=1, details=0))
        if events:
            self.avatar.onBattleEvents(events)

    def close(self):
        """Retire the native Vehicle while its Avatar and space still exist."""
        if self.closed:
            return
        self.closed, self.ready = True, False
        if self._factory is not None:
            try:
                self._factory.destroy_all()
            except Exception as error:
                self._report('cleanup deferred to map retirement', error)


class Roster(object):
    """Every other vehicle of the battle, each behind its own TargetVehicle.

    Only a few load at a time. The server's crews get their guns once all are
    drawn or given up, so no battle starts before this client can show it.
    """
    LOADING = 4

    def __init__(self, runtime, avatar, binding, load_timeout, team, arms,
                 vehicle_type=TargetVehicle, paints=None):
        self._paints = paints or {}  # What players other than this one wear.
        self.runtime, self.avatar, self.binding = runtime, avatar, binding
        self.team, self._load_timeout, self._arms = team, load_timeout, arms
        self._vehicle_type = vehicle_type
        self.vehicles, self._descriptors, self._frags = {}, {}, {}
        self._credits = []  # Ribbons for enemies which still load.
        self._unarmed = None  # Vehicle ids of each kind of crew which waits for a gun.
        self.own_id = self._own_engine_id = self._session = None
        self.closed = False

    def describe(self, selection):
        """One detached descriptor for all vehicles with these modules."""
        key = repr(sorted((name, repr(value)) for name, value in selection.items()))
        if key not in self._descriptors:
            self._descriptors[key] = selected_descriptor(self.runtime.vehicles, selection)
        return self._descriptors[key]

    def update(self, states, own_id, interval, now):
        if self.closed:
            return
        if not isinstance(states, list):
            raise ValueError('invalid Rust roster')
        self.own_id = own_id
        for state in states:
            checked_target(state)
            if state['id'] == own_id:
                continue
            vehicle = self.vehicles.get(state['id'])
            if vehicle is None:
                vehicle = self.vehicles[state['id']] = self._vehicle_type(
                    self.runtime, self.avatar, self.binding, self._load_timeout,
                    ally=state['team'] == self.team, label='vehicle %d' % state['id'],
                    describe=self.describe, on_kill=self.killed,
                    paint=self._paints.get(state['id'], ('', 0)))
            vehicle.update(state, interval, now)

    def credited(self, credit):
        self._credits.append(credit)

    def _present_credits(self):
        waiting = []
        for credit in self._credits:
            vehicle = self.vehicles[credit['target_id']]
            if vehicle.ready:
                vehicle.credited(credit['merit'], credit['damage'])
            elif not vehicle.failed:
                waiting.append(credit)
        self._credits = waiting

    def begin(self, session, engine_id):
        """The own Vehicle is live: load the others and then arm their crews."""
        self._session, self._own_engine_id = session, engine_id

    def poll(self, now):
        if self.closed or self._session is None:
            return
        loading = 0
        for identity in sorted(self.vehicles):
            vehicle = self.vehicles[identity]
            if vehicle.ready or vehicle.failed:
                continue
            loading += 1
            if loading <= self.LOADING or vehicle.engine_id is not None:
                vehicle.poll(now)
        self._present_credits()
        if not loading:
            self._arm()

    def _arm(self):
        """Send one kind of vehicle per frame."""
        if self._unarmed is None:
            self._unarmed, kinds = [], {}
            for identity in sorted(self.vehicles):
                state = self.vehicles[identity].state
                if state['player']:
                    continue
                level = state.get('crew_level')
                key = id(self.describe(state['selection'])), level
                if key not in kinds:
                    kinds[key] = (state['selection'], level, [])
                    self._unarmed.append(kinds[key])
                kinds[key][2].append(identity)
        if self._unarmed:
            selection, level, identities = self._unarmed.pop(0)
            self._session.configure_crews(
                identities, *self._arms(selection, self.describe(selection), level))
            print('[Offline Rust] crews of %s: level %s, vehicles %s' % (
                selection['vehicle'], level, identities))

    def engine_id(self, identity):
        """The native id of any vehicle; zero while it loads or for nobody."""
        if identity == self.own_id:
            return self._own_engine_id or 0
        vehicle = self.vehicles.get(identity)
        return 0 if vehicle is None else vehicle.engine_id or 0

    def killed(self, attacker_id):
        """Count one victim on the stock score panel."""
        if not attacker_id:
            return
        self._frags[attacker_id] = self._frags.get(attacker_id, 0) + 1
        try:
            self.binding.arena_vehicle_statistics(attacker_id, self._frags[attacker_id])
        except Exception as error:
            print('[Offline Rust] score failed: %s' % error)

    def close(self):
        if self.closed:
            return
        self.closed = True
        for vehicle in self.vehicles.values():
            vehicle.close()
