"""Stock presentation of the server's view range and still-only devices."""
from __future__ import print_function

from gui.mods.offline_lan_0922.rust_tank import _vector

DEVICES = ('stereoscope', 'net')
# The working adapter's smallest view-range change worth another update.
STEP_METRES = 0.5


def checked_sight(value):
    """Validate the vision which one snapshot reports for the own tank."""
    if (not isinstance(value, dict) or not _vector((value.get('view_range'),), 1) or
            value['view_range'] < 0. or
            any(not (value.get(name) is None or isinstance(value[name], bool))
                for name in DEVICES)):
        raise ValueError('invalid Rust vision')
    return value


class OwnSight(object):
    """The minimap view circle and the optional-device slots of the own tank."""
    def __init__(self, avatar, entity):
        self.avatar, self.entity = avatar, entity
        self.failed = False
        self._radius, self._active = None, {}
        # Stock announces a device by its first status; only these two get one.
        self._devices = dict(
            ('stereoscope' if device.name == 'stereoscope' else 'net', int(device.id[1]))
            for device in entity.typeDescriptor.optionalDevices
            if device is not None and device.name in ('stereoscope', 'camouflageNet'))

    def present(self, value):
        """A stock panel failure ends this feed, not the battle."""
        if self.failed:
            return
        try:
            radius = value['view_range']
            if self._radius is None or abs(radius - self._radius) > STEP_METRES:
                self.avatar.syncVehicleAttrs({'circularVisionRadius': radius})
                self._radius = radius
            for name, identity in self._devices.items():
                active = value[name]
                if active is not None and self._active.get(name) is not active:
                    self.avatar.updateVehicleOptionalDeviceStatus(
                        self.entity.id, identity, active)
                    self._active[name] = active
        except Exception as error:
            self.failed = True
            print('[Offline Rust] own vision feed failed: %s' % error)
