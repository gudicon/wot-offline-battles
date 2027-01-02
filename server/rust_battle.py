"""Battles of the standalone Rust server behind the LAN waiting room.

The waiting room stays what it was: players, teams, map, line-up and receipts.
`RustLobby` replaces its simulation. It asks the clients which modules they
mount, prepares the files of these vehicles and of the map, runs one Rust
server for the battle and settles the battle by that server's own statistics.
No game process runs beside the players' clients.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import zipfile
from concurrent.futures import ProcessPoolExecutor
from dataclasses import dataclass, fields
from pathlib import Path

from gui.mods.offline_lan_0922 import bot_gunnery
from gui.mods.offline_lan_0922.rust_client import CLIENT_BUILD, RustConnection
from gui.mods.offline_lan_0922.rust_development import checked_scenario

SETTINGS_ENV = "WOT_0922_RUST_BATTLES"
CAPABILITY = "rust_battle_v1"
PORT = 28783
FIT_SECONDS = 30.0
BUILD_SECONDS = 300.0
START_SECONDS = 60.0
# The lobby counts its ticks from the same moment: PREBATTLE_SECONDS.
COUNTDOWN_SECONDS = 10
# Every vehicle builds on this map; a battle then names its own map and poses.
TEMPLATE_MAP = "38_mannerheim_line"
DEATH_REASONS = {"shot": 0, "fire": 1, "ram": 2, "fall": 3, "drowning": 5}
MAX_BUILDERS = 6
# Radio calls which a server crew can carry out.
CALLS = frozenset((
    "ATTACK", "STOP", "TURNBACK", "BACKTOBASE", "ATTENTIONTOCELL", "FOLLOWME", "HELPME",
    "HELPMEEX", "ATTACKENEMY", "SUPPORTMEWITHFIRE"))


@dataclass(frozen=True)
class Settings:
    """Where the Rust server, the exporters and their resources are."""

    server: str
    generator: str
    tools: str
    physics: str
    runtime: str
    navigation: str
    foliage: str
    client: str
    cache: str

    @classmethod
    def from_environment(cls, environment=None):
        raw = (os.environ if environment is None else environment).get(SETTINGS_ENV)
        if not raw:
            return None
        value = json.loads(raw)
        names = {field.name for field in fields(cls)}
        if (not isinstance(value, dict) or set(value) != names or
                any(not isinstance(path, str) or not path for path in value.values())):
            raise ValueError("%s needs the paths %s" % (SETTINGS_ENV, ", ".join(sorted(names))))
        return cls(**value)

    def check(self):
        """Name the first missing resource before anybody waits for a battle."""
        for path in (self.server, self.generator, self.runtime, self.physics):
            if not os.path.isfile(path):
                raise ValueError("a Rust battle file is missing: %s" % path)
        for path in (self.tools, self.navigation, self.client):
            if not os.path.isdir(path):
                raise ValueError("a Rust battle directory is missing: %s" % path)

    def version(self):
        """Identify everything which shapes the prepared files."""
        digest = hashlib.sha256()
        sources = [Path(self.generator), Path(self.runtime), Path(self.physics)]
        sources += sorted(Path(self.tools).glob("*.py"))
        for path in sources:
            digest.update(path.name.encode("utf-8"))
            digest.update(path.read_bytes())
        scripts = os.stat(os.path.join(self.client, "res", "packages", "scripts.pkg"))
        digest.update(("%d %d" % (scripts.st_size, scripts.st_mtime_ns)).encode("ascii"))
        return digest.hexdigest()[:16]


def _publish(folder, build):
    """Fill a folder completely or not at all; another builder may be faster."""
    if os.path.isdir(folder):
        return folder
    parent = os.path.dirname(folder)
    os.makedirs(parent, exist_ok=True)
    work = tempfile.mkdtemp(prefix=".new-", dir=parent)
    try:
        build(work)
        try:
            os.rename(work, folder)
        except OSError:
            if not os.path.isdir(folder):
                raise
    finally:
        shutil.rmtree(work, ignore_errors=True)
    return folder


def _tools(settings):
    if settings.tools not in sys.path:
        sys.path.insert(0, settings.tools)


def build_template(settings, folder):
    """What every vehicle needs: the client's vehicle catalogue and one map."""
    def build(work):
        _tools(settings)
        from bake_environment_0922 import export_environment
        from bake_vehicles_0922 import export
        export_environment(settings.client, TEMPLATE_MAP, os.path.join(work, "environment.json"))
        with zipfile.ZipFile(
                os.path.join(settings.client, "res", "packages", "scripts.pkg")) as archive:
            catalogue = export(archive)
        with open(os.path.join(work, "vehicles.json"), "w", encoding="utf-8") as stream:
            json.dump(catalogue, stream, sort_keys=True, allow_nan=False)
        shutil.copyfile(settings.physics, os.path.join(work, "physics.json"))
    return _publish(folder, build)


