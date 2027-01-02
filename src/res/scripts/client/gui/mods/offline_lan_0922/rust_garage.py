"""Read the crew, devices, consumables and shells of the player's garage vehicle.

The Rust server moves one prepared profile, so the garage vehicle must mount
exactly its modules. `ProfileRequest` has the starter build that profile first. What has no joined effect yet stays mounted and is named
in the log instead of keeping the player out of the battle.
"""
from __future__ import print_function

import json
import os

from gui.mods.offline_lan_0922 import loadout
from gui.mods.offline_lan_0922.equipment_mechanics import equipment_kind
from gui.mods.offline_lan_0922.rust_development import descriptor_selection
from gui.mods.offline_lan_0922.rust_equipment import KINDS
from gui.mods.offline_lan_0922.rust_loadout import SKILLS, has_effect
from gui.mods.offline_lan_0922.rust_paint import garage_outfit


def _member(tankman):
    descriptor = tankman.descriptor
    return dict(level=int(descriptor.roleLevel), vehicle=int(descriptor.vehicleTypeID),
                skills=[str(name) for name in descriptor.skills],
                last_level=int(descriptor.lastSkillLevel))


def _garage_vehicle(items, name):
    found = [item for item in items if str(item.descriptor.type.name) == name]
    if len(found) != 1:
        raise ValueError('the garage has no %s of this Rust profile' % name)
    return found[0]


class ProfileRequest(object):
    """Name the mounted modules to the starter and wait until its server has them.

    The starter owns a new empty directory for each run, so a file there is
    always of this run. Both files appear complete, by a rename.
    """
    REQUEST, REPLY = 'garage-selection.json', 'garage-profile.json'

    def __init__(self, scenario, items):
        self._identity, self._directory = scenario['map_identity'], scenario['exchange']
        self._selection = descriptor_selection(
            _garage_vehicle(items, scenario['vehicle']).descriptor)
        path = os.path.join(self._directory, self.REQUEST)
        with open(path + '.new', 'w') as stream:
            json.dump(self._selection, stream)
        os.rename(path + '.new', path)

    def poll(self):
        """Return the scenario of the prepared server, or None while it is built."""
        path = os.path.join(self._directory, self.REPLY)
        if not os.path.isfile(path):
            return None
        with open(path) as stream:
            reply = json.load(stream)
        if reply.get('error'):
            raise ValueError('no Rust profile for the garage vehicle: %s' % reply['error'])
        return dict(map_identity=self._identity, selection=reply['selection'], garage=True)


def garage_loadout(items, vehicles, selection, arena_type):
    """Return the loadout of the one garage vehicle which the profile describes."""
    item = _garage_vehicle(items, selection['vehicle'])
    mounted = descriptor_selection(item.descriptor)
    if mounted != selection:
        raise ValueError('the garage vehicle mounts other modules than the Rust profile: %s' % (
            ', '.join('%s %r instead of %r' % (key, mounted[key], selection[key])
                      for key in sorted(selection) if mounted[key] != selection[key])))
    crew = [tankman for unused, tankman in sorted(item.crew, key=lambda slot: slot[0])]
    if None in crew or len(crew) != len(item.descriptor.type.crewRoles):
        raise ValueError('the garage vehicle has no complete crew')
    crew = [_member(tankman) for tankman in crew]
    devices = list(item.descriptor.optionalDevices)
    # An empty slot reads back as 0 and keeps its place on the panel.
    compacts = [int(value) for value in item.equipment.regularConsumables.getIntCDs(0)]
    consumables = [loadout._artefact(value, vehicles) for value in compacts]
    if any(compact and value is None for compact, value in zip(compacts, consumables)):
        raise ValueError('a mounted garage consumable is unavailable')
    unjoined = [value for value in consumables
                if value is not None and equipment_kind(value) not in KINDS]
    ignored = ([name for member in crew for name in member['skills'] if name not in SKILLS] +
               [device.name for device in devices
                if device is not None and not has_effect(device)] +
               [value.name for value in unjoined])
    # Stock counts the first paint of any season, whatever map is played.
    paint = item.getBonusCamo()
    return dict(
        garage=True, crew=crew, outfit=garage_outfit(item, arena_type),
        camouflage_id=None if paint is None else int(paint.id),
        devices=[None if device is None else device.name for device in devices],
        consumables=[None if value is None or value in unjoined else value.name
                     for value in consumables],
        ammunition=dict((int(shell.intCD), max(0, int(shell.count))) for shell in item.shells),
        ignored=sorted(set(ignored)))
