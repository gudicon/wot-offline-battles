#!/usr/bin/env python3
"""Run an explicitly selected Rust movement scenario with the installed client.

Install the matching development package through the launcher first. This tool
does not install mods, edit shared configuration or start a native worker.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import zipfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'launcher'))
sys.path.insert(0, str(ROOT / 'src/res/scripts/client'))
import core
from garage_tank_profile_0922 import build_profile, retarget
from inspect_client import inspect_client
from gui.mods.offline_lan_0922.rust_client import CLIENT_BUILD, RustConnection
from gui.mods.offline_lan_0922.rust_development import checked_scenario, scenario_from_profile
from gui.mods.offline_lan_0922.rust_garage import ProfileRequest


def read_battle(args):
    """Take the client's tank from the first seat of the manifest."""
    path = Path(args.battle).resolve()
    seats = [entry for entry in json.loads(path.read_bytes())['vehicles'] if entry.get('player')]
    if not seats:
        raise ValueError('the battle has no place for a player')
    args.profile = str(path.parent / seats[0]['profile'])


def prepare(args, exchange=None):
    if args.battle is not None:
        read_battle(args)
    root = Path(args.game_root).resolve()
    inspect_client(root)
    if not core.inspect_game_root(str(root))['mod_installed']:
        raise ValueError('install the matching development package through the launcher first')
    for path in (args.server, args.collision, args.environment,
                 core.worker_starter_executable(str(root))) + (
                     (args.profile,) if args.garage_vehicle is None else
                     (args.generator, args.runtime, Path(args.exports) / 'vehicles.json',
                      Path(args.exports) / 'physics.json')) + (
                     () if args.target is None else (args.target,)) + (
                     () if args.battle is None else (args.battle,)) + (
                     () if args.destructibles is None else (args.destructibles,)) + (
                     () if args.foliage is None else (args.foliage,)) + (
                     () if args.navigation is None else (args.navigation,)):
        if not Path(path).is_file():
            raise ValueError('required development artifact is missing: %s' % path)
    starter = Path(core.worker_starter_executable(str(root)))
    if '--rust-development'.encode('utf-16le') not in starter.read_bytes():
        raise ValueError('installed starter predates the Rust development entry')
    packages = list((root / 'mods/0.9.22.0.1').glob('org.peng.offline_lan_0922*.wotmod'))
    if len(packages) != 1:
        raise ValueError('one matching launcher-installed client package is required')
    with zipfile.ZipFile(packages[0]) as archive:
        if 'res/scripts/client/gui/mods/offline_lan_0922/rust_viewer.pyc' not in archive.namelist():
            raise ValueError('installed client package predates the Rust development entry')
        tank_module = 'res/scripts/client/gui/mods/offline_lan_0922/rust_tank.pyc'
        if tank_module not in archive.namelist() or b'tank_gun_v20' not in archive.read(tank_module):
            raise ValueError('installed client package predates battles of many Rust tanks')
        if b'destructibles_broken' not in archive.read(tank_module):
            raise ValueError('installed client package predates Rust destructibles')
        garage_module = 'res/scripts/client/gui/mods/offline_lan_0922/rust_garage.pyc'
        if args.garage_vehicle is not None and (
                garage_module not in archive.namelist() or
                ProfileRequest.REQUEST.encode() not in archive.read(garage_module)):
            raise ValueError('installed client package predates garage profiles')
    if args.garage_vehicle is None:
        scenario = profile_scenario(args)
    else:
        with open(args.environment, 'rb') as stream:
            map_name = json.load(stream)['identity']['map']
        scenario = checked_scenario(dict(
            map_identity=dict(client_build=CLIENT_BUILD, map=map_name),
            vehicle=args.garage_vehicle, exchange=str(exchange)))
    if not 1 <= args.port <= 65535:
        raise ValueError('port must be 1..65535')
    environment = core.rust_development_environment(scenario, port=args.port)
    return root, scenario, core.rust_development_command(str(root)), environment