def build_map(settings, map_name, folder):
    def build(work):
        _tools(settings)
        from bake_collision_0922 import export_collision
        from bake_destructible_scene_0922 import export_scene
        from bake_environment_0922 import export_environment
        export_collision(settings.client, map_name, os.path.join(work, "collision.wotcoll"))
        export_environment(settings.client, map_name, os.path.join(work, "environment.json"))
        export_scene(settings.client, map_name, os.path.join(work, "destructibles.json"))
    return _publish(folder, build)


def build_vehicle(settings, selection, template, folder):
    def build(work):
        _tools(settings)
        from garage_tank_profile_0922 import build_profile, build_target
        build_profile(settings.client, template, settings.runtime,
                      os.path.join(template, "environment.json"), settings.generator,
                      selection, work)
        build_target(settings.client, selection, work)
    return _publish(folder, build)


def selection_folder(selection):
    raw = json.dumps(selection, sort_keys=True, separators=(",", ":")).encode("utf-8")
    name = re.sub(r"[^A-Za-z0-9_-]+", "_", selection["vehicle"])[:48]
    return "%s-%s" % (name, hashlib.sha256(raw).hexdigest()[:16])


def checked_selection(value, vehicle=None):
    """A client names modules only; the exporter reads their numbers itself."""
    identity = dict(client_build=CLIENT_BUILD, map=TEMPLATE_MAP)
    selection = checked_scenario(dict(map_identity=identity, selection=value))["selection"]
    if vehicle is not None and selection["vehicle"] != vehicle:
        raise ValueError("the modules belong to another vehicle")
    return selection


