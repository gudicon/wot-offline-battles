# Repository working agreement

This file is the single source of truth for repository-wide agent guidance.
`AGENTS.md` is tracked as a symlink to `CLAUDE.md` so tools that discover either
filename receive the same instructions. With Git `core.symlinks=false`, Windows
checks it out as a small file containing `CLAUDE.md`; follow that pointer and
read this file. Preserve the tracked link and keep shared guidance here rather
than creating a second copy. Read this file before investigating or changing
the repository.

## Working with Peng

- Discuss plans, evidence, tradeoffs, progress, and results with Peng in
  Chinese. Keep code, comments, commit messages, logs, and shared repository
  documentation in English.
- Lead with the observed outcome and supporting evidence. Separate a confirmed
  fact from an inference, and say exactly which boundary still needs a real
  Windows client.
- Prefer the correct root-cause fix with a complete, data-driven scope. Keep
  changes no broader than the affected class of behavior, but do not optimize
  for the smallest diff when the same defect can affect other vehicles, maps,
  or adapters. Audit and cover the full affected class; do not add speculative
  compatibility layers, configuration, or infrastructure unrelated to the
  demonstrated problem.
- Present meaningful tradeoffs instead of silently choosing one. If empirical
  behavior contradicts documentation or a prior conclusion, reproduce the
  behavior first and update the conclusion.
- Treat Peng's gameplay observations as runtime evidence. A screenshot may be
  ambiguous, but do not dismiss the observation because the screenshot is
  ambiguous; inspect the exact map, client data, logs, and lifecycle.
- Fix an in-scope bug directly rather than handing it to an imaginary future
  owner. Preserve unrelated user changes in a dirty worktree.
- Land a change on a branch and open a pull request. That is the default even
  for a fix Peng asked for directly, because he reads the change there before
  it reaches `main`. Push `main` directly only when he asks for it in that
  task; then say so in the handoff. Never force-push. Create a tag or publish
  a release only when Peng explicitly requests it. Keep validation
  proportional to his instruction: report missing Windows evidence honestly,
  but do not invent an extra review, full-CI, or native-acceptance gate after
  he explicitly asks to commit, package, or release without it.

## Start every task from the exact current state

Run these checks before relying on an old handoff, test count, hash, or path:

```bash
pwd
git status --short --branch
git worktree list
git log -5 --oneline --decorate
git rev-parse HEAD
git rev-parse origin/main
```

Before basing work intended for push, or reporting that `HEAD == origin/main`,
run `git fetch --prune origin`. Without a fetch, `origin/main` is only the last
locally observed remote state. An offline diagnostic task need not fetch.

Other agents and worktrees may be active. Coordinate ownership of shared files
before editing them, and rerun validation after the final files stop changing.
A passing test from a drifting intermediate tree is not release evidence.

Do not use destructive Git commands to clean up work that you did not create.
Generated `__pycache__`, `.pyc`, `.pyo`, logs, and release output should not be
committed; remove only exact generated targets after verifying what they are.

## Supported target and repository layout

- The only supported client is Chinese HD `0.9.22.0.1 #1513`, 32-bit x86,
  with an embedded CPython 2.7.7 runtime.
- The live implementation is at the repository root: `src/`, `server/`,
  `tests/`, `tools/`, `navgraphs/`, `foliage/`, and `destructibles/`. Paths
  such as `0.8.2/`, `0.9.22/`, and `ports/0.9.22/` are retired and must not be
  restored.
- The launcher, server, tests, and package build support only this exact client.
  Do not add compatibility machinery for another client without an explicit
  product decision from Peng.
- Historical references to 0.8.2 describe provenance of retained gameplay
  laws, not a supported runtime, package, source tree, or protocol peer.

## Evidence ladder

Use the lowest layer that answers the question, but never claim that it proves
a higher layer:

1. Current repository source and pure-data tests prove local logic.
2. Exact pinned resource data and bytecode prove build-specific Python
   contracts and static content.
3. Contract tests and audits prove that the local adapter matches the reviewed
   contract.
4. Independent package inspection proves what was actually shipped.
5. Only acceptance on the exact Windows client can prove the specific
   BigWorld rendering, native physics, timing, lifecycle, performance, and
   gameplay-feel claims exercised by that acceptance.
6. A native crash requires a first-chance/full dump or minidump plus the
   matching executable, package, `python.log`, and server log. Static guesses
   are not a crash diagnosis.

For example, a Python unit test can prove that a native call is made with the
reviewed arguments. It cannot prove that the native implementation renders,
owns memory safely, or feels identical to retail.

## Exact-client investigation and Python boundary

Use an environment variable rather than embedding a developer path:

```bash
export WOT_0922_CLIENT=/path/to/World_of_Tanks_0.09.22.00.01_CH_1513_HD
export PYTHONDONTWRITEBYTECODE=1
python3 tools/inspect_client.py "$WOT_0922_CLIENT"
```

The pinned compatible build/audit interpreter is CPython 2.7.18. It reads the
same Python 2.7 PYC format, but it is not the embedded 2.7.7 game runtime. On
Peng's Mac, resolve it through pyenv when available:

```bash
PY27="$(PYENV_VERSION=2.7.18 pyenv which python2.7)"
"$PY27" --version
```

- Run `tools/inspect_client.py` before drawing conclusions from a client. It
  checks the regional build, x86 executable, mod paths, representative PYC
  magic, entity definitions, required assets, and reviewed native method table.
  Public source or a differently numbered regional build is a lead, not #1513
  contract evidence.
- Read the exact Python client modules from `res/packages/scripts.pkg` with a
  Python 2.7 interpreter. Its PYC code object begins after the eight-byte
  header. Inspect the producer and every direct consumer, including call and
  unpack widths, guards, cleanup, and private-name ownership. A decompiler is
  orientation, not the contract.
- A packed XML field is not runtime truth until the exact #1513 reader assigns
  or forwards it and a runtime consumer uses it. `tools/packed_xml.py` is a
  library parser, not a client-data inspector by itself.
- Native symbols prove only that an exposed name exists. They do not prove
  units, ownership, callback timing, memory safety, or C++ behavior. Use exact
  Windows runtime evidence, and collect a dump for native crashes.
- For a new BigWorld dependency, verify the exact archive member, signature,
  return/sentinel/exception shape, producer-consumer schema, lifecycle guards,
  asynchronous completion, ownership, idempotence, failure behavior, and
  teardown order. Encode stable contracts in focused ABI/lifecycle audits.
- Tests must never reach the real `APPDATA`/`LOCALAPPDATA`: the launcher reset
  path deletes the saved garage it finds there. Isolate both in the fixture.
- Test fakes must reproduce the native guards relevant to the bug. A fake that
  always succeeds can hide an initialization-order failure.

Client code below `src/res/scripts/client/` must parse and run on Python 2.7.
Avoid annotations, f-strings, keyword-only arguments, `pathlib`, ordered-dict
dependence, and implicit text/bytes assumptions. Compile it without writing
adjacent bytecode:

```bash
"$PY27" - <<'PY'
from __future__ import print_function
import os

root = 'src/res/scripts/client'
paths = sorted(os.path.join(base, name)
               for base, unused_dirs, files in os.walk(root)
               for name in files if name.endswith('.py'))
for path in paths:
    compile(open(path, 'rb').read(), path, 'exec')
print('CPython 2.7 source compile passed: %d files' % len(paths))
PY
```

The server and tests use Python 3. Keep protocol payloads plain JSON so neither
runtime depends on the other's object model. Run resource bakers into a
temporary output and diff it before replacing tracked catalogs.

## BigWorld lifecycle and ownership

- Account, lobby, space load, entity `onEnterWorld`, Avatar promotion, arena
  period, GUI readiness, and teardown order are part of the ABI and may
  overwrite earlier state.
- A native creation call may synchronously re-enter Python. Install identity
  tokens and minimum callback-visible state before making it.
- Apply a native fix at the last stable owner, then prove no later stock
  callback resets it. Keep adapters narrow, reversible, and fenced by current
  entity and round identity.
- Do not fabricate a physical result when a descriptor, native node, collision
  body, or resource is missing. Contain the operation, publish its terminal
  outcome, and preserve coherent shared state.
- Every scheduled callback must validate battle, round, and entity identity.
  Cleanup must be harmless after partial startup and safe to call twice.

## Current operating model

- The user has explicitly selected a full standalone Rust server rewrite,
  including rooms and LAN transport. `server-rust/` is the development tree for
  that replacement. It must not depend on Python or a hidden game process.
  Its current geometry/transport/environment-query prototype is not gameplay-ready:
  keep the installed launcher on the existing implementation until the missing resource,
  simulation, protocol and client-adapter contracts are implemented and tested.
  Do not describe prototype ray/heightfield queries as complete vehicle/combat
  simulation or native terrain-support parity.
  The native-worker requirements below describe the existing playable path,
  not a prohibition on this explicitly authorized replacement architecture.

- A room simulates in its Rust server by default, or else in one mandatory hidden
  native worker. The worker's only simulation path
  is `visible client -> LAN server -> hidden worker -> LAN server -> replicas`.
  Visible clients submit player input and fire intent; they never become Bot or
  projectile authority. Do not restore visible-client authority or the removed
  pure-Python simulation fallback.
- The launcher installs and starts the matching server and worker together.
  Do not build speculative compatibility machinery for combinations it never
  creates. This is a trusted-LAN product, not an anti-cheat boundary.
- Validate wire shape, actor/round identity, and safe numeric bounds, but do
  not reject legal #1513 behavior because a narrow invariant guessed that it
  was impossible. A recoverable bad, stale, duplicate, or locally
  unverifiable message must be contained to that message or operation; it
  must not freeze every Bot, end the round as a system-error draw, disconnect
  all clients, or return everyone to the garage.
