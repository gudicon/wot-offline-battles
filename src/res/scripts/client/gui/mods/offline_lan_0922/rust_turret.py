"""Show the turrets which detonated ammunition racks threw on the Rust server.

The server freezes each flight and owns the landed obstacle. This adapter only
gives the record to the client entity which the working adapter already uses.
"""
from __future__ import print_function

from gui.mods.offline_lan_0922.entities.detached_turret import DetachedTurretPresentation
from gui.mods.offline_lan_0922.turret_obstacle_schema import normalize_proposal

RETRY_SECONDS = .25


def torn_health(constants, vehicle):
    """Prepare one Vehicle for its death without a turret; return that health.

    Stock Vehicle.isTurretDetached wants this health and its own confirmation.
    Both must be there before onHealthChanged assembles the wreck.
    """
    vehicle._Vehicle__turretDetachmentConfirmed = True
    return int(constants.SPECIAL_VEHICLE_HEALTH.TURRET_DETACHED)


def checked_turret(value):
    row = None if not isinstance(value, dict) else normalize_proposal(
        dict(value, actor_kind='bot', actor_id=value.get('vehicle_id')))
    if row is None:
        raise ValueError('invalid Rust turret')
    return row


class ThrownTurrets(object):
    def __init__(self, runtime, avatar, presentation_type=DetachedTurretPresentation):
        # The server has resolved every flight, so nothing collides here.
        self._presentation = presentation_type(
            runtime.bigworld, runtime.math, avatar, None, log=self._report)
        self._waiting = []  # [record, time of its message, next attempt].
        self.closed = False

    @staticmethod
    def _report(what, error):
        print('[Offline Rust] %s: %s' % (what, error))

    def thrown(self, value, now):
        row = checked_turret(value)
        if not self.closed:
            print('[Offline Rust] vehicle %d lost its turret: flies %.1f s' % (
                row['actor_id'], row['flight']['duration']))
            self._waiting.append([row, now, now])

    def poll(self, now, vehicle_of):
        """Show what can be shown. vehicle_of gives a drawn Vehicle or None."""
        if self.closed:
            return
        try:
            for entry in tuple(self._waiting):
                row, started, due = entry
                vehicle = vehicle_of(row['actor_id'])
                if now < due or vehicle is None:
                    continue
                entry[2] = now + RETRY_SECONDS
                plan = self._presentation.prepare_canonical(vehicle, row)
                if plan is not None and self._presentation.launch_canonical(
                        plan, row, now, now - started):
                    self._waiting.remove(entry)
            self._presentation.advance(now)
        except Exception as error:
            # A turret which cannot fly must not stop the battle.
            self._report('thrown turrets failed', error)
            self.close()

    def close(self):
        """Retire the entities. Call again while their battle space still exists."""
        self.closed, self._waiting = True, []
        try:
            self._presentation.destroy_all()
        except Exception as error:
            self._report('turret cleanup deferred to map retirement', error)
