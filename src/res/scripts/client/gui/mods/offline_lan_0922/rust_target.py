"""Present the Rust server's physical target as one stock enemy Vehicle.

Rust owns its motion, armour verdicts and health. This adapter reuses the native
remote Vehicle factory and the stock hit, health, marker and kill boundaries;
a presentation failure never changes a server result.
"""
from __future__ import print_function

from gui.mods.offline_lan_0922.entities.native_remote_vehicle import (
    NativeRemoteVehicleFactory, set_draw_visibility)
from gui.mods.offline_lan_0922.entities.remote_vehicle import encode_damage_sticker
from gui.mods.offline_lan_0922.gun_mechanics import _field
from gui.mods.offline_lan_0922.rust_development import selected_descriptor
from gui.mods.offline_lan_0922.rust_tank import _integer, _vector

VERDICTS = ('ricochet', 'resisted', 'pierced')
EFFECT_GROUPS = ('armorRicochet', 'armorResisted', 'armorHit')
SHOT_REASON = 0  # constants.ATTACK_REASON_INDICES['shot'].


def checked_target(value):
    if not isinstance(value, dict):
        raise ValueError('invalid Rust target')
    pose, motion = value.get('pose'), value.get('motion')
    if (not _integer(value.get('id')) or not isinstance(value.get('selection'), dict) or
            not isinstance(pose, dict) or not _vector(pose.get('position')) or
            not _vector([pose.get(name) for name in (
                'yaw', 'pitch', 'roll', 'turret_yaw', 'gun_pitch')], 5) or
            not isinstance(motion, dict) or not _vector(motion.get('track_scroll'), 2) or
            not isinstance(motion.get('engine_enabled'), bool) or
            not _integer(value.get('health')) or not _integer(value.get('max_health')) or
            not _integer(value.get('revision')) or
            not 0 <= value['health'] <= value['max_health'] or not value['max_health']):
        raise ValueError('invalid Rust target state')
    return value


def checked_impact(value):
    if (not isinstance(value, dict) or value.get('verdict') not in VERDICTS or
            not _vector(value.get('position')) or not _vector(value.get('direction')) or
            any(not _integer(value.get(name)) or value[name] < 0
                for name in ('vehicle_id', 'damage', 'health', 'revision'))):
        raise ValueError('invalid Rust vehicle impact')
    return value


