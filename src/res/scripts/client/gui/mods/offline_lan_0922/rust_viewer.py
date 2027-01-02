"""Opt-in native own-Vehicle startup for the standalone Rust movement slice."""
from __future__ import print_function

import time

from gui.mods.offline_lan_0922.native_battle_lifecycle import NativeBattleLifecycle
from gui.mods.offline_lan_0922.rust_bases import own_team
from gui.mods.offline_lan_0922.rust_client import RustConnection
from gui.mods.offline_lan_0922.rust_development import checked_scenario
from gui.mods.offline_lan_0922.rust_tank import TankSession
from gui.mods.offline_lan_0922.rust_own_vehicle import OwnVehiclePresentation
from gui.mods.offline_lan_0922.rust_garage import ProfileRequest, garage_loadout
from gui.mods.offline_lan_0922.rust_gun import OwnGun, crew_arms
from gui.mods.offline_lan_0922.rust_insight import OwnInsight
from gui.mods.offline_lan_0922.rust_loadout import mounted_loadout
from gui.mods.offline_lan_0922.rust_scenery import DestructibleScenery
from gui.mods.offline_lan_0922.rust_target import OwnCondition, Roster
from gui.mods.offline_lan_0922.rust_paint import room_paints, wear
from gui.mods.offline_lan_0922.rust_turret import ThrownTurrets
from gui.mods.offline_lan_0922.entities.avatar_server import AvatarServerBridge
from gui.mods.offline_lan_0922.entities.bigworld_binding import BigWorldVehicleBinding
from gui.mods.offline_lan_0922.entities.runtime import EntityPropertyBuilder


def _runtime():
    import AccountCommands
    import AreaDestructibles
    import ArenaType
    import BattleFeedbackCommon
    import AvatarInputHandler
    import BigWorld
    import DestructiblesCache
    import Math
    import constants
    import game
    import material_kinds
    import nations
    from Avatar import ClientVisibilityFlags
    from AvatarInputHandler import aih_constants, cameras, gun_marker_ctrl
    from OfflineMapCreator import g_offlineMapCreator
    from gun_rotation_shared import encodeGunAngles
    from projectile_trajectory import getShotAngles
    from gui.app_loader import g_appLoader
    from gui.battle_control.battle_constants import VEHICLE_VIEW_STATE
    from gui.app_loader.settings import GUI_GLOBAL_SPACE_ID
    from helpers import EffectMaterialCalculation
    from helpers import dependency
    from skeletons.gui.game_control import IBrowserController
    from skeletons.gui.shared import IItemsCache
    from gui.shared.utils import HangarSpace
    from gui.shared.utils.requesters import REQ_CRITERIA
    from items import tankmen, vehicles
    from vehicle_systems.tankStructure import TankPartNames
    from gui.mods.offline_lan_0922.compat import g_compatibility
    from gui.mods.offline_lan_0922.native_mapping_mask import call_with_standard_gameplay_mask

    class Runtime(object):
        pass

    result = Runtime()
    result.bigworld, result.math, result.constants = BigWorld, Math, constants
    result.game, result.app_loader = game, g_appLoader
    result.vehicle_view_state = VEHICLE_VIEW_STATE
    result.browser_controller = dependency.instance(IBrowserController)
    result.compatibility, result.hangar_space = g_compatibility, HangarSpace
    result.gui_global_space_id = GUI_GLOBAL_SPACE_ID
    result.offline_map_creator = g_offlineMapCreator
    result.arena_cache, result.arena_visibility_mask = ArenaType.g_cache, ArenaType.getVisibilityMask
    result.client_visibility_flags = ClientVisibilityFlags
    result.call_with_standard_gameplay_mask = call_with_standard_gameplay_mask
    result.cameras, result.material_kinds = cameras, material_kinds
    result.nations = nations
    result.aih_constants, result.gun_marker_ctrl = aih_constants, gun_marker_ctrl
    result.effect_material_calculation = EffectMaterialCalculation
    result.area_destructibles = AreaDestructibles
    result.destructibles_cache = DestructiblesCache
    result.battle_feedback_common = BattleFeedbackCommon
    result.tank_part_names = TankPartNames
    result.vehicles, result.encode_gun_angles = vehicles, encodeGunAngles
    result.get_shot_angles, result.tankmen = getShotAngles, tankmen
    result.garage_vehicles = lambda: dependency.instance(
        IItemsCache).items.getVehicles(REQ_CRITERIA.INVENTORY).values()
    result.account_commands, result.arcade_mode = AccountCommands, AvatarInputHandler._CTRL_MODE.ARCADE
    return result


