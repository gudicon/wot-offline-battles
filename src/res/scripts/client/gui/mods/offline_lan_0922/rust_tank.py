"""Main-thread protocol-6 tank control and authoritative presentation.

No BigWorld imports, local vehicle solver, prediction or worker process. The
server supplies the reviewed model origin; the caller owns native readiness.
"""
from __future__ import print_function
import math

try:
    integer_types = (int, long)
except NameError:
    integer_types = (int,)


# A newer aim supersedes the last one, so a fast client need not send every frame.
AIM_SECONDS = 0.025


def _integer(value, minimum=0):
    return (not isinstance(value, bool) and isinstance(value, integer_types)
            and minimum <= value <= 0xffffffffffffffff)


def _vector(value, width=3):
    return (isinstance(value, (tuple, list)) and len(value) == width and
            all(not isinstance(v, bool) and isinstance(v, integer_types + (float,))
                and not math.isnan(v) and not math.isinf(v) for v in value))


def _burst_place(index, count):
    """Whether index lies inside a group of count rounds of one trigger."""
    return _integer(index) and _integer(count) and index < count


def checked_gun_state(value):
    burst = value.get('burst') if isinstance(value, dict) else None
    counters = ('selected', 'clip', 'remaining_us', 'reload_us', 'revision', 'reload_cycle')
    if (not isinstance(value, dict) or
            not all(_integer(value.get(name)) for name in counters) or
            not isinstance(value.get('ammunition'), list) or
            not all(_integer(count) for count in value['ammunition']) or
            value['selected'] >= len(value['ammunition']) or
            (burst is not None and (
                not isinstance(burst, dict) or
                not _burst_place(burst.get('next'), burst.get('count'))))):
        raise ValueError('invalid authoritative gun state')
    return value


def checked_ram(value):
    """Return one ram's losses by server vehicle identity."""
    vehicles = value.get('vehicles') if isinstance(value, dict) else None
    if (not isinstance(vehicles, list) or len(vehicles) != 2 or
            not _vector(value.get('position')) or
            not _vector([value.get('closing_speed')], 1)):
        raise ValueError('invalid Rust ram')
    for loss in vehicles:
        if not isinstance(loss, dict) or any(
                not _integer(loss.get(name)) or loss[name] < 0
                for name in ('vehicle_id', 'damage', 'health', 'revision')):
            raise ValueError('invalid Rust ram loss')
    return dict((loss['vehicle_id'], loss) for loss in vehicles)


def checked_battle(value):
    """Validate whether this battle runs yet, and its remaining seconds."""
    if (not isinstance(value, dict) or not isinstance(value.get('started'), bool) or
            (value.get('seconds_left') is not None) != value['started'] or
            (value['started'] and (not _vector((value['seconds_left'],), 1) or
                                   value['seconds_left'] < 0.)) or
            (value.get('countdown') is not None and (
                value['started'] or not _vector((value['countdown'],), 1) or
                not 0. <= value['countdown'] <= 60.))):
        raise ValueError('invalid Rust battle state')
    return value


def checked_credit(value):
    """Validate what one vehicle did for its team without the last blow."""
    if (not isinstance(value, dict) or
            value.get('merit') not in ('spotted', 'track', 'stun', 'radio') or
            any(not _integer(value.get(name), low) for name, low in (
                ('vehicle_id', 1), ('target_id', 1), ('damage', 0)))):
        raise ValueError('invalid Rust credit')
    return value


def checked_broken(items):
    """Validate one ordered batch of destroyed map objects."""
    if not isinstance(items, list):
        raise ValueError('invalid Rust destruction batch')
    for item in items:
        module = isinstance(item, dict) and item.get('kind') == 'module'
        if (not isinstance(item, dict) or
                item.get('kind') not in ('fragile', 'module', 'falling', 'tree') or
                not _integer(item.get('chunk_id')) or not _integer(item.get('item_index')) or
                module != _integer(item.get('material_kind')) or
                not _vector(item.get('position')) or
                not _vector((item.get('fall_yaw'), item.get('speed')), 2) or
                not isinstance(item.get('shot'), bool)):
            raise ValueError('invalid Rust destruction')
    return items


def checked_condition(value):
    """Validate the own armour owner's health; None on a server without one."""
    if value is not None and (
            not isinstance(value, dict) or
            any(not _integer(value.get(name)) for name in ('id', 'health', 'max_health', 'revision'))
            or not 0 <= value['health'] <= value['max_health'] or not value['max_health'] or
            not (value.get('drowning_us') is None or _integer(value['drowning_us']))):
        raise ValueError('invalid own vehicle condition')
    return value


