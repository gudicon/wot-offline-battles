"""The paint and the gun marks which vehicles of a Rust battle wear.

Paint is the client's own outfit for the season of the arena. The own vehicle
takes it from the garage; the others take what their players told the room.
Crews have neither. A paint which cannot be read leaves the vehicle bare.
"""
from __future__ import print_function

import base64


def _season(arena_type):
    from items.components.c11n_constants import SeasonType
    return int(SeasonType.fromArenaKind(arena_type.vehicleCamouflageKind))


def _bare(error):
    print('[Offline Rust] a vehicle stays without its paint: %s' % error)
    return ''


def garage_outfit(item, arena_type):
    """The outfit of the garage vehicle; stock has already expanded its style."""
    try:
        return item.getOutfit(_season(arena_type)).strCompactDescr or ''
    except Exception as error:
        return _bare(error)


def room_paints(rows, vehicles, arena_type):
    """Return {vehicle id: (outfit, marks)} of the players in the room's start message."""
    result = {}
    for row in rows:
        outfit = ''
        try:
            encoded = (row.get('outfits') or {}).get(str(_season(arena_type)))
            if encoded:
                outfit = base64.b64decode(encoded.encode('ascii'))
        except Exception as error:
            outfit = _bare(error)
        result[vehicles[str(row['id'])]] = (outfit, int(row.get('marks_on_gun') or 0))
    return result


def wear(properties, paint):
    """Put one (outfit, marks) pair into the properties of a new Vehicle."""
    properties['publicInfo'].update(outfit=paint[0], marksOnGun=paint[1])
    return properties
