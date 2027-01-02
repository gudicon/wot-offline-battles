"""Choose the vehicles of a battle's Bots from the exact client's catalogue.

The mixin needs `_runtime` (`nations` and `vehicles`), `_start_message`,
`client`, `_worker_mode` and `_resolve_descriptor(name)` of its owner and leaves
its choice in `_bot_vehicle_assignments`, keyed by team and slot.
"""
from __future__ import print_function

import random

from gui.mods.offline_lan_0922 import vehicle_blacklist
from gui.mods.offline_lan_0922 import vehicle_configuration
from gui.mods.offline_lan_0922.ai import planner as bot_planner


def _field(value, name, default=None):
    if isinstance(value, dict):
        return value.get(name, default)
    return getattr(value, name, default)


class BotLineup(object):
    @staticmethod
    def _vehicle_excluded(entry):
        name = _field(entry, 'name')
        if vehicle_blacklist.is_unusable(name):
            return True
        return not vehicle_configuration.is_standard_battle_vehicle(entry)

    @staticmethod
    def _vehicle_class_order(entry):
        tags = _field(entry, 'tags', ()) or ()
        for tag, order in (('heavyTank', 0), ('mediumTank', 1),
                           ('AT-SPG', 2), ('lightTank', 3), ('SPG', 4)):
            if tag in tags:
                return order
        return 1

    @staticmethod
    def _vehicle_profile(entry):
        """Convert a #1513 vehicle item or descriptor type to AI data."""
        return {
            'name': str(_field(entry, 'name', '')),
            'level': int(_field(entry, 'level', 1) or 1),
            'tags': _field(entry, 'tags', ()) or (),
        }

    def _prepare_bot_vehicle_assignments(self, player_descriptor):
        """Build the mature mirrored 0.8.2 line-up afresh per battle.

        There is deliberately no process-wide vehicle pool.  The selected
        battle tiers and role template are shared by both teams, humans remove
        their matching slots, and bots fill the remainder from the complete
        eligible #1513 vehicle catalog.  Every process derives the same local
        random stream from the server roster; otherwise the hidden worker and
        visible client pre-load different tanks before the canonical manifest
        arrives and the real line-up is loaded again during the countdown.
        """
        try:
            planning_descriptor = player_descriptor
            server_players = []
            for raw in self._start_message.get('players') or ():
                if not isinstance(raw, dict):
                    continue
                try:
                    player_id = int(raw.get('id'))
                    if player_id <= 0:
                        continue
                except (TypeError, ValueError, OverflowError):
                    continue
                server_players.append((player_id, raw))
            server_players.sort(key=lambda value: value[0])
            if server_players:
                # The off-map worker Avatar is only an engine loading carrier.
                # Visible LAN clients must use this same canonical anchor too;
                # anchoring each process to its own selected tank gives every
                # client a different speculative roster in a mixed-tier room.
                anchor_id, anchor = server_players[0]
                vehicle_name = anchor.get('vehicle')
                if vehicle_name and not (
                        not self._worker_mode and
                        anchor_id == getattr(
                            self.client, 'player_id', None)):
                    planning_descriptor = self._resolve_descriptor(
                        vehicle_name)
            player_profile = self._vehicle_profile(
                planning_descriptor.type)
            tier = int(player_profile['level'])
            tier_mode = bot_planner.normalize_bot_tier_mode(
                self._start_message.get('bot_tier_mode'))
            excluded_names = set(
                self._start_message.get('bot_excluded_vehicles') or ())
            all_candidates = []
            for nation in self._runtime.nations.AVAILABLE_NAMES:
                nation_id = self._runtime.nations.INDICES[nation]
                values = self._runtime.vehicles.g_list.getList(nation_id)
                iterator = getattr(values, 'itervalues', None)
                entries = iterator() if callable(iterator) else values.values()
                for entry in entries:
                    if not self._vehicle_excluded(entry):
                        all_candidates.append(self._vehicle_profile(entry))
            candidates = [
                candidate for candidate in all_candidates
                if bot_planner.vehicle_in_bot_tier_mode(
                    tier, candidate['level'], tier_mode)
            ]
            if not candidates:
                return False
            automatic_candidates = [candidate for candidate in candidates
                                    if candidate['name'] not in excluded_names]
            if automatic_candidates:
                candidates = automatic_candidates
            # If every candidate was excluded, retain the template shape only
            # until explicit slot overrides below can fill a fully pinned team.
            # The final automatic pool and completeness check still forbid a
            # fallback to an excluded player tank.
            candidates.sort(key=lambda value: (
                int(value.get('level', 0)),
                self._vehicle_class_order(value),
                str(value.get('name', ''))))

            seed_players = ';'.join(
                '%d,%s,%s,%s' % (
                    player_id, raw.get('team', ''), raw.get('slot', ''),
                    raw.get('vehicle', ''))
                for player_id, raw in server_players)
            seed_bots = ';'.join(
                '%s,%s,%s' % (
                    raw.get('id', ''), raw.get('team', ''),
                    raw.get('slot', ''))
                for raw in sorted(
                    (value for value in
                     (self._start_message.get('bots') or ())
                     if isinstance(value, dict)),
                    key=lambda value: (
                        int(value.get('team', 0)),
                        int(value.get('slot', 0)),
                        int(value.get('id', 0)))))
            lineup_random = random.Random(bot_planner.stable_seed(
                'battle-lineup-v1', self._start_message.get('round_id'),
                self._start_message.get('map'), seed_players, seed_bots))

            roster = self._start_message.get('bots') or ()
            bots_by_team = dict((team, sorted(
                (raw for raw in roster if isinstance(raw, dict) and
                 int(raw.get('team', 0)) == team),
                key=lambda raw: int(raw.get('slot', 0))))
                for team in (1, 2))
            humans_by_team = {1: [], 2: []}
            for raw in self._start_message.get('players') or ():
                if not isinstance(raw, dict):
                    continue
                if self._worker_mode:
                    try:
                        if int(raw.get('id')) <= 0:
                            continue
                    except (TypeError, ValueError, OverflowError):
                        continue
                team = int(raw.get('team', 0) or 0)
                if team not in humans_by_team:
                    continue
                try:
                    if (not self._worker_mode and raw.get('id') == getattr(
                            self.client, 'player_id', None)):
                        descriptor = player_descriptor
                    else:
                        descriptor = self._resolve_descriptor(
                            raw.get('vehicle'))
                    humans_by_team[team].append(
                        self._vehicle_profile(descriptor.type))
                except Exception:
                    pass
            if not humans_by_team[1] and not humans_by_team[2]:
                team = int(getattr(self.client, 'team', 1) or 1)
                humans_by_team[1 if team != 2 else 2].append(player_profile)

            available_tiers = sorted(set(
                int(candidate['level']) for candidate in candidates))
            match_tiers = list(bot_planner.bot_match_tiers(
                tier, tier_mode, lineup_random.random(),
                lineup_random.random(), available_tiers))
            for profiles in humans_by_team.values():
                for profile in profiles:
                    if profile['level'] not in match_tiers:
                        match_tiers.append(profile['level'])
                    if not any(
                            candidate['level'] == profile['level'] and
                            bot_planner.vehicle_match_class(candidate) ==
                            bot_planner.vehicle_match_class(profile)
                            for candidate in candidates):
                        candidates.append(profile)
            match_tiers = tuple(sorted(set(match_tiers)))
            team_size = max(
                len(humans_by_team[team]) + len(bots_by_team[team])
                for team in (1, 2))
            requirements = bot_planner.shared_human_requirements(
                humans_by_team)
            template = bot_planner.build_match_template(
                candidates, team_size, player_profile, match_tiers,
                lineup_random, requirements)
            automatic_candidates = [
                candidate for candidate in candidates
                if candidate['name'] not in excluded_names]

            assignments = {}
            for team in (1, 2):
                team_bots = bots_by_team[team]
                picked = bot_planner.remaining_match_template(
                    template, humans_by_team[team])
                # Human tier/class reservations may mirror their exact tank.
                # Apply profile exclusions after removing human slots so that
                # those reservations cannot put an edited tank back in a Bot.
                picked = [entry for entry in picked
                          if entry['name'] not in excluded_names]
                # Apply the bot-only quota after removing human slots. A human
                # SPG must not force mirrored artillery onto the opposing bots.
                # Explicit lineup overrides below retain the host's choices.
                picked = bot_planner.select_bot_lineup(
                    picked or automatic_candidates, len(team_bots),
                    spg_limit=0, fallback_candidates=automatic_candidates)
                picked = list(picked[:len(team_bots)])
                lineup_random.shuffle(picked)
                picked.sort(key=self._vehicle_class_order)
                for raw, entry in zip(team_bots, picked):
                    assignments[(team, int(raw.get('slot', 0)))] = \
                        entry['name']
            allowed_names = set(
                candidate['name'] for candidate in all_candidates)
            bot_slots = set((team, int(raw.get('slot', 0)))
                            for team in (1, 2) for raw in bots_by_team[team])
            for raw in self._start_message.get('bot_lineup') or ():
                if not isinstance(raw, dict):
                    self._bot_vehicle_assignments = {}
                    return False
                try:
                    team = int(raw.get('team'))
                    slot = int(raw.get('slot'))
                except (TypeError, ValueError, OverflowError):
                    self._bot_vehicle_assignments = {}
                    return False
                vehicle = raw.get('vehicle')
                if team not in (1, 2) or not 0 <= slot < 15:
                    self._bot_vehicle_assignments = {}
                    return False
                if vehicle is None:
                    # A slot that pins only its Bot skill tier keeps the
                    # generated vehicle; the worker reads that tier directly.
                    continue
                if vehicle not in allowed_names:
                    self._bot_vehicle_assignments = {}
                    return False
                if (team, slot) in bot_slots:
                    assignments[(team, slot)] = vehicle
            if excluded_names and set(assignments) != bot_slots:
                self._bot_vehicle_assignments = {}
                return False
            self._bot_vehicle_assignments = assignments
            return True
        except Exception as error:
            print('[Offline LAN 0.9.22] no Bot line-up: %r' % error)
            # The local tank remains a valid descriptor fallback. The complete
            # roster table itself is a #1513 retail API and is ABI-audited.
            self._bot_vehicle_assignments = {}
            return False