def checked_vehicle(value, map_identity):
    if (not isinstance(value, dict) or not _integer(value.get('id'), 1) or
            not _integer(value.get('generation'), 1) or
            not _integer(value.get('owner_id'), 1) or
            not _integer(value.get('physics_time_us')) or
            not _integer(value.get('input_sequence')) or
            not _integer(value.get('aim_sequence')) or
            ((value.get('gun_angles') is None) != (value.get('aim_sequence') == 0)) or
            (value.get('gun_angles') is not None and not _vector(value['gun_angles'], 2)) or
            value.get('map_identity') != map_identity or
            not isinstance(value.get('engine_enabled'), bool) or
            not isinstance(value.get('observed', False), bool) or
            value.get('status') not in ('active', 'faulted') or
            not isinstance(value.get('selection'), dict) or
            not _vector(value.get('model_origin_from_core')) or
            not _vector(value.get('center')) or
            not _vector(value.get('linear_velocity')) or
            not _vector(value.get('track_scroll'), 2) or
            not _vector(value.get('angular_velocity'))):
        raise ValueError('invalid authoritative tank snapshot')
    for name in ('basis', 'presentation_basis'):
        basis = value.get(name)
        if not (isinstance(basis, list) and len(basis) == 3 and
                all(_vector(row) for row in basis)):
            raise ValueError('invalid authoritative tank %s' % name)
    if value.get('gun_state') is not None:
        checked_gun_state(value['gun_state'])
    checked_condition(value.get('condition'))
    return value


