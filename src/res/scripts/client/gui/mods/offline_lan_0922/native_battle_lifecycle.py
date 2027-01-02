"""Shared #1513 native map, GUI and Account/Avatar lifecycle boundaries.

This module owns no movement, combat, worker, transport or frame simulation.
The playable LAN runtime and standalone Rust development entry share these
reviewed engine operations without sharing their simulation owners.
"""
from __future__ import print_function

SPACE_VISIBILITY_CHECK_SECONDS = 0.50


class _LiveSpaceVisibilityPending(Exception):
    """The mapped native space has not reached BigWorld.spaces yet."""


class NativeBattleLifecycle(object):
    def _preflight_lobby_retirement(self):
        """Validate destructive lobby boundaries before changing GUI state."""
        clear = getattr(
            self._runtime.bigworld, 'clearEntitiesAndSpaces', None)
        if not callable(clear):
            raise RuntimeError(
                'BigWorld.clearEntitiesAndSpaces is unavailable')
        hangar_space = getattr(
            self._runtime.hangar_space, 'g_hangarSpace', None)
        if hangar_space is None:
            raise RuntimeError('hangar space owner is unavailable')
        if not (bool(getattr(hangar_space, 'inited', False)) and
                bool(getattr(hangar_space, 'spaceInited', False))):
            raise RuntimeError(
                'hangar space is not ready for battle transition')
        return clear, hangar_space


    def _retire_lobby_entities(self, boundary):
        """Cross the same Account-to-Avatar boundary as the #1513 observer.

        BigWorld cannot safely promote a client-only Avatar while the lobby
        Account and hangar space are still alive.  The public 0.9.22 observer
        clears them before creating its Avatar; retaining the Account here can
        terminate the native process before Python gets a traceback.
        """
        clear, hangar_space = boundary
        # PlayerAccount.onBecomeNonPlayer owns the complete stock transition:
        # it first detaches ChatManager and all account helpers, then its
        # personality event destroys current/preview vehicles and HangarSpace.
        # Clearing only HangarSpace leaves zombie references to the Account
        # after BigWorld empties the PyEntity dictionary.
        self._lobby_retire_started = True
        if not self._runtime.compatibility.retire_current_player():
            raise RuntimeError('lobby Account retirement did not run')
        if (bool(getattr(hangar_space, 'inited', False)) or
                bool(getattr(hangar_space, 'spaceInited', False))):
            raise RuntimeError(
                'Account retirement did not destroy the hangar space')

        # Keep Account.g_accountRepository alive deliberately.  Exact #1513
        # PlayerAvatar.__init__ reuses its syncData, intUserSettings and
        # prebattleInvitations; the public observer creates that repository
        # when necessary instead of deleting it during this transition.
        clear()
        try:
            player = self._runtime.bigworld.player()
        except ReferenceError:
            player = None
        if player is not None:
            raise RuntimeError('lobby Account survived battle transition')


    def _actual_gui_space_id(self):
        """Read the accepted AppLoader state, not its optimistic context."""
        state = getattr(
            self._runtime.app_loader, '_AppLoader__state', None)
        get_space_id = getattr(state, 'getSpaceID', None)
        if not callable(get_space_id):
            raise RuntimeError('actual battle GUI state is unavailable')
        return get_space_id()


    def _enter_battle_loading(self):
        """Dispose the live lobby before retiring its Account owner."""
        space_ids = self._runtime.gui_global_space_id
        app_loader = self._runtime.app_loader
        if self._actual_gui_space_id() != space_ids.LOBBY:
            raise RuntimeError('battle GUI is not in the lobby state')
        if not app_loader.showBattleLoading():
            raise RuntimeError('battle loading GUI transition was rejected')
        if self._actual_gui_space_id() != space_ids.BATTLE_LOADING:
            raise RuntimeError('battle loading GUI transition did not finish')


    def _create_native_battle_map(self, map_name):
        """Use stock map bookkeeping without starting its viewer UI.

        OfflineMapCreator is a map-viewer helper: it opens the battle page
        before loading, then replaces the battle camera and leaves the GUI
        visibility watcher disabled.  The LAN runtime intentionally starts the
        normal PlayerAvatar battle session, whose ArenaLoadController owns the
        eventual battle page.  Both viewer-only steps are suppressed here.
        The stock helper still owns space creation, geometry mapping, Avatar
        properties and teardown ids.
        """
        creator = self._runtime.offline_map_creator
        setup_name = '_OfflineMapCreator__setupCamera'
        original_setup = getattr(creator, setup_name, None)
        if not callable(original_setup):
            raise RuntimeError(
                'OfflineMapCreator viewer-camera boundary is unavailable')
        creator_dict = getattr(creator, '__dict__', {})
        had_instance_setup = setup_name in creator_dict
        original_instance_setup = creator_dict.get(setup_name)

        app_loader = self._runtime.app_loader
        page_name = 'showBattlePage'
        original_show_page = getattr(app_loader, page_name, None)
        if not callable(original_show_page):
            raise RuntimeError(
                'OfflineMapCreator battle-page boundary is unavailable')
        # Exact _AppLoader uses __slots__, so its instance cannot be patched.
        # Patch the defining class for this synchronous create() window.  Read
        # and restore the raw class attribute to avoid Python 2 bound-method
        # wrappers and never overwrite another patch installed meanwhile.
        loader_type = type(app_loader)
        loader_dict = getattr(loader_type, '__dict__', {})
        had_class_show_page = page_name in loader_dict
        original_class_show_page = loader_dict.get(page_name)

        bigworld = self._runtime.bigworld
        game_module = self._runtime.game

        mapping_name = 'addSpaceGeometryMapping'
        bigworld_dict = getattr(bigworld, '__dict__', {})
        had_instance_mapping = mapping_name in bigworld_dict
        original_instance_mapping = bigworld_dict.get(mapping_name)
        original_add_mapping = getattr(bigworld, mapping_name, None)
        if not callable(original_add_mapping):
            raise RuntimeError(
                'BigWorld.addSpaceGeometryMapping boundary is unavailable')

        original_abort = getattr(game_module, 'abort', None)
        if not callable(original_abort):
            raise RuntimeError('game.abort boundary is unavailable')

        def defer_battle_page(unused_app_loader):
            return None

        def finish_battle_map_setup():
            # OfflineMapCreator disables this watcher before mapping.  Keep it
            # disabled while native static-scene handlers consume the selected
            # gameplay mapping, then restore normal battle GUI visibility at
            # the stock setup-camera boundary without the viewer camera.
            set_watcher = getattr(bigworld, 'setWatcher', None)
            if callable(set_watcher):
                set_watcher('Visibility/GUI', True)

        def reject_game_abort(*unused_args, **unused_kwargs):
            raise RuntimeError(
                'native Avatar requested game.abort during battle start')

        def add_standard_space_geometry(space_id, *args, **kwargs):
            self._prepare_standard_mapping_visibility(space_id)
            call_with_mask = getattr(
                self._runtime, 'call_with_standard_gameplay_mask', None)
            if not callable(call_with_mask):
                raise RuntimeError(
                    '#1513 native mapping-mask boundary is unavailable')
            return call_with_mask(
                original_add_mapping, (space_id,) + args, kwargs)

        setattr(loader_type, page_name, defer_battle_page)
        try:
            game_module.abort = reject_game_abort
            setattr(bigworld, mapping_name, add_standard_space_geometry)
            setattr(creator, setup_name, finish_battle_map_setup)
            try:
                creator.create(map_name)
            finally:
                current_add_mapping = getattr(
                    bigworld, '__dict__', {}).get(mapping_name)
                if current_add_mapping is add_standard_space_geometry:
                    if had_instance_mapping:
                        setattr(
                            bigworld, mapping_name,
                            original_instance_mapping)
                    else:
                        try:
                            delattr(bigworld, mapping_name)
                        except AttributeError:
                            pass
                current_setup = getattr(
                    creator, '__dict__', {}).get(setup_name)
                if current_setup is finish_battle_map_setup:
                    if had_instance_setup:
                        setattr(
                            creator, setup_name, original_instance_setup)
                    else:
                        try:
                            delattr(creator, setup_name)
                        except AttributeError:
                            pass
        finally:
            if getattr(game_module, 'abort', None) is reject_game_abort:
                game_module.abort = original_abort
            current_show_page = getattr(
                loader_type, '__dict__', {}).get(page_name)
            if current_show_page is defer_battle_page:
                if had_class_show_page:
                    setattr(
                        loader_type, page_name, original_class_show_page)
                else:
                    try:
                        delattr(loader_type, page_name)
                    except AttributeError:
                        pass


    def _install_battle_gui_guard(self):
        """Keep exact #1513 GUI transitions ordered for this local round.

        Space loading and arena-roster polling run on separate callbacks.  The
        stock server makes their ordering deterministic; this client-only
        runtime must tolerate either callback arriving first without allowing
        Lobby -> Battle or a late Battle -> BattleLoading regression.
        """
        if self._app_loader_guard is not None:
            return
        app_loader = self._runtime.app_loader
        loader_type = type(app_loader)
        loader_dict = getattr(loader_type, '__dict__', {})
        original_loading = loader_dict.get('showBattleLoading')
        original_page = loader_dict.get('showBattlePage')
        space_ids = getattr(self._runtime, 'gui_global_space_id', None)
        if (not callable(original_loading) or not callable(original_page) or
                space_ids is None):
            raise RuntimeError('battle GUI state boundaries are unavailable')
        lobby_id = space_ids.LOBBY
        loading_id = space_ids.BATTLE_LOADING
        battle_id = space_ids.BATTLE

        def actual_space_id(loader):
            if loader is not app_loader:
                state = getattr(loader, '_AppLoader__state', None)
                get_state_space_id = getattr(state, 'getSpaceID', None)
                if not callable(get_state_space_id):
                    raise RuntimeError(
                        'actual battle GUI state is unavailable')
                return get_state_space_id()
            # Exact #1513 getSpaceID() returns __ctx.guiSpaceID.  changeSpace()
            # writes that requested id *before* asking the current state to
            # accept it, so a rejected transition leaves the public value
            # polluted.  The state object is the authoritative boundary.
            return self._actual_gui_space_id()

        if actual_space_id(app_loader) != lobby_id:
            raise RuntimeError('battle GUI is not in the lobby state')

        def ordered_loading(loader):
            if loader is not app_loader:
                return original_loading(loader)
            if actual_space_id(loader) != lobby_id:
                return None
            # Stock Avatar promotion stops browsers too late for our explicit
            # lobby disposal. WebBrowser.destroy reads its live UI movie while
            # resetting native Scaleform rendering. Drain the stock owner first;
            # its later promotion callback then sees an empty browser registry.
            self._runtime.browser_controller.onAvatarBecomePlayer()
            result = original_loading(loader)
            if (not result or
                    actual_space_id(loader) != loading_id):
                return None
            return result

        def ordered_page(loader):
            if loader is not app_loader:
                return original_page(loader)
            current = actual_space_id(loader)
            if current == battle_id:
                return None
            if current == lobby_id:
                if not ordered_loading(loader):
                    return None
                current = actual_space_id(loader)
            # Never hand an illegal transition to Scaleform.  The startup
            # timeout will recover the lobby if the native loading state could
            # not be established.
            if current != loading_id:
                return None
            result = original_page(loader)
            if (not result or
                    actual_space_id(loader) != battle_id):
                return None
            return result

        loader_type.showBattleLoading = ordered_loading
        loader_type.showBattlePage = ordered_page
        self._app_loader_guard = {
            'type': loader_type,
            'loading_original': original_loading,
            'loading_wrapper': ordered_loading,
            'page_original': original_page,
            'page_wrapper': ordered_page,
        }


    def _restore_battle_gui_guard(self):
        guard = self._app_loader_guard
        self._app_loader_guard = None
        if guard is None:
            return
        loader_type = guard['type']
        loader_dict = getattr(loader_type, '__dict__', {})
        if (loader_dict.get('showBattleLoading') is
                guard['loading_wrapper']):
            loader_type.showBattleLoading = guard['loading_original']
        if loader_dict.get('showBattlePage') is guard['page_wrapper']:
            loader_type.showBattlePage = guard['page_original']


    def _configure_standard_space_visibility(self, space_id=None):
        """Best-effort maintenance of the mapped typed gameplay bit."""
        try:
            return self._apply_standard_space_visibility(space_id)
        except _LiveSpaceVisibilityPending:
            # The mapping itself already received the selected bit.  The
            # periodic guard can finish the typed write when exact #1513
            # publishes this client-only space through BigWorld.spaces.
            return None
        except Exception as error:
            # Visibility only filters map decoration such as inactive bases.
            # A missing client-only space contract must never discard an
            # otherwise playable battle.
            self._standard_space_visibility = None
            self._warn_standard_space_visibility(error)
            return None


    def _standard_visibility_contract(self):
        """Return the selected gameplay bit and exact client/server masks."""
        visibility = getattr(
            self._runtime, 'client_visibility_flags', None)
        gameplay_mask = getattr(
            self._runtime, 'arena_visibility_mask', None)
        if visibility is None or not callable(gameplay_mask):
            raise RuntimeError(
                '#1513 space visibility boundary is unavailable')
        try:
            # These are unsigned 32-bit masks.  CLIENT_MASK is a Python long
            # in the 32-bit #1513 client and cannot be narrowed through int().
            client_bits = visibility.CLIENT_MASK
            server_bits = visibility.SERVER_MASK
            gameplay_id = int(self._arena_type.gameplayID)
            selected_bit = gameplay_mask(gameplay_id)
        except (AttributeError, TypeError, ValueError, OverflowError):
            raise RuntimeError(
                '#1513 space visibility contract is invalid')
        if (client_bits & server_bits or
                (client_bits | server_bits) != 0xffffffff or
                selected_bit <= 0 or selected_bit & (selected_bit - 1) or
                selected_bit & ~server_bits):
            raise RuntimeError(
                '#1513 gameplay visibility mask is invalid')
        return selected_bit, client_bits, server_bits


    def _prepare_standard_mapping_visibility(self, space_id):
        """Latch the CTF bit before the exact native mapping call."""
        selected_bit, client_bits, server_bits = \
            self._standard_visibility_contract()
        # This runtime exposes only standard CTF arenas.  The exact #1513
        # native helper narrows the hard-coded all-bits mapping mask to this
        # one wire bit; reject any build/data drift before touching code.
        if selected_bit != 0x00000001:
            raise RuntimeError(
                '#1513 standard gameplay visibility bit is not 0x1')
        self._standard_space_visibility = (
            space_id, selected_bit, client_bits, server_bits)
        self._next_space_visibility_check = (
            self._clock() + SPACE_VISIBILITY_CHECK_SECONDS)
        return selected_bit


    def _apply_standard_space_visibility(self, space_id=None):
        """Maintain the live typed property after geometry is mapped."""
        selected_bit, client_bits, server_bits = \
            self._standard_visibility_contract()
        if space_id is None:
            space_id = self._avatar.spaceID
        self._standard_space_visibility = (
            space_id, selected_bit, client_bits, server_bits)
        self._next_space_visibility_check = (
            self._clock() + SPACE_VISIBILITY_CHECK_SECONDS)
        space = self._live_standard_space(space_id)
        actual = space.itemsVisibilityMask
        if actual != selected_bit:
            space.itemsVisibilityMask = selected_bit
            actual = space.itemsVisibilityMask
        if actual != selected_bit:
            raise RuntimeError(
                '#1513 typed gameplay visibility mask was not applied: '
                'expected=0x%x actual=%r' % (selected_bit, actual))
        return selected_bit


    def _live_standard_space(self, space_id):
        """Return mapped space data, or defer while native publication lags."""
        spaces = getattr(self._runtime.bigworld, 'spaces', None)
        if spaces is None:
            raise RuntimeError(
                '#1513 live space visibility data is unavailable')
        try:
            return spaces[space_id]
        except KeyError:
            # Exact #1513 raises ``No space(<id>) exists.`` during the short
            # interval between geometry mapping and PySpaces publication.
            raise _LiveSpaceVisibilityPending()


    def _maintain_standard_space_visibility(self, now):
        """Restore a gameplay bit if later stock code widens the server mask."""
        boundary = self._standard_space_visibility
        if boundary is None or now < self._next_space_visibility_check:
            return False
        self._next_space_visibility_check = (
            now + SPACE_VISIBILITY_CHECK_SECONDS)
        space_id, selected_bit, client_bits, server_bits = boundary
        try:
            space = self._live_standard_space(space_id)
            current = space.itemsVisibilityMask
            if current & server_bits == selected_bit:
                return False
            # Preserve any live client-only flags while replacing only the
            # server gameplay selection that controls bases and capture zones.
            corrected = (current & client_bits) | selected_bit
            space.itemsVisibilityMask = corrected
            actual = space.itemsVisibilityMask
            if actual != corrected:
                raise RuntimeError(
                    '#1513 typed gameplay visibility mask was not applied: '
                    'expected=0x%x actual=%r' % (corrected, actual))
        except _LiveSpaceVisibilityPending:
            return False
        except Exception as error:
            self._standard_space_visibility = None
            self._warn_standard_space_visibility(error)
            return False
        return True


    def _warn_standard_space_visibility(self, error):
        if self._space_visibility_warning_reported:
            return
        self._space_visibility_warning_reported = True
        self._warn_optional_failure('map visibility filtering', error)


    def _invalidate_native_arena_info(self):
        """Start stock BattleLoading after player id and roster are present."""
        provider = getattr(self._avatar, 'guiSessionProvider', None)
        shared = getattr(provider, 'shared', None)
        arena_load = getattr(shared, 'arenaLoad', None)
        invalidate = getattr(arena_load, 'invalidateArenaInfo', None)
        if not callable(invalidate):
            raise RuntimeError('native arena-load controller is unavailable')
        invalidate()


    def _synchronise_player_identity(self, expected_vehicle_id):
        """Refresh ArenaDP before marker plugins cache the local vehicle id."""
        expected_vehicle_id = int(expected_vehicle_id)
        if expected_vehicle_id <= 0:
            raise RuntimeError('#1513 player vehicle identity is invalid')
        get_player = getattr(self._runtime.bigworld, 'player', None)
        if not callable(get_player):
            raise RuntimeError('#1513 BigWorld player API is unavailable')
        current_player = get_player()
        if current_player is not self._avatar:
            raise RuntimeError(
                '#1513 BigWorld player changed before ArenaDP refresh')
        avatar_vehicle_id = int(getattr(current_player, 'playerVehicleID', 0))
        if avatar_vehicle_id != expected_vehicle_id:
            raise RuntimeError(
                '#1513 Avatar player identity mismatch before ArenaDP '
                'refresh: expected=%s avatar=%s' % (
                    expected_vehicle_id, avatar_vehicle_id))
        avatar_team = int(getattr(current_player, 'team', 0))
        if avatar_team not in (1, 2):
            raise RuntimeError(
                '#1513 Avatar team is invalid before ArenaDP refresh: '
                'team=%s' % avatar_team)
        provider = getattr(self._avatar, 'guiSessionProvider', None)
        get_arena_dp = getattr(provider, 'getArenaDP', None)
        if not callable(get_arena_dp):
            raise RuntimeError('#1513 ArenaDP provider is unavailable')
        arena_dp = get_arena_dp()
        required = getattr(arena_dp, 'isRequiredDataExists', None)
        get_player_vehicle_id = getattr(
            arena_dp, 'getPlayerVehicleID', None)
        if not callable(required) or not callable(get_player_vehicle_id):
            raise RuntimeError('#1513 ArenaDP player identity API is unavailable')
        # #1513 initializes ArenaDP before the local Vehicle exists, so its
        # cached player id is the integer 0.  getPlayerVehicleID(True) only
        # refreshes a None cache and therefore cannot repair that state.
        # isRequiredDataExists() is the stock boundary which treats 0 as
        # incomplete and re-reads the already-validated Avatar identity.
        if not required():
            raise RuntimeError('#1513 ArenaDP player identity is incomplete')
        refreshed_vehicle_id = int(get_player_vehicle_id(False))
        if refreshed_vehicle_id != expected_vehicle_id:
            raise RuntimeError(
                '#1513 ArenaDP player identity refresh mismatch: '
                'expected=%s arenaDP=%s' % (
                    expected_vehicle_id, refreshed_vehicle_id))
        self._runtime.compatibility.synchronise_vehicle_marker_identity(
            expected_vehicle_id)
        return self._assert_player_identity(expected_vehicle_id)


    def _assert_player_identity(self, expected_vehicle_id):
        """Reject any drift that would relabel player damage as ally damage."""
        expected_vehicle_id = int(expected_vehicle_id)
        avatar_vehicle_id = int(getattr(self._avatar, 'playerVehicleID', 0))
        provider = getattr(self._avatar, 'guiSessionProvider', None)
        get_arena_dp = getattr(provider, 'getArenaDP', None)
        if not callable(get_arena_dp):
            raise RuntimeError('#1513 ArenaDP provider is unavailable')
        arena_dp = get_arena_dp()
        get_player_vehicle_id = getattr(
            arena_dp, 'getPlayerVehicleID', None)
        if not callable(get_player_vehicle_id):
            raise RuntimeError('#1513 ArenaDP player identity API is unavailable')
        arena_vehicle_id = int(get_player_vehicle_id(False))
        if (avatar_vehicle_id != expected_vehicle_id or
                arena_vehicle_id != expected_vehicle_id):
            raise RuntimeError(
                '#1513 player identity mismatch: expected=%s avatar=%s '
                'arenaDP=%s' % (
                    expected_vehicle_id, avatar_vehicle_id,
                    arena_vehicle_id))
        self._runtime.compatibility.assert_vehicle_marker_identity(
            expected_vehicle_id)
        return True


    def _release_retained_client_space(self, space_id, mapping_id=0):
        """Close the exact #1513 space even if stock destroy lost its id."""
        try:
            space_id = int(space_id or 0)
            mapping_id = int(mapping_id or 0)
        except (TypeError, ValueError):
            return RuntimeError('stock map teardown exposed invalid space ids')
        if space_id <= 0:
            return None
        is_client_space = getattr(
            self._runtime.bigworld, 'isClientSpace', None)
        if not callable(is_client_space):
            return None
        try:
            retained = bool(is_client_space(space_id))
        except Exception as error:
            return error
        if not retained:
            return None
        first_error = None
        if mapping_id > 0:
            remove_mapping = getattr(
                self._runtime.bigworld, 'delSpaceGeometryMapping', None)
            if callable(remove_mapping):
                try:
                    remove_mapping(space_id, mapping_id)
                except Exception as error:
                    first_error = error
        for name in ('clearSpace', 'releaseSpace'):
            function = getattr(self._runtime.bigworld, name, None)
            if not callable(function):
                if first_error is None:
                    first_error = RuntimeError(
                        'BigWorld.%s is unavailable' % name)
                continue
            try:
                function(space_id)
            except Exception as error:
                if first_error is None:
                    first_error = error
        try:
            retained = bool(is_client_space(space_id))
        except Exception as error:
            if first_error is None:
                first_error = error
            retained = True
        if retained and first_error is None:
            first_error = RuntimeError(
                'stock map teardown retained client space %s' % space_id)
        return first_error


    def _read_engine_player(self):
        try:
            return self._runtime.bigworld.player(), None
        except ReferenceError:
            return None, None
        except Exception as error:
            return None, error


    def _force_clear_engine_player(self, retained_message):
        first_error = None
        found_clear = False
        player = None
        try:
            self._runtime.compatibility.retire_current_player()
        except Exception as error:
            first_error = error
        for name in ('clearEntitiesAndSpaces', 'clearAllSpaces'):
            clear = getattr(self._runtime.bigworld, name, None)
            if not callable(clear):
                continue
            found_clear = True
            succeeded = False
            try:
                clear()
                succeeded = True
            except Exception as error:
                if first_error is None:
                    first_error = error
            player, player_error = self._read_engine_player()
            if player_error is not None and first_error is None:
                first_error = player_error
            if succeeded and player_error is None and player is None:
                return first_error
        if not found_clear:
            return RuntimeError('no engine entity-clear boundary is available')
        if player is not None:
            return RuntimeError(retained_message)
        return first_error
