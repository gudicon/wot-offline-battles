"""Export base capture references from the working LAN server's own law.

Synthetic vehicles enter, leave, get hurt and die around both circles. They are
not captures of a battle.
"""
import argparse
import json
from pathlib import Path
import random
import sys
from types import SimpleNamespace as Object

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'server'))
import lan_battle_server as source  # noqa: E402

BASES = {1: [(200., 100.)], 2: [(-150., -80.)]}


def battle(rng):
    """One server with the methods of the law and only the state they use."""
    teams = dict((number, rng.choice((1, 2))) for number in range(1, 9))
    statistics = {}
    server = Object(
        tick=0, battle_result=None, capture_bases=BASES, bot_states={}, players={},
        base_captured_team=0, capture_threat_bases={1: [], 2: []},
        capture_contributors={1: {}, 2: {}}, capture_cursors={1: 0, 2: 0},
        capture_invaders={1: set(), 2: set()},
        capture_attempt_participants={1: set(), 2: set()},
        rules_state=dict(bases=dict((str(team), dict(
            points=0, time_left=0., invaders=0, stopped=False)) for team in (1, 2))),
        _combat_accepting=lambda: True,
        _capture_vehicle_key=source.BattleState._capture_vehicle_key,
        _statistics_row=lambda *actor: statistics.setdefault(
            actor, dict(capture_points=0, dropped_capture_points=0)))
    server._finish_battle = lambda *result: setattr(server, 'battle_result', result)

    def place(number):
        if rng.random() < .25:
            return [round(rng.uniform(-400., 400.), 2) for _ in 'xz']
        x, z = BASES[3 - teams[number]][0]
        return [round(middle + rng.uniform(-42., 42.), 2) for middle in (x, z)]

    def bases():
        return [[state[key] for key in ('points', 'time_left', 'invaders')]
                for state in (server.rules_state['bases'][str(team)] for team in (1, 2))]
    living = sorted(rng.sample(sorted(teams), rng.randint(1, 8)))
    for number in living:
        x, z = place(number)
        server.bot_states[number] = dict(
            id=number, team=teams[number], alive=True, world_pose=True, x=x, z=z)
    steps, previous = [], None
    for _ in range(140):
        hurt = []
        for number in living:
            state, chance = server.bot_states[number], rng.random()
            if chance < .03:
                state['x'], state['z'] = place(number)
            elif chance < .04:
                hurt.append(number)
                source.BattleState._drop_capture_for_vehicle(server, 'bot', number)
            elif chance < .043:
                state['alive'] = False
        after_hurt = bases() if hurt else None
        server.tick += source.TICK_HZ
        source.BattleState._update_capture(server)
        present = [[number, teams[number], server.bot_states[number]['x'],
                    server.bot_states[number]['z']]
                   for number in living if server.bot_states[number]['alive']]
        # Null repeats the vehicles of the second before.
        steps.append([hurt, after_hurt, None if present == previous else present, bases(),
                      server.battle_result])
        previous = present
        if server.battle_result is not None:
            break
    return steps


def capture():
    rng = random.Random(20270102)
    return dict(source='working Python LAN server capture law; synthetic vehicles',
                bases=[BASES[1][0], BASES[2][0]], battles=[battle(rng) for _ in range(16)])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    args.output.write_text(json.dumps(capture(), separators=(',', ':')) + '\n', newline='\n')