class TankSession(object):
    """Poll once per rendered frame; callbacks run only on that thread.

    Keyboard changes supersede unsent keyboard state. Reliable take/release
    commands retain the connection's ordering. Held input stays held on Rust.
    """
    def __init__(self, connection, map_identity, presentation):
        self.connection = connection
        self.map_identity = dict(map_identity)
        self.presentation = presentation
        self.vehicle = None
        self._generation = 0
        self._sequence = 0
        self._desired = (0, None)
        self._sent = None
        self._aim_sequence = 0
        self._aim_desired = self._aim_sent = self._laying = None
        self._aim_time = float('-inf')
        self._time_us = -1
        self._take_request = None
        self._release_request = None
        self._gun_requests = {}
        self.closed = False
        self.finished = False  # The server announced how this battle ended.
        self.battle = dict(started=False, seconds_left=None)
        self.errors = []

    @property
    def owned(self):
        welcome = self.connection.welcome
        return (self.vehicle is not None and welcome is not None and
                self.vehicle['owner_id'] == welcome['player_id'])

    @property
    def destroyed(self):
        condition = None if self.vehicle is None else self.vehicle.get('condition')
        return condition is not None and condition['health'] == 0

    def _ready(self):
        welcome = self.connection.welcome
        if (welcome is None or 'tank_control_v2' not in welcome.get('capabilities', ())
                or welcome.get('map_identity') != self.map_identity):
            raise ValueError('matching standalone tank capability is not ready')

    def take(self, build=None, vehicle_id=None):
        """Take the named or a free tank, with the body of its mounted devices if given."""
        self._ready()
        if self._take_request is None and self.vehicle is None:
            self._take_request = self.connection.request(
                'take_tank', **dict((name, value) for name, value in (
                    ('build', build), ('vehicle_id', vehicle_id)) if value is not None))
        return self._take_request

    def set_controls(self, signals, engine_enabled=None):
        if (not _integer(signals) or signals & ~0x3f or
                (engine_enabled is not None and not isinstance(engine_enabled, bool))):
            raise ValueError('invalid standalone tank input')
        self._desired = (signals, engine_enabled)

    def set_aim(self, turret_yaw, gun_pitch, laying=None):
        """Measured gun angles, and where the sight points for a hull which follows it."""
        if not _vector((turret_yaw, gun_pitch), 2):
            raise ValueError('invalid native gun angles')
        self._ready()
        if 'tank_aim_v2' not in self.connection.welcome.get('capabilities', ()):
            raise ValueError('standalone tank aiming capability is not ready')
        self._aim_desired, self._laying = (turret_yaw, gun_pitch), laying

    def _gun_request(self, kind, **fields):
        """Queue one reliable gun operation for the current owned generation."""
        if (self.closed or not self.owned or self._release_request is not None or
                self.finished or self.vehicle['status'] != 'active'):
            return None
        request_id = self.connection.request(kind, generation=self._generation, **fields)
        self._gun_requests[request_id] = kind
        return request_id

    def configure_gun(self, fit):
        """Arm the own tank with its mounted gun, devices and crew."""
        self._ready()
        if 'tank_gun_v19' not in self.connection.welcome.get('capabilities', ()):
            raise ValueError('standalone tank gun capability is not ready')
        return self._gun_request('tank_gun', fit=fit)

    def configure_crews(self, vehicle_ids, fit, gunnery, profile):
        """Arm the server's crews in these equal vehicles."""
        return self._gun_request('crew_gun', vehicle_ids=list(vehicle_ids), fit=fit,
                                 gunnery=gunnery, profile=profile)

    def use_equipment(self, equipment_id, selected, active=None):
        """Use a consumable, or switch one which stays on."""
        return self._gun_request('tank_equipment', id=equipment_id, selected=selected,
                                 active=active)

    def change_gun_setting(self, setting):
        return self._gun_request('tank_gun_setting', setting=setting)

    def switch_siege(self, enabled):
        return self._gun_request('tank_siege', enabled=enabled)

    def fire(self, selected, trigger):
        return self._gun_request('tank_fire', selected=selected, trigger=trigger)

    def focus_lost(self):
        self.set_controls(0, self._desired[1])

    def set_movement(self, signals):
        # PERIOD can synchronously publish keyboard state before the first
        # explicit engine-enable request has left the main-thread queue.
        self.set_controls(signals, self._desired[1])

    def release(self):
        if self.owned and self._release_request is None:
            self._release_request = self.connection.request(
                'release_tank', generation=self._generation)
        return self._release_request

    def _received(self):
        try:
            return self.connection.poll()
        except Exception:
            # The room ends the server soon after the result. The battle stays
            # on the screen until the room takes its players back.
            if not self.finished:
                raise
            return []

    def poll(self, now):
        if self.closed:
            return []
        try:
            messages = self._received()
            for message in messages:
                kind = message['type']
                if kind == 'tank_spawn':
                    vehicle = checked_vehicle(message.get('vehicle'), self.map_identity)
                    if vehicle['generation'] <= self._generation:
                        continue
                    self.presentation.remove()
                    self._generation = vehicle['generation']
                    self._sequence = 0
                    self._aim_sequence = 0
                    self._aim_desired = self._aim_sent = self._laying = None
                    self._time_us = vehicle['physics_time_us']
                    self._sent = None
                    self._gun_requests = {}
                    self._take_request = None
                    self.finished = False
                    self.battle = checked_battle(message.get('battle'))
                    self.vehicle = vehicle
                    self.presentation.spawn(vehicle)
                    self.presentation.update(vehicle, 0.0, now)
                    self.presentation.vehicles_updated(
                        message.get('vehicles'), vehicle['id'], 0.0, now)
                elif kind == 'snapshot' and message.get('vehicle') is not None:
                    vehicle = checked_vehicle(message['vehicle'], self.map_identity)
                    if (self.vehicle is None or vehicle['generation'] != self._generation
                            or vehicle['physics_time_us'] <= self._time_us):
                        continue
                    if (vehicle['owner_id'] != self.vehicle['owner_id'] or
                            vehicle['id'] != self.vehicle['id'] or
                            vehicle['selection'] != self.vehicle['selection'] or
                            vehicle['model_origin_from_core'] !=
                            self.vehicle['model_origin_from_core']):
                        raise ValueError('tank identity changed inside a generation')
                    interval = (vehicle['physics_time_us'] - self._time_us) / 1000000.0
                    self.presentation.update(vehicle, interval, now)
                    self.vehicle = vehicle
                    self._time_us = vehicle['physics_time_us']
                    self.battle = checked_battle(message.get('battle'))
                    self.presentation.vehicles_updated(
                        message.get('vehicles'), vehicle['id'], interval, now)
                    if message.get('bases') is not None:
                        self.presentation.bases_updated(message['bases'])
                elif kind == 'tank_removed' and message.get('generation') == self._generation:
                    self.presentation.remove()
                    self.vehicle = None
                    self._release_request = None
                    self._desired = (0, None)
                    self._aim_desired = self._aim_sent = self._laying = None
                elif kind == 'projectile_launch':
                    if self._shown_round(message.get('projectile')):
                        if not _burst_place(message.get('burst_index'),
                                            message.get('burst_count')):
                            raise ValueError('invalid Rust burst round')
                        self.presentation.projectile_launched(message)
                elif kind == 'projectile_ricochet':
                    ricochet = message.get('ricochet')
                    if isinstance(ricochet, dict) and self._shown_round(ricochet.get('projectile')):
                        self.presentation.projectile_ricocheted(ricochet)
                elif kind == 'projectile_terminal':
                    if self._shown_round(message.get('terminal')):
                        self.presentation.projectile_ended(message['terminal'])
                elif kind == 'vehicle_ram':
                    if (self.vehicle is not None and
                            message.get('generation') == self._generation):
                        self.presentation.vehicles_rammed(message.get('ram'))
                elif kind == 'vehicle_critical':
                    if (self.vehicle is not None and
                            message.get('generation') == self._generation):
                        self.presentation.vehicle_suffered(
                            message.get('aftermath'), message.get('attacker_id'))
                elif kind == 'vehicle_turret':
                    if (self.vehicle is not None and
                            message.get('generation') == self._generation):
                        self.presentation.turret_thrown(message.get('turret'), now)
                elif kind == 'vehicle_credit':
                    if (self.vehicle is not None and
                            message.get('generation') == self._generation):
                        self.presentation.vehicle_credited(message.get('credit'))
                elif kind == 'battle_result':
                    if (self.vehicle is not None and
                            message.get('generation') == self._generation):
                        self.finished = True
                        self.presentation.battle_finished(message.get('result'))
                elif kind == 'destructibles_broken':
                    if (self.vehicle is not None and
                            message.get('generation') == self._generation):
                        self.presentation.scenery_broken(checked_broken(message.get('items')))
                elif (kind == 'reply' and message.get('request_id') in self._gun_requests and
                        self._gun_reply(message)):
                    pass
                elif kind == 'reply' and message.get('ok') is False:
                    if message.get('request_id') == self._take_request:
                        self._take_request = None
                    if message.get('request_id') == self._release_request:
                        self._release_request = None
                    # Input already on the wire when the tank died or its battle
                    # ended is expected.
                    if message.get('code') != 'tank_destroyed':
                        self.errors.append(message)
                        self.errors = self.errors[-32:]
                elif kind == 'tank_fault' and message.get('generation') == self._generation:
                    self.errors.append(message)
                    self.errors = self.errors[-32:]
            self.presentation.poll(now)
            if self.connection.closed and not self.finished:
                self.close()
            elif (self.owned and self._release_request is None and
                  not self.destroyed and not self.finished and
                  self.vehicle['status'] == 'active'):
                signals, engine = self._desired
                if engine is None:
                    engine = self.vehicle['engine_enabled']
                state = (signals, engine)
                if state != self._sent:
                    self._sequence += 1
                    self.connection.request('tank_input', generation=self._generation,
                                            sequence=self._sequence, signals=signals,
                                            engine_enabled=engine)
                    self._sent = state
                # Later rounds of a burst leave along the client's present ray.
                aim = (self._aim_desired, self.presentation.burst_ray(), self._laying)
                burst = self._aim_sent is not None and self._aim_sent[1] is not None
                waits = ((aim[1] is not None) == burst and
                         0. <= now - self._aim_time < AIM_SECONDS)
                if self._aim_desired is not None and aim != self._aim_sent and not waits:
                    self._aim_sequence += 1
                    fields = {} if aim[1] is None else dict(trigger=aim[1])
                    if aim[2] is not None:
                        fields['laying'] = aim[2]
                    self.connection.request('tank_aim', generation=self._generation,
                                            sequence=self._aim_sequence,
                                            gun_angles=self._aim_desired, **fields)
                    self._aim_sent, self._aim_time = aim, now
            return messages
        except Exception:
            self.close()
            raise

    def _shown_round(self, value):
        """Accept the rounds of this generation, whoever fired them."""
        identity = value.get('round') if isinstance(value, dict) else None
        return (self.vehicle is not None and isinstance(identity, dict) and
                identity.get('generation') == self._generation)

    def _gun_reply(self, message):
        """Return whether the owner settled this answer without an error."""
        kind = self._gun_requests.pop(message['request_id'])
        if message.get('gun_state') is not None:
            checked_gun_state(message['gun_state'])
        return self.presentation.gun_replied(kind, message)

    def close(self):
        self.closed = True
        self.vehicle = None
        try:
            self.presentation.remove()
        finally:
            self.connection.close()