class TargetVehicle(object):
    """One target for one own-Avatar generation.

    The native Vehicle is created only after the own Vehicle is live, so its
    asynchronous entry can never be mistaken for the player's vehicle.
    """
    def __init__(self, runtime, avatar, binding, load_timeout,
                 factory_type=NativeRemoteVehicleFactory):
        self.runtime, self.avatar, self.binding = runtime, avatar, binding
        self._load_timeout = float(load_timeout)
        self._factory_type = factory_type
        self._factory = None
        self.engine_id = self._state = self._deadline = None
        self._revision = 0
        self._health = None  # Last health given to the native Vehicle.
        self.ready = self.failed = self.closed = False

    def _report(self, what, error):
        print('[Offline Rust] target %s: %s' % (what, error))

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
        if self.ready:
            self._publish_health(0)
            if not self.failed:
                try:
                    self._move(interval, now)
                except Exception as error:
                    self._fail('motion failed', error)

    def _move(self, interval=0., now=None):
        pose, motion = self._state['pose'], self._state['motion']
        self.binding.set_vehicle_pose(
            self.engine_id, self.runtime.math.Vector3(*pose['position']),
            (pose['roll'], pose['pitch'], pose['yaw']), interval, now)
        self.binding.update_vehicle_aim(
            self.engine_id, pose['yaw'], pose['yaw'] + pose['turret_yaw'], pose['gun_pitch'])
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
        descriptor = selected_descriptor(self.runtime.vehicles, state['selection'])
        if int(descriptor.maxHealth) != state['max_health']:
            raise ValueError('client and server maximum health differ')
        properties = self.binding.properties_from_compact_descr(
            descriptor.makeCompactDescr(), 2, 'Target')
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
        """Open the initial enemy gate; this development target is always seen."""
        vehicle, pose = self._factory.get(self.engine_id), self._state['pose']
        vehicle._spot_visible = True
        vehicle._offlineNativeDrawVisible = True
        self._move()
        set_draw_visibility(vehicle, True)
        self.binding.start_vehicle_visual(self.engine_id, True)
        vehicle._offlineNativeMarkerVisible = True
        vehicle.targetCaps = [1] if self._health > 0 else []
        self.ready = True
        print('[Offline Rust] target ready: vehicle=%s health=%s position=%s' % (
            self.engine_id, self._health, tuple(pose['position'])))
        self._publish_health(0)

    def struck(self, impact, shot, attacker_id):
        """Present one ordered direct hit, ricochet or splash of the own gun."""
        if self.closed:
            return
        checked_impact(impact)
        if self._state is None or impact['vehicle_id'] != self._state['id']:
            raise ValueError('Rust impact names another vehicle')
        print('[Offline Rust] target hit: %s component=%s armor=%s effective=%s '
              'piercing=%s damage=%d health=%d splash=%s' % (
                  impact['verdict'], impact.get('component_name'), impact.get('armor'),
                  impact.get('effective_armor'), impact.get('piercing'),
                  impact['damage'], impact['health'], impact.get('splash')))
        if impact['revision'] > self._revision:
            self._state = dict(self._state, health=impact['health'],
                               revision=impact['revision'])
            self._revision = impact['revision']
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
        killed = self._health > 0 and impact['health'] == 0
        self._publish_health(attacker_id)
        try:
            self._present_feedback(impact, shot, killed)
        except Exception as error:
            self._report('hit feedback failed', error)

    def _present_impulse(self, impact, effects, unused_attacker):
        impulse = float(_field(effects, 'targetImpulse', 0.) or 0.)
        if impulse > 0. and self._health > 0:
            self._factory.present_hit_impulse(
                self.engine_id, self.runtime.math.Vector3(*impact['direction']),
                impulse / 4. if impact.get('splash') else impulse)

    def _present_sticker(self, impact, effects, unused_attacker):
        stickers = _field(effects, 'targetStickers', None) or {}
        sticker = stickers.get('armorPierced' if impact['verdict'] == 'pierced'
                               else 'armorResisted')
        if sticker is None or impact.get('splash') or self._health <= 0:
            return
        vector, vehicle = self.runtime.math.Vector3, self._factory.get(self.engine_id)
        start, end = [vector(*[impact['position'][i] + impact['direction'][i] * offset
                               for i in range(3)]) for offset in (-.1, .3)]
        code = encode_damage_sticker(
            vehicle, self._factory.projectile_collision_matrix(self.engine_id),
            start, end, impact['component_name'], sticker, self.runtime.math)
        if code is None:
            return
        from VehicleEffects import DamageFromShotDecoder
        component, sticker, start, end = DamageFromShotDecoder.decodeSegment(
            code, vehicle.typeDescriptor)
        if component and start is not None and end is not None and start != end:
            vehicle.appearance.addDamageSticker(code, component, sticker, start, end)

    def _present_effect(self, impact, effects, attacker_id):
        vector = self.runtime.math.Vector3
        direction = vector(*impact['direction'])
        factor = 100. * impact['damage'] / self._state['max_health']
        if impact.get('splash'):
            stages, group, unused = effects['armorSplashHit']
            vehicle, matrix = self._factory.get(self.engine_id), self.runtime.math.Matrix()
            matrix.setTranslate((0., 0., 0.))
            vehicle.appearance.boundEffects.addNewToNode(
                self.runtime.tank_part_names.HULL, matrix, group, stages,
                entity=vehicle, damageFactor=factor)
            return
        stages, group, unused = effects[EFFECT_GROUPS[VERDICTS.index(impact['verdict'])]]
        position = vector(*impact['position'])
        self.avatar.terrainEffects.addNew(
            position, group, stages, None, dir=direction,
            start=position - direction.scale(.4), end=position + direction.scale(.4),
            showShockWave=False, showFlashBang=False,
            # The identities select the player's own impact sound.
            isPlayerVehicle=False, entity_id=self.engine_id, attackerID=attacker_id,
            damageFactor=factor, hitdir=direction)

    def _publish_health(self, attacker_id):
        """Feed one server health change through the stock Vehicle callbacks."""
        health, previous = self._state['health'], self._health
        if health == previous:
            return
        self._health = health
        vehicle = self._factory.get(self.engine_id)
        vehicle.health = health
        vehicle.onHealthChanged(health, attacker_id, SHOT_REASON)
        if health <= 0 < previous:
            # A wreck stays drawn and collidable but is no longer a target.
            vehicle.targetCaps = []
            crew, vehicle.isCrewActive = vehicle.isCrewActive, False
            vehicle.set_isCrewActive(crew)
        self.avatar.guiSessionProvider.setVehicleHealth(
            False, self.engine_id, health, attacker_id, SHOT_REASON)
        if health <= 0 < previous:
            self.binding.arena_vehicle_killed(self.engine_id, attacker_id, SHOT_REASON)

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
        if killed:
            flags |= hits.VEHICLE_KILLED
        self.avatar.showShotResults([(int(flags) << 32) | self.engine_id])
        kinds, events = self.runtime.battle_feedback_common.BATTLE_EVENT_TYPE, []
        if damage > 0:
            shell = _field(shot, 'shell')
            kind = _field(shell, 'kind') or _field(_field(shell, 'type'), 'name')
            events.append(dict(eventType=int(kinds.DAMAGE), targetID=self.engine_id, count=1,
                               details=int(kinds.packDamage(
                                   damage, SHOT_REASON, False,
                                   constants.SHELL_TYPES_INDICES[kind], False))))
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