def profile_scenario(args):
    with open(args.profile, 'rb') as stream:
        raw = stream.read(1048577)
    if len(raw) > 1048576:
        raise ValueError('development profile exceeds resource limit')
    loadout = None if args.loadout is None else json.loads(Path(args.loadout).read_bytes())
    return scenario_from_profile(json.loads(raw), loadout, args.garage)


def server_command(args):
    server = [str(Path(args.server).resolve()), '--bind', '127.0.0.1:%d' % args.port,
              '--collision', str(Path(args.collision).resolve()),
              '--environment', str(Path(args.environment).resolve())]
    if args.battle is not None:
        server += ['--battle', str(Path(args.battle).resolve())]
    else:
        server += ['--tank-profile', str(Path(args.profile).resolve())]
    if args.target is not None:
        server += ['--target', str(Path(args.target).resolve())]
    if args.destructibles is not None:
        server += ['--destructibles', str(Path(args.destructibles).resolve())]
    if args.foliage is not None:
        server += ['--foliage', str(Path(args.foliage).resolve())]
    if args.navigation is not None:
        server += ['--navigation', str(Path(args.navigation).resolve())]
    if args.battle_seconds is not None:
        server += ['--battle-seconds', str(args.battle_seconds)]
    return server


def answer_garage(args, exchange, root):
    """Build what the client's garage vehicle needs and return its scenario."""
    selection = json.loads((exchange / ProfileRequest.REQUEST).read_bytes())
    args.profile = build_profile(
        root, args.exports, args.runtime, args.environment, args.generator, selection, exchange)
    if args.target is not None:
        args.target = retarget(root, args.target, selection, exchange)
    args.garage = True
    return profile_scenario(args)


def reply_garage(exchange, reply):
    path = exchange / ProfileRequest.REPLY
    path.with_suffix('.new').write_text(json.dumps(reply), encoding='utf-8')
    path.with_suffix('.new').rename(path)


def await_server(server, scenario, port, timeout=30., enemies=False):
    deadline, connection = time.monotonic() + timeout, None
    try:
        while time.monotonic() < deadline:
            if server.poll() is not None:
                raise RuntimeError('owned Rust server exited before readiness')
            if connection is None:
                try:
                    connection = RustConnection.connect(('127.0.0.1', port), 'Startup check', .2)
                except OSError:
                    time.sleep(.02)
                    continue
            connection.poll()
            if connection.closed:
                raise RuntimeError('Rust server closed the readiness connection')
            welcome = connection.welcome
            if welcome is not None:
                if (welcome.get('map_identity') != scenario['map_identity'] or
                        'tank_control_v2' not in welcome.get('capabilities', ()) or
                        'tank_aim_v2' not in welcome.get('capabilities', ()) or
                        'tank_gun_v20' not in welcome.get('capabilities', ()) or
                        (enemies and 'battle_roster_v1' not in welcome.get('capabilities', ()))):
                    raise RuntimeError('Rust server has a different map or tank capability')
                return
            time.sleep(.01)
        raise RuntimeError('Rust server readiness timed out')
    finally:
        if connection is not None:
            connection.close()


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('game-root', 'server', 'collision', 'environment'):
        parser.add_argument('--' + name, required=True)
    tank = parser.add_mutually_exclusive_group(required=True)
    tank.add_argument('--profile', help='prepared tank profile JSON')
    tank.add_argument('--garage-vehicle', metavar='NATION:NAME',
                      help='garage vehicle; its profile is built for the mounted modules')
    target = ROOT / 'server-rust/target'
    tank.add_argument('--battle', help='manifest of all vehicles; the client takes its first seat')
    parser.add_argument('--generator', default=str(
        target / 'release/examples' / ('selected_ms1_profile' + ('.exe' if os.name == 'nt' else ''))),
        help='built selected_ms1_profile example, for --garage-vehicle')
    parser.add_argument('--exports', default=str(target),
                        help='directory of vehicles.json and physics.json, for --garage-vehicle')
    parser.add_argument('--runtime', help='observed physics globals JSON, for --garage-vehicle')
    parser.add_argument('--target', help='development target JSON; omit for an empty range')
    parser.add_argument('--destructibles', help='destructible objects JSON; omit to keep all objects solid')
    parser.add_argument('--navigation', help='navgraphs/<map>.json; needed by a target crew with a lane')
    parser.add_argument('--foliage', help='foliage/<map>.json; omit for a map without soft cover')
    parser.add_argument('--loadout', help='optional devices, crew and consumables JSON of the own tank')
    parser.add_argument('--garage', action='store_true', help='take crew, devices, consumables and shells from the saved garage')
    parser.add_argument('--battle-seconds', type=int, help='battle length, 60..14400; 900 by default')
    parser.add_argument('--port', type=int, default=28783)
    parser.add_argument('--check', action='store_true', help='validate inputs and print commands without launching')
    args = parser.parse_args(argv)
    if args.battle is not None and args.target is not None:
        parser.error('--battle already names every vehicle')
    if args.garage_vehicle is not None:
        if args.runtime is None or args.loadout is not None:
            parser.error('--garage-vehicle needs --runtime and takes no --loadout')
        with tempfile.TemporaryDirectory(prefix='wot-rust-garage-') as exchange:
            return run(parser, args, Path(exchange))
    return run(parser, args)