class AvatarInput(object):
    """Scoped #1513 PlayerAvatar.moveVehicle(flags, isKeyDown) replacement.

    The controlled Avatar sends keyboard state directly to Rust. Its old native
    filter and protocol-5 mailbox are never called. Other Avatars keep their
    original method. Installation requires an already admitted presentation.
    """
    def __init__(self, avatar, session):
        if not session.owned:
            raise ValueError('Rust tank must be admitted before binding input')
        self.avatar = avatar
        self.session = session
        self.avatar_type = type(avatar)
        self.original = self.avatar_type.moveVehicle
        original = self.original

        def move(instance, flags, is_key_down):
            if instance is not avatar:
                return original(instance, flags, is_key_down)
            if getattr(instance, '_PlayerAvatar__isOnArena', False) and session.owned:
                # WASD and cruise control. Blocked tracks only keep the hull
                # from turning by itself.
                session.presentation.tracks_blocked(bool(int(flags) & 64))
                session.set_movement(int(flags) & 0x3f)
            else:
                session.focus_lost()
            return None
        self.wrapper = move
        self.avatar_type.moveVehicle = move
        self.closed = False

    def close(self):
        if self.closed:
            return
        self.closed = True
        self.session.focus_lost()
        current = self.avatar_type.__dict__.get('moveVehicle')
        if current is self.wrapper:
            self.avatar_type.moveVehicle = self.original


