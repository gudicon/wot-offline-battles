"""One native own Vehicle driven only by protocol-6 Rust snapshots.

The map owner supplies a live Avatar and exact mounted Vehicle properties.
AvatarServerBridge owns creation/destruction; this adapter owns pose providers,
the external-motion claim and scoped input. It never enters BattleRuntime.
"""
from __future__ import print_function
import copy
import math
import struct

from gui.mods.offline_lan_0922.entities.native_remote_vehicle import present_shot_impulse
from gui.mods.offline_lan_0922.rust_bases import BaseCapture
from gui.mods.offline_lan_0922.rust_critical import checked_aftermath
from gui.mods.offline_lan_0922.rust_siege import SiegePresenter, SightFollower
from gui.mods.offline_lan_0922.rust_tank import (
    AvatarInput, AvatarFireLock, BindingPresentation, CameraAttachment, checked_credit,
    checked_ram,
    integer_types, _integer, _vector)


def _native_vector(values):
    values = struct.unpack('<3f', struct.pack('<3f', *values))
    if any(math.isnan(v) or math.isinf(v) for v in values):
        raise ValueError('Rust presentation vector is not finite float32')
    return values


def _stock_projection(velocity, axis):
    """Native speed/rspeed f50f80/f50ec0: float32 (y + x) + z."""
    def f32(value):
        return struct.unpack('<f', struct.pack('<f', value))[0]
    products = [f32(f32(velocity[i]) * f32(axis[i])) for i in range(3)]
    return f32(f32(products[1] + products[0]) + products[2])


class BodySwinging(object):
    """Bind the stock SwingingAnimator of the own hull to its drawn pose.

    #1513 CompoundAppearance.activate linked it to the native filter and the
    first compound provider; the own model follows neither. The drawn pose
    already carries terrain, so the compensation is identity.
    """
    def __init__(self, math_module):
        self.math = math_module
        self._stock = None

    def bind(self, entity, model):
        animator = getattr(entity.appearance, 'swingingAnimator', None)
        if animator is None:
            self._stock = None  # Stock drops the animator of a wreck.
            return
        if self._stock is not None and self._stock[0] is animator:
            return
        stock = (animator, animator.placingCompensationMatrix, animator.worldMatrix)
        compensation = self.math.Matrix()
        compensation.setIdentity()
        self._stock = stock  # Restoration also covers a partial failure.
        animator.placingCompensationMatrix = compensation
        animator.worldMatrix = model.matrix

    def _owned(self, entity):
        return (self._stock is not None and
                getattr(entity.appearance, 'swingingAnimator', None) is self._stock[0])

    def rock(self, entity, direction, impulse):
        """Never write through an animator which this owner did not bind."""
        return self._owned(entity) and present_shot_impulse(
            self.math, entity.appearance, direction, impulse)

    def restore(self, entity):
        if self._owned(entity):
            animator, compensation, world = self._stock
            try:
                animator.placingCompensationMatrix = compensation
                animator.worldMatrix = world
            except Exception as error:
                print('[Offline Rust] own body swinging restore failed: %s' % error)
        self._stock = None


