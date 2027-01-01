"""Stock presentation of base capture and of the battle which it ends."""
from __future__ import print_function

from gui.mods.offline_lan_0922.rust_tank import _integer, _vector

FULL = 100
# Each server reason and its name in constants.FINISH_REASON.
REASONS = {'base captured': 'BASE', 'team_eliminated': 'EXTERMINATION',
           'battle_timeout': 'TIMEOUT'}


def checked_bases(value):
    """Validate both capture circles of one snapshot."""
    for team in ('1', '2'):
        base = value.get(team) if isinstance(value, dict) else None
        if (not isinstance(base, dict) or
                not _integer(base.get('points')) or not 0 <= base['points'] <= FULL or
                not _integer(base.get('invaders')) or base['invaders'] < 0 or
                not _vector((base.get('time_left'),), 1) or base['time_left'] < 0. or
                not isinstance(base.get('stopped'), bool)):
            raise ValueError('invalid Rust team bases')
    return value


def own_team(lobby, player_id):
    """The side which the server gave this player."""
    team = [player.get('team') for player in lobby.get('players', ())
            if player.get('id') == player_id]
    if len(team) != 1 or team[0] not in (1, 2):
        raise ValueError('Rust lobby names no team of this player')
    return team[0]


class BaseCapture(object):
    """Feed the capture panels of the arena, then its AFTERBATTLE period.

    The order follows the working adapter: the captured base, the period with
    the outcome, which every stock consumer reads, then the notification.
    """
    BASE = 0  # A standard battle has one base in each team.

    def __init__(self, constants, avatar, binding):
        self.constants, self.avatar, self.binding = constants, avatar, binding
        self._shown = {}
        self.result = None

    def update(self, value, live):
        checked_bases(value)
        if not live or self.result is not None:
            return
        for team in (1, 2):
            base = value[str(team)]
            state = (base['points'], base['time_left'], base['invaders'], base['stopped'])
            previous = self._shown.get(team, (0, 0., 0, False))
            if state == previous:
                continue
            self._shown[team] = state
            if (state[2] > 0) != (previous[2] > 0) or state[0] < previous[0]:
                print('[Offline Rust] base %d: points=%d invaders=%d' % (team, state[0], state[2]))
            self._present('base points', lambda: self.avatar.arena.onTeamBasePointsUpdate(
                team, self.BASE, *state))

    def finish(self, result):
        if (not isinstance(result, dict) or result.get('reason') not in REASONS or
                not _integer(result.get('winner')) or result['winner'] not in (0, 1, 2) or
                result.get('base_team') != (
                    3 - result['winner'] if result['reason'] == 'base captured' else 0) or
                result['base_team'] == 3):
            raise ValueError('invalid Rust battle result')
        if self.result is not None:
            return
        self.result = result
        winner, base = result['winner'], result['base_team']
        reason = getattr(self.constants.FINISH_REASON, REASONS[result['reason']])
        print('[Offline Rust] battle finished: winner=%d, %s%s' % (
            winner, result['reason'], ' %d' % base if base else ''))
        if base:
            self._present('captured base',
                          lambda: self.avatar.arena.onTeamBaseCaptured(base, self.BASE))
        self._present('afterbattle period', lambda: self.binding.arena_period(
            'afterbattle', winner_team=winner, finish_reason=int(reason)))
        self._present('round end', lambda: self.avatar.onRoundFinished(winner, reason))

    def _present(self, what, present):
        """A stock panel failure never changes the server's battle."""
        try:
            present()
        except Exception as error:
            print('[Offline Rust] %s failed: %s' % (what, error))