# The working server shows a result this long before it resets the round.
RESULT_SECONDS = 5.


class RustViewer(NativeBattleLifecycle):
    """One map/Avatar generation, main-thread polling and deferred restoration.

    start() is called only after the native lobby is ready. No BattleRuntime,
    protocol-5 transport, local solver, Bot loop or worker is constructed.
    """
    def __init__(self, config, scenario, runtime=None, clock=None,
                 connect=None, presentation_type=OwnVehiclePresentation,
                 session_type=TankSession, binding_type=BigWorldVehicleBinding, owner=None):
        self._config, self.scenario = dict(config), checked_scenario(scenario)
        self._runtime, self._clock = runtime or _runtime(), clock or time.time
        self._connect = connect or RustConnection.connect
        self._presentation_type, self._session_type = presentation_type, session_type
        self._binding_type = binding_type
        # A waiting room, which ends the battle and hears how it went here.
        self._owner = owner
        self._radio = None if owner is None else owner.radio
        self.state, self.error = 'idle', None
        self.connection = self.session = self.presentation = self._server = None
        self._avatar = self._arena_type = None
        self._token = self._callback_id = self._restore_callback = None
        self._app_loader_guard = self._standard_space_visibility = None
        self._space_visibility_warning_reported = False
        self._next_space_visibility_check = 0.
        self._map_create_attempted = self._lobby_retire_started = False
        self._battle_configured = False
        self._identity_published = False
        self._deadline = 0.
        self._result_deadline = None
        self._retired_owners = None
        self._restore_needed = False
        self._lobby = self._scenery = self._profile_request = None
        self._retained_space = self._retained_mapping = 0

    def _warn_optional_failure(self, label, error):
        print('[Offline Rust] %s: %s' % (label, error))

    def start(self):
        if self.state != 'idle':
            raise RuntimeError('Rust development entry is single-use')
        self._token = object()
        self._deadline = self._clock() + float(self._config['startupTimeoutSeconds'])
        try:
            if 'exchange' in self.scenario:
                self.state = 'profiling'
                self._profile_request = ProfileRequest(
                    self.scenario, self._runtime.garage_vehicles())
            else:
                self._join()
            self._schedule_tick()
            return True
        except Exception:
            self.stop(restore_account=False)
            raise

    def _join(self):
        self.state = 'connecting'
        self.connection = self._connect(
            (self._config['host'], self._config['port']), self._config['name'])

    def _schedule_tick(self):
        token = self._token

        def tick():
            if self._token is not token:
                return
            self._callback_id = None
            try:
                self.poll()
                if self._token is token:
                    self._schedule_tick()
            except Exception as error:
                self.error = str(error)
                print('[Offline Rust] startup/frame failed: %s' % error)
                self._fail()
        self._callback_id = self._runtime.bigworld.callback(0., tick)

    @property
    def restoring(self):
        """Whether the lobby returns at the next frame boundary."""
        return self._restore_callback is not None

    def _leave(self):
        if self._owner is None:
            self.stop()
        else:
            self._owner.left()

    def _fail(self):
        if self._owner is None:
            self.stop()
            return
        try:
            self.stop()
        finally:
            if not self.restoring:
                self._owner.failed(self.error, self.state == 'stopped')

    def poll(self):
        if self._token is None:
            return
        now = self._clock()
        if self.state == 'leaving':
            self._leave()
            return
        if self.state == 'profiling':
            prepared = self._profile_request.poll()
            if prepared is not None:
                self.scenario = checked_scenario(prepared)
                # Building the profile does not use up the battle's own startup time.
                self._deadline = now + float(self._config['startupTimeoutSeconds'])
                self._join()
        elif self.state == 'connecting':
            for message in self.connection.poll():
                if message['type'] == 'tank_spawn':
                    raise RuntimeError('Rust development room already owns a tank')
                if message['type'] == 'lobby':
                    self._lobby = message
            if self.connection.closed:
                raise RuntimeError('Rust server disconnected before map startup')
            if self.connection.welcome is not None and self._lobby is not None:
                self._open_map()
        elif self.session is not None:
            self.session.poll(now)
            self.connection.measure(now)
            if self.session.errors:
                raise RuntimeError('Rust tank operation failed: %r' % self.session.errors[-1])
            if self.session.closed:
                raise RuntimeError('Rust tank connection closed')
            if self.presentation.retired:
                self._leave()
                return
            if self.session.vehicle is not None and self.session.vehicle['status'] != 'active':
                raise RuntimeError('Rust tank entered a terminal fault')
            if self.presentation.entity_id is not None and not self._identity_published:
                self._synchronise_player_identity(self.presentation.entity_id)
                self._invalidate_native_arena_info()
                self._identity_published = True
                print('[Offline Rust] own Vehicle identity published: %s' % self.presentation.entity_id)
            if (self.presentation.ready and not self.presentation.live and
                    float(self._runtime.bigworld.spaceLoadStatus()) >= 1.):
                self._configure_standard_space_visibility()
                self.presentation.start_controls(True)
                self.state = 'live'
                print('[Offline Rust] native controls live: map=%s vehicle=%s' % (
                    self.scenario['map_identity']['map'], self.presentation.entity_id))
            self._maintain_standard_space_visibility(now)
            if self._radio is not None and self.state == 'live':
                self._radio.poll()
            if self._owner is not None:
                pass  # The room shows the result as long as it wants to.
            elif self.session.finished and self._result_deadline is None:
                self._result_deadline = now + RESULT_SECONDS
            elif self._result_deadline is not None and now >= self._result_deadline:
                print('[Offline Rust] battle finished: back to the garage')
                self.state = 'leaving'
                return
        if self.state != 'live' and now >= self._deadline:
            raise RuntimeError('Rust development startup timed out')

    def _open_map(self):
        welcome = self.connection.welcome
        if (welcome.get('map_identity') != self.scenario['map_identity'] or
                'tank_control_v2' not in welcome.get('capabilities', ()) or
                'tank_aim_v2' not in welcome.get('capabilities', ()) or
                'tank_gun_v19' not in welcome.get('capabilities', ())):
            raise ValueError('Rust development requires a matching map and capability')
        map_name = self.scenario['map_identity']['map']
        candidates = [a for a in self._runtime.arena_cache.values()
                      if a.geometryName.replace('\\', '/').rsplit('/', 1)[-1] == map_name
                      and a.gameplayName == 'ctf']
        if len(candidates) != 1:
            raise ValueError('exact standard Rust arena is missing or ambiguous')
        self._arena_type = candidates[0]
        selected = self.scenario['selection']
        # A loadout which does not fit must fail before the lobby retires.
        value, outfit = self.scenario.get('loadout'), ''
        if self.scenario.get('garage'):
            value = garage_loadout(
                self._runtime.garage_vehicles(), self._runtime.vehicles, selected,
                self._arena_type)
            outfit = value.pop('outfit')
            print('[Offline Rust] garage loadout: %s, paint of %d bytes' % (value, len(outfit)))
        loadout = mounted_loadout(
            self._runtime.vehicles, self._runtime.tankmen, selected, value)
        team = self._config.get('team') or own_team(self._lobby, welcome['player_id'])
        boundary = self._preflight_lobby_retirement()
        constants, compatibility = self._runtime.constants, self._runtime.compatibility
        compatibility.set_battle_network_client(self.connection)
        self._battle_configured = True
        compatibility.configure_battle(
            constants.ARENA_GUI_TYPE.RANDOM, constants.ARENA_BONUS_TYPE.REGULAR,
            self._config['name'], team, arena_type_id=self._arena_type.id)
        self._install_battle_gui_guard()
        self._enter_battle_loading()
        self._retire_lobby_entities(boundary)
        if 'destructibles_v1' in welcome.get('capabilities', ()):
            self._scenery = DestructibleScenery(self._runtime, map_name)
            self._scenery.start()
        self._map_create_attempted = True
        self._create_native_battle_map(map_name)
        creator = self._runtime.offline_map_creator
        if not creator.Active():
            raise RuntimeError('stock OfflineMapCreator rejected Rust map')
        self._avatar = self._runtime.bigworld.player()
        if (self._avatar is None or
                not getattr(self._avatar, '_offlineLANInitComplete', False) or
                not getattr(self._avatar, '_offlineLANPlayerReady', False)):
            raise RuntimeError('stock Rust Avatar did not finish native promotion')
        creator.SetActive(False)
        if self._scenery is not None:
            self._scenery.bind(self._avatar)
        self._configure_standard_space_visibility()
        binding = self._binding_type(
            self._runtime.bigworld, self._avatar, constants,
            self._runtime.vehicles.VehicleDescr, self._runtime.encode_gun_angles,
            outfit_provider=lambda unused: '')
        room = self._config.get('room')
        paints = {} if room is None else room_paints(
            room['players'], room['rust']['vehicles'], self._arena_type)
        unused, marks = paints.get(self._config.get('vehicle_id'), ('', 0))
        properties = wear(binding.properties_from_compact_descr(
            loadout['descriptor'].makeCompactDescr(), team, self._config['name']),
            (outfit, marks))
        roster = Roster(self._runtime, self._avatar, binding,
                        float(self._config['startupTimeoutSeconds']), team,
                        lambda *arguments: crew_arms(self._runtime.vehicles, *arguments),
                        paints=paints)
        self.presentation = self._presentation_type(
            self._runtime.bigworld, self._runtime.math, compatibility, self._avatar,
            binding, selected, float(self._config['startupTimeoutSeconds']),
            self._runtime.arcade_mode, constants.VEHICLE_SETTING.AUTOROTATION_ENABLED,
            gun=OwnGun(self._runtime, self._avatar, loadout),
            roster=roster,
            condition=OwnCondition(self._runtime, self._avatar, binding, roster.killed),
            scenery=self._scenery, loadout=loadout, constants=constants,
            reticle=(self._runtime.aih_constants.GUN_MARKER_FLAG, self._runtime.gun_marker_ctrl),
            radio=self._radio, insight=OwnInsight(
                self._runtime, self._avatar, loadout['warnings'], roster), turrets=ThrownTurrets(self._runtime, self._avatar))
        self.session = self._session_type(
            self.connection, self.scenario['map_identity'], self.presentation)
        commands = self._runtime.account_commands
        self._server = AvatarServerBridge(
            self._avatar, binding, EntityPropertyBuilder(binding.PROPERTY_NAMES),
            self.presentation, on_vehicle_enter=self.presentation.prepare,
            initial_period=None, on_leave=self._request_leave,
            on_monitor_vehicle_devices=self.presentation.insight.monitor,
            account_commands=(commands.CMD_GET_AVATAR_SYNC,
                              commands.CMD_ADD_INT_USER_SETTINGS,
                              commands.CMD_DEL_INT_USER_SETTINGS),
            on_account_int_command=compatibility.dispatch_account_int_command,
            radio_player_getter=self._runtime.bigworld.player)
        self.presentation.attach(self._server, self.session, dict(properties=properties))
        if self._radio is not None:
            self._radio.attach(self._server, self._avatar, roster)
        print('[Offline Rust] own body: %s' % (loadout['build'],))
        self.session.take(loadout['build'], self._config.get('vehicle_id'))
        self.state = 'loading'

    def _request_leave(self, *unused):
        # Avatar mailboxes may be inside a native lifecycle callback. Retire
        # only at the next owned frame boundary.
        self.state = 'leaving'

    def stop(self, show_login=False, restore_account=True, release_join=True):
        self._token = None
        world, compatibility = self._runtime.bigworld, self._runtime.compatibility
        if self._callback_id is not None:
            world.cancelCallback(self._callback_id)
            self._callback_id = None
        if self._restore_callback is not None:
            world.cancelCallback(self._restore_callback)
            self._restore_callback = None
        errors = []
        if self._radio is not None:
            self._radio.close()
        try:
            if self.session is not None:
                self.session.close()
            elif self.connection is not None:
                self.connection.close()
        except Exception as error:
            errors.append(error)
        current_player, player_error = self._read_engine_player()
        if (self._map_create_attempted or self._lobby_retire_started) and (player_error is not None or (
                self._avatar is not None and current_player is not None and
                current_player is not self._avatar)):
            raise RuntimeError('Rust teardown cannot retire a replacement native player')
        creator = self._runtime.offline_map_creator
        if self._map_create_attempted or self._lobby_retire_started:
            space = self._retained_space or getattr(creator, '_OfflineMapCreator__spaceId', 0)
            mapping = self._retained_mapping or getattr(creator, '_OfflineMapCreator__spaceMappingId', 0)
            self._retained_space, self._retained_mapping = space, mapping
            turrets = getattr(self.presentation, 'turrets', None)
            if turrets is not None:
                # One which was still loading at the first close may exist now.
                turrets.close()
            try:
                compatibility.retire_current_player()
            except Exception as error:
                errors.append(error)
            if self._map_create_attempted:
                try:
                    creator.destroy()
                except Exception as error:
                    errors.append(error)
            space_error = self._release_retained_client_space(space, mapping)
            if space_error is not None:
                errors.append(space_error)
            if space and world.isClientSpace(space):
                raise RuntimeError('Rust native space retirement is incomplete')
            self._retained_space = self._retained_mapping = 0
            player, read_error = self._read_engine_player()
            if read_error is not None or player is not None:
                clear_error = self._force_clear_engine_player('Rust map retained its native player')
                if clear_error is not None:
                    errors.append(clear_error)
            player, read_error = self._read_engine_player()
            if read_error is not None or player is not None:
                raise RuntimeError('Rust native player retirement is incomplete')
        if self._battle_configured:
            compatibility.deactivate_map()
            self._battle_configured = False
        self._restore_battle_gui_guard()
        if self._scenery is not None:
            try:
                self._scenery.stop()
            except Exception as error:
                errors.append(error)
        self._retired_owners = (self.presentation,
                                dict(self.presentation.__dict__) if self.presentation else None,
                                self.session, self._server, self._avatar)
        if self.presentation is not None:
            self.presentation.active = False
            self.presentation.finish_retired_map()
        # Keep all Python/native provider owners alive through the deferred
        # engine callback, as on the established playable teardown path.
        self._restore_needed = self._restore_needed or self._lobby_retire_started
        self._map_create_attempted = self._lobby_retire_started = False
        self.state = 'stopped'
        if errors:
            self._warn_optional_failure('cleanup recovered through map retirement', errors[0])
        if restore_account and self._restore_needed:
            owners = self._retired_owners

            def restore():
                if self._retired_owners is not owners:
                    return
                self._restore_callback = None
                try:
                    compatibility.restore_lobby_account()
                except Exception as error:
                    self.error, self.state = 'Rust lobby restore failed: %s' % error, 'failed'
                    print('[Offline Rust] %s' % self.error)
                    if self._owner is not None:
                        self._owner.failed(self.error, False)
                    return
                self._restore_needed = False
                self._retired_owners = None
                if self._owner is not None and self.error:
                    self._owner.failed(self.error, True)
            self._restore_callback = world.callback(0., restore)
