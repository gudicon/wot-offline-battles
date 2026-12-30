"""Native presentation of map objects which the Rust server has broken.

The server alone decides what breaks. This owner replays its ordered events
through destructibles_authority.py, the working #1513 controller adapter. A
native refusal is local to one object: it is reported and never ends a session.
"""
from __future__ import print_function


class DestructibleScenery(object):
    def __init__(self, runtime, avatar):
        self._runtime, self._avatar = runtime, avatar
        self._authority = None
        self._pending, self.failures = [], 0

    def broken(self, items):
        self._pending.extend(items)

    def start(self):
        """Install the reviewed descriptor guards before the first native order."""
        if self._authority is not None:
            return
        from gui.mods.offline_lan_0922 import destructibles_authority, destructibles_compat
        destructibles_compat.install(
            self._runtime.area_destructibles, self._runtime.destructibles_cache)
        destructibles_authority.reset(self._avatar.spaceID)
        self._authority = destructibles_authority

    def poll(self):
        """Present everything received so far. Call only in a live native space."""
        if not self._pending:
            return
        self.start()
        items, self._pending = self._pending, []
        for item in items:
            try:
                self._present(item)
            except Exception as error:
                self.failures += 1
                print('[Offline Rust] destructible %s %s/%s was not presented: %s' % (
                    item['kind'], item['chunk_id'], item['item_index'], error))

    def _present(self, item):
        space, authority = self._avatar.spaceID, self._authority
        wire = (space, item['chunk_id'], item['item_index'])
        position = self._runtime.math.Vector3(*item['position'])
        kind = item['kind']
        if kind == 'tree':
            # The exporter read this identity from the reviewed map catalog.
            applied = authority.destroy_validated_tree(
                *(wire + (item['fall_yaw'], item['speed'], position)))
        elif kind == 'falling':
            applied = authority.destroy_column(
                *(wire + (item['fall_yaw'], item['speed'], position)))
        elif kind == 'module':
            applied = authority.destroy_module(
                *(wire + (item['material_kind'], position, item['shot'])))
        else:
            applied = authority.destroy_fragile(*(wire + (position, item['shot'])))
        if not applied and not authority.is_destroyed(
                item['chunk_id'], item['item_index'], item['material_kind']):
            raise RuntimeError('native controller refused the order')
