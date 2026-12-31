"""Mount the exact client's consumables and present their server-owned charges."""
from __future__ import print_function

import math

from gui.mods.offline_lan_0922.equipment_mechanics import (
    default_bot_consumables, project_equipment)
from gui.mods.offline_lan_0922.rust_critical import CREW, DEVICES
from gui.mods.offline_lan_0922.rust_tank import _integer

# The working adapter mounts these when there is no garage vehicle to ask.
OWN_NAMES = ('smallrepairkit', 'smallmedkit', 'handextinguishers')
KINDS = ('repairkit', 'medkit', 'extinguisher')


def kit_definition(contract):
    """Project one reviewed equipment contract onto the server's consumable."""
    if contract['kind'] not in KINDS:
        raise ValueError('Rust server has no effect for %s' % contract['name'])
    reuse = contract['reuseCount']
    return dict(
        id=contract['id'], kind=contract['kind'],
        # reuseCount counts uses after the first charge; negative is unlimited.
        uses=None if reuse < 0 else reuse + 1,
        cooldown_us=int(round(contract['cooldownSeconds'] * 1000000.)),
        automatic=contract['autoactivate'], whole=contract['repairAll'],
        bonus=contract['bonusValue'], fire_chance=contract['fireStartingChanceFactor'])


def own_contracts(cache):
    named = dict((descriptor.name.lower(), descriptor)
                 for descriptor in cache.equipments().values())
    return [project_equipment(named[name]) for name in OWN_NAMES]


def crew_kits(cache):
    """The working adapter's fixed Bot loadout."""
    return [kit_definition(contract) for contract in default_bot_consumables(cache)]


def checked_equipment(value):
    """Validate the charges and cooldowns of one snapshot."""
    if not isinstance(value, list) or len(value) > 3:
        raise ValueError('invalid Rust equipment')
    for row in value:
        if (not isinstance(row, dict) or not _integer(row.get('id')) or
                not _integer(row.get('cooldown_us')) or
                not (row.get('uses') is None or _integer(row.get('uses')))):
            raise ValueError('invalid Rust equipment')
    return value


class OwnEquipment(object):
    """Stock consumable slots and their activation for one own Vehicle."""
    def __init__(self, runtime, avatar, entity, session):
        self.avatar, self.entity, self.session = avatar, entity, session
        self._stages = runtime.constants.EQUIPMENT_STAGES
        contracts = own_contracts(runtime.vehicles.g_cache)
        self.kits = [kit_definition(contract) for contract in contracts]
        self._mounted = dict((contract['id'], contract) for contract in contracts)
        self._shown = {}

    def _echo(self, row):
        """The stock (quantity, stage, seconds) of one server charge."""
        if row['uses'] == 0:
            return 0, int(self._stages.EXHAUSTED), 0
        if row['cooldown_us']:
            return 1, int(self._stages.COOLDOWN), int(math.ceil(row['cooldown_us'] / 1000000.))
        return 1, int(self._stages.READY), 0

    def present(self, rows):
        """Publish transitions only: stock counts the seconds down itself, and
        an identical update resets its open device selector."""
        for row in checked_equipment(rows):
            quantity, stage, seconds = self._echo(row)
            if self._shown.get(row['id']) == (quantity, stage):
                continue
            compact = self._mounted[row['id']]['compactDescr']
            self.avatar.updateVehicleAmmo(self.entity.id, compact, quantity, stage, seconds)
            self._shown[row['id']] = (quantity, stage)

    def activate(self, code):
        """Send one stock activation code: equipment ID and chosen extra."""
        kit, index = code & 65535, code >> 16
        contract = self._mounted.get(kit)
        if contract is None:
            raise ValueError('native consumable is not mounted on the Rust tank')
        selected = None
        if contract['kind'] != 'extinguisher' and not contract['repairAll']:
            extras = self.entity.typeDescriptor.extras
            selected = str(extras[index].name) if 0 <= index < len(extras) else None
            crew = selected is not None and selected[:-len('Health')].rstrip('0123456789') in CREW
            if selected not in DEVICES and not crew:
                raise ValueError('native consumable names no device or crewman')
        return self.session.use_equipment(kit, selected)
