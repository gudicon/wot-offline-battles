"""Base capture panels and the outcome of a battle in stock order."""
from types import SimpleNamespace as Object
import unittest

import test_rust_own_vehicle  # noqa: F401  Installs the client import path.
from gui.mods.offline_lan_0922 import rust_bases

RESULT = dict(winner=1, reason='base captured', base_team=2)


def bases(points=0, time_left=0., invaders=0):
    empty = dict(points=0, time_left=0., invaders=0, stopped=False)
    return {'1': empty, '2': dict(empty, points=points, time_left=time_left, invaders=invaders)}


class BaseCaptureTests(unittest.TestCase):
    def setUp(self):
        self.log = log = []
        arena = Object(
            onTeamBasePointsUpdate=lambda *args: log.append(('points',) + args),
            onTeamBaseCaptured=lambda *args: log.append(('captured',) + args))
        self.avatar = Object(arena=arena,
                             onRoundFinished=lambda *args: log.append(('finished',) + args))
        self.binding = Object(arena_period=lambda *args, **more: log.append((args, more)))
        self.owner = rust_bases.BaseCapture(
            Object(FINISH_REASON=Object(EXTERMINATION=1, BASE=2, TIMEOUT=3)), self.avatar, self.binding)

    def test_only_changes_of_a_live_battle_reach_the_stock_panel(self):
        self.owner.update(bases(3, 97., 1), False)
        self.owner.update(bases(), True)
        self.assertEqual(self.log, [])
        self.owner.update(bases(3, 97., 1), True)
        self.owner.update(bases(3, 97., 1), True)
        self.owner.update(bases(), True)
        self.assertEqual(self.log, [('points', 2, 0, 3, 97., 1, False),
                                    ('points', 2, 0, 0, 0., 0, False)])

    def test_the_outcome_is_presented_once_and_ends_the_panel(self):
        self.owner.finish(dict(RESULT))
        self.owner.finish(dict(RESULT))
        self.owner.update(bases(50, 50., 1), True)
        self.assertEqual(self.log, [
            ('captured', 2, 0),
            (('afterbattle',), dict(winner_team=1, finish_reason=2)), ('finished', 1, 2)])

    def test_lost_teams_and_the_clock_end_a_battle_without_a_base(self):
        self.owner.finish(dict(winner=0, reason='battle_timeout', base_team=0))
        self.assertEqual(self.log, [
            (('afterbattle',), dict(winner_team=0, finish_reason=3)), ('finished', 0, 3)])
        another = rust_bases.BaseCapture(self.owner.constants, self.avatar, self.binding)
        another.finish(dict(winner=2, reason='team_eliminated', base_team=0))
        self.assertEqual(self.log[-1], ('finished', 2, 1))

    def test_a_broken_stock_panel_does_not_hide_the_outcome(self):
        del self.avatar.arena.onTeamBaseCaptured
        self.owner.finish(dict(RESULT))
        self.assertEqual(self.log[-1], ('finished', 1, 2))

    def test_malformed_values_are_refused(self):
        for changes in (dict(points=101), dict(time_left=-1.), dict(invaders=True)):
            with self.assertRaises(ValueError):
                self.owner.update(bases(**changes), True)
        for changes in (dict(winner=2), dict(reason='luck'), dict(base_team=0),
                        dict(winner=0, base_team=3), dict(reason='team_eliminated')):
            with self.assertRaises(ValueError):
                self.owner.finish(dict(RESULT, **changes))
        lobby = dict(players=[dict(id=4, team=2)])
        self.assertEqual(rust_bases.own_team(lobby, 4), 2)
        with self.assertRaises(ValueError):
            rust_bases.own_team(lobby, 5)


if __name__ == '__main__':
    unittest.main()
