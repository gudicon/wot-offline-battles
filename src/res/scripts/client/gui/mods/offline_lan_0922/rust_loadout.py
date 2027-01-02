"""Mounted devices and crew of the own Rust tank: reload, laying, vision, driving, repair.

The exact client computes every factor on a detached descriptor. Only devices
and skills with an effect joined here are accepted; what the same crew changes
in signal range stays out of the battle. So does a reinforced suspension's
vehicleByChassisDamageFactor, which nothing in the client reads.
Grousers and driver_badRoadsKing help on medium and soft ground only, which the
server's map collision never reports.
"""
from __future__ import print_function

import copy

from gui.mods.offline_lan_0922 import loadout, spotting
from gui.mods.offline_lan_0922.critical_damage import _crew_roster
from gui.mods.offline_lan_0922.device_damage import _DEVICE_HP_SPEC, _misc_factor
from gui.mods.offline_lan_0922.equipment_mechanics import equipment_kind
from gui.mods.offline_lan_0922.rust_development import selected_descriptor
from gui.mods.offline_lan_0922.rust_equipment import (
    STUN_RESISTANCE, mounted_consumables)

# A tag, a name or a class: #1513 leaves many devices without a tag of their own.
DEVICES = ('rammer', 'ventilation', 'enhancedAimDrives', 'aimingStabilizer',
           'coatedOptics', 'stereoscope', 'camouflageNet', 'toolbox',
           'EnhancedSuspension', 'wetCombatPack_class1', 'wetCombatPack_class2',
           'carbonDioxide', 'filterCyclone', 'AntifragmentationLining')
SKILLS = {  # The role which learns a skill, or None for everybody.
    'brotherhood': None, 'camouflage': None, 'repair': None, 'loader_intuition': 'loader',
    'loader_desperado': 'loader', 'gunner_smoothTurret': 'gunner',
    'driver_smoothDriving': 'driver', 'driver_virtuoso': 'driver',
    'commander_eagleEye': 'commander', 'radioman_finder': 'radioman',
    'commander_sixthSense': 'commander', 'commander_expert': 'commander',
    'driver_rammingMaster': 'driver', 'driver_tidyPerson': 'driver',
    'gunner_sniper': 'gunner', 'gunner_rancorous': 'gunner', 'gunner_gunsmith': 'gunner',
    'loader_pedant': 'loader', 'radioman_lastEffort': 'radioman'}
# #1513 PERKS work only when they are complete.
PERKS = ('brotherhood', 'loader_intuition', 'loader_desperado', 'loader_pedant',
         'commander_sixthSense', 'commander_expert', 'driver_tidyPerson',
         'gunner_sniper', 'gunner_rancorous', 'radioman_lastEffort')
VIEW_SKILLS = ('commander_eagleEye', 'radioman_finder')


class _Member(object):
    def __init__(self, compact):
        self.strCD = compact


def has_effect(device):
    return bool(set(DEVICES).intersection(
        set(device.tags) | set((device.name, type(device).__name__))))


def _level(member, skill):
    """Trained level; only the skill learned last can be incomplete."""
    if skill not in member['skills']:
        return 0
    return member.get('last_level', 100) if skill == member['skills'][-1] else 100


def _mount(vehicles, descriptor, names, garage=False):
    named = dict((device.name, device)
                 for device in vehicles.g_cache.optionalDevices().values())
    for slot, name in enumerate(names):
        if name is None:
            continue
        device = named.get(name)
        if device is None or not (garage or has_effect(device)):
            raise ValueError('Rust server has no effect for device %s' % name)
        allowed, reason = descriptor.mayInstallOptionalDevice(device.compactDescr, slot)
        if not allowed:
            raise ValueError('client refuses device %s: %s' % (name, reason))
        descriptor.installOptionalDevice(device.compactDescr, slot)


