"""Explicit, process-local standalone development scenario and fitting."""
from __future__ import print_function

import copy
import json

from gui.mods.offline_lan_0922.rust_client import CLIENT_BUILD
from gui.mods.offline_lan_0922.vehicle_configuration import (
    _mounted_component, _require_installed, is_standard_battle_vehicle)

MODE = 'rust_development'
SCENARIO_ENV = 'OFFLINE_LAN_0922_RUST_SCENARIO'


def scenario_from_profile(profile, loadout=None, garage=False):
    if (not isinstance(profile, dict) or
            profile.get('format') != 'wot-selected-tank-profile-v1' or
            profile.get('client_build') != CLIENT_BUILD or
            profile.get('state_scope') != 'controlled_development_scenario'):
        raise ValueError('explicit controlled Rust tank profile required')
    scenario = dict(map_identity=profile.get('map_identity'),
                    selection=profile.get('selection'))
    if loadout is not None:
        scenario['loadout'] = loadout
    if garage:
        scenario['garage'] = True
    return checked_scenario(scenario)


def _checked_loadout(value):
    """Shape only; the exact client decides what fits the vehicle."""
    if (not isinstance(value, dict) or
            set(value) - set(('consumables',)) != set(('devices', 'crew'))):
        raise ValueError('Rust loadout needs devices and crew')
    names = lambda row: isinstance(row, list) and all(
        isinstance(name, type(u'')) and name for name in row) and len(set(row)) == len(row)
    if not names(value['devices']) or len(value['devices']) > 3:
        raise ValueError('invalid Rust optional devices')
    consumables = value.get('consumables', [])
    if not names(consumables) or len(consumables) > 3:
        raise ValueError('invalid Rust consumables')
    if not isinstance(value['crew'], list) or not value['crew']:
        raise ValueError('explicit Rust crew required')
    for member in value['crew']:
        if (not isinstance(member, dict) or set(member) != set(('level', 'skills')) or
                type(member['level']) is not int or not 50 <= member['level'] <= 100 or
                not names(member['skills'])):
            raise ValueError('invalid Rust crew member')


def _checked_identity(identity):
    if (not isinstance(identity, dict) or set(identity) != set(('client_build', 'map')) or
            identity.get('client_build') != CLIENT_BUILD or
            not isinstance(identity.get('map'), type(u'')) or
            not identity['map'] or any(c in identity['map'] for c in '/\\.')):
        raise ValueError('exact Rust map identity required')


def checked_scenario(value):
    if not isinstance(value, dict):
        raise ValueError('Rust scenario must be an object')
    identity, selection = value.get('map_identity'), value.get('selection')
    _checked_identity(identity)
    if 'exchange' in value:
        # The modules are still unknown: the garage names them first.
        if (set(value) != set(('map_identity', 'vehicle', 'exchange')) or
                any(not isinstance(value[key], type(u'')) or not value[key]
                    for key in ('vehicle', 'exchange'))):
            raise ValueError('a Rust garage request needs a vehicle and an exchange directory')
        return copy.deepcopy(value)
    keys = set(('vehicle', 'chassis', 'engine', 'fuel_tank', 'radio', 'turrets'))
    if not isinstance(selection, dict) or set(selection) != keys:
        raise ValueError('complete Rust module selection required')
    for key in keys - set(('turrets',)):
        if not isinstance(selection[key], type(u'')) or not selection[key]:
            raise ValueError('Rust module name required: %s' % key)
    turrets = selection['turrets']
    if not isinstance(turrets, list) or not turrets:
        raise ValueError('explicit Rust turret/gun selection required')
    for pair in turrets:
        if (not isinstance(pair, dict) or set(pair) != set(('turret', 'gun')) or
                any(not isinstance(pair[k], type(u'')) or not pair[k]
                    for k in ('turret', 'gun'))):
            raise ValueError('invalid Rust turret/gun selection')
    result = dict(map_identity=identity, selection=selection)
    if 'loadout' in value:
        _checked_loadout(value['loadout'])
        result['loadout'] = value['loadout']
    if 'garage' in value:
        if value['garage'] is not True or 'loadout' in value:
            raise ValueError('a Rust scenario takes either the garage or a loadout')
        result['garage'] = True
    return copy.deepcopy(result)


def load_scenario(environ):
    raw = environ.get(SCENARIO_ENV, '')
    if not raw or len(raw) > 16384:
        raise ValueError('bounded process-local Rust scenario required')
    return checked_scenario(json.loads(raw))


def descriptor_selection(descriptor):
    """Name the mounted modules, including both members of every turret slot.

    The client's names are byte strings; a selection read from JSON has text.
    """
    text = type(u'')
    return dict(vehicle=text(descriptor.type.name),
                chassis=text(descriptor.chassis.name), engine=text(descriptor.engine.name),
                fuel_tank=text(descriptor.fuelTank.name), radio=text(descriptor.radio.name),
                turrets=[dict(turret=text(_mounted_component(descriptor, 'turret', i).name),
                              gun=text(_mounted_component(descriptor, 'gun', i).name))
                         for i in range(len(descriptor.type.turrets))])


def selected_descriptor(vehicles, selection):
    """Construct a detached descriptor; never mutate the persistent garage."""
    descriptor = vehicles.VehicleDescr(typeName=selection['vehicle'])
    vehicle_type = descriptor.type
    if not is_standard_battle_vehicle(vehicle_type):
        raise ValueError('Rust selection is not a standard battle vehicle')

    def choose(candidates, name):
        matches = [c for c in candidates if c.name == name]
        if len(matches) != 1:
            raise ValueError('Rust module is missing or ambiguous: %s' % name)
        return matches[0]

    for key, candidates, mounted in (
            ('chassis', vehicle_type.chassis, 'chassis'),
            ('engine', vehicle_type.engines, 'engine'),
            ('fuel_tank', vehicle_type.fuelTanks, 'fuelTank'),
            ('radio', vehicle_type.radios, 'radio')):
        component = choose(candidates, selection[key])
        descriptor.installComponent(component.compactDescr, 0)
        _require_installed(None, descriptor, component, mounted)
    if len(vehicle_type.turrets) != len(selection['turrets']):
        raise ValueError('Rust turret slot count differs from client')
    for position, pair in enumerate(selection['turrets']):
        turret = choose(vehicle_type.turrets[position], pair['turret'])
        gun = choose(turret.guns, pair['gun'])
        descriptor.installTurret(turret.compactDescr, gun.compactDescr, position)
        _require_installed(None, descriptor, turret, 'turret', position)
        _require_installed(None, descriptor, gun, 'gun', position)
    # Later installation may rebuild descriptor components. Check the final
    # selected names.
    if descriptor_selection(descriptor) != selection:
        raise ValueError('final client fitting differs from Rust selection')
    return descriptor
