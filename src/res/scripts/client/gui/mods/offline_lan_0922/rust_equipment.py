"""Mount the exact client's consumables and present their server-owned charges."""
from __future__ import print_function

import math

from gui.mods.offline_lan_0922.equipment_mechanics import (
    default_bot_consumables, equipment_kind, project_equipment)
from gui.mods.offline_lan_0922.rust_critical import CREW, DEVICES
from gui.mods.offline_lan_0922.rust_tank import _integer

# The working adapter mounts these when there is no garage vehicle to ask.
OWN_NAMES = ('smallrepairkit', 'smallmedkit', 'handextinguishers')
KINDS = ('repairkit', 'medkit', 'extinguisher', 'fuel', 'rpm_limiter', 'stimulator')


# Duration and strength, in the order of the server's pair.
STUN_RESISTANCE = ('stunResistanceDuration', 'stunResistanceEffect')


def kit_definition(contract, item):
    """Project one client consumable and its reviewed contract onto the server's."""
    if contract['kind'] not in KINDS:
        raise ValueError('Rust server has no effect for %s' % contract['name'])
    reuse = contract['reuseCount']
    return dict(
        id=contract['id'], kind=contract['kind'],
        # reuseCount counts uses after the first charge; negative is unlimited.
        uses=None if reuse < 0 else reuse + 1,
        cooldown_us=int(round(contract['cooldownSeconds'] * 1000000.)),
        automatic=contract['autoactivate'], whole=contract['repairAll'],
        bonus=contract['bonusValue'], fire_chance=contract['fireStartingChanceFactor'],
        power=contract['enginePowerFactor'], engine_wear=contract['engineHpLossPerSecond'],
        stun_resistance=[float(getattr(item, name, 0.)) for name in STUN_RESISTANCE])


def mounted_consumables(cache, descriptor, names=None):
    """Return the client's consumables by name, as its garage would accept them.

    None is an empty slot.
    """
    named = dict((item.name.lower(), item) for item in cache.equipments().values())
    mounted = []
    for name in OWN_NAMES if names is None else names:
        if name is None:
            mounted.append(None)
            continue
        item = named.get(name.lower())
        if item is None or equipment_kind(item) not in KINDS:
            raise ValueError('Rust server has no effect for consumable %s' % name)
        if (not item.checkCompatibilityWithVehicle(descriptor)[0] or not all(
                item.checkCompatibilityWithOther(other) for other in mounted if other is not None)):
            raise ValueError('client refuses consumable %s' % name)
        mounted.append(item)
    return mounted


def crew_kits(cache):
    """The working adapter's fixed Bot loadout."""
    items = cache.equipments()
    return [kit_definition(contract, items[contract['id']])
            for contract in default_bot_consumables(cache)]


def checked_equipment(value):
    """Validate the charges and cooldowns of one snapshot."""
    if not isinstance(value, list) or len(value) > 3:
        raise ValueError('invalid Rust equipment')
    for row in value:
        if (not isinstance(row, dict) or not _integer(row.get('id')) or
                not _integer(row.get('cooldown_us')) or
                not isinstance(row.get('active'), bool) or
                not (row.get('uses') is None or _integer(row.get('uses')))):
            raise ValueError('invalid Rust equipment')
    return value


class OwnEquipment(object):
    """Stock consumable slots and their activation for one own Vehicle."""
    def __init__(self, runtime, avatar, entity, session, consumables):
        self.avatar, self.entity, self.session = avatar, entity, session
        self._stages = runtime.constants.EQUIPMENT_STAGES
        mounted = [item for item in consumables if item is not None]
        contracts = [project_equipment(item) for item in mounted]
        self._empty = [slot for slot, item in enumerate(consumables) if item is None]
        self.kits = [kit_definition(contract, item)
                     for contract, item in zip(contracts, mounted)]
        self._mounted = dict((contract['id'], contract) for contract in contracts)
        self._shown = {}
        self._slots = 0  # Stock appends each first update to its panel.

    def _echo(self, row):
        """The stock (quantity, stage, seconds) of one server charge."""
        if row['uses'] == 0:
            return 0, int(self._stages.EXHAUSTED), 0
        if row['active']:
            # A trigger item in this stage sends its bare ID to be switched off.
            return 1, int(self._stages.PREPARING), 0
        if row['cooldown_us']:
            return 1, int(self._stages.COOLDOWN), int(math.ceil(row['cooldown_us'] / 1000000.))
        return 1, int(self._stages.READY), 0

    def _publish_empty_slots(self):
        while self._slots in self._empty:
            self.avatar.updateVehicleAmmo(self.entity.id, 0, 0, 0, 0)
            self._slots += 1

    def present(self, rows):
        """Publish transitions only: stock counts the seconds down itself, and
        an identical update resets its open device selector."""
        for row in checked_equipment(rows):
            if row['id'] not in self._shown:
                self._publish_empty_slots()
                self._slots += 1
            quantity, stage, seconds = self._echo(row)
            if self._shown.get(row['id']) == (quantity, stage):
                continue
            compact = self._mounted[row['id']]['compactDescr']
            self.avatar.updateVehicleAmmo(self.entity.id, compact, quantity, stage, seconds)
            self._shown[row['id']] = (quantity, stage)
        self._publish_empty_slots()

    def activate(self, code):
        """Send one stock activation code: equipment ID and chosen extra."""
        kit, index = code & 65535, code >> 16
        contract = self._mounted.get(kit)
        if contract is None:
            raise ValueError('native consumable is not mounted on the Rust tank')
        if contract['kind'] == 'rpm_limiter':
            return self.session.use_equipment(kit, None, bool(index))
        selected = None
        if contract['kind'] != 'extinguisher' and not contract['repairAll']:
            extras = self.entity.typeDescriptor.extras
            selected = str(extras[index].name) if 0 <= index < len(extras) else None
            crew = selected is not None and selected[:-len('Health')].rstrip('0123456789') in CREW
            if selected not in DEVICES and not crew:
                raise ValueError('native consumable names no device or crewman')
        return self.session.use_equipment(kit, selected)