def _train(tankmen, vehicle_type, members):
    """Build one tankman per crew slot like items.utils.generateDefaultCrew.

    A garage member also names the vehicle he is trained for and the level of
    his last skill; the client ignores a skill which does not fit his slot.
    """
    nation, vehicle = vehicle_type.id
    if len(members) != len(vehicle_type.crewRoles):
        raise ValueError('Rust crew needs %d members' % len(vehicle_type.crewRoles))
    crew = []
    for member, roles in zip(members, vehicle_type.crewRoles):
        garage = 'vehicle' in member
        for skill in () if garage else member['skills']:
            if skill not in SKILLS:
                raise ValueError('Rust server has no effect for skill %s' % skill)
            if SKILLS[skill] is not None and SKILLS[skill] not in roles:
                raise ValueError('%s needs a %s' % (skill, SKILLS[skill]))
        if not garage and member['skills'] and member['level'] != tankmen.MAX_SKILL_LEVEL:
            raise ValueError('only a fully trained tankman learns skills')
        crew.append(_Member(tankmen.stripNonBattle(tankmen.generateCompactDescr(
            (nation, False, False, 0, 0, 0), member.get('vehicle', vehicle), roles[0],
            member['level'], [str(skill) for skill in member['skills']],
            _level(member, member['skills'][-1]) if member['skills'] else
            tankmen.MAX_SKILL_LEVEL))))
    return crew


def _factors(descriptor, crew=None, consumables=(), level=None):
    """The client's factors with what works by being mounted.

    #1513 treats each given item as active, so a limiter stays out; the server
    owns its switch and the engine power of both.
    """
    factors = loadout.attribute_factors(descriptor, crew, [
        item for item in consumables
        if item is not None and equipment_kind(item) in ('fuel', 'stimulator')], crew_level=level)
    if factors is None:
        raise ValueError('client rejected the Rust crew or devices')
    return factors


def _side(descriptor, factors):
    """The working adapter's complete multipliers of one vehicle's gun.

    A stabiliser is not among them: stock reads it from the mounted descriptor.
    """
    bundle = loadout.modifiers(descriptor, factors=factors)
    return dict(
        reload=bundle['reload_factor'], turret_speed=bundle['crew_factor'],
        gun_speed=bundle['gun_rotation_factor'], dispersion=bundle['dispersion_factor'],
        aiming_time=bundle['aim_time_factor'])


def spotting_definition(descriptor, factors, camouflage_id=None):
    """Project the vision and camouflage of one vehicle with a conscious crew."""
    misc = descriptor.miscAttrs
    profile = loadout.spotting_profile(descriptor, None, factors=factors)
    view = lambda active: spotting.effective_view_range(
        descriptor.turret.circularVisionRadius, misc['circularVisionRadiusFactor'],
        profile['vision_factor'], profile['binocular_factor'], active)
    moving, still = descriptor.computeBaseInvisibility(profile['camouflage_factor'], None)
    (added, scale), (settled, settled_scale) = (
        profile['invisibility_moving'], profile['invisibility_still'])
    # Paint hides a vehicle whatever becomes of its crew.
    painted = descriptor.computeBaseInvisibility(profile['camouflage_factor'], camouflage_id)
    result = dict(
        paint=(painted[0] - moving) * scale,
        view_range=view(False), shot_factor=float(descriptor.gun.invisibilityFactorAtShot),
        # A net leaves the moving aspect in force until it has settled.
        camouflage=[(moving + added) * scale, (still + added) * scale])
    if profile['has_binoculars']:
        result['stereoscope'] = dict(value=view(True), delay_seconds=profile['binocular_delay'])
    if profile['has_camouflage_net']:
        result['net'] = dict(
            value=(still + settled) * settled_scale - result['camouflage'][1],
            delay_seconds=profile['camouflage_net_delay'])
    return result


def _carriers(descriptor, members, skill):
    rows = zip(_crew_roster(descriptor), members, descriptor.type.crewRoles)
    return [(index, name + 'Health') for index, (name, member, roles) in enumerate(rows)
            if _level(member, skill) >= (100 if skill in PERKS else 1) and
            (SKILLS[skill] is None or SKILLS[skill] in roles)]


def _alone(tankmen, descriptor, members, consumables):
    """The crew's factors when at most one member keeps a skill."""
    def factors(skill, index):
        crew = [member if position == index or skill not in member['skills'] else dict(
                    member, skills=[name for name in member['skills'] if name != skill],
                    # The skills left before an incomplete one are complete.
                    last_level=100 if skill == member['skills'][-1] else _level(
                        member, member['skills'][-1]))
                for position, member in enumerate(members)]
        return _factors(descriptor, _train(tankmen, descriptor.type, crew), consumables)
    return factors


def _repair(descriptor, members=(), alone=None):
    """The working adapter's repair speed over that of a crew without the skill.

    The skill is averaged over the whole crew, so every carrier owns a share.
    """
    result = dict(device=float(descriptor.miscAttrs.get('repairSpeedFactor', 1.)))
    carriers = _carriers(descriptor, members, 'repair')
    if carriers:
        nobody = alone('repair', None)['repairSpeed']
        result['skill'] = dict((name, alone('repair', index)['repairSpeed'] / nobody - 1.)
                               for index, name in carriers)
    return result


