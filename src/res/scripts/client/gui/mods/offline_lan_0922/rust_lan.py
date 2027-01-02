"""Battles of the Rust server which the LAN waiting room starts.

`describe_battle` answers the room which modules the player's garage vehicle
and, on the host, the crews' vehicles mount. `RustBattleRuntime` has the
interface of BattleRuntime for LANSession; `RustViewer` does the work.
"""
from __future__ import print_function

from gui.mods.offline_lan_0922 import vehicle_configuration
from gui.mods.offline_lan_0922.bot_lineup import BotLineup
from gui.mods.offline_lan_0922.rust_development import descriptor_selection
from gui.mods.offline_lan_0922.rust_garage import _garage_vehicle
from gui.mods.offline_lan_0922.rust_radio import RoomRadio
from gui.mods.offline_lan_0922.rust_viewer import RustViewer, _runtime


def _shells(descriptor):
    """The gun's own order, which the battle receipt counts shells by."""
    return [int(shot.shell.compactDescr) for shot in descriptor.gun.shots]


class _Lineup(BotLineup):
    """The existing line-up rules over the answer which the room asked for."""
    _worker_mode = False

    def __init__(self, runtime, client, message):
        self._runtime, self.client = runtime, client
        self._start_message = message
        self._bot_vehicle_assignments = {}
        self._descriptors = {}

    def _resolve_descriptor(self, name):
        if name not in self._descriptors:
            descriptor = self._runtime.vehicles.VehicleDescr(typeName=name)
            vehicle_configuration.install_top_modules(descriptor)
            self._descriptors[name] = descriptor
        return self._descriptors[name]

    def selections(self, own):
        if not self._prepare_bot_vehicle_assignments(own):
            raise ValueError("the crews' vehicles could not be chosen")
        rows = []
        for bot in self._start_message['bots']:
            name = self._bot_vehicle_assignments.get((bot['team'], bot['slot']), own.type.name)
            rows.append(dict(id=bot['id'],
                             selection=descriptor_selection(self._resolve_descriptor(name))))
        return rows


def describe_battle(message, client, runtime):
    """The `rust_fit` answer to one `rust_prepare` of the room."""
    rows = [row for row in message['players'] if row['id'] == client.player_id]
    if len(rows) != 1:
        raise ValueError('the room prepares a battle without this player')
    descriptor = _garage_vehicle(runtime.garage_vehicles(), rows[0]['vehicle']).descriptor
    answer = dict(selection=descriptor_selection(descriptor), shells=_shells(descriptor))
    if message['host_player_id'] == client.player_id:
        answer['bots'] = _Lineup(runtime, client, message).selections(descriptor)
    return answer


class RustBattleRuntime(object):
    """One room's battles, each in its own RustViewer."""

    def __init__(self, runtime=None, viewer_type=RustViewer):
        self._runtime, self._viewer_type = runtime, viewer_type
        self._viewer = self._client = self._leave = self._round_id = None
        self.radio = None

    @property
    def runtime(self):
        if self._runtime is None:
            self._runtime = _runtime()
        return self._runtime

    def describe(self, message, client):
        return describe_battle(message, client, self.runtime)

    def start(self, config, message=None, lan_client=None, on_local_leave=None):
        if self._viewer is not None and (
                self.lobby_restore_pending() or self._viewer.state != 'stopped'):
            return False
        self._client, self._leave = lan_client, on_local_leave
        self._round_id = message['round_id']
        try:
            self._viewer = self._prepared_viewer(config, message, lan_client.player_id)
        except Exception as error:
            # Nothing of the lobby is gone yet, so the room simply comes back.
            self.failed(str(error), True)
            return False
        return self._viewer.start()

    def _prepared_viewer(self, config, message, player_id):
        battle = message['rust']
        rows = [row for row in message['players'] if row['id'] == player_id]
        vehicle = self.runtime.garage_vehicles()
        selection = descriptor_selection(_garage_vehicle(vehicle, rows[0]['vehicle']).descriptor)
        settings = dict(config, port=battle['port'], name=rows[0]['name'],
                        team=rows[0]['team'], vehicle_id=battle['vehicles'][str(player_id)], room=message)
        self.radio = RoomRadio(self._client, message['round_id'], rows[0]['team'],
                               battle['vehicles'], battle['bots'])
        return self._viewer_type(
            settings, dict(map_identity=battle['map_identity'], selection=selection, garage=True),
            runtime=self.runtime, owner=self)

    def stop(self, show_login=False, restore_account=True):
        if self._viewer is not None and (
                self._viewer.state != 'stopped' or not restore_account):
            self._viewer.stop(restore_account=restore_account)

    def lobby_restore_pending(self):
        return self._viewer is not None and self._viewer.restoring

    def left(self):
        """The player asked for the garage; the room learns it before the teardown."""
        self._leave()

    def failed(self, error, lobby_restored):
        """A local failure after the viewer's own cleanup."""
        on_event = getattr(self._client, 'on_event', None)
        if callable(on_event):
            on_event('battle_failed', dict(message=error, round_id=self._round_id,
                                           lobby_restored=lobby_restored))

    def _unused(self, *unused):
        """The Rust connection brings the battle; the room only keeps its frame."""

    on_battle_live = on_snapshot = on_events = on_roster = _unused
    on_bot_observation = on_fire_intent_result = _unused
    on_player_destructible_contact_result = _unused

    def on_team_chat(self, message):
        self.radio.chat(message)

    def on_team_chat_ack(self, message):
        self.radio.chat_admitted(message)

    def on_team_command(self, message):
        self.radio.command(message)

    def on_team_command_ack(self, message):
        self.radio.command_admitted(message)

    def on_team_command_terminal(self, message):
        self.radio.command_ended(message)


g_rust_battle_runtime = RustBattleRuntime()
