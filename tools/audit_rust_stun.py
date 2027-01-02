"""Export stun references from the working adapter's stun_mechanics.py.

That module belongs to a later upstream commit than this tree, so it is read
from Git history. Synthetic shells and configurations exercise its law only;
they are neither client data nor captures of a native #1513 stun.
"""
import argparse
import json
from pathlib import Path
import random
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ('513e5435:src/res/scripts/client/gui/mods/offline_lan_0922/'
          'stun_mechanics.py')
# Rust field: the source's shell field or stat.
SHELL = dict(radius='stunRadius', duration='stunDuration', strength='stunFactor',
             guaranteed_duration='guaranteedStunDuration',
             damage_duration='damageDurationCoeff',
             guaranteed_effect='guaranteedStunEffect', damage_effect='damageEffectCoeff')
EFFECTS = dict(mobility='mobility', speed='speed', traverse='traverse',
               turret_speed='turret_speed', vision='vision', reload='reload',
               aiming_time='aim_time', dispersion='dispersion',
               bloom_movement='bloom_move', bloom_rotation='bloom_rotation',
               bloom_turret='bloom_turret')


def capture():
    source = subprocess.run(['git', 'show', SOURCE], cwd=str(ROOT), check=True,
                            stdout=subprocess.PIPE).stdout.decode('utf-8')
    law = {}
    exec(compile(source, SOURCE, 'exec'), law)
    rng, cases = random.Random(20270101), []
    number = lambda low, high: round(rng.uniform(low, high), 4)
    for index in range(80):
        share, effect = number(.3, .8), number(.5, 1.)
        shell = dict(radius=number(2., 14.), duration=number(6., 35.),
                     strength=number(.5, 1.), guaranteed_duration=share,
                     damage_duration=round(1. - share, 4), guaranteed_effect=effect,
                     damage_effect=round(1. - effect, 4), minimum=5.,
                     effects=dict((name, number(1., 2.) if stat in law['INCREASING_STATS']
                                   else number(.5, 1.)) for name, stat in EFFECTS.items()))
        config = dict((law['STAT_CONFIG'][stat], shell['effects'][name])
                      for name, stat in EFFECTS.items())
        config['minStunDuration'] = shell['minimum']
        nominal, damage = rng.randrange(100, 1900), rng.choice((0, rng.randrange(1, 2200)))
        distance = rng.choice((0., number(0., shell['radius'] * 1.2)))
        resistance = [0., 0.] if index % 2 else [number(0., .4), number(0., .4)]
        result = law['impact'](
            dict(kind='HIGH_EXPLOSIVE', damage=[nominal, 100],
                 stun=dict((field, shell[name]) for name, field in SHELL.items())),
            damage, distance, config, dict(zip(law['RESISTANCE_FIELDS'], resistance)))
        cases.append(dict(
            shell=shell, damage=damage, nominal=nominal, distance=distance,
            resistance=resistance, result=None if result is None else dict(
                seconds=result[0], effects=dict(
                    (name, result[1][stat]) for name, stat in EFFECTS.items()))))
    return dict(source=SOURCE, inputs='synthetic', cases=cases)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    with args.output.open('w', newline='\n', encoding='utf-8') as stream:
        json.dump(capture(), stream, separators=(',', ':'), allow_nan=False)
        stream.write('\n')
