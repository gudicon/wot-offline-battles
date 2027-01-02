"""What the commander of the own Rust tank notices: Sixth Sense and Expert.

The server tells when an enemy sees the tank and how every vehicle's modules
are; both perks only decide what of it this client shows.
"""
from __future__ import print_function

from gui.mods.offline_lan_0922.battle_feedback import (
    SixthSenseController, VehicleStatePresenter)
from gui.mods.offline_lan_0922.rust_critical import extra_index


class OwnInsight(object):
    def __init__(self, runtime, avatar, warnings, roster):
        self.runtime, self.avatar, self.roster = runtime, avatar, roster
        self._warnings = warnings
        self._alive, self._out = False, ()
        self._told = self.closed = False  # Stock knows that an expert is aboard.
        self._target = self._signature = None
        self._target_id = 0
        self._due = 0.
        self._now = 0.
        self._sense = None
        if 'sixth_sense' in warnings:
            self._sense = SixthSenseController(
                runtime.bigworld.callback, runtime.bigworld.cancelCallback,
                lambda: self, lambda: self._awake('sixth_sense'),
                lambda: self._alive, lambda: not self.closed,
                VehicleStatePresenter(avatar.guiSessionProvider, runtime.vehicle_view_state))

    def _awake(self, name):
        warning = self._warnings.get(name)
        return warning is not None and bool(set(warning['carriers']) - set(self._out))

    def update(self, entity, observed, alive, crew_out, now):
        """One snapshot of the own tank in a running battle."""
        if self.closed:
            return
        self._alive, self._out, self._now = alive, tuple(crew_out), now
        try:
            if self._sense is not None and alive:
                self._sense.observe(observed is True, now)
            if 'expert' in self._warnings:
                self._examine(entity)
        except Exception as error:
            self.close()
            print('[Offline Rust] commander perks failed: %s' % error)

    def _examine(self, entity):
        if not self._told and self._alive:
            self._told = True
            # #1513 reads floatArgs[0] before it dispatches this status.
            self.avatar.updateVehicleMiscStatus(
                entity.id, self.runtime.constants.VEHICLE_MISC_STATUS
                .OTHER_VEHICLE_DAMAGED_DEVICES_VISIBLE, 1, (0.,))
        target = self._target
        if target is None:
            return
        vehicle, state = target.vehicle, target.state
        if (vehicle is None or state['health'] <= 0 or not self._alive or
                not self._awake('expert')):
            self.monitor(0)
            return
        if self._now < self._due:
            return
        critical = state['critical']
        damaged = list(critical['critical']) + (['fire'] if critical['burning'] else [])
        signature = tuple(
            tuple(sorted(extra_index(vehicle.typeDescriptor, name) for name in names))
            for names in (damaged, critical['destroyed']))
        if signature != self._signature:
            self._signature = signature
            self.avatar.showOtherVehicleDamagedDevices(self._target_id, *signature)

    def monitor(self, engine_id):
        """The cell half of stock's mailbox: the vehicle under the sight, or 0."""
        if engine_id and engine_id == self._target_id:
            return True
        previous, self._target_id = self._target_id, 0
        self._target = self._signature = None
        if previous:
            self.avatar.guiSessionProvider.shared.feedback.hideVehicleDamagedDevices(previous)
        if engine_id <= 0:
            return True
        if self.closed or not self._alive or not self._awake('expert'):
            return False
        for target in self.roster.vehicles.values():
            if target.engine_id == engine_id and not target.ally:
                self._target, self._target_id = target, engine_id
                self._due = self._now + self._warnings['expert']['delay']
                return True
        return False

    def close(self):
        """Nothing may be told after the Avatar and its battle are gone."""
        self.closed = True
        self._target, self._target_id = None, 0
        if self._sense is not None:
            self._sense.reset()
