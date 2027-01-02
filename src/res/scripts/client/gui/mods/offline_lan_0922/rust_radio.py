"""Stock team chat and radio commands of a Rust battle.

The waiting room admits, relays and ends them, as it does for its own battles.
It names players and crews by its own ids; the battle names vehicles by place.
"""
from __future__ import print_function

from gui.mods.offline_lan_0922.tactical_radio import COMMAND_DETAIL_FIELDS


class RoomRadio(object):
    def __init__(self, client, round_id, team, players, bots):
        self._client, self._round_id, self._team = client, round_id, team
        self._places = {}
        for kind, rows in (('human', players), ('bot', bots)):
            for identity, place in rows.items():
                self._places[kind, int(identity)] = place
        self._names = dict((place, name) for name, place in self._places.items())
        self._bridge = self._avatar = self._roster = None
        self._started = False
        self._seen = {}

    def attach(self, bridge, avatar, roster):
        self._bridge, self._avatar, self._roster = bridge, avatar, roster

    def poll(self):
        """Open the stock channels once the roster has an ally to talk to."""
        if self._started or self._bridge is None:
            return
        if int(self._avatar.guiSessionProvider.getArenaDP().getAlliesVehiclesNumber()) > 1:
            self._started = True
            self._guarded('start', self._bridge.start_team_chat)

    def close(self):
        """Close the channels while their Avatar and battle GUI still live."""
        bridge, self._bridge = self._bridge, None
        if bridge is not None and self._started:
            self._guarded('close', bridge.close_team_chat)

    @staticmethod
    def _guarded(what, call, *args):
        """Talk never ends a battle."""
        try:
            return call(*args)
        except Exception as error:
            print('[Offline Rust] team chat %s failed: %s' % (what, error))
            return False

    def send_team_chat(self, request):
        return self._bridge is not None and self._client.send_team_chat(request.get('text'))

    def send_team_command(self, request):
        if self._bridge is None:
            return False
        kind = identity = None
        stock_id = request.get('stock_target_id')
        if stock_id is not None:
            places = [place for place in self._names if self._roster.engine_id(place) == stock_id]
            if len(places) != 1:
                return False
            kind, identity = self._names[places[0]]
        return self._client.send_team_command(
            request.get('command'), target_kind=kind, target_id=identity,
            cell_index=request.get('cell_index'), details=request.get('details'))

    def _engine_id(self, kind, identity):
        """A drawn vehicle; its native id is its account in the stock arena too."""
        return self._roster.engine_id(self._places.get((kind, identity)))

    def _current(self, message):
        return self._bridge is not None and message.get('round_id') == self._round_id

    def _fresh(self, message, sequence):
        """The speaker of a new message from the own team, or None."""
        key, number = (sequence, message.get('issuer_id')), message.get(sequence)
        if (not self._current(message) or message.get('team') != self._team or
                number <= self._seen.get(key, 0)):
            return None
        speaker = self._engine_id('human', message.get('issuer_id'))
        if not speaker:
            return None
        self._seen[key] = number
        return speaker

    def chat(self, message):
        speaker = self._fresh(message, 'chat_seq')
        if speaker:
            self._guarded('text', self._bridge.receive_team_chat, message.get('text'), speaker)

    def chat_admitted(self, message):
        if self._current(message):
            self._guarded('answer', self._bridge.receive_team_chat_ack,
                          message.get('chat_seq'), message.get('accepted'))

    def command(self, message):
        speaker, target = self._fresh(message, 'command_seq'), None
        if not speaker:
            return
        if 'target_id' in message:
            target = self._engine_id(message.get('target_kind'), message['target_id'])
            if not target:
                return
        required, optional = COMMAND_DETAIL_FIELDS.get(message.get('command'), ((), ()))
        details = dict((name, message[name]) for name in required + optional if name in message)
        self._guarded('command', self._bridge.receive_team_command, message.get('command'),
                      speaker, target, message.get('cell_index'), details or None)

    def command_admitted(self, message):
        """The crews which obey answer with the stock reply."""
        if self._current(message):
            crews = [self._engine_id('bot', bot) for bot in message.get('recipient_bot_ids') or ()]
            self._guarded('answer', self._bridge.receive_team_command_ack,
                          message.get('command_seq'), message.get('accepted'),
                          [crew for crew in crews if crew])

    def command_ended(self, message):
        if self._current(message):
            print('[Offline Rust] crew order ended: %s (%s)' % (
                message.get('command'), message.get('code')))