def run(parser, args, exchange=None):
    try:
        root, scenario, client_cmd, environment = prepare(args, exchange)
    except (OSError, ValueError, core.LauncherError) as error:
        parser.error(str(error))
    if args.check:
        server_cmd = None if exchange is not None else server_command(args)
        print(json.dumps(dict(server=server_cmd, client=client_cmd, scenario=scenario), indent=2))
        return 0
    flags = subprocess.CREATE_NO_WINDOW if os.name == 'nt' else 0
    log_path = ROOT / 'server-rust/target/rust-development-server.log'
    log_path.parent.mkdir(parents=True, exist_ok=True)
    server = starter = None

    def start_server(scenario):
        owned = subprocess.Popen(server_command(args), stdout=log,
                                 stderr=subprocess.STDOUT, creationflags=flags)
        try:
            await_server(owned, scenario, args.port,
                         enemies=args.target is not None or args.battle is not None)
        except BaseException:
            stop_server(owned)
            raise
        return owned

    def start_client():
        return subprocess.Popen(client_cmd, cwd=str(root), env=environment, creationflags=flags)

    with log_path.open('wb') as log:
        try:
            if exchange is None:
                server = start_server(scenario)
                starter = start_client()
            else:
                starter = start_client()
                while starter.poll() is None and not (exchange / ProfileRequest.REQUEST).is_file():
                    time.sleep(.05)
                if starter.poll() is None:
                    try:
                        scenario = answer_garage(args, exchange, root)
                        server = start_server(scenario)
                        reply = dict(selection=scenario['selection'])
                    except Exception as error:
                        # The client stays in its garage and logs the reason.
                        print('no Rust battle for %s: %s' % (args.garage_vehicle, error),
                              file=sys.stderr)
                        reply = dict(error=str(error))
                    reply_garage(exchange, reply)
            return starter.wait()
        except KeyboardInterrupt:
            if starter is None:
                raise
            subprocess.run(core.starter_stop_command(str(root), starter.pid),
                           cwd=str(root), creationflags=flags, check=True)
            return starter.wait(timeout=30.)
        finally:
            if server is not None:
                stop_server(server)


def stop_server(server):
    if server.poll() is None:
        server.terminate()
        try:
            server.wait(timeout=5.)
        except subprocess.TimeoutExpired:
            server.kill()
            server.wait()


if __name__ == '__main__':
    sys.exit(main())