class OwnVehiclePresentation(BindingPresentation):
    """A single generation per native Avatar; map retirement owns respawn.

    Build AvatarServerBridge with this object as lan_sender, prepare as
    on_vehicle_enter and initial_period=None. Then attach(bridge, session,
    spawn_snapshot), where session.presentation is this object. Poll through
    TankSession on each frame. start_controls arms the gun only after native
    readiness, source binding and the firing lock succeed. The stock arena stays
    in its initial WAITING period until the server starts the battle.
    """
    def __init__(self, bigworld, math_module, compatibility, avatar, binding,
                 selection, load_timeout, arcade_mode, autorotation_setting, gun=None,
                 roster=None, condition=None, scenery=None, loadout=None,
                 constants=None, reticle=None, radio=None,
                 turrets=None, insight=None):
        BindingPresentation.__init__(self, binding, None, selection)
        if (isinstance(load_timeout, bool) or
                not isinstance(load_timeout, integer_types + (float,)) or
                math.isnan(load_timeout) or math.isinf(load_timeout) or load_timeout <= 0):
            raise ValueError('positive finite own-Vehicle load timeout required')
        self.bigworld, self.math = bigworld, math_module
        self.compatibility, self.avatar = compatibility, avatar
        self.space_id = int(avatar.spaceID)
        if self.space_id <= 0 or arcade_mode is None:
            raise ValueError('live native space and arcade-mode identity required')
        self.load_timeout, self.arcade_mode = load_timeout, arcade_mode
        if isinstance(autorotation_setting, bool) or not isinstance(autorotation_setting, integer_types):
            raise ValueError('exact autorotation setting code required')
        self.autorotation_setting = autorotation_setting
        self.bridge = self.session = self.spawn_snapshot = None
        self.matrix = self.entity = self.claim = self.input = None
        self.fire_lock = None
        # Without a gun owner this Avatar can aim, but its trigger stays gated.
        self.gun, self.roster = gun, roster  # The roster owns all other vehicles.
        self.condition = condition  # Server health of this tank, if any.
        self.scenery = scenery
        self.insight = insight  # What the commander notices.
        self.turrets = turrets  # Those which exploded racks threw.
        # The stock flags and marker choice which a countdown needs to show an aim.
        self.reticle = reticle
        self.radio = radio  # The room's chat and commands, if there is a room.
        self.counting = False  # The countdown is on the stock clock.
        self.bases = None if constants is None else BaseCapture(constants, avatar, binding)
        self.loadout = loadout  # Devices and crew; None aims like a bare gun.
        self.swinging = BodySwinging(math_module)
        # The gun owner brings the client's aiming functions.
        self.sight = None if gun is None else SightFollower(gun.runtime, avatar)
        self.siege = SiegePresenter(binding)
        self.siege_setting = (None if constants is None else
                              constants.VEHICLE_SETTING.SIEGE_MODE_ENABLED)
        self.native_matrix = self.native_stabilised = None
        self.camera = self._camera_attachment = None
        self._model_event = self._model_callback = None
        self._appearance = None
        self._engine_mode = None
        self._aim_echo = self._sent_laying = None
        self._rotation_locked = None
        self._targeting = None  # The last published factors.
        self._snapshot = self._token = self._deadline = None
        self._overlay = self._sources_bound = self._model_dirty = False
        self._ready_published = self.ready = self.live = self.retired = False
        self.begun = False  # The server started this battle's clock.
        self._error = None
        self.finished = False
        self._previous_velocity = self._previous_time_us = None
        self._previous_origin_offset = None
        self._camera_acceleration = None
        self._control_mode = None
        self._render_from = self._render_to = None
        self._render_start = self._render_duration = 0.

    def attach(self, bridge, session, spawn_snapshot):
        if self.bridge is not None or self.retired:
            raise RuntimeError('own-Vehicle bridge is already attached')
        if (session.presentation is not self or bridge._avatar is not self.avatar or
                bridge._binding is not self.binding or bridge._lan_sender is not self or
                bridge._on_vehicle_enter != self.prepare or bridge._initial_period is not None):
            raise ValueError('own-Vehicle bridge/input/readiness ownership differs')
        properties = spawn_snapshot['properties']['publicInfo']
        if not properties.get('compDescr'):
            raise ValueError('exact mounted compact descriptor is required')
        self.spawn_snapshot = copy.deepcopy(spawn_snapshot)
        self.bridge, self.session = bridge, session
        self.compatibility.attach_avatar_server(self.avatar, bridge)

    @property
    def destroyed(self):
        return self.condition is not None and self.condition.destroyed

    def send_avatar_input(self, vehicle_id, kind, payload):
        if self.destroyed:
            # Stock postmortem still flushes its last gun and cruise commands.
            return False
        if kind in ('track_world', 'track_relative', 'stop_tracking'):
            self._check_entity()
            if vehicle_id != self.entity_id or not self.active:
                raise RuntimeError('Rust gun input owner changed')
            if kind == 'stop_tracking':
                angles = (payload.get('turret_yaw'), payload.get('gun_pitch'))
                if not _vector(angles, 2):
                    raise ValueError('invalid native stop-tracking angles')
                self._follow(None)
            else:
                try:
                    point = tuple(payload.get('point'))
                except TypeError:
                    raise ValueError('invalid native tracking point')
                if not _vector(point):
                    raise ValueError('invalid native tracking point')
                if kind == 'track_relative':
                    point = [a + b for a, b in zip(self._current_pose[0], point)]
                self._follow(point)
                angles = None
            if self.begun:
                self._sample_aim(angles)
            return True
        if kind == 'shoot' and self.gun is not None:
            self._check_entity()
            if vehicle_id != self.entity_id or not self.live:
                raise RuntimeError('Rust gun trigger owner changed')
            return self.gun.shoot()
        # Movement and cruise control bypass this mailbox.
        raise RuntimeError('unsupported native command in Rust movement slice: %s' % kind)

    def reject_native_shot_wait(self):
        self.gun.reject_native_shot_wait()

    def burst_ray(self):
        if self.live and self.gun is not None and not self.destroyed:
            return self.gun.burst_ray()

    def projectile_launched(self, message):
        if self.live and self.gun is not None:
            self._check_entity()
            identity = message.get('vehicle_id')
            if not _integer(identity, 1):
                raise ValueError('Rust round names no vehicle')
            shooter = None
            if identity != self._snapshot['id']:
                shooter = None if self.roster is None else self.roster.vehicles.get(identity)
                if shooter is None or shooter.vehicle is None:
                    return  # Its round still damages; only the drawing is absent.
            self.gun.launched(message, shooter)

    def projectile_ricocheted(self, ricochet):
        if self.live and self.gun is not None:
            self._present_impacts(self.gun.ricocheted(ricochet), [ricochet.get('impact')])

    def projectile_ended(self, terminal):
        if self.live and self.gun is not None:
            self._present_impacts(self.gun.ended(terminal),
                                  [terminal.get('impact')] + list(terminal.get('others', ())))

    def _present_impacts(self, admitted, impacts):
        """Show what one drawn round did to every vehicle which it reached."""
        if admitted is None or self.roster is None:
            return
        shot, shooter = admitted
        own = self._snapshot['id']
        attacker = self.roster.engine_id(shooter)
        for impact in impacts:
            if impact is None:
                continue
            victim = self.roster.vehicles.get(impact.get('vehicle_id'))
            if victim is not None:
                victim.struck(impact, shot, attacker, shooter == own)
            elif self.condition is not None:
                self._check_entity()
                enemy = self.roster.vehicles.get(shooter)
                self.condition.struck(impact, shot, attacker,
                                      None if enemy is None else enemy.position,
                                      self._current_pose[0])

    def vehicles_rammed(self, ram):
        """Present one ordered ram on both sides."""
        losses = checked_ram(ram)
        if not self.live or self.roster is None or self.condition is None:
            return
        self._check_entity()
        own = self._snapshot['id']
        if set(losses) - set(self.roster.vehicles) - set((own,)):
            raise ValueError('Rust ram names another vehicle')
        for identity, other in zip(sorted(losses), sorted(losses, reverse=True)):
            attacker = self.roster.engine_id(other)
            if identity == own:
                self.condition.rammed(losses[identity], attacker)
            else:
                self.roster.vehicles[identity].rammed(
                    losses[identity], ram['position'], ram['closing_speed'], attacker,
                    other == own)

    def vehicle_suffered(self, aftermath, attacker):
        """Present ordered fire damage and repairs of one vehicle."""
        checked_aftermath(aftermath)
        if not _integer(attacker):
            raise ValueError('invalid Rust attacker')
        if not self.live or self.roster is None or self.condition is None:
            return
        self._check_entity()
        own, engine_id = self._snapshot['id'], self.roster.engine_id(attacker)
        if aftermath['vehicle_id'] == own:
            self.condition.suffered(aftermath, engine_id)
        elif aftermath['vehicle_id'] in self.roster.vehicles:
            self.roster.vehicles[aftermath['vehicle_id']].suffered(
                aftermath, engine_id, attacker == own)
        else:
            raise ValueError('Rust aftermath names another vehicle')

    def turret_thrown(self, turret, now):
        if self.turrets is not None:
            self.turrets.thrown(turret, now)

    def _drawn_vehicle(self, identity):
        """The native Vehicle of any roster place, or None while it loads."""
        if self._snapshot is not None and identity == self._snapshot['id']:
            return self.entity
        vehicle = None if self.roster is None else self.roster.vehicles.get(identity)
        return None if vehicle is None else vehicle.vehicle

    def vehicle_credited(self, credit):
        """Show what the own tank did for its team; others get their own ribbons."""
        checked_credit(credit)
        if self._snapshot is not None and credit['vehicle_id'] == self._snapshot['id'] and (
                self.roster is not None):
            if credit['target_id'] not in self.roster.vehicles:
                raise ValueError('Rust credit names another vehicle')
            self.roster.credited(credit)

    def send_team_chat(self, request):
        """The stock channel of AvatarServerBridge."""
        return self.radio is not None and self.radio.send_team_chat(request)

    def send_team_command(self, request):
        return self.radio is not None and self.radio.send_team_command(request)

    def bases_updated(self, value):
        if self.bases is not None:
            self.bases.update(value, self.live)

    def battle_finished(self, result):
        """Present the outcome; the server takes no further trigger or input."""
        self.finished = True
        if self.fire_lock is not None:
            self.fire_lock.locked = True
        if self.bases is not None:
            self.bases.finish(result)

    def scenery_broken(self, items):
        # Kept until the native space can show them.
        if self.scenery is not None:
            self.scenery.broken(items)

    def vehicles_updated(self, states, own_id, interval, now):
        if self.roster is not None:
            self.roster.update(states, own_id, interval, now)

    def gun_replied(self, kind, message):
        if not self.live or self.gun is None:
            return message.get('ok') is True
        self._check_entity()
        return self.gun.replied(kind, message)

    def tracks_blocked(self, blocked):
        if self.sight is not None:
            self.sight.blocked = blocked

    def _follow(self, point):
        if self.sight is not None:
            self.sight.track(point)

    def _laying(self):
        if self.sight is None:
            return None
        return self.sight.laying(self.entity, self.matrix, self._current_pose[1])

    def _sample_aim(self, angles=None):
        if angles is None:
            angles = (self.avatar.gunRotator.turretYaw, self.avatar.gunRotator.gunPitch)
        if not _vector(angles, 2):
            raise ValueError('invalid native gun angles')
        laying = self._laying()
        if (angles, laying) != (self._aim_echo, self._sent_laying):
            # Reuse the working adapter's current-angle echo. The own stock
            # rotator retains speed/limit/matrix ownership; delayed network
            # snapshots never replay older angles into this local rotator.
            hull_yaw = self._current_pose[1][2]
            self.binding.update_vehicle_aim(self.entity_id, hull_yaw,
                                           hull_yaw + angles[0], angles[1])
            self.session.set_aim(angles[0], angles[1], laying)
            self._aim_echo, self._sent_laying = angles, laying

    def change_vehicle_setting(self, vehicle_id, code, value):
        if (not isinstance(code, bool) and isinstance(code, integer_types) and
                code == self.autorotation_setting):
            self._check_entity()
            if vehicle_id != self.entity_id or not self.active:
                raise RuntimeError('Rust autorotation setting owner changed')
            if not isinstance(value, integer_types) or value not in (0, 1):
                raise ValueError('native autorotation setting must be boolean')
            # #1513 InputHandler.start synchronously publishes this preference
            # through enableOwnVehicleAutorotation. It changes UI/input state,
            # not the selected physical resource configuration. Let the bridge
            # echo it through stock updateVehicleSetting; Rust receives explicit
            # movement and measured native angles.
            return False
        if self.destroyed:
            return True  # A dead tank's shell keys have no server owner.
        if self.live and self.gun is not None:
            self._check_entity()
            if vehicle_id != self.entity_id:
                raise RuntimeError('Rust gun setting owner changed')
            if code == self.siege_setting:
                if value not in (0, 1):
                    raise ValueError('native siege setting must be boolean')
                self.session.switch_siege(bool(value))
                return True
            if self.gun.change_setting(code, value):
                return True
        raise RuntimeError('vehicle settings cannot change inside a Rust generation')

    def spawn(self, snapshot):
        if self.retired or self.active:
            raise RuntimeError('a new Rust generation requires a fresh native Avatar')
        if self.bridge is None or not self.session.owned:
            raise RuntimeError('own Vehicle requires an admitted Rust owner')
        self._check_avatar()
        BindingPresentation.spawn(self, snapshot)
        self._snapshot, self._token = snapshot, object()
        self.matrix = self.math.Matrix()
        self._write_pose(snapshot)
        self.input = AvatarInput(self.avatar, self.session)
        self.fire_lock = AvatarFireLock(self.avatar)
        actor = copy.deepcopy(self.spawn_snapshot)
        actor['position'], actor['rotation'] = self.pose(snapshot)
        try:
            self.entity_id = self.bridge.addVehicleToArena(actor)
        except Exception:
            # Creation rollback can retain its id when native deletion fails.
            self.entity_id = self.bridge.vehicle_id
            self.remove()
            raise

    def _check_avatar(self):
        if (self.bigworld.player() is not self.avatar or
                int(self.avatar.spaceID) != self.space_id):
            raise RuntimeError('Rust own Avatar or space identity changed')

    def _check_entity(self):
        self._check_avatar()
        if (self.entity is None or int(self.entity.id) != self.entity_id or
                int(self.entity.spaceID) != self.space_id or
                int(self.avatar.playerVehicleID) != self.entity_id or
                self.bridge.vehicle_id != self.entity_id):
            raise RuntimeError('Rust own Vehicle identity changed')
        registered = self.bigworld.entity(self.entity_id)
        if registered is not None and registered is not self.entity:
            raise RuntimeError('Rust own Vehicle registry identity changed')

    def prepare(self, entity):
        """Called before stock PlayerAvatar.vehicle_onEnterWorld/startVisual."""
        if not self.active or self._token is None or self.entity_id is None:
            raise RuntimeError('Rust own Vehicle entered before creation returned')
        if self.entity is not None:
            raise RuntimeError('Rust own Vehicle was prepared more than once')
        self.entity = entity  # Retain the callback-visible owner before calls.
        self._check_entity()
        self._write_pose(self._snapshot)
        expected = self.spawn_snapshot['properties']['publicInfo']['compDescr']
        if entity.typeDescriptor.makeCompactDescr() != expected:
            raise ValueError('native mounted descriptor differs from Rust presentation')
        self.native_matrix = self.compatibility.native_vehicle_attribute(entity, 'matrix')
        native_filter = self.compatibility.native_vehicle_attribute(entity, 'filter')
        self.native_stabilised = getattr(native_filter, 'stabilisedMatrix', self.native_matrix)
        self._overlay = True
        self._publish_pose()
        self.claim = self.compatibility.claim_external_vehicle_motion(self.avatar, entity)

    def _write_pose(self, snapshot):
        self._render_from = self._render_to = self.pose(snapshot)
        self._render_duration = 0.
        self._set_matrix_pose(*self._render_to)

    def _set_matrix_pose(self, position, rotation):
        position = _native_vector(position)
        self._current_pose = (position, rotation)
        self.matrix.setRotateYPR((rotation[2], rotation[1], rotation[0]))
        self.matrix.translation = self.math.Vector3(position)

    def _advance_pose(self, now):
        target = self._render_to
        if self._render_duration <= 0.:
            return target
        ratio = max(0., min(1., (now - self._render_start) / self._render_duration))
        source = self._render_from
        position = tuple(source[0][i] + (target[0][i] - source[0][i]) * ratio
                         for i in range(3))
        rotation = tuple(source[1][i] + ((target[1][i] - source[1][i] + math.pi)
                                       % (2. * math.pi) - math.pi) * ratio
                         for i in range(3))
        self._set_matrix_pose(position, rotation)
        return position, rotation

    def update(self, snapshot, interval, now):
        if not self.active:
            return
        self._snapshot = snapshot
        current = self._advance_pose(now)
        self._render_from, self._render_to = current, self.pose(snapshot)
        self._render_start, self._render_duration = now, interval
        if interval <= 0.:
            self._set_matrix_pose(*self._render_to)
        # Camera-only point velocity estimate from accepted output transforms.
        # Helper angular velocity omits the yaw imposed by its preparation, so
        # use successive rotated offsets instead of either body's angular rate.
        # Stock speed/rspeed below retain independent physical-core projections.
        offset = [sum(self.origin[row] * snapshot['presentation_basis'][row][axis]
                      for row in range(3)) for axis in range(3)]
        velocity = tuple(snapshot['linear_velocity'])
        timestamp = snapshot['physics_time_us']
        acceleration = (0., 0., 0.)  # Initial camera estimate, not body force.
        if self._previous_time_us is not None and timestamp > self._previous_time_us:
            dt = (timestamp - self._previous_time_us) / 1000000.0
            velocity = tuple(velocity[i] + (offset[i] - self._previous_origin_offset[i]) / dt
                             for i in range(3))
            acceleration = tuple((velocity[i] - self._previous_velocity[i]) / dt
                                 for i in range(3))
        self._previous_time_us, self._previous_velocity = timestamp, velocity
        self._previous_origin_offset = tuple(offset)
        self._camera_acceleration = acceleration
        if self.entity is not None:
            self._check_entity()
            self._publish_pose()
            if self.ready:
                self._publish_tracks()
            if self.live and self.condition is not None:
                self.condition.update(snapshot.get('condition'))
                if (self.begun and not self.destroyed and
                        self._targeting_factors() != self._targeting):
                    self._publish_targeting()
            if self.begun and not self.destroyed:
                if self.siege.show(self.entity_id, snapshot.get('siege')):
                    # The composite descriptor changed its gun and chassis.
                    self._publish_targeting()
                if self.sight is not None and self.sight.point is not None:
                    self._sample_aim()
            if self.insight is not None and self.begun and not self.finished:
                critical = None if self.condition is None else self.condition.critical
                self.insight.update(
                    self.entity, snapshot.get('observed'), not self.destroyed,
                    () if critical is None else critical['crew_out'], now)
            if self.live and self.gun is not None and not self.destroyed:
                self.gun.present(snapshot.get('gun_state'))
                self.gun.present_sight(snapshot.get('sight'))
                if snapshot.get('condition') is not None:
                    self.gun.present_equipment(snapshot['condition'].get('equipment'))

    def _publish_tracks(self, force=False):
        # Stock own aux-data consumption calls this appearance boundary after
        # isStarted. Its native animator also needs the engine-mode gate: idle
        # mode pins scroll to zero. These are presentation states, not physical
        # engine commands or a reconstruction of retail sound/RPM behavior.
        self._check_entity()
        if not self.entity.isStarted or self.entity.appearance is not self._appearance:
            raise RuntimeError('Rust track appearance is not started or changed')
        left, right = self._snapshot['track_scroll']
        state = (0 if not self._snapshot['engine_enabled'] else
                 (2 if left != 0. or right != 0. else 1))
        mode = (state, 0)
        if force or mode != self._engine_mode:
            self.entity.engineMode = mode
            self._appearance.changeEngineMode(mode, True)
            self._engine_mode = mode
        self._appearance.updateTracksScroll(left, right)

    def _publish_pose(self):
        snapshot = self._snapshot
        forward, up = snapshot['basis'][2], snapshot['basis'][1]
        speed = _stock_projection(snapshot['linear_velocity'], forward)
        turn = _stock_projection(snapshot['angular_velocity'], up)
        # Keep Euler values alongside the provider; no native Matrix readback
        # or temporary per-frame native matrix is required.
        unused_position, rotation = self._current_pose
        velocity = self._previous_velocity or tuple(snapshot['linear_velocity'])
        acceleration = self._camera_acceleration or (0., 0., 0.)
        velocity, acceleration = _native_vector(velocity), _native_vector(acceleration)
        self.compatibility.set_vehicle_pose_overlay(
            self.entity, self.matrix.translation, rotation[2], self.matrix,
            speed, turn, self.math.Vector3(velocity), self.math.Vector3(acceleration))

    def _configure_gun_access(self):
        if self.live and self.destroyed:
            # Stock death stopped the rotator; only the trigger gate remains.
            self.fire_lock.locked = True
            return
        locked = not (self.live and self.begun)
        changed = bool(self.avatar.isGunLocked) != locked
        self.avatar.isGunLocked = locked
        if changed or self._rotation_locked != locked:
            self.avatar.gunRotator.lock(locked)
            self._rotation_locked = locked
        if self.fire_lock is not None:
            self.fire_lock.locked = not (
                self.live and self.begun and not self.finished and self.gun is not None and self.gun.armed)

    def _targeting_factors(self):
        """Turret and gun speed, dispersion, aiming time, then the three blooms.

        Devices and crew come from the loadout, losses from the server. A
        smoothing skill works while one of its carriers is conscious.
        """
        names = ('turret_speed', 'gun_speed', 'dispersion', 'aiming_time')
        blooms = ('bloom_turret', 'bloom_movement', 'bloom_rotation')
        critical = None if self.condition is None else self.condition.critical
        lost, out = ({}, ()) if critical is None else (
            critical['factors'], critical['crew_out'])
        stunned = [lost.get(name, 1.) for name in blooms]
        if self.loadout is None:
            return tuple(lost.get(name, 1.) for name in names) + tuple(stunned)
        own, smoothing = self.loadout['own'], self.loadout['smoothing']
        smooth = [smoothing[name]['factor']
                  if name in smoothing and set(smoothing[name]['carriers']) - set(out) else 1.
                  for name in ('turret', 'movement')] + [1.]
        return tuple(own[name] * lost.get(name, 1.) for name in names) + tuple(
            skill * factor for skill, factor in zip(smooth, stunned))

    def _publish_targeting(self):
        """Start the stock rotator through Avatar's reviewed cell boundary.

        Reuse the working adapter's descriptor fields with the loadout's and
        the server's factors, not fitted speeds. Stock itself applies the
        stabiliser of the mounted descriptor to every kind of bloom.
        """
        self._targeting = self._targeting_factors()
        (turning, elevation, dispersion, aiming,
         turret_bloom, movement_bloom, rotation_bloom) = self._targeting
        descriptor = self.entity.typeDescriptor
        gun, turret, chassis = descriptor.gun, descriptor.turret, descriptor.chassis
        factors = chassis.shotDispersionFactors
        values = (self.avatar.gunRotator.turretYaw, self.avatar.gunRotator.gunPitch,
                  turret.rotationSpeed * turning, gun.rotationSpeed * elevation, dispersion,
                  gun.shotDispersionFactors['turretRotation'] * turret_bloom,
                  factors[0] * movement_bloom, factors[1] * rotation_bloom,
                  gun.aimingTime * aiming)
        if not _vector(values, 9) or any(values[i] < 0. for i in range(2, 8)) or values[8] <= 0.:
            raise ValueError('invalid own targeting parameters')
        self.avatar.updateTargetingInfo(*values)

    def _bind_swinging(self, model):
        """A failed cosmetic binding leaves the hull still, not the battle."""
        try:
            self.swinging.bind(self.entity, model)
        except Exception as error:
            print('[Offline Rust] own body swinging failed: %s' % error)

    def _bind_model(self):
        model = self.entity.model
        if model is None:
            raise RuntimeError('Rust own Vehicle compound is unavailable')
        model.matrix = self.matrix
        self._bind_swinging(model)

    def _subscribe_model(self):
        appearance = self.entity.appearance
        event = appearance.onModelChanged
        token = self._token

        def changed():
            if (not self.active or self._token is not token or
                    self.entity.appearance is not appearance):
                return
            try:
                self._check_entity()
                self._bind_model()
                self._model_dirty = True
            except Exception as error:
                self._error = error
        self._appearance = appearance
        self._model_event, self._model_callback = event, changed
        event += changed

    def _bind_sources(self, initial=False):
        self._publish_pose()
        self._bind_model()
        self._publish_tracks(force=True)
        if self.destroyed:
            self._bind_wreck()
            return
        self._sources_bound = True  # Restoration also covers partial failure.
        self.compatibility.bind_vehicle_pose_sources(self.avatar, self.entity)
        handler = self.avatar.inputHandler
        mode = handler._AvatarInputHandler__ctrlModeName
        if initial and mode != self.arcade_mode:
            raise RuntimeError('initial Rust own control mode is not arcade')
        if mode == self.arcade_mode:
            camera = handler._AvatarInputHandler__curCtrl.camera
            if camera is not self.camera:
                if self._camera_attachment is not None:
                    self._camera_attachment.close()
                self.camera = camera
                # Stock startup may already have captured our canonical
                # matrix. Restore the explicitly retained native source.
                self._camera_attachment = CameraAttachment(
                    camera, self.matrix, restore_provider=self.native_matrix)
                self._camera_attachment.attach()
            if initial:
                camera.setToVehicleDirection()
                self.avatar.gunRotator.reset()
        elif self._camera_attachment is not None:
            self._camera_attachment.close()
            self._camera_attachment = self.camera = None
        self._rotation_locked = None
        self._configure_gun_access()
        self._control_mode = mode
        self._model_dirty = False
        if self.begun:
            self._publish_targeting()

    def _bind_wreck(self):
        """Follow a dead model without touching stock's postmortem camera.

        PostMortemControlMode already took the attached live matrix; binding
        the providers again would steal its killer view, and targeting data
        would restart the stopped gun rotator.
        """
        mode = self.avatar.inputHandler._AvatarInputHandler__ctrlModeName
        if mode != self.arcade_mode and self._camera_attachment is not None:
            self._camera_attachment.close()
            self._camera_attachment = self.camera = None
        self._control_mode, self._model_dirty = mode, False

    def poll(self, now):
        if not self.active:
            return
        self._check_avatar()
        previous_pose = self._current_pose
        current_pose = self._advance_pose(now)
        if self.entity is not None and current_pose != previous_pose:
            self._publish_pose()
        if self._error is not None:
            raise self._error
        if self._deadline is None:
            self._deadline = now + self.load_timeout
        status, error = self.bridge.vehicleEnterStatus(self.entity_id)
        if status == 'failed':
            raise RuntimeError('Rust own Vehicle entry failed: %s' % error)
        if self.ready:
            self._check_entity()
            self.compatibility.claim_external_vehicle_motion(self.avatar, self.entity)
            if not self.binding.is_vehicle_ready(self.entity_id):
                raise RuntimeError('Rust own Vehicle lost native readiness')
            if self.entity.appearance is not self._appearance:
                raise RuntimeError('Rust own appearance identity changed')
            handler = self.avatar.inputHandler
            mode = handler._AvatarInputHandler__ctrlModeName
            current_camera = (handler._AvatarInputHandler__curCtrl.camera
                              if mode == self.arcade_mode else None)
            if (self._model_dirty or mode != self._control_mode or
                    current_camera is not self.camera):
                self._bind_sources()
            self._configure_gun_access()
            if self.live:
                if not self.begun:
                    self._await_battle()
                if self.begun and not self.destroyed:
                    self._sample_aim()
                if self.roster is not None:
                    self.roster.poll(now)
                if self.turrets is not None:
                    self.turrets.poll(now, self._drawn_vehicle)
                if self.scenery is not None:
                    self.scenery.poll()
            return
        if self.entity is not None and self.binding.is_vehicle_ready(self.entity_id):
            self._check_entity()
            if self.bridge.flushClientReady():
                self._ready_published = True
            if self._ready_published:
                native_filter = self.compatibility.native_vehicle_attribute(self.entity, 'filter')
                self.native_stabilised = getattr(native_filter, 'stabilisedMatrix', self.native_matrix)
                self._subscribe_model()
                self._bind_sources(initial=True)
                self.ready = True
                return
        if now >= self._deadline:
            raise RuntimeError('Rust own Vehicle loading timed out')

    def start_controls(self, engine_enabled):
        if not isinstance(engine_enabled, bool):
            raise ValueError('explicit engine state required')
        if not self.active or not self.ready or self.live:
            raise RuntimeError('Rust own Vehicle is not ready for PERIOD')
        self._check_entity()
        self._configure_gun_access()
        self.session.set_controls(0, engine_enabled)
        self.live = True  # PERIOD can synchronously re-enter moveVehicle.
        self._configure_gun_access()
        try:
            if self.condition is not None:
                self.condition.bind(self.entity, self.matrix, self.swinging)
                self.condition.update(self._snapshot.get('condition'))
            if self.gun is not None:
                self.gun.configure(self.session, self.entity, self.selection)
            if self.roster is not None:
                self.roster.begin(self.session, self.entity_id)
            self._await_battle()
        except Exception:
            self.session.close()
            raise

    def _await_battle(self):
        battle = self.session.battle
        if battle['started']:
            self._begin()
        elif battle.get('countdown') is not None and not self.counting:
            self.counting = True
            self.binding.arena_period('prebattle', battle['countdown'])
            self._show_reticle()

    def _show_reticle(self):
        """Stock draws no aim before BATTLE; the working runtime raises the same gates."""
        if self.reticle is None:
            return
        flags, markers = self.reticle
        handler = self.avatar.inputHandler
        self.avatar._PlayerAvatar__isOnArena = True
        handler._AvatarInputHandler__curCtrl.setGunMarkerFlag(True, flags.CONTROL_ENABLED)
        handler.showGunMarker2(markers.useServerGunMarker())
        handler.showGunMarker(markers.useClientGunMarker())
        self._publish_targeting()
        self._configure_gun_access()

    def _begin(self):
        """Everybody is ready: the server's clock runs and guns are free."""
        pressed = bool(self.avatar._PlayerAvatar__isOnArena)
        self.begun = True
        self._configure_gun_access()
        self.binding.arena_period('battle', self.session.battle['seconds_left'])
        if pressed:
            # The countdown raised isOnArena, so stock skips its own refresh of held keys.
            self.avatar.moveVehicle(self.avatar.makeVehicleMovementCommandByKeys(), False)
        self._publish_targeting()
        self._configure_gun_access()
        print('[Offline Rust] native targeting initialized: started=%s' %
              getattr(self.avatar.gunRotator, '_VehicleGunRotator__isStarted', None))

    def remove(self):
        if not self.active and self.entity_id is None and self.claim is None:
            return
        self.active = self.ready = self.live = self.begun = False
        self._previous_velocity = self._previous_time_us = None
        self._previous_origin_offset = self._camera_acceleration = None
        self.retired, self._token = True, None
        if self.input is not None:
            self.input.close()
            self.input = None
        if (self.bigworld.player() is not self.avatar or
                int(self.avatar.spaceID) != self.space_id or
                int(self.avatar.playerVehicleID) not in (0, self.entity_id)):
            raise RuntimeError('Rust own teardown needs map retirement after identity drift')
        registered = self.bigworld.entity(self.entity_id) if self.entity_id is not None else None
        if self.entity is not None and registered is not None and registered is not self.entity:
            raise RuntimeError('Rust own teardown cannot destroy a replacement registry identity')
        # Stop native rotation callbacks before removing their model/pose owner.
        # Only touch the retained Avatar after the ownership checks above.
        self._configure_gun_access()
        if self.insight is not None:
            self.insight.close()
        if self.turrets is not None:
            self.turrets.close()
        if self.condition is not None:
            self.condition.close()
        if self.roster is not None:
            self.roster.close()
        if self.gun is not None:
            self.gun.close()
        if self.fire_lock is not None:
            self.fire_lock.close()
            self.fire_lock = None
        self.compatibility.clear_target_focus()
        if self._model_event is not None and self._model_callback is not None:
            self._model_event -= self._model_callback
            self._model_callback = self._model_event = None
        if self._camera_attachment is not None:
            self._camera_attachment.close()
            self._camera_attachment = self.camera = None
        if self.entity is not None:
            self.swinging.restore(self.entity)
        if self._overlay:
            self.compatibility.clear_vehicle_pose_overlay(self.entity)
            self._overlay = False
        if self._sources_bound:
            self.compatibility.restore_vehicle_pose_sources(
                self.avatar, self.entity, self.native_matrix, self.native_stabilised)
            self._sources_bound = False
        self.bridge.destroy()
        self.entity_id = self.bridge.vehicle_id
        if self.claim is not None:
            self.compatibility.release_external_vehicle_motion(self.claim)
            self.claim = None
        self.entity = None

    def finish_retired_map(self):
        """Release Python owners after enforced engine/map teardown only.

        Failed entry may not have reached the native physics seam. Its pending
        claim can be fenced only by the map owner's complete deactivation.
        """
        if self.active or self.bigworld.player() is self.avatar:
            raise RuntimeError('Rust own Avatar has not retired')
        if self.entity_id is not None:
            registered = self.bigworld.entity(self.entity_id)
            if registered is not None and (self.entity is None or registered is self.entity):
                raise RuntimeError('Rust own Vehicle is still engine-owned')
        claim = self.compatibility._external_vehicle_motion
        if claim is not None and claim['token'] is self.claim:
            raise RuntimeError('Rust own motion claim has not retired')
        # Their entities left with the map; close() never runs against a dead space.
        self.roster = self.condition = self.turrets = None
        if self.gun is not None:
            self.gun.close()
            self.gun = None
        if self.input is not None:
            self.input.close()
            self.input = None
        self.entity_id = self.entity = self.claim = None
        if self.fire_lock is not None:
            self.fire_lock.close()
            self.fire_lock = None
        self.matrix = self.native_matrix = self.native_stabilised = None
        self._model_callback = self._model_event = self._camera_attachment = self.camera = None
        self._appearance = None
