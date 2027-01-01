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
import time
import zipfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'launcher'))
sys.path.insert(0, str(ROOT / 'src/res/scripts/client'))
import core
from inspect_client import inspect_client
from gui.mods.offline_lan_0922.rust_client import RustConnection
from gui.mods.offline_lan_0922.rust_development import scenario_from_profile


def prepare(args):
    root = Path(args.game_root).resolve()
    inspect_client(root)
    if not core.inspect_game_root(str(root))['mod_installed']:
        raise ValueError('install the matching development package through the launcher first')
    for path in (args.server, args.profile, args.collision, args.environment,
                 core.worker_starter_executable(str(root))) + (
                     () if args.target is None else (args.target,)) + (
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
        if tank_module not in archive.namelist() or b'tank_gun_v14' not in archive.read(tank_module):
            raise ValueError('installed client package predates Rust modules and crew')
        if b'destructibles_broken' not in archive.read(tank_module):
            raise ValueError('installed client package predates Rust destructibles')
    with open(args.profile, 'rb') as stream:
        raw = stream.read(1048577)
    if len(raw) > 1048576:
        raise ValueError('development profile exceeds resource limit')
    loadout = None if args.loadout is None else json.loads(Path(args.loadout).read_bytes())
    scenario = scenario_from_profile(json.loads(raw), loadout, args.garage)
    if not 1 <= args.port <= 65535:
        raise ValueError('port must be 1..65535')
    server = [str(Path(args.server).resolve()), '--bind', '127.0.0.1:%d' % args.port,
              '--collision', str(Path(args.collision).resolve()),
              '--environment', str(Path(args.environment).resolve()),
              '--tank-profile', str(Path(args.profile).resolve())]
    if args.target is not None:
        server += ['--target', str(Path(args.target).resolve())]
    if args.destructibles is not None:
        server += ['--destructibles', str(Path(args.destructibles).resolve())]
    if args.foliage is not None:
        server += ['--foliage', str(Path(args.foliage).resolve())]
    if args.navigation is not None:
        server += ['--navigation', str(Path(args.navigation).resolve())]
    environment = core.rust_development_environment(scenario, port=args.port)
    return root, scenario, server, core.rust_development_command(str(root)), environment


def await_server(server, scenario, port, timeout=30., target=False):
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
                        'tank_aim_v1' not in welcome.get('capabilities', ()) or
                        'tank_gun_v14' not in welcome.get('capabilities', ()) or
                        (target and 'tank_target_v7' not in welcome.get('capabilities', ()))):
                    raise RuntimeError('Rust server has a different map or tank capability')
                return
            time.sleep(.01)
        raise RuntimeError('Rust server readiness timed out')
    finally:
        if connection is not None:
            connection.close()


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('game-root', 'server', 'profile', 'collision', 'environment'):
        parser.add_argument('--' + name, required=True)
    parser.add_argument('--target', help='development target JSON; omit for an empty range')
    parser.add_argument('--destructibles', help='destructible objects JSON; omit to keep all objects solid')
    parser.add_argument('--navigation', help='navgraphs/<map>.json; needed by a target crew with a lane')
    parser.add_argument('--foliage', help='foliage/<map>.json; omit for a map without soft cover')
    parser.add_argument('--loadout', help='optional devices, crew and consumables JSON of the own tank')
    parser.add_argument('--garage', action='store_true', help='take crew, devices, consumables and shells from the saved garage')
    parser.add_argument('--port', type=int, default=28783)
    parser.add_argument('--check', action='store_true', help='validate inputs and print commands without launching')
    args = parser.parse_args(argv)
    try:
        root, scenario, server_cmd, client_cmd, environment = prepare(args)
    except (OSError, ValueError, core.LauncherError) as error:
        parser.error(str(error))
    if args.check:
        print(json.dumps(dict(server=server_cmd, client=client_cmd, scenario=scenario), indent=2))
        return 0
    flags = subprocess.CREATE_NO_WINDOW if os.name == 'nt' else 0
    log_path = ROOT / 'server-rust/target/rust-development-server.log'
    log_path.parent.mkdir(parents=True, exist_ok=True)
    with log_path.open('wb') as log:
        server = subprocess.Popen(server_cmd, stdout=log, stderr=subprocess.STDOUT, creationflags=flags)
        try:
            await_server(server, scenario, args.port, target=args.target is not None)
            starter = subprocess.Popen(client_cmd, cwd=str(root), env=environment, creationflags=flags)
            try:
                return starter.wait()
            except KeyboardInterrupt:
                subprocess.run(core.starter_stop_command(str(root), starter.pid),
                               cwd=str(root), creationflags=flags, check=True)
                return starter.wait(timeout=30.)
        finally:
            if server.poll() is None:
                server.terminate()
                try:
                    server.wait(timeout=5.)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait()


if __name__ == '__main__':
    sys.exit(main())
