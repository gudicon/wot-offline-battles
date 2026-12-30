"""Export ram references from the working tank_collision.py and battle_runtime.py.

Synthetic boxes, masses and motions exercise the existing laws only. They are
neither vehicle resources nor captures of native #1513 rams.
"""
import argparse
import json
from pathlib import Path
import random
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / 'src/res/scripts/client'), str(ROOT / 'tools')]
from audit_rust_hull_contact import body, tank
from gui.mods.offline_lan_0922 import tank_collision
from gui.mods.offline_lan_0922.battle_runtime import BattleRuntime


def capture():
    rng, cases = random.Random(20261231), []
    shapes = [[rng.uniform(.8, 1.9), rng.uniform(1.6, 3.8), 0., rng.uniform(1.4, 2.6)]
              for _ in range(8)]
    while len(cases) < 300:
        a, b = [body(rng, rng.choice(shapes)) for _ in range(2)]
        first, second = tank(1, a), tank(2, b)
        point = BattleRuntime._ram_obb_overlap_point(first, second)
        contact = tank_collision.obb_impact_contact(
            first['x'], first['z'], first['yaw'], a['shape'], a['velocity'],
            second['x'], second['z'], second['yaw'], b['shape'], b['velocity'])
        case = dict(bodies=[a, b], normal=contact and contact[:2], point=point)
        if contact is not None:
            armor = [rng.uniform(5., 60.), rng.uniform(5., 60.)]
            closing = tank_collision.planar_closing_speed(
                a['velocity'], b['velocity'], contact)
            other, own = tank_collision.ram_damage(
                closing, a['mass'], b['mass'], *armor)
            case.update(armor=armor, closing=closing, damage=[own, other])
        elif len(cases) % 4:
            continue
        cases.append(case)
    return dict(source='existing Python ram laws; synthetic inputs', cases=cases)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    with args.output.open('w', newline='\n', encoding='utf-8') as stream:
        json.dump(capture(), stream, separators=(',', ':'), allow_nan=False)
        stream.write('\n')