- Coalesce only state that is genuinely superseded. Preserve barriers,
  accepted fire intents, projectile terminal events, destruction events, and
  other one-shot transitions. Never silently discard an admitted shot or a
  frame merely because the next update arrived late.
- An accepted operation needs an observable terminal outcome. A fire intent,
  for example, must become a launched/terminal projectile or an explicit local
  failure with correct ammunition and reload state. A sound-only no-op that
  permits immediate refiring is a bug.
- Use exact client descriptors and client-owned input for the vehicle, gun,
  shell, crew, equipment, muzzle, pose, and control state the client already
  knows. Do not invent coefficients, clamps, fallback parameters, or simplified
  formulas to make a result look plausible.

## Runtime lessons from Windows playtesting

### Standalone Rust continuation

- Current continuation: movement presentation/startup is connected and the user
  has accepted tracks and turning stability. Native aiming is now connected:
  the exact client's VehicleGunRotator owns limits/speed/matrices, its existing
  packed-angle echo remains local, and tank_aim_v2 records measured angles in
  Rust with an independent owner/generation/sequence fence. Own snapshots must
  not replay stale angles into that local rotator. The user reported that the
  initial aiming join did not work. It omitted Avatar.updateTargetingInfo, so
  native start silently returned with no rotation speed. Publish the selected
  bare-module targeting fields after PERIOD, and on model/control rebind.
  The original bytecode reproduces that guard. Do not use isGunLocked as a
  fire-only gate: it also prevents sniper entry. AvatarFireLock now intercepts
  only this Avatar's shoot before native timers/effects; normal aiming stays
  unlocked, and teardown restores only its own hook. The corrected Windows
  package reports native rotator started=True; Rust observed aim_sequence=45
  with nonzero yaw/pitch. On 2026-12-29 the user confirmed that the corrected
  mouse aiming and sniper entry work. This is accepted Windows playtest
  evidence; do not describe these checks as pending or ask to repeat them.
  Zero angle transport alone was not proof that a native rotator ran. Client firing
  is now joined under tank_gun_v20. `gun::{Definition,State}` owns per-shell
  ballistics, ammo/clip/reload, shell keys and one-round admission; `dispersion`
  ports GunState.scatter and `Launch::limit_distance` freezes range by travelled
  path length. tank_gun configures once per selection/generation, tank_fire
  carries a selected shell plus native trigger ray/dispersion, and
  tank_gun_setting carries next/current/reload_clip. Rejections do not debit;
  admitted terminal failures keep the debit/reload. gun_state.revision fences
  coalesced snapshots against newer replies; reload_cycle separates reloads.
  `rust_gun.OwnGun` exports the live bare descriptor, publishes ammo, current
  shell, then reload, and drives stock showShooting and the shared
  `_RemoteShotPresenter`. AvatarFireLock opens only once that owner is armed;
  keep it as the gate for no gun and teardown. A trigger refusal
  must release the native wait and its two-second guard, never end the session.
  A burst gun launches `gun.burst` rounds per trigger: `State::fire` admits the first
  and `fire_due` the rest on burst_mechanics.py's cadence, each with its own debit,
  scatter and projectile under one request_id; the reload starts after the last.
  Later player rounds need the present muzzle, so `tank_aim` carries the native ray
  as `trigger` while `gun_state.burst` is set. `showShooting(count)` runs once, for
  `burst_index` 0. A 2026-12-31 installed-client session fired BT-7 bursts of three
  at 0.2 s from both tanks, standing and driving. An open in-game menu swallows
  clicks silently; do not mistake that for a gun fault.
  Devices and crew work through `rust_loadout.mounted_loadout`: the exact client
  computes every factor on a detached descriptor before the lobby retires. The own
  entity mounts the devices, because stock's reticle reads a stabiliser from its
  descriptor; do not also multiply the published bloom by it. The target stays bare
  with a default crew of its rating's level (`crew_reload_us`, `crew_spotting` and its gunnery).
  `--loadout` (optional) names devices and one entry per crew slot; without it the own
  tank has that same default crew, so none of its values is the bare one. `DEVICES`
  and `SKILLS` list what is accepted; a name without a joined effect is an error.
  Laying factors go out in `_targeting_factors` with the server's losses.
  `spotting::Definition::sight` applies the stereoscope and net after their still
  delay and takes skills away with a knocked-out carrier; the snapshot's `sight`
  drives the stock view circle and slots through `rust_sight`. `loader` owns both perks: one
  roll per conscious carrier for a current shell, never with a clip or burst, and
  Desperado below its health share. A commander who also loads (T-46) gets no
  commander bonus.
  2026-12-31 installed-client sessions showed 3.969 s on a T-46, 8 intuitions in 46
  changes with the stock notice, and 4.031 to 3.664 s below 23 of 230 health on a BT-7.
  Another one drove a T-46 with aim drives, stereoscope, net and all five laying and
  vision skills: 325.7 to 407.1 m after three still seconds, and back while driving.
  A stabiliser fits none of the exported tanks and has no native run, nor has a net or
  camouflage skill hiding a tank. `mobility` applies the driver's level to rolling
  resistance and driver_virtuoso to the traverse. `cruise_signals` is Vehicle +0x10:
  never feed it the held keys, which halves every speed; wheel resistance multiplies
  by the ground factor at Chassis +0x14, never by dt. Profiles take speed limits,
  traverse and pivot kind from the vehicle. A 2027-01-01 installed-client session
  drove a T-46 this way with stock cruise control and turned it on the spot at the
  authored traverse with the skill. `centerRotationFwdSpeed` is server-only: the
  user approved `smplRotSpeed` in its place on 2027-01-01, a rule of our own and not
  game data. `critical::Repair` joins the toolbox and each conscious carrier's share
  of the repair skill with the kit's passive; 12 and 21.6 s are the untrained crew's.
  Two 2027-01-01 installed-client sessions repaired an MS-1 track in 5.25 and 12.0 s
  with and without both. A new hit on a broken track restarts its repair.
  `take_tank.build` (tank_control_v2) carries the own tank's mass with its devices and
  the health factors of reinforced modules; `Template::with_build` starts the machine
  with that mass, inertia and springs. The profile's `compression` law is required for it.
  A 2027-01-01 installed-client session drove a BT-7 with 200 kg of devices this way; a
  hit on a reinforced module has no native run.
  Not joined: vehicleByChassisDamageFactor (no known law), signal effects, grousers and
  driver_badRoadsKing (this map backend reports only firm ground).
  `--garage` takes crew, devices, consumables and shells from the saved garage vehicle
  (`rust_garage`), read before the lobby retires. Its modules must equal the profile's
  selection. Unjoined skills and devices stay mounted and are logged as `ignored`; do not
  refuse them. Empty consumable slots are published as item 0, which keeps the stock keys.
  2027-01-01 installed-client sessions read a prepared save this way and refused the
  default MS-1 for its other gun. Use a temporary `APPDATA` with a copied
  `account_state.json` for such tests, never the player's saves.
  `--garage-vehicle NATION:NAME` instead of `--profile` builds the profile for the mounted
  modules: the client names them in the lobby (`rust_garage.ProfileRequest`, two files in a
  directory of that run), `tools/garage_tank_profile_0922.py` runs the exporters and the
  generator, and only then does the server start. Do not decode the save in the tool: the
  client alone knows the mounted modules. `--target` then gives place and orders only.
  2027-01-01 installed-client sessions started the default MS-1, T-34 and Tiger II.
  Every profile's vehicle also exports as a target. One without a decoded interior gets no
  zones, as in critical_damage.py; never borrow another vehicle's interior for it.
  IN PROGRESS, resume here: the usual waiting room starts Rust battles.
  The Python lobby (`lan_battle_server.py`, protocol 5) stays and replaces only the worker and
  its simulation: `server/rust_battle.py` freezes the roster, sends `rust_prepare`, collects
  every client's modules (`rust_fit`), builds map, vehicle and manifest files in a cache and
  starts one Rust process per battle on port 28783. It watches that process as an `observer`
  (no seat, `statistics` only) and settles receipts from it. `battle_start` then carries
  `rust`, and the client's `rust_lan.RustBattleRuntime` runs one `RustViewer` with an owner.
  The launcher option "New battle server" chooses it; the user made it the default on
  2027-01-02. An edited vehicle profile always uses the worker.
  2027-01-02 installed-client sessions started 15 against 15 and 5 against 5 on
  38_mannerheim_line by the usual buttons; the second showed the victory, the stock result
  screen with its rewards and the garage. Preparing 30 new vehicles and a map took 14.5 s.
  The room ends the server with the result, so `TankSession` tolerates a lost connection
  once `finished`. `RustConnection.measure` feeds the stock latency panel.
  Native names are byte strings: convert them before JSON comparisons.
  Two clients on one PC (the second by `--paired-player` with its own `APPDATA`, started
  after the first lobby is ready) fought on opposite sides and in one team; both got the
  result screen after a draw by time. No session has used two PCs or another map.
  `stage_rust` packages the server, generator and exporters; `server-rust/.cargo` links
  the C runtime statically and both workflows build them. A locally built launcher served
  one such battle from its own files with an empty cache.
  `--countdown-seconds` (10 from the lobby) holds every vehicle once all are ready; the
  snapshot's `battle.countdown` starts the stock clock and the lobby's own tick count, by which
  it admits chat and calls. `tally` names merits as `vehicle_credit`, the only source of
  spotting and assist ribbons. Chat and stock commands stay with the lobby and its rules:
  `_follow_rust_vehicles` fills its tables from the statistics once a second, `_forward_calls`
  sends the calls which hold as `calls` over the observer's connection, and `radio` carries
  them out. `rust_radio.RoomRadio` joins the stock channels and translates room ids.
  A 2027-01-02 installed-client session with two clients showed the countdown, text from one
  to the other, crews which stayed by a caller, attacked and gathered in square C8, and one
  spotting ribbon for each player who saw the enemy. Assist ribbons and the calls with a named
  enemy or ally have local tests only.
  The lobby ignores posted clicks while another window covers it. A temporary
  `gui/mods/mod_*.pyc` in res_mods, idle without its own variable, can call
  `bootstrap._session.join()` and `request_start(map)` instead; remove it after the session.
  A posted key may get lost; check `BigWorld.isKeyDown` before calling a still tank a fault.
  Accepted Windows sockets inherit the listener's nonblocking mode: keep
  `transport::wait_for_input`, without which every reader spun on a whole core.
  `bot_gunnery.resolve_rating` or the host's pin gives each crew a `rating` in the manifest.
  `gunnery::Skill` turns it into the gunner's habits, the chances of tactical choices and the
  `crew_level` (75, 90, 100) with which `rust_gun.crew_arms` asks the client for the crew's
  factors. The old planner's weak spots and shell choice are not ported.
  `tally::{Feats, Kill}` carry what medals ask about; `_record_rust_row` and `_record_rust_deed`
  fill the ledgers of `lan_battle_server.py` with them.
  2027-01-02 installed-client sessions of 15 against 15 started on all 41 maps with moving
  crews and no client error but one skipped tree on each of five maps, as with the old server.
  The same day, frames uncapped, parked/driving on three maps, old server against new:
  38_mannerheim_line 123/107 to 267/313 fps, 04_himmelsdorf 113/78 to 242/248,
  28_desert 104/94 to 254/256. The hidden worker's 0.8 core became 0.3 core of the server.
  Every vehicle outside the blacklist (672 of 680) exports with its first and with its last
  modules, and drives and turns on flat ground: `every_exported_vehicle_...` in
  `tank_handling_tests.rs` checks a directory of them. The client itself confirmed the first
  of two `turretPositions` (Comet, M2) and the base64 flag `useHullZ` of the Swedish four.
  `siege` ports `siege_mechanics.py` for those four (Strv 103-0, 103B, S1, UDES 03):
  `tank_siege` asks for a mode, `Session` owns it and its lean, and snapshots carry
  `siege: [state, microseconds left]` for the own and every other vehicle. The fit carries
  `siege` and `yaw_limits` from the client's descriptors. The lean enters the audited
  `hull_aiming` kernel as its target, so the suspension does the work; never pitch the
  presented model beside it. Hulls stand still while switching.
  `tank_aim.laying` is the world direction of the shot to the client's aim point
  (`rust_siege.SightFollower`, stock `getShotAngles`). It leans a sieged hull, and with
  `turns` it turns an idle hull whose gun does not bear: autorotation, which the Rust server
  lacked for every gun with narrow limits. Held keys, the stock preference and blocked tracks
  stop it. `opponent::settle` is the Bot rule of `_update_bot_siege_intent`.
  2027-01-02 installed-client sessions of a Strv 103B turned the idle hull after the mouse
  until the gun bore, switched by the stock key in 2 s and back, leaned from -0.182 to 0.171
  rad with level road wheels, drove at 2.8 m/s and fired once in siege mode. The other three
  vehicles, another player's or a crew's siege vehicle and a destroyed engine have local tests
  or none, no native run.
  `cover` ports the cover manoeuvres of server_bot_ai.py: `Survey` measures places near a crew
  which at most half of its hull shows from, each with a place beside it from which its gun
  reaches the enemy; `Cover` drives there, waits, comes out, fires and returns. One crew is
  surveyed every five ticks. Rules of our own, because the source stops 4.5 m short and its
  full turning circle never hid a tank: `opponent::shunt` turns on the spot and rolls straight
  or backwards onto the exact place, and the time outside counts only once the hull stands.
  The corpus case `covers` compares every order with the old planner.
  The client sends its aim at most 40 times a second; `Player::allowance` admits what a stalled
  connection saved up. One refused command used to end the battle after a hitch of three seconds.
  `perils` ports drowning (turret ring under water: no firing, death after 10 s) and fall
  damage (3 % of the full health per m/s above 10 m/s against the ground) of the working server;
  nobody gets the credit. Overturning cannot happen: `keep_upright` stops a hull at 50 degrees.
  `turret` ports turret_detachment.py: an exploded rack takes turret and gun off the wreck's
  armour, `vehicle_turret` carries the one frozen flight, and `Target::debris` is the landed
  obstacle for shells, hulls and crews. The client marks the wreck (`torn_health`) before its
  death callback and gives the flight to the old `DetachedTurretPresentation` (`rust_turret`).
  2027-01-02 installed-client sessions with probe racks showed the explosion, the burning turret
  in flight and on the ground and the turretless wreck of an enemy, the own turret with the
  killer's view after it, the stock drowning clock from 8 to 1 s with the death at 10 s, and an
  enemy's fall of 51 of 100 health. 2027-01-02 sessions then dropped the own Tiger II
  from 21 m (614 of 1600 health at 22.8 m/s) and stopped a shell and a driving BT-7 at a landed
  turret. The first probe-rack session ended in the lobby without any log or
  crash record before it joined; five later ones did not repeat it.
  `rust_paint` gives each player the outfit of the arena's season and the gun marks: its own from
  the garage, the others' from the room's `battle_start`; crews stay bare. `getBonusCamo` names the
  paint which hides, of whatever season, as in the garage. The server keeps it as `paint` apart
  from `camouflage`, because a lost crewman takes only his share of the latter.
  A 2027-01-02 installed-client session showed a winter pattern on the own MS-1 and its 0.03 of
  concealment. Two clients of one team then showed that paint on the other's screen, and three
  rings on the own Strv 103B; the other client's stock sticker owner held the same rank 3. Those
  marks were set by a probe, because the saves have none, and a tier I gun has no slot for them.
  `talent` holds the skills which act on single events, each while a carrier is conscious:
  Deadeye (frozen into the round at launch), Preventative Maintenance, Controlled Impact,
  Designated Target and Call for Vengeance, and the spall liner's two armour factors (rams,
  bursts, chance to hit the crew). Safe Stowage is part of `build`. Sixth Sense and Expert only
  inform: `rust_insight` shows them from the snapshot's `observed` (a living enemy's last look
  saw the tank) and from the enemy's module state. Inventor and Relaying change signal range only,
  and no source names a law for firefighting here.
  2027-01-02 installed-client sessions showed the stock lamp three seconds after an enemy crew saw
  the tank, and the broken engine of an enemy under the sight after an Expert's four. The client's
  own picker raises `targetFocus` for the drawn vehicles exactly while the cursor ray meets their
  model, so the old adapter's outline code is not needed. The skills not named below
  have local tests only. Two of those sessions ended silently in the lobby while a probe mod walked
  `gc.get_objects()` there; none did without it. Never scan the collector in a probe.
  Armorer (a damaged gun) and Eagle Eye with broken optics use the client's numbers in
  `Target::factors`; the old adapter had neither. 2027-01-02 installed-client sessions of an MS-1
  with probe zones showed them: dispersion x1.6 instead of x2 with a damaged gun, and a view of
  168 instead of 140 m with broken optics.
  2027-01-02 installed-client sessions rammed a parked BT-7 at 11.0 m/s: 102 health lost by each,
  and 84 and 118 with Controlled Impact and a light spall liner, as `ram_damage` computes.
  Four M7 Priests shelled the side of a Tiger II the same day: eight hits took 106 health on
  average, and 77 with a heavy spall liner. After the own death by a fall a parked enemy stayed
  known for 9.6 s, for 12.0 s with Call for Vengeance and for 11.5 s with Designated Target.
  Next: soft ground, stun circles and the native checks named as missing below.
  `battle` owns the roster, and `room` is only its transport. Ids are places in the roster
  from 1, and the crew of vehicle N shoots as owner `opponent::owner(N)`, never as N.
  `--battle <manifest>` (`manifest`, `battle_roster_v1`) names every vehicle; `--tank-profile`
  with `--target` is the same battle of two. The client sends `tank_gun {fit}` for itself and
  `crew_gun {vehicle_ids, fit}` once per distinct selection. Nobody fires before every crew has
  its fit and every connected seat is armed, or 90 s after the first armed player.
  `squad` ports the team pass of server_bot_ai.py: lanes, focus and base defence; sightings
  belong to the team. Lines of fire of all pairs are cached and refreshed for 1/30 of the crews
  a tick, and the teams decide on different ticks: all of it in one tick took 210 ms.
  Wrecks block a line of fire like scenery does.
  Two rules are our own and have no source: `Session::keep_upright` limits the lean of a hull
  to 50 degrees, because only wheels touch the ground and a rolled tank fell through the map;
  `opponent::pace` coasts to hold partial speed and brakes before the drivable ground ends.
  The drive shaft body keeps its identity basis at every heading: its links act on world X.
  `rust_target.Roster` loads four vehicles at a time and arms the crews; the stock arena
  waits until the server's `battle.started`. Hits of others never raise the player's feedback.
  2027-01-02 installed-client sessions fought 15 against 15 BT-7 on 38_mannerheim_line for
  70 s: 107 to 109 fps with the window in the background, markers, minimap, kill log and
  score shown, no client error. That is no comparison with the old server.
  `--target` adds one physical damageable vehicle. `armor`
  ports combat_rules.py, `target` owns its pose/health/revision and
  `Projectiles::advance_against` resolves it against map contacts first.
  Every shell must send `impact`; direct stops use outcome `vehicle`, splash is
  an optional impact on `hit`, one ricochet keeps the projectile ID. Damage is
  health actually lost. `rust_target.TargetVehicle` reuses the native remote
  factory and stock hit/health/kill callbacks; a presentation failure must not
  end the session. A 2026-12-30 installed-client session with screenshots showed
  marker, damage, wreck and kill for hull penetrations; ricochet, resisted hits
  and splash have no native run yet. The target owns a second `tank::Session` of the
  same profile (`Definition::placed`); `tank::advance_pair` steps both machines
  together and applies `hull_contact`, the port of tank_collision.py, after each
  physical step. Translate core, wheels and helper together, never the motor
  body. `Target::place` follows that session; do not give the target another
  pose owner. A target with `orders` has a crew: `opponent` drives a fixed route or a lane
  through ordinary Session input and fires that session's `gun::State`; `gunnery`
  ports the Bot gunner laws. The room keeps the player's armour/health as a
  `Target::twin` (id 1); `advance_against` skips a shooter's own vehicle.
  `rust_target.OwnCondition` presents received damage. After own death never
  republish targeting (it restarts the stopped rotator) or rebind pose providers
  (it ends stock's killer view). A 2026-12-30 installed-client session showed
  the patrol, incoming fire, own damage, wreck and observer mode. `ram`
  ports the ram law and contact-armour probe: `Episode::observe` sees every
  pair step before the response and arms once per contact; the server broadcasts
  `vehicle_ram` and the client presents it with attack reason 2. Never guess
  armour when the probe finds no plate. A 2026-12-31 installed-client session
  rammed the parked target at 7 m/s: 10 health lost by each once, both damage-log
  ram rows and the marker shown, no further loss while pushing on.
  `rust_own_vehicle.BodySwinging` feeds the own hull impulse to the stock swinging
  animator; captured frames do not establish visible rocking.
  Target orders `{team, lane}` select tactics instead of the patrol route: `tactics`
  decides once a second, `navigation` follows the baked graph (`--navigation`) and
  `driver` steers; `crew_profile` in tank_gun carries the planner's vehicle traits.
  These port server_bot_ai.py, ai/navigation.py and ai/driver.py for one vehicle
  against one enemy. Shootable means a clear line AND a pitch inside the gun limits.
  Turning in place inside the turning circle is the one law without a source.
  `gunnery.hull_turn` ports combat_hull_aim: a crew with a limited gun stops and turns its
  hull until the gun bears. A patrolling one stands while it has a shot, a rule of our own.
  A 2027-01-01 installed-client session showed this on a patrolling T28; on a lane it has
  local tests only.
  A crew of class SPG is artillery: it needs only a spotted player, tries the low and then
  the high arc (`gunnery::Arc`), fires standing and exactly laid, and on a lane holds the
  gate which `tactics::battery` picks. The scattered path is not proven before the shot.
  2027-01-01 installed-client sessions showed an M7 Priest on a patrol and on a lane turn,
  fire and hit along the low arc; the high arc has local tests only.
  `stun` ports the later upstream `stun_mechanics.py` (commit 513e5435, not in this tree):
  the shell's stun component and the 11 factors come from the client's `items.stun`, never
  from caliber. Only shells of about 140 mm and more carry it; the M7 Priest's does not.
  `Target` owns it for both tanks, also for a splash which takes no health, and
  `Target::factors` multiplies it into the losses. A later-ending stun replaces the present
  one; a first aid kit, its end or death clears it. `rust_critical.StunTimer` only sets the
  native `stunInfo`. 2027-01-01 installed-client sessions of an FV3805 whose armour was
  probe data of 130 mm stunned the own tank for 18.5 s until the stock key used the kit,
  and the target for 18.8 s with its marker. 2027-01-02 sessions stunned a Tiger II by a
  splash for 16.1 s, and for 14.5 s with a heavy spall liner, until the stun ended by itself. A
  crew's own kit has local tests only. The damage which
  allies do to a stunned vehicle and the stun circles of the map are not joined.
  The player's own M7 Priest works through the stock strategic view and its second view by
  the G key: another session of that day aimed by mouse, landed a shell 779 m away under a
  782 m reticle and destroyed a parked target. The full-traverse guns have no native run.
  A 2026-12-31 installed-client session drove a lane for about 850 m; another
  met the player, halted at 141 m and won. Withdrawal has no native run.
  `capture` (`base_capture_v1`) ports `_update_capture` of lan_battle_server.py for the two
  circles of `objective_bases`, so it needs `--navigation`. Room keeps one `Bases` and one
  `result`. The player's tank takes team 1, or the side which the target's lane leaves free;
  the lobby names it. After `battle_result` both engines stop, nobody fires and
  `RustViewer` leaves after five seconds. A battle also ends when
  one side has no living vehicle, and by time (`--battle-seconds`, 900) as a draw. 2027-01-02
  installed-client sessions showed the own death, the time and the last enemy destroyed by
  the player. A crew goes to `Graph::capture_stands`, never to the exact middle: that is
  often a flagpole without drivable ground, and a crew sent there kept circling beside it.
  2027-01-02 installed-client sessions showed a capture by the player and one by a crew with
  the stock bar, result and return to the garage, and a crew which drove 220 m back to its
  invaded base and dropped the player's points with every hit; a team 1 crew put the
  player on side 2 with its own base and bar. Leaving the circle, several
  invaders and an immobile crew screening its base have local tests only.
  `critical` ports critical_damage.py/device_damage.py over the decoded interior
  surfaces (`interior`, exported by the v2 armour format): device and crew
  rolls, ammunition detonation, fire and field repair. `Target` owns it for both
  tanks; `recover` runs at the start of a tick and broadcasts `vehicle_critical`,
  then `impair` feeds the factors to `gun`, `gunnery`, `spotting` and
  `Session::impair`. Crew loss alone never kills. `rust_critical` presents ordered
  changes once and takes fire, thrown tracks and repair bars from snapshots;
  changed factors republish targeting only while the tank lives. Installed-client
  sessions on 2026-12-31 showed the driver knocked out, a track thrown and
  repaired, a broken engine, gun and turret ring, and a burning target. The last
  two used probe data which moved devices into reach. A detonated rack
  and driving with a thrown track have no native run. `equipment` ports
  equipment_mechanics.py for repair kits, first aid kits and extinguishers.
  `Target` owns it for both tanks; tank_gun mounts the client's projected
  descriptors, tank_equipment uses one, and `recover` advances cooldowns and lets
  automatic extinguishers and the server crew act before the fire burns.
  `rust_equipment` publishes slot transitions only: every stock update resets the
  open device selector. #1513 kits are unlimited (reuseCount -1) with a 90 s
  cooldown. A 2026-12-31 installed-client session put out an own fire, returned the
  driver and repaired the engine by the stock keys. Without --target there is no
  condition owner and so no consumables. Fuel and the RPM limiter
  are chosen by `consumables` of the loadout: `Passives::power` scales the native motor
  power factor in `Room::impair`, fuel turret speed comes from the client's factors, and
  an active limiter wears the engine through `critical::State::wear`. Never feed the
  limiter into attribute_factors, which treats it as always on. A 2027-01-01 installed-client
  session switched it by its key on a BT-7 and wore the engine to damaged after 35 s and
  destroyed after 70 s. Food works through the client's factors alone; the server gets
  `level_increase` so that a lost crewman works at 0.57 of the norm whatever raises the
  others. Ventilation counts from `miscAttrs`: the client's `crewLevelIncrease` factor
  holds food only. A 2027-01-01 installed-client session showed +20 levels with
  ventilation, brotherhood and a ration on an MS-1, and its lost driver at 0.501.
  `scenery_contact` adds
  hull contact with static scenery and terrain cliffs inside `Session::step`:
  world_collision.py's footprint/heights/gradients with closer lanes, answered
  as `hull_contact` against an immovable body. It needs the profile's `geometry`.
  `WOTCOLL4` triangles carry native BSP flags selected by the placed model's own
  material rows; never restore raw indices, which also placed wrecks inside
  intact buildings. Use `vehicle_raycast` for hulls and wheels, `shell_*` for
  shells and sight. `destructibles` owns what breaks (`--destructibles`,
  `destructibles_v1`): the stock crush gate before every physical step, falling
  trees, and shells against catalog boxes, because most intact fences carry flag
  `0x80` and native shell rays pass them. Ids with bit 31 are rubble, present only
  once their instance is broken; `World` hides broken faces for every query.
  `rust_scenery.DestructibleScenery` replays the ordered one-shot events. Objects
  without an exported identity stay solid. Trees do not block shells or sight, standing or felled: a native
  capture over every standing tree of 06_ensk hit no trunk. Do not add trunk collision
  without an explicit product decision. `spotting` ports spotting.py/foliage.py
  for both vehicles: bushes conceal, and so does a felled crown, never a standing
  tree. `tank_gun` carries each side's vision/camouflage; the crew fires only when
  the player is spotted, and `rust_target` hides an unseen target completely.
  A 2026-12-31 installed-client session on 38_mannerheim_line lost the patrolling
  target behind bushes at 135 m ten seconds after its last sighting, silenced its
  gun and showed it again on return; the minimap used the stock last-seen mark.
  No session has yet hidden a vehicle behind a felled crown.
  Start that owner before the map loads: its tree guard needs the installed
  catalog, otherwise a felled tree stays upright. A 2026-12-31 installed-client
  session on 06_ensk shot out one fence tile, drove through the next and an apple
  tree at 6-7 m/s, and was stopped by the house behind them; all three were shown.
  Poles, building modules and rubble have no native run yet.
  A 2026-12-30 installed-client session drove into a building, stopped level at
  it under throttle, slid off along its side and reversed away.
  A 2026-12-30 installed-client session fired six rounds with correct debits,
  reloads, shell changes and terminals and no client error. Ask the user only
  about what that cannot show: rendered muzzle, tracer, impact and HUD.
  `shot_geometry`
  ports the working Python adapter's current stabilised-pose gun transforms;
  `projectile::Launch::from_gun` freezes explicit pivot/speed/gravity/lifetime
  into the existing projectile owner. The 48-case corpus comes from that
  Python source with synthetic mounts, not a native capture. Shot pivot always
  uses turretPositions[0]; barrel-water endpoint uses the explicit active mount
  and gun bbox maximum Z. Neither is a guessed muzzle node.
  `tank::{Definition,Template,Session}` now loads an explicit
  controlled-development profile and owns one selected machine in protocol 6.
  `--tank-profile` enables `tank_control_v2`; `take_tank`, `tank_input` and
  `release_tank` enforce host/owner/generation/sequence identity. Snapshots
  carry core basis/center, velocities, physics time and applied input sequence.
  Fixed physical steps retain elapsed-time debt and held input; disconnect
  removes the actor, and a failed frame publishes one local terminal fault.
  `transport::serve_room` reuses the existing room/queue owner.
  `examples/selected_ms1_profile.rs` prepares a labelled profile from the local
  exact exports and approved ground model. Shared controlled scenario inputs
  moved from tests/support to examples/support. `rust_tank.py` provides the
  engine-free main-thread TankSession, scoped AvatarInput and a binding
  presentation adapter. Neither bootstrap nor the installed launcher invokes
  it yet. AvatarInput follows the audited PlayerAvatar.moveVehicle(flags,
  isKeyDown) boundary and bypasses both the old native filter notification and
  protocol-5 mailbox for its one controlled Avatar.
  A real Python 2.7 -> TCP -> Rust -> snapshot -> callback trial already ran
  against exported 38_mannerheim_line and moved the actor; the owned test
  server was stopped. This is not native rendering acceptance.
  `FactoryPresentation` now owns asynchronous presentation creation/readiness/
  destruction through the existing RemoteVehicleFactory/authoritative set_pose
  boundary. Poll it each frame even without snapshots. It updates pending
  poses during resource loading, checks errors/timeouts/readiness loss and
  retains a failed teardown's entity ID for close() retry. Optional camera
  ownership accepts an already initialized arcade camera; its ready compound
  provider is restored before destruction unless another owner replaced it.
  This is not stock Avatar/camera startup or native rendering acceptance.
  Snapshot model_origin_from_core now comes from model_origin's reviewed
  configurePhysics COM producer: normal-mode clearance/bodyHeight/COM shift
  use double arithmetic before one narrowing; selected chassis hullCOMZ uses
  the same five-axle float32 mean as wheel layout. Native output negates the
  stored COM before rotation/translation. The client requires the field and
  fences geometry changes within a generation. Do not replace this producer
  with hull-size/bbox guesses or silently substitute a caller expectation.
  The focused audit excludes native orientation quantization/D3DX transforms.
  Exact lifecycle tracing shows that normal battle UI/input requires a native
  own Vehicle. RemoteVehicleFactory alone cannot satisfy Avatar readiness.
  compat.claim_external_vehicle_motion(avatar, vehicle) now reserves that exact
  actor before startVisual and blocks its stock __startWGPhysics producer,
  including model refresh. Install its active pose overlay first. Keep the
  opaque claim through engine destruction; release rejects live/pending actors
  and stale tokens cannot clear a new claim. Map deactivation/fini fence it.
  `rust_own_vehicle.OwnVehiclePresentation` now joins AvatarServerBridge and
  the compatibility overlays/claim, with scoped input, explicit post-readiness
  PERIOD, gun locking, model/control-mode rebinding and retryable teardown.
  Fake-engine tests cover this join. Windows trials now reach native own-Vehicle
  readiness and publish engine-enabled Rust snapshots; rendered vehicle/camera
  and driving acceptance remain unproved.
  Bridge startup rollback retains unfinished arena/entity/selection cleanup.
  `rust_viewer.RustViewer` now wires the separate development entry through
  bootstrap, launcher helpers and the starter's --rust-development argument.
  It shares the unchanged native map/GUI/visibility/identity/retirement methods
  with BattleRuntime through NativeBattleLifecycle, without constructing the
  old simulation. It requires an explicit process-local scenario from a labelled
  profile and fits/checks the complete client module selection before retirement.
  Keyboard input preserves pending engine commands across synchronous PERIOD.
  The user has authorized installing the matching development package through
  the launcher and running exact-client native startup/rendering acceptance in
  D:\\Games\\World of Tanks for this continuation. Do not ask again for that
  approved test session. The package has been installed through the launcher's
  transactional installer and the owned client has been exercised. Stock
  InputHandler.start publishes AUTOROTATION_ENABLED before full GUI readiness;
  OwnVehiclePresentation now accepts this validated UI preference and lets the
  bridge echo stock updateVehicleSetting. It is not a physical module change;
  other unsupported settings remain rejected and firing stays locked. Preserve
  the actual server terminal reason in startup/frame diagnostics. A subsequent
  bounded trial reached native controls and active, engine-enabled Rust snapshots
  without a tank fault. This does not prove rendering or driving. The helper
  tools/run_rust_development_0922.py has a read-only --check mode and rejects
  older installed packages/starters. Do not adopt the same own entity
  through NativeRemoteVehicleFactory or replace its own gun-rotator providers.
  Install Rust AvatarInput before PERIOD can synchronously send movement;
  keep unimplemented firing locked after native readiness unlocks the gun.
  Reuse the stock OfflineMapCreator and established Account retirement/restore
  boundaries; do not enter the legacy local solver or start a hidden worker.
  Native readiness has Windows evidence; complete game acceptance is still
  pending. The user permission above covers this test session's lifecycle. Keep
  gameplay_ready false. Useful ignored
  local artifacts are target/selected-ms1-lan-profile.json,
  target/probe-rust-tank-client.py and target/rust-input-boundary.txt under
  server-rust. Recheck Git and current test results before resuming.

  The user subsequently drove the Rust MS-1 and reported stationary tracks
  and tipping while turning on flat ground. The own presenter had no belt
  animation feed. Snapshots now include exact f897b0 five-wheel side averages
  and the presenter publishes engine-mode gating before updateTracksScroll,
  including delayed model readiness and refresh. Native output f56c42 selects
  helper orientation under enableSabilization; presentation_basis now carries
  that selection independently of physical core basis/center/velocities.
  Neither change proves native rendered acceptance or resolves physical roll.
  A separate resistance bug rejected zero-span intermediate NaN before native
  MAXSS selected zero; original x86 edge captures now cover this correction.
  Initial flat-ground diagnostics reproduced gross physical roll because the
  Rust scenario retained common bodyHeight=2.5, stiffness0/1=1 and five default
  axle positions spanning 5 metres. The user correctly pointed out the existing
  working server. Reuse its source before proposing another physics model.
  copied_suspension now ports vehicle_physics.derive_suspension_params' ordinary
  client setup: descriptor-sized height/clearance/axles, mass-derived linear
  spring stiffness/damping, existing inertia factors and 1.25-g gravity. The
  scenario generator applies this before native mode configuration and converts
  spring units from kilograms to tonnes once. No new tuning or ground-model
  changes are introduced; no further approval is needed to reuse this existing
  working implementation. Eight source-derived fixtures match. The checked-in
  profile and newly exported resource-backed profile pass ten-second flat
  neutral/forward/pivot/diagonal trials (maximum measured core roll about 3.3
  degrees). The checked-in handling test is now enabled in ordinary CI; an
  explicit-profile variant still requires WOT_0922_TANK_PROFILE. This ports
  parameter derivation, not the whole Python force/contact integrator or retail
  suspension parity. The user confirmed on 2026-12-29 that the Rust MS-1
  tracks work and the tank is stable, and explicitly stated that this had
  already been reported the previous day. Record this as exact-client user
  playtest evidence for track animation and the reported turning/roll fix;
  do not ask to repeat these checks or describe them as pending. Earlier
  unproved-rendering/driving statements above describe historical milestones,
  not the current status of these two fixes. Complete gameplay/retail parity
  remains outside that confirmation; keep gameplay_ready false.

  A later Windows continuation reproduced a browser teardown race during Rust
  Avatar promotion: BrowserController still held a WebBrowser whose LobbyEntry
  component had already been disposed by showBattleLoading. The shared GUI
  guard now invokes the stock IBrowserController.onAvatarBecomePlayer drain
  before lobby disposal; its later stock promotion callback sees no browsers.
  Both playable and Rust runtime loaders must resolve this service. Keep the
  live-movie ordering regression and exact-client lifecycle audit together.

- Resume entry point: shared material ownership is already connected to the
  machine. Read `machine::{Materials,Dynamics,PrimaryContext,WheelContext}`,
  `material_settings::SelectedMaterials` and `vehicle_modes::configure_modes`
  before extending selected-tank assembly. The next deliverable is a selected
  mode with explicit complete resources, bodies/settings, motor state and a
  concrete Dynamics owner; reuse the existing material owner and kernels.
  First trace the remaining selected settings and runtime overrides to their
  actual producers. The installed client vehicle projection has only partial
  ground data, so exporting the same narrow dictionary again cannot provide
  the missing ten-field records. Missing effective data must stay an explicit
  assembly error. Keep native constructor state separate from configured data.
  `selected_mode::SelectedMode` joins engine/drive/core/material settings and
  replaces them transactionally while retaining ground/query state. Its
  `CoreAndMotor` construction takes explicit `BodyMotion` and `MotorState`
  inputs; `reconfigure_core_and_motor` stages the reviewed core tensor and
  motor-mode application together with settings. It does not implement the
  native vehicle constructor, wheels/chassis setup or concrete Dynamics.
  The selected-body corpus test replays both same-host core-mass and engine
  reset corpora through this boundary.
  `wheel_mass::WheelMass` now reads independently narrowed chassis mass,
  radius and both inertia factors. `SelectedMode::construct_wheels` creates ten
  bodies from explicit motion inputs; it does not derive mounts/poses, spring
  settings, caches or chassis lifecycle. The wheel mass/tensor native audit
  covers the setup division and constructor tensor block. Reuse these bodies
  while tracing the remaining chassis setup rather than rebuilding their math.
  Use `cargo test --manifest-path server-rust/Cargo.toml --locked --lib machine::tests`
  for the composed regression entry point; full validation commands and native
  audit boundaries are documented in README.md and COMPATIBILITY_REVIEW.md.
  Verify the current Git/remote state at resumption rather than treating an
  earlier session's hash or CI result as current evidence.

- `machine::State::advance` now owns current map contacts, ten springs,
  sliding wheel joints, angular axle rows, report groups, substep caches and
  whole-frame rollback. `track.rs` implements alignment after core motion;
  the owner dispatches separately produced additional phases. `motor.rs`
  implements torque/loss curves, speed rows, resets and post-step compensation;
  `rust_client.py` provides an engine-free Python 2 protocol-6 connection.
  Do not rebuild these kernels as the next milestone. The next missing chain
  is effective resource/global assembly, remaining drive effects, native hit identity,
  selected machine construction, then room input/snapshots and presentation.
  `Dynamics`/`Materials` remain mandatory implementations, not empty defaults.
  `transmission::Plan` now adds genuine motor/wheel links after chassis rows,
  including two-contact axle admission, explicit side records and per-wheel
  cache publication. A synthetic 20-frame integration test moves the core via
  these links and actual map contacts; it is not stock vehicle acceptance.
  `drive_control` now implements Tank side planning/reversal guards, motor
  actions and held-input restart ownership, with 1,024 native plans. Native
  bounded wheel brakes are assembled before other wheel rows. Warm-cache grip
  bounds are mandatory BEFORE the first sweep (`0xf899f0`/`0xf89090`); the later
  TrackChassis callback alone was insufficient and caused an unstable synthetic
  pivot trial. `TrackChassis::grip` now supplies this first publication. Do not
  regress it to initially unlimited friction. Require raw braked/released
  callback globals independently of the selected per-side pair; rebind that
  pair after each current control plan, including
  when flags change between substeps. Never freeze it in machine settings.
  Chassis bound scale +0x48/4c is also phase-owned: `roller_friction` derives it
  from both active terrain/static normal groups before initial grip and rows.
  Require its four effective named roller globals; never freeze a prior scale
  or use retained classes/proximity planes as active support. Its standard
  double-acos/narrowing has a documented one-ULP difference from some installed
  SSE2 UCRT captures; exact sampled bounds are not exact transcendental parity.
  `hull_aiming` owns current relative pitch/yaw and correction, including
  f86e00 active correction and f89f01 relaxation. Concrete parent preparation
  writes tan(correction) to all current spring axes; correctionCenterZ is a
  selected pitch field, not a caller axis. Retain physical angular acceleration
  between primary substeps and clear it for additional dispatch. Aim commands,
  eligibility and resumed state stay explicit; native_initial is fresh creation
  only. All this state must roll back with a late frame failure.
  `hydro_resistance` owns Vehicle f84090 linear/angular rows from explicit
  hydroResistanceFactor/RotFactor. Compute CURRENT full-vehicle COM before
  these rows; native world preparation precedes Tank row production. Angular
  bounds also consume the linear factor; never simplify that grouping.
  `Parent::after_motor` follows f91831..f91865: physical helper rows follow
  motor planning/limits and read current brakes, before chassis/wheel rows.
  Twenty-frame synthetic checks cover forward/reverse, opposite skid pivots
  and neutral, not stock handling.
  `slip.rs` now implements `0xf88e90`/`0xf967a0` velocity-dependent grip scales
  from current contact-point velocity, with fixed/ellipse branches, blend and
  boost predicates; 384 native cases and both composed movement policies pass.
  Providers own selected coefficients. The machine derives live owner/control
  flags and evaluates grip profiles against each current contact normal.
  `wheel_resistance` now implements `0xf899f0`'s resistance tail, including
  zero-brake admission, slope ramp, physical torque or existing-lock-row bounds;
  384 native cases match. The machine applies it using current-contact warm
  loads and mandatory explicit shared-material settings. `transmission::lock_row`
  now owns static angular lock construction (256 native cases); the machine
  owns the independent +0x49c cache and the resistance-bound consumer. Positive
  brakes choose the separate core/wheel row; otherwise turning, low speed or
  explicit runtime 0x2131b14 admits a lock even without contact.
  `motor_limits` now reproduces Tank limit selection/order (768 native cases),
  including direction adjustments and overspeed torque. `motor_phase::State`
  owns refresh before planning, torque/rows afterward, separate soft/hard caches,
  and accepted-tail buffer clearing without a second integration. Machine
  acceptance has mutable staged bodies; its synthetic control path uses this
  owner and rolls it back after a late failure. Additional preparation skips
  limits. `selected_dynamics::Concrete` joins `selected_parent::State` and
  `selected_additional::State` for primary helpers and the fresh final body
  phase. `SelectedConstruction::dynamics` joins them with the constructed motor
  and shared wheel mounts; `RigidBody::additional_from_core` follows f91170's
  full core copy/reset, including retained dt/ring/split and reseeded poses.
  `selected_machine::SelectedMachine::build` joins these products with selected
  materials, original-mass gravity and the selected chassis callback. Reuse
  this owner rather than creating another frame adapter. Callback scalar keys
  are gravity/fullMass and wheelDryFrictionFactor/wheelSinkageResistFactor;
  native +0x19c is FIVE axles, not ten wheel bodies. Runtime/group/memory and
  creation inputs remain explicit, and WorldSettings forwards actual frame dt
  through the existing OwnerTimeSteps kernel.
  Fresh mode construction uses `selected_chassis::ModeConstruction` for
  constructor-owned load weights, joint offsets and sway fields. The reviewed
  readers leave these lanes untouched; the common +b8 supplies primary query
  extension and additional geometry. Generic/resumed effective sway fields,
  zero vector and eligibility remain explicit; never infer them from similarly
  named Python keys or treat fresh constructor state as a live-game capture.
  Preserve raw provider planes for proximity-only hits and keep primary force
  reset away from the helper. Source ownership of materials/settings and
  selected machine construction remain. Do not
  substitute precomputed scale values or a guessed ground-material mapping.
  `slope_resistance` now owns `0xf874f9..0xf87649`'s contributions to one shared
  Chassis forward row, using `0xf82150`'s current mass-weighted wheel center
  (384 native cases). Original wheel body masses are mandatory settings; do
  not invert rounded inverse mass or substitute the core center. Chassis
  +0x94 points to the core frame: its +0x14 is core up-axis Y, NOT an engine
  mode field. The machine now derives it live for both resistance paths.
  Native `0xf78b00` clears a cache without a current handle. Vehicle `0xf84000`
  and wheel `0xf7f99b` publication supersede earlier retain-inactive-cache
  assumptions: motor/drive/brake/lock/optional-joint/shared-row caches now clear
  when absent (128 native cases). Preserve this post-solver ownership.
  `material_settings` converts complete selected chassis dictionaries into
  ground/contact/grip/slope/resistance settings. Native ground storage is
  soft/medium/firm; firmness and contact kind are separate. Grip inserts the
  second configured point first, deduplicates below squared distance 1e-8,
  and uses the final x to choose sampling versus scale 1. The machine owns
  current-normal scale evaluation. Never use peak x or stale provider scales.
  Effective complete grounds and native hit IDs are still caller contracts;
  neither the development physics model nor narrow vehicle projection supplies
  a complete stock material configuration.
  `material_kinds::MaterialKinds` now reads the explicit stock material identity
  export from `misc.pkg/system/data/material_kinds.xml`. Its named effect-index
  map feeds `vehicle_modes::update_config`; optional strengths and effect-ID
  lists retain the original initializer's assignments and XML order. Water is
  the synthetic signed ID -100, and `default: [0]` is an explicit initializer
  entry, not a missing-ID fallback. Never cast the signed lists into native
  GroundMaterialGroups or treat this metadata as complete chassis coefficients.
  The baker supports type-5 packed base64 words as well as plain strings.
  `material_settings::GroundOwner` now owns the shared Chassis ground-selection
  transition after wheel acquisition. Count wheel contact class 1, independently
  of active flags. Fewer than five selects explicit native material 105/firm;
  five or more queries material then firmness at core X/Z. The threshold is
  fixed by the reviewed mode reader, not the number of wheels. Both queries
  must succeed; signed firmness clamps to 1..3. Failure retains the entire
  previous ground record/factor, including across mode/map changes. Current
  contact profiles still use the current mode. Do not replace shared ground
  coefficients with per-wheel hit material guesses or reselect them after a
  failed query.
  The compiled-scene provider chain is now traced from WG creation through
  Vehicle +0x1b0 to Chassis +8. Its SceneObstaclesCollider point slots +0x18 and
  +0x1c are explicitly unimplemented in #1513 and return false without changing
  output words. `SceneGroundQueries` reproduces this concrete backend; do not
  replace it with guessed texture/material sampling or use it as a generic
  fallback for another provider. `GroundOwner::native_initial` reproduces the
  reviewed constructor only: use it at creation, never after query failure or
  mode changes, and never call those values effective selected-tank settings.
  `SelectedMaterials<Q>` now implements the machine material owner, including
  the explicit SceneGroundQueries backend. Acquisition precedes shared-ground
  preparation, which precedes control planning and row construction. Wheel
  last_contact_kind is separate from active contact identity/caches: native
  reset retains +0x3f0. Preserve that class across contact loss and replace it
  only after accepted projection. Materials now supply resistance as well as
  grip; do not reintroduce independent Dynamics/WheelWork resistance settings.
  State::advance takes mutable materials and commits their shared ground/query
  state with the complete frame. Late additional-phase failure must roll back
  all primary substeps, material state and retained wheel classes together.
  PrimaryContext/WheelContext carry the prepared ground snapshot. Cached
  Chassis +0x14 factor is NOT planner input +0x18; ground-record +0x24 is
  rotationFactor. Keep those field owners distinct in selected Dynamics.
  The one-controllable-tank path is still unfinished and `gameplay_ready` false.
- Native wheel descriptor `+0x5c=2` means unbounded row storage; correction
  kind at `+0x44=2` selects split-position solving. Sliding and angular axle
  restraints are ordinary rows with correction kind 1. Preserve this distinction
  and the separate wheel report groups at `+0x3b4` and `+0x3b8`.
- The active rewrite branch is `feature/standalone-rust-simulation`, reviewed
  in draft PR #1 against `win7-classic-launcher`. Continue on that branch;
  verify its current worktree and remote state before relying on a handoff.
  Use `--repo gudicon/wot-offline-battles` with `gh`: the default repository
  can resolve to the upstream fork parent instead of this working repository.
- Discuss this user's work in Russian. Keep source, comments, documentation
  and commits in English.
- Implemented library boundaries include native row preparation/sweeps,
  body registration and motion arithmetic, reviewed orientation/inertia math,
  force-buffer lifecycle, three-slot motion history, all seven prepared solver
  buckets and the reviewed TrackChassis intermediate callback. Read
  `server-rust/src/solver/passes.rs`,
  `server-rust/src/body/lifecycle.rs` and their canonical evidence in
  `COMPATIBILITY_REVIEW.md` before continuing.
- Prepared one-body/static-surface sweeps are in `solver/surface.rs`; their
  native oracle is `tools/audit_native_surface_0922.py`. Type-0/type-1
  preparation and cached seeding use `SurfaceConstraint::prepare`, with oracle
  `tools/audit_native_surface_prepare_0922.py`. The machine composes static map
  contacts and cross-frame caches; production native hit identity, dynamic
  vehicle contacts and selected-machine integration still require completion.
- Friction and type-2 preparation/sweeps are in `solver/friction.rs` and
  `solver/split.rs`; `solver/callbacks.rs` covers report groups and TrackChassis
  grip updates; `solver/helpers.rs` adds Anchor and `solver/gimlet.rs` adds
  Gimlet; `solver/rail.rs` adds Rail. The composed native
  oracle uses actual Vehicle dispatch with an explicitly empty helper list or
  `--with-anchors`, `--gimlets <corpus>` and `--rails <corpus>`. Preserve frozen friction limits and the
  two-body split executor's zero-feedback behavior.
- Gimlet's two independent profiles feed its third interpolation. Preserve
  descending ranges, the strict small-span midpoint and the audited PC53
  projection/narrowing. Its raw configured fields are explicit inputs, not
  substitutes for selected-mode/control assembly.
- TrackChassis also publishes track factors `+0x38c/+0x390`. Preserve inactive
  values and let Rail consume the updated `+0x390` in the same callback phase.
  Row-bound-only callback tests do not prove this producer/consumer contract.
  `physics_runtime.rs` consumes an explicitly exported PE-loader initial state
  and explicit later overrides. Initial image values do not prove effective
  game configuration. Never silently replace an unknown later override.
- Engine status: `engine_settings::EngineSettings::read` reproduces reader
  `0xf7ecd0` (loss curve, then scalars) and `motor_mode()` feeds the motor
  kernels; `MotorState::apply_mode` reproduces mode application `0xf7ea60`.
  The loss-curve abscissae are the inline mode-constructor immediates, because
  the only reader call passes a fresh object; do not substitute configured
  RPM. `MotorMode::idle_speed` is mode `+8`, stored from `startRPM`; `idleRPM`
  is mode `+4`, the idle-throttle target of `0xf7f220`. Inertia tensors come
  from `D3DXMatrixScaling` plus `D3DXMatrixInverse`, whose SSE path uses RCPSS
  with one Newton step: use `orientation::scaling_inverse`, never `1/x`.
  `core_mass::CoreMass::read` reproduces the core mass and tensor block of
  Vehicle mode application `0xf84370`; its later chassis call and callback
  registrations are untraced. `drive_control::Mode::read` and
  `CoreMass::from_mode` read their traced keys from one configured mode
  dictionary. Still open: the `engineTorque` projection consumer, engine
  construction and mode selection. The reviewed core/motor mode block now joins
  these readers, `apply_mode` and `motor_mode` through `SelectedMode`; full
  selected-machine construction still needs the remaining chassis/drive work.
- Next physics work, in dependency order:

  1. Establish complete effective selected resources, runtime overrides and
     the material map from reviewed #1513 producers. `GroundRecord::read`
     requires all ten fields for every firm/medium/soft record in every group.
     Do not fill missing fields from the development model or narrow exporter.
     The pinned `_xphysicsParseGround` defaults only `hbComSideFriction`
     (0.0), `hbSideFrictionAddition` (0.0) and `rotationFactor` (1.0) and
     scales `dirtSideVelocity`/`dirtCumulationRate` by `KMH_TO_MS`. The six
     fields `dirtCumulationRate`, `dirtReleaseRate`, `dirtSideVelocity`,
     `maxDirt`, `sideFriction` and `fwdFriction` are required by that parser
     and absent from every installed client resource: they are server-only,
     as are the whole soft and firm records (the client ships only
     `medium/rollingFriction` for six materials). On 2026-12-19 the user
     selected an explicit development model for exactly this gap:
     `development_grounds` with `server-rust/development-ground-model.json`.
     Use only that labelled resource, keep the client medium rolling friction
     unchanged, and never describe its values as retail. Changing its numbers
     or extending the model to other missing data needs the user's approval.
     Other detailed chassis/engine fields need no model: the original
     `updatePhysicsCfg` overlays client data on the shared default dictionary.
     Installed MS-1 now assembles complete engine, drive, core and
     chassis-material settings (`tests/selected_mode_settings.rs`, ignored,
     needs the baked `physics.json`). Its hull-aiming descriptor now comes from
     the MS-1 resource via `ModeDescriptor::from_hull_aiming_resource`; never
     borrow another vehicle's aiming data. The four wheel-resistance globals
     have explicit observed-session captures and an atomic importer; they are
     not universal defaults. Remaining machine/runtime fields still need their
     own producers.
     The read-only collector's `--dynamics` mode and
     `RuntimeParameters::apply_live_dynamics` now cover all reviewed chassis/
     wheel/rail globals plus the full ground map atomically. Require a labelled
     actual snapshot for effective data; the ordinary import fixture is
     explicitly synthetic. The collector never launches the game itself.
     Labelled 2026-12-27 player/worker captures now agree on all sixteen globals
     and a single all-zero material map. `read_live_dynamics` needs no initial
     image resource. Do not silently apply that one-group map to six groups.
     The opt-in development `uniform_single_group` permits reduction only when
     every native float32 field matches across groups within each firmness.
     It changes no coefficients/map and rejects even signed-zero differences.
     Installed MS-1 now advances on exported 38_mannerheim_line static/terrain
     contacts in a controlled 100-frame settle plus five 200-frame trials.
     These are development-model/resource integration checks, not stock handling
     or complete creation/eligibility ownership. Mode application disables the
     motor; use the separate `set_engine_enabled` command before driving.
     Selected wheel dimensions/offset now derive from hullSize/hullCOMShiftY
     through the audited Vehicle-to-TrackChassis caller.
  2. Join `vehicle_modes::configure_modes`, explicit per-mode geometry and
     `material_settings::ChassisMaterials::read` into selected-machine settings.
     Keep the four wheel-resistance runtime globals explicit. Use the existing
     `SelectedMaterials<SceneGroundQueries>` with complete resources and finish
     selected `Dynamics`; preserve the separation between
     effect-material ID, ground firmness and terrain/static/dynamic contact kind.
  3. Construct and advance the selected tank with real resources and map
     contacts, retaining transactional failures and cache ownership. Complete
     native parent/helper eligibility and dynamic contact production; the
     optional additional phase mechanism already exists in `solver::owner`.
  4. Connect room input/snapshots and client presentation, then verify behavior
     on the exact Windows client before changing `gameplay_ready`.

  Resume from these missing joins rather than reimplementing audited kernels.
  `modes::build_configurations` implements JSON-shaped mode copying and recursive
  overrides. `vehicle_modes.rs` adds reviewed scalar/configuration projection
  using explicit descriptor and preprojected native geometry inputs; its oracle
  skips the two native-vector geometry blocks. The separate native-vector audit
  covers those blocks. `bake_vehicle_model_bounds_0922.py` now exports the
  reviewed NodelessModel embedded-BSP-v2 loader box and radius, with explicit
  fresh/cached BSP state; never substitute triangle extrema or assume padding.
  Its 256 native arithmetic cases pass, with 18 ordinary-test captures.
  `bake_vehicle_descriptor_geometry_0922.py` joins default-mode single-turret
  installable components and mounting positions into DescriptorGeometry; both
  installed MS-1 cache-state exports pass the original-bytecode/native-vector
  projector check in Rust. It does not create a live machine.
  `drive_frame.rs` derives the Tank pre-step flag snapshot before planner side
  updates. Plans must carry it; the machine owns paired grip, fixed/dynamic slip
  and owner boost flags instead of taking them from Materials. All 1,024 native
  flag cases match; 26 captures are included. Preserve the numeric comparison
  of raw masks 2 and 8, strict doubled reverse threshold, and pre-planner order.
  The oracle excludes parent preparation, COM aggregation and timer updates.
  Control +0xd is reset by parent preparation and ORs current wheel +0x3c8
  contacts by side at f82035; it is not a persistent material/slip flag. The
  machine now acquires all ten contacts before rows/grip, requires two side
  controls and owns both contact flags per substep. The last-wheel-contact
  regression checks first-wheel boost and clearing after contact loss.
  Complete descriptor/equipment/crew projection, loader-bounds integration and
  selected settings assembly remain required. Material conversion is already
  implemented; effective complete material resources are still missing.
  Do not substitute raw defaults for the complete selected-mode assembly.
  `vehicle_modes::configure_modes` joins mode expansion and projection only;
  it requires explicit geometry for every resulting mode.
  Vehicle resource/contact production and LAN tank integration remain incomplete.
  Keep `gameplay_ready: false`; the installed launcher retains its existing
  playable implementation. Do not claim an FPS gain without client measurements.
- D3DX normalization uses processor-dependent RSQRTSS estimates. Exact-bit
  orientation/contact corpora are same-host evidence; ordinary contact CI uses
  a documented geometry tolerance. Do not claim cross-CPU bit identity.
- Solver dt and body dt are distinct contracts. The reviewed solver owner
  clamps its timestep while forwarding the original timestep to the reviewed
  object/body update path. `solver/owner.rs` traces the Vehicle/Tank dispatch:
  core and internal track bodies consume clamped solver dt. The final additional
  pass reconstructs frame dt from float32(substeps)*requested_substep_dt;
  it uses freshly prepared bodies/rows after registration reset, not the primary
  arrays twice. Full track integration also has a separate alignment step.
  Preserve explicit
  iteration settings, stable row
  bucket order and transactional failures.
- Local native audits use bounded read-only-image x86 emulation. Optional
  D3DX math oracles run only in an owned helper; the Rust runtime has no D3DX
  dependency. Installed-system DLL/CPU profile evidence does not prove which
  profile the stock game loads. Keep native binaries, resource exports and
  generated reference corpora under ignored `server-rust/target/`.
- Obtain user authorization before launching or terminating `WorldOfTanks.exe`;
  the user may be playing. Authorization already given in the current task persists;
  do not ask repeatedly for the same approved test session. Its normal lifecycle
  includes closing the test processes that the agent started. Never terminate
  a pre-existing user game without separate explicit authorization.
  Read-only executable inspection and owned audit helpers do
  not require launching the game. Never modify the online `D:\\Games\\Tanki`.
- REA MCP transport was unavailable during this investigation. Existing offline
  REA CLI/Ghidra analysis is available; do not repeat stale transport calls or
  alter tool registration merely to resume known static analysis.

### Bot motion and navigation

- Planning cadence and motion cadence are separate. When no new decision
  arrives, continue the last valid movement command. Stop only for an explicit
  tactical hold, terminal state, proved physical blocker, or safety condition.
  Apply elapsed time when an update is late rather than throwing the interval
  away.
- Do not make vehicle avoidance or contact prediction expensive enough to
  produce repeated throttle-zero commands. Reduced planning or spotting
  cadence is acceptable; visible walk-stop-walk motion is not. Friendly ram
  damage is currently disabled, so elaborate teammate avoidance is lower
  priority than continuous movement.
- Navigation hazards must agree across A*, direct shortcuts, path smoothing,
  local recovery, and the runtime motion probe. Shallow water is a high-cost
  passable fallback when no dry path exists, not a preferred shortcut that
  ends in a deeper-water rejection loop.
- Route endpoints, capture targets, and tactical objectives are distinct. Do
  not send the whole team to one base coordinate when staging, screening,
  artillery deployment, or map-authored routes are available.
- Diagnose a stationary Bot by separating presentation from authoritative
  motion. At a bounded cadence record Bot ID, combat mode, route target, water
  depth, motion-probe verdict, throttle, planner age, and queue age. A healthy
  planning frequency does not prove that it issued movement.

### Projectiles, collision, and native presentation

- Freeze an accepted shot's shell, muzzle, direction, dispersion, timing, and
  relevant vehicle state exactly once. Deferred shell selection must not
  rebind it. A projectile/native-query failure is local to that projectile and
  must preserve terminal, reload, and ammunition bookkeeping.
- Human and Bot paths need parity coverage. Bot-only projectile tests do not
  prove that a human shot advances, resolves, damages, reports feedback, and
  settles ammunition correctly.
- Evaluate moving targets against the correct pose and time. Never leave
  collision, reticle, or projectile code using a vehicle's spawn pose, and do
  not mix a current client reticle with an unrelated historical target pose
  without an explicit latency model.
- Keep one owner for each remote pose, gun/turret angle, track state,
  visibility state, projectile visual, and native callback. Competing native
  and replicated writers cause jitter, extreme gun angles, stale shadows,
  frozen minimap markers, and birth-pose collision errors.
- Visibility covers the complete presentation: entity, compound, decals,
  tracks, shadow, outline, marker, minimap notification, and repeated spotted
  sound. Render/AOI range applies to friendly vehicles as well as enemies.
- Collision damage uses horizontal contact-normal closing speed, not full
  relative or vertical velocity. Preserve the first-impact face; a later SAT
  separation normal is not a new impact. Do not select the whole vehicle's
  thinnest armour when the contact ray cannot establish a matching plate.
- Do not tune collision formulas by feel. The current explicit product choice
  is no friendly ram damage and a temporary 25% enemy-ram scale while exact
  retail calibration remains under investigation.
- Once a fragile destructible is positively identified locally, its collision
  and presentation may yield immediately while the worker publishes the
  canonical event. Do not stop or rewind the tank while waiting. Real walls
  and unidentified objects must continue to block.

### Performance investigations

- Start from captured `PERF` stage timing and a reproducible scene. Separate
  render-frame time, networking, Bot update/publication, presentation, native
  queries, and projectile terminal work.
- Measure feedback loops, queue age, retries, reuse, and fairness. A low frame
  rate can shrink a per-frame probe budget, defer motion receipts, and make
  traffic progressively worse.
- Prefer removing unread state, reusing geometrically valid receipts,
  distributing bounded work fairly, and reducing redundant candidates before
  changing cadence or safety budgets.
- Do not reduce projectile or collision safety to improve a microbenchmark.
  Exact Windows frame pacing is the performance acceptance boundary.

## Canonical documentation

Keep the documentation small. These files have owners; do not duplicate them:

- Root `CLAUDE.md`: repository-wide agent guidance; `AGENTS.md` only links to
  it.
- Root `README.md`: what the project is, how a player runs it, how to build it.
- Root `INSTALL.txt`: what the client package contains and how to play.
- Root `COMPATIBILITY_REVIEW.md`: exact-client interfaces and lifecycle
  evidence for the #1513 port.
- `launcher/LAUNCHER_README.txt`: the text shipped inside the launcher
  download, including the bundled-runtime licenses.
- `.github/workflows/tests.yml`: what CI actually executes.

Do not add a new document for a change that fits in code, a test, or one of the
files above. Do not hard-code a current test count, release status, CI URL, or
source hash in this instruction file.

## Change, validation, and handoff discipline

- Diagnose with read-only checks first. Implement only when the task includes a
  change.
- Test the narrow failure first, then the relevant subsystem, and run a broader
  gate only when the risk or explicit request requires it. Use
  `PYTHONDONTWRITEBYTECODE=1` for Python tests where possible. If Peng asks for
  no review, no CI, or an immediate commit/package, obey rather than adding
  process theatre.
- For asynchronous tests, wait for a state transition or acknowledgement. Do
  not use a small fixed sleep as proof that a handler or worker consumed a
  message.
- Unless Peng explicitly asks to skip them, inspect the staged diff, run the
  proportional checks, commit one coherent change, open its pull request, and
  verify the exact pushed commit's relevant CI for runtime, packaging, CI, or
  release behavior.

A useful final handoff records:

- exact `HEAD`, branch, and whether `HEAD == origin/main`;
- files changed and the user-visible result;
- exact commands run and their results;
- package or runtime identity when relevant;
- what remains unproved, especially native Windows behavior;
- whether work was committed, opened as a pull request, merged, tagged,
  or released.

Never describe a task as complete merely because the static tree is green when
the stated acceptance requires native Windows evidence.

## Peng's Windows VM, diagnostics, and release delivery

- Windows `C:\\Mac\\Home\\Desktop` maps to macOS `/Users/peng/Desktop`.
  Shared-folder writes can leave files owned by root on macOS. If a precise
  replacement is blocked, use `prlctl exec` to perform it from Windows rather
  than weakening permissions broadly.
- Deploy test builds through the launcher. Do not manually leave another mod
  copy in the game directory; stale copies and cross-owner moves have caused
  installation failures. Keep the shared Desktop free of ambiguous old builds.
- Treat one report as a coherent session: server log, visible-client
  `python.log`, hidden-worker log, launcher log, and dump when present. Start
  ProcDump and helpers without a visible console or focus steal. Normal Alt+F4
  or launcher-requested termination is not a crash.
- Persist valid garage, module, and crew changes at safe change boundaries;
  avoid per-frame disk writes, but do not make persistence depend on a perfect
  shutdown or one particular launcher button.
- For releases, align every version pin, build the final Windows launcher from
  the intended `main` commit with the x64 GitHub Actions workflow, and inspect
  the outer ZIP, PE machine type, nested `0.9.22.zip`, and contained `.wotmod`.
  Automated packaging proves the artifact contract, not untested gameplay.
- Do not calculate or report checksums unless explicitly requested or required
  by an integrity gate.