class AvatarFireLock(object):
    """Block only this Avatar's shoot entry before native timers/effects.

    isGunLocked is also a stock aiming/control-mode lock, so it cannot serve
    as a fire-only gate. The owner clears locked once Rust answers for a gun.
    """
    def __init__(self, avatar):
        self.avatar_type = type(avatar)
        self.original = self.avatar_type.shoot
        original = self.original
        gate = self

        def shoot(instance, isRepeat=False):
            if instance is avatar and gate.locked and not gate.closed:
                return False
            return original(instance, isRepeat)

        self.wrapper = shoot
        self.locked = True
        self.closed = False
        self.avatar_type.shoot = shoot

    def close(self):
        if self.closed:
            return
        self.closed = True
        if self.avatar_type.__dict__.get('shoot') is self.wrapper:
            self.avatar_type.shoot = self.original


class BindingPresentation(object):
    """Use the existing authoritative remote-vehicle presentation boundary.

    model_origin_from_core comes from the server's configured COM producer.
    An optional explicit expectation checks the selected native presentation;
    it never substitutes for a missing server field.
    """
    def __init__(self, binding, entity_id, selection, model_origin_from_core=None):
        if model_origin_from_core is not None and not _vector(model_origin_from_core):
            raise ValueError('explicit model origin is required')
        self.binding = binding
        self.entity_id = entity_id
        self.selection = dict(selection)
        self._expected_origin = (None if model_origin_from_core is None else
                                 tuple(model_origin_from_core))
        self.origin = self._expected_origin
        self.active = False

    def spawn(self, vehicle):
        if vehicle['selection'] != self.selection:
            raise ValueError('presentation selection differs from Rust tank')
        origin = vehicle.get('model_origin_from_core')
        if not _vector(origin):
            raise ValueError('server model origin is required')
        if self._expected_origin is not None and tuple(origin) != self._expected_origin:
            raise ValueError('presentation model origin differs from Rust tank')
        self.origin = tuple(origin)
        self.active = True

    def update(self, vehicle, interval, now):
        if not self.active:
            return
        position, rotation = self.pose(vehicle)
        self.binding.set_vehicle_pose(self.entity_id, position, rotation,
                                      relax_time=interval, now=now)

    def pose(self, vehicle):
        basis = vehicle['presentation_basis']
        forward = basis[2]
        rotation = (math.atan2(basis[0][1], basis[1][1]),
                    math.atan2(-forward[1], math.hypot(forward[0], forward[2])),
                    math.atan2(forward[0], forward[2]))
        position = tuple(vehicle['center'][axis] + sum(
            self.origin[row] * basis[row][axis] for row in range(3))
                         for axis in range(3))
        return position, rotation

    def burst_ray(self):
        return None

    def projectile_launched(self, message):
        """Shot visuals belong to a presentation with a native gun owner."""

    def projectile_ricocheted(self, ricochet):
        """See projectile_launched."""

    def projectile_ended(self, terminal):
        """See projectile_launched."""

    def vehicles_rammed(self, ram):
        """Both sides of a ram belong to the native own presentation."""

    def vehicle_suffered(self, aftermath, attacker):
        """Fire damage and repairs belong to the native own presentation."""

    def turret_thrown(self, turret, now):
        """Torn turrets belong to the native own presentation."""

    def vehicle_credited(self, credit):
        """Ribbons belong to the native own presentation."""

    def tracks_blocked(self, blocked):
        pass

    def scenery_broken(self, items):
        """Map objects belong to the native own presentation."""

    def vehicles_updated(self, states, own_id, interval, now):
        """Other vehicles belong to the native own presentation."""

    def gun_replied(self, kind, message):
        return message.get('ok') is True

    def remove(self):
        self.active = False

    def poll(self, now):
        pass