def _build(descriptor, tankmen=None, members=()):
    """The body which the server moves: complete mass and stronger modules."""
    health = dict((name, _misc_factor(descriptor, spec[2]))
                  for name, spec in _DEVICE_HP_SPEC.items())
    if _carriers(descriptor, members, 'loader_pedant'):
        # Several carriers do not add up.
        health['ammoBayHealth'] *= float(
            tankmen.getSkillsConfig().getSkill('loader_pedant').ammoBayHealthFactor)
    return dict(mass_kg=float(descriptor.physics['weight']),
                health=dict((name, factor) for name, factor in health.items() if factor != 1.))


def _add_spotting_skills(descriptor, members, factors, result, alone):
    """Split off what each carrier adds, so that it leaves with this crewman."""

    for skill in VIEW_SKILLS:
        carriers = _carriers(descriptor, members, skill)
        if carriers:
            nobody = alone(skill, None)['circularVisionRadius']
            result.setdefault('view_skills', []).append(dict(
                (name, alone(skill, index)['circularVisionRadius'] / nobody)
                for index, name in carriers))
    carriers = _carriers(descriptor, members, 'camouflage')
    if carriers:
        nobody = alone('camouflage', None)['camouflage']
        result['camouflage_skill'] = dict(
            (name, (alone('camouflage', index)['camouflage'] - nobody) / factors['camouflage'])
            for index, name in carriers)


def _smoothing(tankmen, descriptor, members):
    """Bloom skills which #1513's crew chain leaves to the server.

    The working adapter applies them at full level without any crew bonus. Here
    the best trained crewmen count with the level they have.
    """
    config, result = tankmen.getSkillsConfig(), {}
    for name, skill in (('turret', 'gunner_smoothTurret'), ('movement', 'driver_smoothDriving')):
        carriers = _carriers(descriptor, members, skill)
        if carriers:
            level = max(_level(members[index], skill) for index, unused in carriers)
            result[name] = dict(
                carriers=[carrier for index, carrier in carriers
                          if _level(members[index], skill) == level],
                factor=1. - level * float(
                    config.getSkill(skill).shotDispersionFactorPerLevel))
    return result


def _mobility(descriptor, factors, members=None):
    """The working adapter's derive_params factors for firm ground."""
    result = dict(resistance=float(factors['chassis/terrainResistance'][0]))
    carriers = _carriers(descriptor, members or (), 'driver_virtuoso')
    if carriers:
        result['turning'] = dict(carriers=[name for unused, name in carriers],
                                 factor=float(factors['vehicle/rotationSpeed']))
    return result


def _stun_resistance(descriptor):
    """Shares which the mounted devices take off a stun's duration and strength."""
    return [float(descriptor.miscAttrs.get(name, 0.)) for name in STUN_RESISTANCE]


def _level_increase(tankmen, descriptor, factors, members=()):
    """Levels which VehicleDescrCrew adds to everybody.

    Ventilation is a miscAttrs entry of the descriptor and the factor holds food
    only; the crew chain adds brotherhood itself.
    """
    result = float(descriptor.miscAttrs.get('crewLevelIncrease', 0.) +
                   factors['crewLevelIncrease'])
    if members and len(_carriers(descriptor, members, 'brotherhood')) == len(members):
        result += float(tankmen.getSkillsConfig().getSkill('brotherhood').crewLevelIncrease)
    return result


def _perks(tankmen, descriptor, members):
    config, result = tankmen.getSkillsConfig(), {}
    carriers = lambda skill: [name for unused, name in _carriers(descriptor, members, skill)]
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


