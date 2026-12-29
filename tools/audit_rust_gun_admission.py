"""Capture reload/clip/ammunition transitions from the working Python GunState.

The explicit synthetic gun inputs exercise bookkeeping only, not native firing
or real shell ballistics. No coefficients are exported as vehicle resources.
"""
import argparse
import json
from pathlib import Path
import sys
from types import SimpleNamespace as Object

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'src/res/scripts/client'))
from gui.mods.offline_lan_0922.gun_mechanics import GunState


def capture():
    cases = []
    for clip_size in (1, 3):
        ids, ammunition = [101, 102], [2, 3]
        gun = Object(shots=[{'shell': {'compactDescr': key}} for key in ids],
                     reloadTime=2., clip=(clip_size, .5), burst=(1, 0.),
                     shotDispersionAngle=.1, aimingTime=2.,
                     shotDispersionFactors={'afterShot': 1.5, 'turretRotation': 0.})
        descriptor = Object(gun=gun, maxAmmo=5, activeGunShotIndex=0,
                            chassis=Object(shotDispersionFactors=(0., 0.)))
        state = GunState(descriptor, ammo_layout=dict(zip(ids, ammunition)))
        definition = dict(shell_ids=ids, ammunition=ammunition, selected=0,
                          clip_size=clip_size, reload_us=round(state.reload * 1000000),
                          clip_reload_us=round(state.clip_reload * 1000000))
        trace = []
        actions = [('fire', 0), ('tick', 250000), ('tick', 1750000)]
        for _ in range(7):
            actions.extend([('fire', 0), ('fire', 0), ('tick', 500000), ('tick', 1500000)])
        for kind, value in actions:
            fired = None
            if kind == 'tick':
                state.tick(value / 1000000., True, 0., 0., 0., descriptor)
            else:
                fired = state.commit_fire()
            trace.append(dict(kind=kind, elapsed_us=value, fired=fired,
                              ammunition=list(state.ammo), selected=state.shot_index,
                              clip=state.clip, remaining_us=round(state.reload_time * 1000000)))
        cases.append(dict(definition=definition, trace=trace))
    return dict(source='existing Python GunState; synthetic bookkeeping inputs', cases=cases)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    with args.output.open('w', newline='\n', encoding='utf-8') as stream:
        json.dump(capture(), stream, indent=2, allow_nan=False)
        stream.write('\n')
