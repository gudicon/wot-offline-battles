"""The hull which follows the sight: autorotation and siege mode.

The Rust server turns and leans the hull. The exact client names the limits of
its mounted vehicle and where the sight points, and presents the server's mode.
"""
from __future__ import print_function
import math

from gui.mods.offline_lan_0922.rust_tank import _integer

SIEGE_STATES = (0, 1, 2, 3)  # VEHICLE_SIEGE_STATE; the odd ones are switching.
BLOCK_TRACKS = 64  # PlayerAvatar.moveVehicle flag.


def _microseconds(seconds):
    return int(round(float(seconds) * 1000000.0))


def modes(descriptor):
    """The travel and the siege descriptor; the second is None without the mode."""
    if not descriptor.hasSiegeMode:
        return descriptor, None
    return descriptor.defaultVehicleDescr, descriptor.siegeVehicleDescr


def siege_definition(descriptor):
    """Project what siege mode changes, or None for an ordinary vehicle."""
    travel, siege = modes(descriptor)
    if siege is None:
        return None
    switch = descriptor.type.siegeModeParams
    angles = descriptor.type.hullAimingParams['pitch']['wheelsCorrectionAngles']
    limits = siege.gun.pitchLimits['absolute']
    return dict(
        switch_on_us=_microseconds(switch['switchOnTime']),
        switch_off_us=_microseconds(switch['switchOffTime']),
        engine_damaged=float(switch['engineDamageCoeff']),
        speed=[float(now) / float(before) for now, before in zip(
            siege.physics['speedLimits'], travel.physics['speedLimits'])],
        reload=float(siege.gun.reloadTime) / float(travel.gun.reloadTime),
        gun_pitch=[float(limits[0]), float(limits[1])],
        lean=[float(angles['pitchMin']), float(angles['pitchMax'])])


def yaw_limits(descriptor):
    limits = descriptor.gun.turretYawLimits
    return None if limits is None else [float(value) for value in tuple(limits)[:2]]


def checked_siege(value):
    if value is not None and (
            not isinstance(value, list) or len(value) != 2 or value[0] not in SIEGE_STATES or
            not _integer(value[1]) or (value[0] % 2 == 1) != (value[1] > 0)):
        raise ValueError('invalid Rust siege state')
    return value


class SiegePresenter(object):
    """Publish each change of one vehicle's mode once."""
    def __init__(self, binding):
        self.binding = binding
        self.shown = 0  # A new Vehicle stands in travel mode.

    def show(self, entity_id, value):
        """Return whether the vehicle changed its mode now."""
        if checked_siege(value) is None or value[0] == self.shown:
            return False
        self.shown = value[0]
        self.binding.update_vehicle_siege_state(entity_id, value[0], value[1] / 1000000.0)
        return True


class SightFollower(object):
    """Where the sight of the own tank points, for the hull behind the gun."""
    def __init__(self, runtime, avatar):
        self.runtime, self.avatar = runtime, avatar
        self.point = None
        self.blocked = False  # The player holds the tracks.

    def track(self, point):
        self.point = None if point is None else tuple(point)

    def laying(self, entity, matrix, rotation):
        """World direction of the shot which reaches the tracked point.

        #1513 getShotAngles adds the drop of the shell and answers in the frame
        of the vehicle's matrix, beyond every limit of the gun.
        """
        descriptor, rotator = entity.typeDescriptor, self.avatar.gunRotator
        if self.point is None or (
                descriptor.gun.turretYawLimits is None and not descriptor.hasSiegeMode):
            return None
        yaw, pitch = self.runtime.get_shot_angles(
            descriptor, self.runtime.math.Matrix(matrix),
            (rotator.turretYaw, rotator.gunPitch), self.runtime.math.Vector3(*self.point))[:2]
        level = math.cos(pitch)
        local = (math.sin(yaw) * level, -math.sin(pitch), math.cos(yaw) * level)
        handler = self.avatar.inputHandler
        return dict(direction=list(_turned(local, rotation)),
                    turns=bool(handler.getAutorotation()) and not self.blocked)


def _turned(vector, rotation):
    """A vector of the hull in the world; rotation is (roll, pitch, yaw)."""
    x, y, z = vector
    roll, pitch, yaw = rotation
    x, y = x * math.cos(roll) - y * math.sin(roll), x * math.sin(roll) + y * math.cos(roll)
    y, z = y * math.cos(pitch) - z * math.sin(pitch), y * math.sin(pitch) + z * math.cos(pitch)
    return (x * math.cos(yaw) + z * math.sin(yaw), y, z * math.cos(yaw) - x * math.sin(yaw))
