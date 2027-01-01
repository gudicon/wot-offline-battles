"""Read the crew, devices, consumables and shells of the player's garage vehicle.

The Rust server moves one prepared profile, so the garage vehicle must mount
exactly its modules. What has no joined effect yet stays mounted and is named
in the log instead of keeping the player out of the battle.
"""
from __future__ import print_function

from gui.mods.offline_lan_0922 import loadout
from gui.mods.offline_lan_0922.equipment_mechanics import equipment_kind
from gui.mods.offline_lan_0922.rust_development import descriptor_selection
from gui.mods.offline_lan_0922.rust_equipment import KINDS
from gui.mods.offline_lan_0922.rust_loadout import SKILLS, has_effect


def _member(tankman):
    descriptor = tankman.descriptor
    return dict(level=int(descriptor.roleLevel), vehicle=int(descriptor.vehicleTypeID),
                skills=[str(name) for name in descriptor.skills],
                last_level=int(descriptor.lastSkillLevel))


def garage_loadout(items, vehicles, selection):
    """Return the loadout of the one garage vehicle which the profile describes."""
    found = [item for item in items if str(item.descriptor.type.name) == selection['vehicle']]
    if len(found) != 1:
        raise ValueError('the garage has no %s of this Rust profile' % selection['vehicle'])
    item, = found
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
    return dict(
        garage=True, crew=crew,
        devices=[None if device is None else device.name for device in devices],
        consumables=[None if value is None or value in unjoined else value.name
                     for value in consumables],
        ammunition=dict((int(shell.intCD), max(0, int(shell.count))) for shell in item.shells),
        ignored=sorted(set(ignored)))
