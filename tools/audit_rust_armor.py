"""Capture armour, HE blast and range cases from the working combat_rules.

Synthetic shells and plates exercise the laws only; no coefficient here is a
vehicle resource. The Rust port replays this corpus.
"""
import argparse
import json
import math
from pathlib import Path
import random
import sys
from types import SimpleNamespace as Object

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'src/res/scripts/client'))
from gui.mods.offline_lan_0922 import combat_rules

KINDS = ('ARMOR_PIERCING', 'ARMOR_PIERCING_CR', 'ARMOR_PIERCING_HE',
         'HOLLOW_CHARGE', 'HIGH_EXPLOSIVE')
VERDICTS = ('ricochet', 'resisted', 'pierced')


def shell_pair(generator, kind):
    wire = dict(kind=kind, caliber=generator.choice([20., 37., 76., 122., 152.]),
                damage=generator.uniform(20., 500.), devices=1.,
                piercing=[generator.uniform(30., 250.), 0.])
    wire['piercing'][1] = wire['piercing'][0] * generator.uniform(.5, 1.)
    shell = dict(kind=kind, caliber=wire['caliber'], damage=(wire['damage'], 1.))
    if kind == 'HIGH_EXPLOSIVE':
        explosion = dict(radius=generator.uniform(.3, 4.),
                         damage_factor=generator.uniform(.3, .6),
                         absorption_factor=generator.uniform(.5, 1.5),
                         edge_damage_factor=generator.uniform(.05, .3))
        wire['explosion'] = explosion
        shell.update(explosionRadius=explosion['radius'],
                     explosionDamageFactor=explosion['damage_factor'],
                     explosionDamageAbsorptionFactor=explosion['absorption_factor'],
                     explosionEdgeDamageFactor=explosion['edge_damage_factor'])
    shot = dict(shell=shell, piercingPower=tuple(wire['piercing']), maxDistance=720.)
    return wire, shot


def material_pair(generator, kind_id):
    if generator.random() < .08:
        return None, None
    structural = generator.random() < .5
    track = not structural and generator.random() < .5
    wire = dict(armor=generator.choice([0., 5., 8., 16., 40., 100., generator.uniform(1., 200.)]),
                vehicle_damage_factor=1. if structural else 0.,
                use_hit_angle=not track, may_ricochet=not track and generator.random() < .9,
                collide_once_only=track,
                check_caliber_for_ricochet=generator.random() < .85,
                check_caliber_for_hit_angle_norm=generator.random() < .85)
    return wire, dict(
        kind=kind_id, armor=wire['armor'], vehicleDamageFactor=wire['vehicle_damage_factor'],
        useHitAngle=wire['use_hit_angle'], mayRicochet=wire['may_ricochet'],
        collideOnceOnly=wire['collide_once_only'],
        checkCaliberForRichet=wire['check_caliber_for_ricochet'],
        checkCaliberForHitAngleNorm=wire['check_caliber_for_hit_angle_norm'],
        useAntifragmentationLining=True)


def plates(generator, limit):
    wires, hits = [], []
    distance = generator.uniform(.01, 1.)
    kinds = {}
    for _ in range(generator.randint(1, 5)):
        # Repeated kinds keep one material, as in a real component table.
        component, kind = generator.randrange(3), generator.randrange(1, 4)
        wire, material = kinds.setdefault((component, kind), material_pair(generator, kind))
        cosine = generator.choice([1., generator.uniform(0., .12), generator.uniform(.1, 1.),
                                   generator.uniform(.3, .4)])
        wires.append(dict(distance=distance, angle_cos=cosine, component=component,
                          kind=kind, material=wire))
        hits.append(Object(dist=distance, hitAngleCos=cosine, matInfo=material,
                           compName=component))
        distance += generator.uniform(0., limit)
    return wires, hits


def capture():
    generator = random.Random(922)
    contacts, blasts, ranges = [], [], []
    for index in range(320):
        wire, shot = shell_pair(generator, KINDS[index % len(KINDS)])
        layers, hits = plates(generator, .3)
        distance = generator.choice([20., 100., generator.uniform(100., 719.), 720.])
        factor, multiplier = generator.uniform(.75, 1.25), generator.choice([1., .75])
        loss = generator.choice([0., generator.uniform(0., 60.)])
        base = combat_rules.range_piercing(shot, distance) * multiplier * factor
        contact = combat_rules.resolve_armor_contact(
            shot, distance, hits, pierce_loss=loss, penetration_factor=factor,
            base_penetration_multiplier=multiplier)
        contacts.append(dict(
            shell=wire, base=base, loss=loss, hits=layers,
            contact=None if contact is None else dict(
                verdict=VERDICTS[contact['result']], distance=contact['distance'],
                accumulated_loss=contact['accumulated_loss'],
                effective_armor=contact['effective_armor'], piercing=contact['piercing'])))
        ranges.append(dict(piercing=wire['piercing'], distance=distance,
                           result=combat_rules.range_piercing(shot, distance)))
    for _ in range(160):
        wire, shot = shell_pair(generator, 'HIGH_EXPLOSIVE')
        layers, hits = plates(generator, .8)
        length = generator.uniform(1., 5.)
        direction = [generator.gauss(0., 1.) for _ in range(3)]
        norm = math.sqrt(sum(v * v for v in direction))
        start = [generator.uniform(-5., 5.) for _ in range(3)]
        end = [start[i] + direction[i] / norm * length for i in range(3)]
        offset = generator.uniform(0., .5)
        burst = [start[i] + direction[i] / norm * offset for i in range(3)]
        rolled = float(generator.randint(20, 600))
        contact = combat_rules.he_blast_contact(shot, burst, start, end, hits, rolled)
        blasts.append(dict(
            shell=wire, burst=burst, start=start, end=end, rolled=rolled, hits=layers,
            contact=None if contact is None else dict(
                damage=contact['damage'], distance=contact['distance'],
                point=list(contact['point']))))
    return dict(source='existing Python combat_rules; synthetic inputs',
                contacts=contacts, ranges=ranges, blasts=blasts)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    with args.output.open('w', newline='\n', encoding='utf-8') as stream:
        json.dump(capture(), stream, separators=(',', ':'), allow_nan=False)
        stream.write('\n')
