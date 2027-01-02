"""Native presentation of map objects which the Rust server has broken.

The server alone decides what breaks. This owner replays its ordered events
through destructibles_authority.py, the working #1513 controller adapter. A
native refusal is local to one object: it is reported and never ends a session.
"""
from __future__ import print_function


class DestructibleScenery(object):
    """Owns the reviewed native guards for one map.

    start() runs before the map loads, so chunk loading already passes the
    guards and no catalog is parsed during play. bind() follows native
    promotion, stop() follows the map's retirement.
    """
    def __init__(self, runtime, map_name):
        self._runtime, self._map_name = runtime, map_name
        self._avatar = self._authority = self._sensor = None
        self._pending, self.failures = [], 0

    def start(self):
        from gui.mods.offline_lan_0922 import (
            destructibles_authority, destructibles_compat, destructibles_sensor,
            prebaked_destructibles)
        destructibles_compat.install(
            self._runtime.area_destructibles, self._runtime.destructibles_cache)
        self._authority, self._sensor = destructibles_authority, destructibles_sensor
        # The guards prove a tree's native identity against this catalog.
        catalog = prebaked_destructibles.load_catalog(self._map_name)
        if catalog is None:
            raise ValueError('installed destructible catalog lacks this map')
        self._sensor.set_catalog(catalog)

    def bind(self, avatar):
        self._avatar = avatar
        self._sensor.reset(avatar.spaceID)

    def stop(self):
        sensor, self._sensor = self._sensor, None
        self._avatar, self._pending = None, []
        if sensor is not None:
            sensor.reset()
            sensor.set_catalog(None)

    def broken(self, items):
        self._pending.extend(items)

    def poll(self):
        """Present everything received so far. Call only in a live native space."""
        if not self._pending or self._avatar is None:
            return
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
            order = wire + (item['fall_yaw'], item['speed'], position)
            applied = authority.destroy_validated_tree(*order)
            if applied and authority.ensure_tree_presentation(*order) == 'pending':
                raise RuntimeError('native animation did not start')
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