class CameraAttachment(object):
    """Own one reviewed ArcadeCamera.vehicleMProv assignment reversibly.

    The caller supplies an initialized arcade camera, after its stock setup.
    This does not initialize an Avatar or select a stock control mode.
    """
    def __init__(self, camera, provider, restore_provider=None):
        self.camera = camera
        self.provider = provider
        self.previous = (camera.vehicleMProv if restore_provider is None
                         else restore_provider)
        self.closed = False

    def attach(self):
        self.camera.vehicleMProv = self.provider
        if self.camera.vehicleMProv is not self.provider:
            raise RuntimeError('arcade camera rejected Rust presentation')

    def close(self):
        if self.closed:
            return
        if self.camera.vehicleMProv is self.provider:
            self.camera.vehicleMProv = self.previous
            if self.camera.vehicleMProv is not self.previous:
                raise RuntimeError('arcade camera rejected provider restoration')
        self.closed = True


class FactoryPresentation(BindingPresentation):
    """Own a RemoteVehicleFactory actor through asynchronous model loading.

    The factory must already be installed in the current map. Descriptor,
    properties belong to the explicitly selected tank. The origin comes from
    its server snapshot. Poll every rendered frame, including frames without
    new network snapshots.
    Shared factory resources stay with the map owner, which calls destroy_all
    only after this actor and its camera have been released.
    """
    def __init__(self, binding, factory, descriptor, properties, selection,
                 model_origin_from_core=None, load_timeout=None, camera=None):
        BindingPresentation.__init__(
            self, binding, None, selection, model_origin_from_core)
        if (isinstance(load_timeout, bool) or
                not isinstance(load_timeout, integer_types + (float,)) or
                math.isnan(load_timeout) or math.isinf(load_timeout) or
                load_timeout <= 0):
            raise ValueError('positive finite presentation load timeout required')
        self.factory = factory
        self.descriptor = descriptor
        self.properties = properties
        self.load_timeout = load_timeout
        self.camera = camera
        self.attachment = None
        self.ready = False
        self._deadline = None

    def spawn(self, vehicle):
        self.remove()
        BindingPresentation.spawn(self, vehicle)
        # Reserve all owner state before create: resource completion may run
        # synchronously. The factory owns callback fencing by entity identity.
        self.ready = False
        self._deadline = None
        try:
            position, rotation = self.pose(vehicle)
            self.entity_id = self.factory.create(
                self.descriptor, self.properties, position, rotation)
        except Exception:
            self.active = False
            raise

    def poll(self, now):
        if not self.active:
            return
        error = self.factory.error(self.entity_id)
        if error is not None:
            raise RuntimeError('Rust tank presentation load failed: %s' % error)
        if self.ready:
            if not self.factory.is_ready(self.entity_id):
                raise RuntimeError('Rust tank presentation lost its native model')
            return
        if self._deadline is None:
            self._deadline = now + self.load_timeout
        if self.factory.is_ready(self.entity_id):
            entity = self.factory.get(self.entity_id)
            if self.camera is not None:
                # Keep ownership before the native setter, including when it
                # raises after assignment or restoration itself needs retry.
                self.attachment = CameraAttachment(self.camera, entity.model.matrix)
                self.attachment.attach()
            self.ready = True
        elif now >= self._deadline:
            raise RuntimeError('Rust tank presentation load timed out')

    def remove(self):
        self.active = False
        self.ready = False
        if self.attachment is not None:
            self.attachment.close()
            self.attachment = None
        if self.entity_id is not None:
            # Preserve the exact id after a failed native teardown so close()
            # can retry without orphaning the factory's remaining resources.
            self.factory.destroy(self.entity_id)
            self.entity_id = None
        self._deadline = None
