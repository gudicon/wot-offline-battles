"""Mounted devices and crew of the own Rust tank, as far as they change reloading.

The exact client computes every factor on a detached descriptor. Only devices
and skills whose reload effect the Rust server implements are accepted; the
other effects of the same devices and skills stay out of the battle.
"""
from __future__ import print_function

import copy

from gui.mods.offline_lan_0922 import loadout
from gui.mods.offline_lan_0922.critical_damage import _crew_roster
from gui.mods.offline_lan_0922.rust_development import selected_descriptor

DEVICES = ('rammer', 'ventilation')
SKILLS = ('brotherhood', 'loader_intuition', 'loader_desperado')


class _Member(object):
    def __init__(self, compact):
        self.strCD = compact


def _mount(vehicles, descriptor, names):
    named = dict((device.name, device)
                 for device in vehicles.g_cache.optionalDevices().values())
    for slot, name in enumerate(names):
        device = named.get(name)
        if device is None or not set(DEVICES).intersection(device.tags):
            raise ValueError('Rust server has no reload effect for device %s' % name)
        allowed, reason = descriptor.mayInstallOptionalDevice(device.compactDescr, slot)
        if not allowed:
            raise ValueError('client refuses device %s: %s' % (name, reason))
        descriptor.installOptionalDevice(device.compactDescr, slot)


def _train(tankmen, vehicle_type, members):
    """Build one tankman per crew slot like items.utils.generateDefaultCrew."""
    nation, vehicle = vehicle_type.id
    if len(members) != len(vehicle_type.crewRoles):
        raise ValueError('Rust crew needs %d members' % len(vehicle_type.crewRoles))
    crew = []
    for member, roles in zip(members, vehicle_type.crewRoles):
        for skill in member['skills']:
            if skill not in SKILLS:
                raise ValueError('Rust server has no reload effect for skill %s' % skill)
            if skill.startswith('loader_') and 'loader' not in roles:
                raise ValueError('%s needs a loader' % skill)
        if member['skills'] and member['level'] != tankmen.MAX_SKILL_LEVEL:
            raise ValueError('only a fully trained tankman learns skills')
        crew.append(_Member(tankmen.stripNonBattle(tankmen.generateCompactDescr(
            (nation, False, False, 0, 0, 0), vehicle, roles[0], member['level'],
            [str(skill) for skill in member['skills']], tankmen.MAX_SKILL_LEVEL))))
    return crew


def _reload_factor(descriptor, crew=None):
    """The working adapter's complete multiplier on gun.reloadTime."""
    factors = loadout.attribute_factors(descriptor, crew)
    if factors is None:
        raise ValueError('client rejected the Rust crew or devices')
    return loadout.modifiers(descriptor, factors=factors)['reload_factor']


def _perks(tankmen, descriptor, members):
    names, config, result = _crew_roster(descriptor), tankmen.getSkillsConfig(), {}
    carriers = lambda skill: [name + 'Health' for name, member in zip(names, members)
                              if skill in member['skills']]
    if carriers('loader_intuition'):
        result['intuition'] = dict(
            carriers=carriers('loader_intuition'),
            chance=float(config.getSkill('loader_intuition').chance))
    if carriers('loader_desperado'):
        perk = config.getSkill('loader_desperado')
        result['desperado'] = dict(
            carriers=carriers('loader_desperado'),
            health_share=float(perk.vehicleHealthFraction),
            reload_factor=float(perk.gunReloadTimeFactor))
    return result


def reload_loadout(vehicles, tankmen, selection, value=None):
    """Return the reload of the own tank and of a target crew.

    Without an explicit loadout both have the client's default full crew and
    no device, which is also the working adapter's Bot.
    """
    bare = selected_descriptor(vehicles, selection)
    crew_factor = _reload_factor(bare)
    if value is None:
        return dict(factor=crew_factor, crew_factor=crew_factor, perks={})
    value = copy.deepcopy(value)
    descriptor = selected_descriptor(vehicles, selection)
    _mount(vehicles, descriptor, value['devices'])
    crew = _train(tankmen, descriptor.type, value['crew'])
    return dict(factor=_reload_factor(descriptor, crew), crew_factor=crew_factor,
                perks=_perks(tankmen, descriptor, value['crew']))