def _talents(descriptor, tankmen=None, members=(), sight=None):
    """Skills which act on single events, and the liner's two armour factors."""
    misc = descriptor.miscAttrs
    result = dict(spall=max(1., float(misc.get('antifragmentationLiningFactor', 1.))),
                  crew_hit=float(misc.get('crewChanceToHitFactor', 1.)))
    config = None if tankmen is None else tankmen.getSkillsConfig()

    def perk(skill):
        carriers = [name for unused, name in _carriers(descriptor, members, skill)]
        return (carriers, config.getSkill(skill)) if carriers else (None, None)
    for name, skill, field in (
            ('sniper', 'gunner_sniper', 'deviceChanceToHitBoost'),
            ('tidy', 'driver_tidyPerson', 'fireStartingChanceFactor'),
            ('last_effort', 'radioman_lastEffort', 'duration')):
        carriers, numbers = perk(skill)
        if carriers:
            result[name] = dict(carriers=carriers, value=float(getattr(numbers, field)))
    carriers, numbers = perk('gunner_rancorous')
    if carriers:
        # The client's reader already made radians of the angle.
        result['designation'] = dict(carriers=carriers, seconds=float(numbers.duration),
                                     half_angle=float(numbers.sectorHalfAngle))
    carriers = _carriers(descriptor, members, 'driver_rammingMaster')
    if carriers:
        step = float(config.getSkill('driver_rammingMaster').rammingBonusFactorPerLevel)
        result['ramming'] = dict((name, step * _level(members[index], 'driver_rammingMaster'))
                                 for index, name in carriers)
    carriers = _carriers(descriptor, members, 'gunner_gunsmith')
    if carriers:
        step = float(config.getSkill('gunner_gunsmith').shotDispersionFactorPerLevel)
        result['gunsmith'] = dict((name, 1. - step * _level(members[index], 'gunner_gunsmith'))
                                  for index, name in carriers)
    if _carriers(descriptor, members, 'commander_eagleEye'):
        # The sight holds the client's factor for working optics, bonus levels included.
        perk = config.getSkill('commander_eagleEye')
        ratio = (float(perk.distanceFactorPerLevelWhenDeviceDestroyed) /
                 float(perk.distanceFactorPerLevelWhenDeviceWorking))
        result['optics'] = dict((name, (1. + (factor - 1.) * ratio) / factor)
                                for name, factor in sight['view_skills'][0].items())
    return result


def _warnings(descriptor, tankmen, members):
    """Carriers and delay of the commander's two perks, which only inform."""
    config, result = tankmen.getSkillsConfig(), {}
    for name, skill in (('sixth_sense', 'commander_sixthSense'), ('expert', 'commander_expert')):
        carriers = [carrier for unused, carrier in _carriers(descriptor, members, skill)]
        if carriers:
            result[name] = dict(carriers=carriers, delay=float(config.getSkill(skill).delay))
    return result


def bare_loadout(vehicles, descriptor, level=None):
    """A vehicle with the client's default crew and no device.

    The working adapter's Bot is the same vehicle.
    """
    factors = _factors(descriptor, level=level)
    side, sight = _side(descriptor, factors), spotting_definition(descriptor, factors)
    driving = _mobility(descriptor, factors)
    return dict(descriptor=descriptor, ammunition=None, own=side, perks={}, smoothing={},
                spotting=sight, mobility=driving, repair=_repair(descriptor),
                level_increase=_level_increase(None, descriptor, factors), build=_build(descriptor),
                stun_resistance=_stun_resistance(descriptor),
                talents=_talents(descriptor), warnings={},
                consumables=mounted_consumables(vehicles.g_cache, descriptor))


def mounted_loadout(vehicles, tankmen, selection, value=None):
    """Return the own tank with its devices and crew."""
    result = bare_loadout(vehicles, selected_descriptor(vehicles, selection))
    if value is None:
        return result
    value = copy.deepcopy(value)
    descriptor = selected_descriptor(vehicles, selection)
    _mount(vehicles, descriptor, value['devices'], value.get('garage', False))
    consumables = mounted_consumables(vehicles.g_cache, descriptor, value.get('consumables'))
    factors = _factors(
        descriptor, _train(tankmen, descriptor.type, value['crew']), consumables)
    sight = spotting_definition(descriptor, factors, value.get('camouflage_id'))
    alone = _alone(tankmen, descriptor, value['crew'], consumables)
    _add_spotting_skills(descriptor, value['crew'], factors, sight, alone)
    result.update(descriptor=descriptor, ammunition=value.get('ammunition'), own=_side(descriptor, factors), spotting=sight,
                  perks=_perks(tankmen, descriptor, value['crew']),
                  smoothing=_smoothing(tankmen, descriptor, value['crew']),
                  mobility=_mobility(descriptor, factors, value['crew']),
                  repair=_repair(descriptor, value['crew'], alone),
                  level_increase=_level_increase(
                      tankmen, descriptor, factors, value['crew']),
                  stun_resistance=_stun_resistance(descriptor),
                  talents=_talents(descriptor, tankmen, value['crew'], sight),
                  warnings=_warnings(descriptor, tankmen, value['crew']),
                  build=_build(descriptor, tankmen, value['crew']), consumables=consumables)
    return result