class Workshop:
    """Prepare maps and vehicles once and keep them for the next battles."""

    def __init__(self, settings, executor=None):
        self.settings = settings
        self._executor = executor
        version = settings.version()
        self.root = os.path.join(settings.cache, version)
        # Files of earlier versions and of killed battles are of no use any more.
        if os.path.isdir(settings.cache):
            for name in os.listdir(settings.cache):
                if re.fullmatch("[0-9a-f]{16}", name) and name != version:
                    shutil.rmtree(os.path.join(settings.cache, name), ignore_errors=True)
        shutil.rmtree(os.path.join(self.root, "battles"), ignore_errors=True)

    def prepare(self, map_name, places, folder, log=print):
        """Write one battle's manifest and return its files."""
        settings = self.settings
        template = os.path.join(self.root, "template")
        folders = {selection_folder(place["selection"]): place["selection"] for place in places}
        folders = {name: (selection, os.path.join(self.root, "vehicles", name))
                   for name, selection in folders.items()}
        maps = os.path.join(self.root, "maps", map_name)
        missing = [name for name, (unused, path) in folders.items() if not os.path.isdir(path)]
        failed = {}
        if missing or not os.path.isdir(maps) or not os.path.isdir(template):
            log("RUST BATTLE prepares map=%s vehicles=%d of %d" % (
                map_name, len(missing), len(folders)))
            workers = max(1, min(MAX_BUILDERS, (os.cpu_count() or 2) // 2, len(missing) + 1))
            executor = self._executor or ProcessPoolExecutor(max_workers=workers)
            try:
                scene = executor.submit(build_map, settings, map_name, maps)
                executor.submit(build_template, settings, template).result(BUILD_SECONDS)
                jobs = {name: executor.submit(build_vehicle, settings, folders[name][0],
                                              template, folders[name][1]) for name in missing}
                for name, job in jobs.items():
                    try:
                        job.result(BUILD_SECONDS)
                    except Exception as error:
                        failed[name] = error
                scene.result(BUILD_SECONDS)
            finally:
                if self._executor is None:
                    executor.shutdown(wait=False)
        self._replace_failed(places, failed, log)
        return self._manifest(map_name, places, folder, maps)

    @staticmethod
    def _replace_failed(places, failed, log):
        """A crew can drive another vehicle of this battle; a player cannot."""
        if not failed:
            return
        for place in places:
            name = selection_folder(place["selection"])
            if name not in failed:
                continue
            if place["player"]:
                raise ValueError("%s has no Rust profile: %s" % (
                    place["selection"]["vehicle"], failed[name]))
            usable = [other for other in places
                      if selection_folder(other["selection"]) not in failed]
            usable.sort(key=lambda other: (other["team"] != place["team"], other["player"]))
            if not usable:
                raise ValueError("no vehicle of this battle has a Rust profile")
            log("RUST BATTLE replaces %s by %s: %s" % (
                place["selection"]["vehicle"], usable[0]["selection"]["vehicle"], failed[name]))
            place["selection"] = usable[0]["selection"]

    def _manifest(self, map_name, places, folder, maps):
        identity = dict(client_build=CLIENT_BUILD, map=map_name)
        os.makedirs(folder, exist_ok=True)
        written, vehicles = set(), []
        for place in places:
            name = selection_folder(place["selection"])
            if name not in written:
                written.add(name)
                for kind in ("tank-profile", "target"):
                    source = os.path.join(self.root, "vehicles", name, kind + ".json")
                    with open(source, encoding="utf-8") as stream:
                        value = json.load(stream)
                    value["map_identity"] = identity
                    target = os.path.join(folder, "%s.%s.json" % (name, kind))
                    with open(target, "w", encoding="utf-8") as stream:
                        json.dump(value, stream, separators=(",", ":"))
            vehicles.append(dict(
                profile=name + ".tank-profile.json", target=name + ".target.json",
                team=place["team"], name=place["name"], player=place["player"]))
            if "rating" in place:
                vehicles[-1]["rating"] = place["rating"]
        path = os.path.join(folder, "battle.json")
        with open(path, "w", encoding="utf-8") as stream:
            json.dump(dict(format="wot-development-battle-v1", vehicles=vehicles), stream)
        return dict(
            battle=path, collision=os.path.join(maps, "collision.wotcoll"),
            environment=os.path.join(maps, "environment.json"),
            destructibles=os.path.join(maps, "destructibles.json"),
            navigation=os.path.join(self.settings.navigation, map_name + ".json"),
            foliage=os.path.join(self.settings.foliage, map_name + ".json"))


def server_command(settings, files, host, port, seconds):
    command = [settings.server, "--bind", "%s:%d" % (host, port),
               "--battle-seconds", str(int(seconds)),
               "--countdown-seconds", str(COUNTDOWN_SECONDS), "--until-stdin-closes"]
    for name in ("battle", "collision", "environment", "destructibles", "navigation", "foliage"):
        if name == "foliage" and not os.path.isfile(files[name]):
            continue
        command += ["--" + name, files[name]]
    return command


class Process:
    """One Rust battle server and the lobby's observing connection to it."""

    def __init__(self, command, port, popen=subprocess.Popen, connect=RustConnection.connect,
                 clock=time.monotonic):
        self._port, self._connect, self._clock = port, connect, clock
        self._connection, self._asked, self._request = None, None, None
        self.ready, self.told = False, None
        # Radio calls which hold now, those the server has, and its last refusal.
        self.calls, self._called, self.refused = [], [], None
        # The server ends with this pipe, even when the lobby is killed.
        self._process = popen(command, stdin=subprocess.PIPE,
                              creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))

    def poll(self):
        """Read what arrived and ask for fresh statistics once a second."""
        if self._process.poll() is not None:
            raise RuntimeError("the Rust server exited with code %s" % self._process.returncode)
        if self._connection is None:
            try:
                self._connection = self._connect(
                    ("127.0.0.1", self._port), "Lobby", .05, observer=True)
            except OSError:
                return
        for message in self._connection.poll():
            if message.get("type") == "error":
                self.refused = message.get("code")
            if message.get("type") == "reply" and message.get("request_id") == self._request:
                self._request = None
                # The server forgets a battle as soon as its last player is gone.
                if (self.told is None or not self.told["battle"]["started"] or
                        message["battle"]["started"]):
                    self.told = message
        if self._connection.closed:
            raise RuntimeError("the Rust server closed the lobby's connection")
        self.ready = self._connection.welcome is not None
        now = self._clock()
        if self.ready and self._request is None and (
                self._asked is None or now - self._asked >= 1.0):
            self._asked, self._request = now, self._connection.request("statistics")
        if self.ready and self.calls != self._called:
            self._called = self.calls
            self._connection.request("calls", calls=self.calls)

    def stop(self):
        if self._connection is not None:
            self._connection.close()
            self._connection = None
        if self._process.poll() is None:
            self._process.terminate()
            try:
                self._process.wait(timeout=5.0)
            except subprocess.TimeoutExpired:
                self._process.kill()
                self._process.wait()
        if self._process.stdin is not None:
            self._process.stdin.close()


class Round:
    """What one battle still waits for."""

    def __init__(self, message, deadline):
        self.message, self.deadline = message, deadline
        self.round_id = message["round_id"]
        self.stage = "fitting"
        self.fits, self.bots, self.shells = {}, {}, {}
        self.places, self.actors = [], []
        self.files = self.error = self.process = None
        self.followed = None
        self.folder = None


def crit_mask(crits, devices, crew):
    """The client's bits for modules damaged or destroyed and crewmen knocked out."""
    mask = 0
    for name, state in crits:
        if state == "out":
            index = crew.get(name[:-len("Health")] if name.endswith("Health") else name)
            shift = 24
        else:
            index, shift = devices.get(name), 0 if state == "damaged" else 12
        if index is not None:
            mask |= 1 << (shift + index)
    return mask


class RustLobby:
    """A waiting room whose battles run in a standalone Rust server."""

    rust_settings = None
    rust_host = "127.0.0.1"
    rust_devices, rust_crew = {}, {}
    rust_authority = None
    rust_log = staticmethod(print)
    rust_process = Process

    def __init__(self, *args, **kwargs):
        self.rust_round = None
        self.rust_workshop = None
        super().__init__(*args, **kwargs)
        self._elect_bot_authority()

    # The clients accept a battle only from infrastructure, never from a player.
    def _elect_bot_authority(self):
        self.bot_authority_id = self.rust_authority

    def _authority_fields(self):
        return {"worker_status": "connected", "worker_failure_reason": ""}

    def _start_refusal(self):
        if any(CAPABILITY not in player.capabilities
               for player in self.players.values() if player.connected):
            return "missing_rust_battle_capability"
        try:
            self.rust_settings.check()
        except (OSError, ValueError) as error:
            self.rust_log("RUST BATTLE refused: %s" % error)
            return "rust_battle_files_missing"
        return None

    def _activate_battle_if_ready(self):
        return None

    def _maybe_finish_battle(self):
        return False

    def request_start(self, player_id, requested_map=None, requested_round_seconds=None):
        with self.lock:
            message, error = super().request_start(
                player_id, requested_map, requested_round_seconds)
            if message is None:
                return None, error
            self._stop_rust_round()
            self.rust_round = Round(message, time.monotonic() + FIT_SECONDS)
            return {
                "type": "rust_prepare", "protocol": message["protocol"],
                "round_id": message["round_id"], "map": message["map"],
                "host_player_id": message["host_player_id"],
                "players": [{name: player[name] for name in ("id", "team", "slot", "vehicle")}
                            for player in message["players"]],
                "bots": message["bots"], "bot_tier_mode": message["bot_tier_mode"],
                "bot_lineup": message["bot_lineup"],
                "bot_excluded_vehicles": message["bot_excluded_vehicles"],
            }, None

    def publish_start(self, message):
        self.broadcast(message)

    def accept_rust_fit(self, player_id, message):
        """Keep which modules one client mounts, and the host's choice for the crews."""
        with self.lock:
            battle, player = self.rust_round, self.players.get(player_id)
            if (battle is None or battle.stage != "fitting" or player is None or
                    message.get("round_id") != battle.round_id):
                return False
            if message.get("error"):
                battle.error = "%s: %s" % (player.name, str(message["error"])[:160])
                return False
            try:
                selection = checked_selection(message.get("selection"), player.vehicle)
                shells = message.get("shells")
                if (not isinstance(shells, list) or not 1 <= len(shells) <= 16 or
                        any(type(shell) is not int or shell < 1 for shell in shells)):
                    raise ValueError("the gun's shells are missing")
                bots = {}
                if player_id == battle.message["host_player_id"]:
                    for row in message.get("bots") or ():
                        bots[int(row["id"])] = checked_selection(row["selection"])
                    if set(bots) != {bot["id"] for bot in battle.message["bots"]}:
                        raise ValueError("the line-up is incomplete")
                    battle.bots = bots
            except (KeyError, TypeError, ValueError) as error:
                battle.error = "%s: %s" % (player.name, error)
                return False
            battle.fits[player_id], battle.shells[player_id] = selection, shells
            return True

    def _rust_participants(self):
        return [player for player in self.players.values()
                if player.connected and player.participating]

    def _start_building(self, battle):
        """Order the places by team and slot, as the map's line-up expects them."""
        rows = [(player.team, player.slot, "player", player.player_id, player.name,
                 battle.fits[player.player_id]) for player in self._rust_participants()]
        rows += [(bot["team"], bot["slot"], "bot", bot["id"], bot["name"],
                  battle.bots[bot["id"]]) for bot in battle.message["bots"]]
        rows.sort(key=lambda row: row[:2])
        battle.actors = [(row[2], row[3]) for row in rows]
        battle.places = [dict(team=row[0], player=row[2] == "player", name=row[4],
                              selection=row[5]) for row in rows]
        pins = {(entry["team"], entry["slot"]): entry["skill"]
                for entry in battle.message["bot_lineup"] or () if "skill" in entry}
        for row, place in zip(rows, battle.places):
            if not place["player"]:
                pin = pins.get(row[:2])
                place["rating"] = (
                    bot_gunnery.rating_for_skill(pin) if pin else bot_gunnery.resolve_rating(
                        battle.message["bot_skill_mode"], battle.round_id, *row[:2]))
        battle.stage, battle.deadline = "building", time.monotonic() + BUILD_SECONDS

        def build():
            try:
                if self.rust_workshop is None:
                    self.rust_workshop = Workshop(self.rust_settings)
                battles = os.path.join(self.rust_workshop.root, "battles")
                os.makedirs(battles, exist_ok=True)
                battle.folder = tempfile.mkdtemp(prefix="battle-", dir=battles)
                battle.files = self.rust_workshop.prepare(
                    battle.message["map"], battle.places, battle.folder, self.rust_log)
            except Exception as error:
                battle.error = str(error) or type(error).__name__
            with self.lock:
                if self.rust_round is not battle and battle.folder is not None:
                    shutil.rmtree(battle.folder, ignore_errors=True)
        threading.Thread(target=build, name="rust-battle-build", daemon=True).start()

    def _advance_rust_round(self):
        """Take one step towards the battle; runs on the tick thread."""
        with self.lock:
            battle = self.rust_round
            if battle is None or self.battle_result is not None:
                return
            if battle.stage == "fitting" and not battle.error:
                waiting = [player.name for player in self._rust_participants()
                           if player.player_id not in battle.fits]
                host = battle.message["host_player_id"]
                if not waiting and host in battle.fits:
                    self._start_building(battle)
                elif time.monotonic() >= battle.deadline or host not in self.players:
                    battle.error = "no answer from %s" % (", ".join(waiting) or "the host")
            elif battle.stage == "building" and battle.files is not None:
                battle.process = self.rust_process(server_command(
                    self.rust_settings, battle.files, self.rust_host, PORT,
                    self.battle_duration_seconds), PORT)
                battle.stage, battle.deadline = "starting", time.monotonic() + START_SECONDS
            elif battle.stage in ("building", "starting") and time.monotonic() >= battle.deadline:
                battle.error = "the Rust battle was not ready in time"
        if battle.process is not None:
            try:
                battle.process.poll()
            except (OSError, RuntimeError, ValueError) as error:
                battle.error = battle.error or str(error)
        with self.lock:
            if self.rust_round is not battle:
                return
            if battle.error:
                self._fail_rust_round(battle)
            elif battle.stage == "starting" and battle.process.ready:
                self._open_rust_battle(battle)
            elif battle.stage == "running":
                self._follow_rust_battle(battle)

    def _open_rust_battle(self, battle):
        battle.stage = "running"
        vehicles, bots = ({str(actor[1]): index + 1 for index, actor in enumerate(battle.actors)
                           if actor[0] == kind} for kind in ("player", "bot"))
        message = dict(battle.message, rust=dict(
            port=PORT, vehicles=vehicles, bots=bots,
            map_identity=dict(client_build=CLIENT_BUILD, map=battle.message["map"])))
        self.rust_log("RUST BATTLE ready round=%d map=%s vehicles=%d" % (
            battle.round_id, battle.message["map"], len(battle.actors)))
        self.broadcast_loading_transition(message)

    def _follow_rust_battle(self, battle):
        told = battle.process.told
        if told is None:
            return
        if self.phase == "loading" and (
                told["battle"]["started"] or told["battle"]["countdown"] is not None):
            self.phase, self.tick = "battle", 0
            self.state_revision += 1
            self.broadcast(self.lobby_message())
            self.rust_log("RUST BATTLE live round=%d" % battle.round_id)
        if told["result"] is not None:
            result = told["result"]
            self._settle_rust_battle(
                battle, result["winner"], result["reason"], result["base_team"])
        elif self.phase == "battle":
            if told is not battle.followed:
                battle.followed = told
                self._follow_rust_vehicles(battle, told)
            self._forward_calls(battle)

    def _follow_rust_vehicles(self, battle, told):
        """What the rules of the stock radio ask about places, sightings and crews."""
        actors = {index + 1: actor for index, actor in enumerate(battle.actors)}
        manifest, states, orders, known = [], {}, [], {1: set(), 2: set()}
        for index, vehicle in told["vehicles"].items():
            actor, place = actors.get(int(index)), battle.places[int(index) - 1]
            left, maximum = told["health"][index]
            if actor is None:
                continue
            if vehicle["spotted"]:
                known[3 - place["team"]].add(actor)
            if actor[0] == "player":
                player = self.players.get(actor[1])
                if player is not None:
                    player.x, player.z, player.yaw = (vehicle[name] for name in ("x", "z", "yaw"))
                    player.health, player.alive = left, left > 0
                    player.client_position = True
                continue
            manifest.append(dict(id=actor[1], name=place["name"], team=place["team"],
                                 vehicle=place["selection"]["vehicle"]))
            states[actor[1]] = dict(
                manifest[-1], x=vehicle["x"], z=vehicle["z"], yaw=vehicle["yaw"],
                health=left, max_health=maximum, alive=left > 0,
                critical=dict(destroyed=[] if vehicle["mobile"] else ["engineHealth"]))
            orders.append(dict(id=actor[1], combat_mode=vehicle["mode"] or ""))
        self.bot_manifest, self.bot_states = manifest, states
        self.bot_orders = dict(self.bot_orders, orders=orders)
        # Sightings belong to the team.
        self.player_spotted = {player.player_id: frozenset(known[player.team])
                               for player in self.players.values() if player.team in known}
        self.bot_spotted = {bot["id"]: frozenset(known[bot["team"]]) for bot in manifest}
        if told.get("bases"):
            self.capture_bases = {str(team): [list(told["bases"][team - 1])] for team in (1, 2)}

    def _forward_calls(self, battle):
        """Give the server the calls which still hold, in its own numbers."""
        places = {actor: index + 1 for index, actor in enumerate(battle.actors)}
        calls = []
        for order in self._active_team_commands_locked():
            call = dict(command=order["command"],
                        issuer=places[("player", order["issuer_id"])],
                        crews=[places[("bot", bot)] for bot in order["recipient_bot_ids"]])
            if "cell_index" in order:
                call["cell"] = order["cell_index"]
            if "target_kind" in order:
                kind = "player" if order["target_kind"] == "human" else "bot"
                call["target"] = places[(kind, order["target_id"])]
            if order["command"] in CALLS:
                calls.append(call)
        battle.process.calls = calls
        if battle.process.refused is not None:
            self.rust_log("RUST BATTLE calls refused: %s" % battle.process.refused)
            battle.process.refused = None

    def _fail_rust_round(self, battle):
        """Nobody gains or loses anything by a battle which did not work."""
        self.rust_log("RUST BATTLE failed round=%d stage=%s: %s" % (
            battle.round_id, battle.stage, battle.error))
        denial = {
            "type": "start_denied", "protocol": battle.message["protocol"],
            "round_id": battle.round_id, "state_revision": self.state_revision,
            "code": "rust_battle_failed", "reason": str(battle.error)[:200],
            "host_player_id": self.host_player_id, "players": len(self.players),
        }
        self._reset_round()
        self.broadcast(denial)
        self.broadcast(self.lobby_message())

    def _finish_abandoned_battle(self):
        """Settle a battle which every player has left by its last statistics."""
        battle = self.rust_round
        if (battle is None or self.phase != "battle" or self.battle_result is not None or
                self._rust_participants()):
            return False
        told = battle.process.told
        self._record_rust_battle(battle, told)
        return self._finish_rust_battle(battle, self._remaining_bot_winner(), "all_players_left", 0)

    def _settle_rust_battle(self, battle, winner, reason, base_team):
        self._record_rust_battle(battle, battle.process.told)
        if reason == "base captured":
            self.base_captured_team = int(winner)
        return self._finish_rust_battle(battle, winner, reason, base_team)

    def _finish_rust_battle(self, battle, winner, reason, base_team):
        if not self._finish_battle(winner, reason, base_team):
            battle.error = "the battle result could not be stored"
            return False
        self.pending_events = []
        self.rust_log("RUST BATTLE finished round=%d winner=%d reason=%s" % (
            battle.round_id, winner, reason))
        for player in list(self.players.values()):
            self._deliver_result_receipt(player, round_id=self.round_id)
        return True

    def _record_rust_battle(self, battle, told):
        """Translate the server's rows into the ledgers which pay the players."""
        rows = {int(key): row for key, row in told["statistics"].items()}
        health = {int(key): value for key, value in told["health"].items()}
        actors = {index + 1: actor for index, actor in enumerate(battle.actors)}
        teams = {}
        self.bot_manifest, self.bot_states = [], {}
        for index, actor in actors.items():
            place, row = battle.places[index - 1], rows.get(index, {})
            teams[index] = place["team"]
            left, maximum = health.get(index, (0, 0))
            killer = actors.get(row.get("killer", 0), ("", 0))
            reason = DEATH_REASONS.get(row.get("death"), 0)
            if actor[0] == "bot":
                state = dict(
                    id=actor[1], name=place["name"], team=place["team"],
                    vehicle=place["selection"]["vehicle"], health=left,
                    max_health=max(1, maximum), alive=left > 0, death_reason=0 if left > 0 else reason,
                    death_attacker_kind=killer[0], death_attacker_id=killer[1])
                self.bot_manifest.append(dict(state))
                self.bot_states[actor[1]] = state
                continue
            player = self.players.get(actor[1])
            if player is not None:
                player.health, player.alive = left, left > 0
                player.death_reason = 0 if left > 0 else reason
                player.death_attacker_kind, player.death_attacker_id = killer
                player.team_killer = bool(row.get("ally_kills"))
            for participant in self.round_participants.values():
                if participant["player_id"] == actor[1]:
                    participant.update(
                        health=left, alive=left > 0,
                        death_reason=0 if left > 0 else reason, death_attacker_kind=killer[0],
                        death_attacker_id=killer[1], team_killer=bool(row.get("ally_kills")))
        for index, row in rows.items():
            if index in actors:
                self._record_rust_row(battle, actors, teams, index, row)
        for team, attempt in enumerate(told.get("capturers") or (), 1):
            self.capture_attempt_participants[team] = {
                actors[index] for index in attempt if index in actors}

    def _record_rust_row(self, battle, actors, teams, index, row):
        actor = actors[index]
        own = self._statistics_row(*actor)
        own["team"] = teams[index]
        own["shots_fired"] = row["shots"]
        own["damage_received"] = row["received"]
        own["potential_damage_received"] = row["potential"]
        own["capture_points"] = row["capture_points"]
        own["dropped_capture_points"] = row["dropped_points"]
        feats = row.get("feats", {})
        for name, feat in (
                ("hits_with_damage", "damaging_hits"), ("sniper_damage_dealt", "sniper_damage"),
                ("best_deflection_streak", "best_bounces"),
                ("deflected_hits_at_low_health", "weak_bounces")):
            own[name] = feats.get(feat, 0)
        for ledger, feat in ((self.ally_hits, "ally_hits"),
                             (self.best_multi_kill_shot, "best_shot_kills"),
                             (self.lone_stand_enemies, "lone_stand")):
            ledger[actor] = feats.get(feat, 0)
        if feats.get("last_round"):
            self.last_shell_finishers.add(actor)
        if feats.get("lucky"):
            self.lucky_devils.add(actor)
        if actor[0] == "player":
            order = battle.shells.get(actor[1], [])
            own["shells_fired"] = {str(order.index(int(shell))): count
                                   for shell, count in row["shells"].items()
                                   if int(shell) in order}
            own["equipment_used"] = {str(item): 1 for item in row["equipment"]}
        self.ally_damage[actor] = row["ally_damage"]
        self.team_kills[actor] = row["ally_kills"]
        for other, deed in row["targets"].items():
            if int(other) in actors:
                self._record_rust_deed(actor, actors[int(other)], deed)

    def _record_rust_deed(self, actor, target, deed):
        def count(name):
            return int(deed.get(name, 0))
        own, other = self._statistics_row(*actor), self._statistics_row(*target)
        mask = crit_mask(deed.get("crits", ()), self.rust_devices, self.rust_crew)
        for name, value in (
                ("shots_hit", count("hits")), ("shots_penetrated", count("pierced")),
                ("damage_dealt", count("damage")), ("spotted", count("spotted")),
                ("damage_assisted_track", count("assisted_track")),
                ("damage_assisted_radio", count("assisted_radio")),
                ("damage_assisted_stun", count("assisted_stun")),
                ("kills", int(bool(deed.get("killed"))))):
            own[name] += value
        other["damage_blocked"] += count("blocked")
        other["hits_received"] += count("hits")
        other["damaging_hits_received"] += count("harmful")
        other["deflected_hits_received"] += count("ricochets") + count("harmless")
        other["crits_received_mask"] |= mask
        for name, value in (
                ("spotted", count("spotted")), ("direct_hits", count("hits")),
                ("explosion_hits", count("blasts")), ("piercings", count("pierced")),
                ("damage", count("damage")), ("assist_track", count("assisted_track")),
                ("assist_radio", count("assisted_radio")),
                ("assist_stun", count("assisted_stun")), ("fire", count("fires")),
                ("stun_num", count("stuns")), ("stun_duration", count("stun_us") // 1000000),
                ("target_kills", int(bool(deed.get("killed"))))):
            if value:
                self._increment_interaction(actor, target, name, value)
        if mask:
            self._or_interaction(actor, target, "crits", mask)
        for name, value in (
                ("damage_blocked", count("blocked")), ("damage_received", count("damage")),
                ("ricochets_received", count("ricochets")),
                ("no_damage_direct_hits_received", count("harmless"))):
            if value:
                self._increment_interaction(target, actor, name, value)
        if deed.get("spotted"):
            self.ever_spotted_targets.add(target)
        tracks = {"leftTrackHealth", "rightTrackHealth"}
        if count("damage") or any(
                name in tracks and state == "destroyed" for name, state in deed.get("crits", ())):
            self.support_targets.setdefault(actor, set()).add(target)
        if deed.get("sole_spotter"):
            self.exclusive_spot_assists.setdefault(actor, set()).add(target)
        if count("damage"):
            self.damaged_targets.setdefault(actor, set()).add(target)
            self.enemy_damage_received[target] = (
                self.enemy_damage_received.get(target, 0) + count("damage"))
        if deed.get("killed"):
            reason = DEATH_REASONS.get(deed["killed"], 0)
            self._statistics_interaction(actor, target)["death_reason"] = reason
            kill = deed.get("kill") or {}
            self.kill_records.append({
                "actor_kind": actor[0], "actor_id": actor[1], "victim_kind": target[0],
                "victim_id": target[1], "death_reason": reason,
                "distance": kill.get("distance"),
                "defended_base": kill.get("defended_base", False),
                "actor_speed": kill.get("actor_speed", 0.0),
                "victim_speed": kill.get("victim_speed", 0.0)})
            for player in self.players.values():
                if actor == ("player", player.player_id):
                    player.frags += 1

    def _stop_rust_round(self):
        battle, self.rust_round = self.rust_round, None
        if battle is None:
            return
        if battle.process is not None:
            battle.process.stop()
        if battle.folder is not None:
            shutil.rmtree(battle.folder, ignore_errors=True)

    def _reset_round(self):
        self._stop_rust_round()
        super()._reset_round()

    def tick_once(self, dt):
        """Keep the room's clock; the Rust server moves, shoots and counts."""
        self._advance_rust_round()
        with self.lock:
            if self.phase != "battle":
                return
            if self.battle_result is not None and self.tick + 1 >= self.result_reset_tick:
                self._reset_round()
                message = self.lobby_message()
            else:
                self.tick += 1
                return
        self.broadcast(message)

    def stop_rust_battles(self):
        with self.lock:
            self._stop_rust_round()
