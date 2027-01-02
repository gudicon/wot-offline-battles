# World of Tanks Offline Battles

Play standard battles with bots in the Chinese HD Windows client
`0.9.22.0.1 #1513`, alone or with friends on a LAN.

You supply your own client. The client still provides the maps, vehicles,
rendering, HUD and physics. This repository provides the client mod, the bot
and battle logic, a small LAN server and a launcher.

## Play

1. Download `WoT-Offline-Battles-Launcher-Windows.zip` from the releases,
   unpack it, and start `WoT-Offline-Battles-Launcher.exe`.
2. Select your World of Tanks folder. The launcher recognizes the client,
   removes any older mod files and installs the matching mod.
3. Select a mode:
   - **Single player**: you play alone against bots. The launcher runs the
     server for you; every battle uses the same LAN authority path.
   - **Host a LAN battle**: other players join this PC. The launcher starts the
     server and prints the address to give them.
   - **Join a LAN battle**: type the host's address, for example
     `192.168.1.20`.
4. Click **Start game**. In the garage, fit a tank and click **Battle!**.
   Everyone lands in the LAN waiting room over the stock queue screen. The
   host picks the map - **RANDOM MAP**, or **MAP** to browse the client's own
   map window and choose a battle time - and clicks **START BATTLE**.
   **LEAVE** returns you to the garage.

The mod's waiting room and LAN notifications follow the launcher's selected
English or Simplified Chinese language when you start the game. **Automatic**
uses the same resolved system language as the launcher. Restart the game after
changing this selection. Stock garage and battle UI keep the client's language;
Chinese map labels come from the client's own arena catalog. Direct batch-file
launches retain English unless `WOT_OFFLINE_UI_LANGUAGE=zh` is set.

When you host, approve the UAC prompt that opens TCP 28782 for the launcher.
Run the server only on a network you trust.

## The garage

The 0.9.22 client gets a working offline garage:

- Every vehicle in the client is owned, and every module in its own tech tree
  is unlocked. Each vehicle starts with its top chassis, turret, gun, engine,
  radio and fuel tank, plus an automatic fire extinguisher, a large first aid
  kit and a large repair kit.
- You can change modules, optional devices, consumables, shells, camouflage
  and crew skills. Every item costs nothing.
- The garage is written to the selected save after each change, so it survives
  a restart.
- The battle runs the vehicle the garage fitted. Crew skills, optional devices
  and consumables move the same values the garage parameters panel shows: view
  range, concealment, reload, aim time, dispersion, traverse, engine power,
  terrain resistance and repair speed.

## Saves

The launcher's Saves tab keeps any number of independent saves. Each one owns
its own garage, crew, account settings and battle results under
`%APPDATA%/Wargaming.net/WorldOfTanks/offline_lan_0922/saves/<save>/`, and the
selected save is written into the client configuration when the game starts.
State written by a build without saves moves into the default save on the next
start.

A new save is created as one of two accounts, and the choice is permanent. A
fully unlocked save is the historical garage: every vehicle, module and
consumable is already owned. A new account starts the way a real World of Tanks
account does, with the tier 1 starter tanks, 100000 credits, 30 garage slots
and nothing else researched; credits and experience are earned in battle, and
vehicles, modules, ammunition and consumables are researched and bought in the
garage at this client's own prices. Gold is spent but not earned, so premium
vehicles and gold ammunition are paid for out of the gold the launcher grants.

Taking a complex optional device off a vehicle follows the client's own rule:
its descriptor says whether the device survives being removed, and one that
does not is destroyed unless the player pays the game's own removal price --
10 gold in a career, nothing in a fully unlocked save.

Ammunition and consumables are stock now, not scenery. A battle spends the
rounds it fired and one of each consumable it used, the server reports both,
and reloading buys whatever the depot is short of at this client's prices. An
account that cannot pay for a full load does not get one.

A battle leaves the vehicle as damaged as it ended: the client's own
inventory carries the outstanding repair cost beside the remaining health, so
the garage shows the tank destroyed or damaged and the maintenance panel
offers the repair. The bill comes out of the client's own repair formula --
one health point costs what that vehicle charges per point -- and it has to be
paid before the tank can fight again. A save keeps the damage across a
restart, because a restart is not a free repair.

Crew members are recruited from the same three schools the game offers, at
50%, 75% or 100% of their role: free, 20000 credits and 200 gold in a career,
and free in a fully unlocked save. A recruit goes to the barracks or straight
into a seat.

The barracks holds the crew members no vehicle is carrying. Selling a vehicle
can send its crew there instead of dismissing them, a seat can be unloaded and
filled again, and a crew member can move straight from one tank to another;
whoever leaves a seat needs a free berth, which is the same check the game's
own dialogs make before they offer the choice. A vehicle remembers the crew that
left it, so the game's own "return crew" button puts them back where they
were -- until the game is restarted, because the inventory ids a return works
by are rebuilt from the save rather than stored in it. A crew member can only
take a seat in the vehicle they were trained for, and retraining -- at the same three
schools, one crew member or a whole crew at a time -- is how they change
vehicle. The client works out the role level they keep, so the loss is the
game's own.

The launcher's Account tab shows the selected save's credits, gold and free
experience and lets a player set them. Gold is the one currency an offline
account can never earn -- there is no store to buy it from and no battle that
pays it -- so this is where a save gets it. A save has no balances until the
game has started it once, and the game must be closed while they are changed,
because the client owns the same file.

The Shop tab sells every vehicle this client prices in gold: 196 of them, and
145 are reward or event tanks the game's own shop never sold and that no tech
tree leads to. A purchase takes the gold out of the selected save and leaves
the vehicle waiting; the next time the game starts that save, the client builds
it into the garage, stock and with a crew, exactly as a shop purchase arrives.
A vehicle this client cannot build stays waiting and says why in the client
log, so a purchase is never silently lost.

Only the client can name a saved vehicle, so a save written before this
version says nothing about what it owns. The shop refuses to sell to such a
save until the game has started it once; otherwise it would charge gold for a
vehicle the save already has.

Vehicle data profiles are deliberately not part of a save: they change
the client catalogue for a whole room, so they belong to the installation.

The launcher's Tools tab can also edit vehicle data directly. A vehicle data
profile is a named set of Packed XML field changes (health, damage,
penetration, armour, speeds, reload and more) made in the launcher's editor;
it never changes `scripts.pkg`. In single player the selected profile is
activated only for that session and removed when the game closes. In a LAN
room the host's profile is pinned for the whole room: the room server shares
the modified package members with every joining launcher, which installs the
same temporary overlay before the game starts, so every client (host, hidden
simulation worker and joiners) runs identical modified vehicle data. A room
whose profile changed after it started must be restarted first.

## What is in the battle

- 15-versus-15 spawning, countdown, capture, elimination and timeout, then a
  clean next round.
- Same-era gunnery: shell flight time and gravity, dispersion, penetration by
  range, normalization, ricochet, overmatch, spaced armour, HE splash, ramming,
  module and crew damage, fires and repairs.
- Spotting with view range, camouflage, movement, firing, foliage, line of
  sight and last-known positions.
- Bots that use map geometry, terrain, water, firing lanes, team strength and
  shared contacts to route, take cover, pick targets and choose ammunition,
  including SPG arcs. Navigation and foliage data ship for all 41 supported
  standard-battle maps.
- Team text chat, minimap pings and fixed battle messages are relayed to
  human teammates, including the sender, independently from Bot responses.
  Text and pings remain available during the countdown and after the sender's
  tank is destroyed; a team with no living Bots can still communicate.
  Text uses the stock team
  channel, formatting and cooldown. Reload, cassette and SPG aim-area messages
  preserve the status supplied by the stock client. Common/all-team chat is
  not supported.
- Stock battle commands can direct nearby allied Bots: request help, name a
  target, ask a Bot to follow or stop, return to base, or ping a minimap cell.
  General requests prefer up to three mobile Bots within 300 metres. If none
  nearby can respond, up to two eligible Bots farther away answer instead.
  Selection is deterministic; a named ally command addresses only that Bot.
  Each assigned Bot replies through the stock team-message system. Movement
  orders last up to two minutes, while short
  tactical commands last 15 seconds. Once accepted, navigation orders override
  autonomous tactical choices; unavailable Bots or missing destinations produce
  no positive reply.
  Minimap requests choose passable ground inside the cell; following Bots
  leave room behind the player. Native menu, marker and sound presentation
  still needs acceptance on the supported Windows client.
- Automatically generated Bot lineups contain no self-propelled artillery.
  Player vehicles and manually assigned Bot lineups remain unrestricted;
  tank destroyers are not artillery and remain in the automatic pool.
- Bot competence is a spectrum, not a tier. Each Bot gets one rating that
  sets the crew level its vehicle is trained to, how long that gunner takes
  to react, how patiently it waits for the aiming circle, how far off centre
  it lays the gun and how badly it leads a moving target. The same rating is
  the chance it does the tactically right thing each time the situation
  comes up: reaching for cover, peeking out of it, angling its hull, picking
  the round that beats the armour in front of it, aiming at the part it can
  actually hurt, turning on whoever just hit it, breaking off when it should,
  avoiding a crossfire and going around a flank. A weak Bot is not a Bot that
  does everything slightly worse; it is one that does not think of some of
  it. The waiting room chooses how competence is spread over the whole roster
  - easy, relaxed, pub mix, hard or brutal - and the launcher's exact Bot
  lineup can still pin one slot to a named tier, with or without also pinning
  its vehicle.
- Live combat statistics, a damage log with assists, hit and critical-damage
  messages, target outlines, vehicle fires, wrecks, and a consumables panel
  that counts down each cooldown.
- A LAN match is one shared battle: lineups, countdown, orders, projectiles,
  health, critical damage, destructibles, capture and results stay
  synchronized through the Rust battle server, which the launcher uses by
  default, or through the room's hidden simulation worker.
- The results screen awards battle heroes, historical, special and
  commemorative medals from the client's own achievement thresholds, and both
  the vehicle and the account dossier keep counting them. Medals the client
  itself retired, cancelled before release, or that need data this
  reconstruction does not own are listed with their reason in
  `battle_achievements.py` rather than guessed.
- Battle payments follow the published structure: Credits are a base amount
  per vehicle tier that alone carries the 1.85 victory multiplier, a
  tier-independent amount per point of damage, double for detecting artillery,
  and one capture payment split between the vehicles that completed it; XP
  adds 50 percent on a win and returns five percent as Free XP. Damage XP
  uses an offline tier curve derived from the captured tables, and kill XP
  uses victim durability. These are balance approximations, not recovered
  retail formulas: percentile ratios do not identify XP coefficients, and
  durability does not uniquely determine tier.
- A premium vehicle's own XP bonus and crew-training rate come from the
  client's own `premiumVehicleXPFactor` and `crewXpFactor`. The XP bonus is
  banked and shown in the results breakdown, but it never enters the number
  the mastery badge ranks, which stays the bare battle XP.
- Mastery badges and Marks of Excellence use the real bar. Wargaming computes
  both from the live player population, so `tools/bake_mastery_thresholds_0922.py`
  captures the published retail tables into `mastery_catalog.py`: base XP for
  each mastery class, and average combined damage by percentile for the gun
  marks. A battle's own base XP decides the class the results screen shows,
  and the vehicle's own average combined damage decides its marks. That
  average is retail's: an exponential moving average over 100 battles that
  starts from zero on a fresh vehicle, so marks take most of a hundred good
  battles rather than one.

This is a reconstruction from the frozen clients and same-era mechanics, not
Wargaming's retail server. LAN play assumes trusted clients. Native rendering,
physics and frame pacing can only be judged in the Windows client.

## Build it yourself

### Standalone Rust server rewrite

`server-rust/` is the beginning of the standalone server rewrite. It runs
without Python, BigWorld or a hidden game process. The Python LAN room starts one for
each battle and keeps rooms, chat and rewards; the launcher uses it by default. It is
not complete yet: see the gaps named in `CLAUDE.md`. It uses development protocol 6 on
its own port, `28783`.

Implemented: a TCP room for up to 30 connections, balanced teams, host handoff,
a fixed 30 Hz simulation clock, coalesced 15 Hz snapshots, reliable projectile
launch/terminal events, BVH-accelerated triangle queries and constant-acceleration
point-projectile flight. Repeated request IDs cannot launch a second projectile.
Socket writes are isolated from the simulation; a stalled peer affects only
its own connection. Base-LOD terrain-height queries use the pinned client's
checkerboard triangles, float32 pixel conversion and point-hole lookup;
bounded, rotated BWWa water-cell queries are also available. Terrain holes and
missing terrain produce distinct outcomes. This prototype has no
accounts or gameplay rewards.

Continuous terrain collision now shares an immutable map owner with static
geometry. Straight and accelerated point traces visit intersected grid cells,
split at horizontal turning points and solve face contacts analytically.
Hole footprints remain open; clear-cell edges are closed collision surfaces.
This is the standalone collision model, not native BigWorld traversal parity.

Default-mode bare-module drive data can also be loaded from the pinned client:
mass, engine power, speed limits, traverse rate and terrain resistance are
resolved from an explicit installed-module selection. This is a partial vehicle
data contract; it does not establish equipment/crew effects, art availability
or native movement.

The next required work is native collision parity and water-alpha semantics,
runtime collision-mask decoding, complete vehicle descriptors and dynamics,
vehicle collision and armour, the existing
combat/spotting/Bot rules, then the client and launcher adapter. None of these
is replaced with a flat map, guessed vehicle parameters or client-owned damage.
Only then can the hidden worker be removed altogether. Battles of 15
against 15 on three maps showed two to three times the frame rate of the hidden
worker on one PC (2027-01-02, frame limit removed).

Build and check the Rust server with an installed Rust toolchain:

```powershell
cargo test --manifest-path server-rust/Cargo.toml --locked
cargo build --manifest-path server-rust/Cargo.toml --release --locked
```

To inspect real authored static geometry locally, first validate the pinned
client and export a map. The exporters also validate the supplied client.
The environment exporter uses the existing pinned Pillow tooling dependency:

```powershell
python -B tools/bake_collision_0922.py --client "$env:WOT_0922_CLIENT" --map 06_ensk --output server-rust/target/06_ensk.wotcoll
python -B tools/bake_environment_0922.py --client "$env:WOT_0922_CLIENT" --map 06_ensk --output server-rust/target/06_ensk.environment.json
server-rust/target/release/wot-offline-server.exe --collision server-rust/target/06_ensk.wotcoll --environment server-rust/target/06_ensk.environment.json
```

Collision assets now use `WOTCOLL4`, which embeds the client build and map
identity. Re-export files made by the earlier formats. The server rejects a
collision/environment pair for different maps or builds. `--environment` may
be omitted for static-only queries; no environment capability is then advertised.

The generated collision file and its JSON inspection sidecar are local build
artifacts. They contain authored static BSP triangles with placement identities,
not terrain or a complete collision world. Each triangle carries the native
flags of its compiled model's material row. One BSP is shared by a building's
intact modules and their wrecks, so triangles outside the placed model's rows
are left out and counted. Vehicles ignore flags `0x50` (fog, stumps, debris);
shells and sight lines ignore `0x80` (vehicle-only walls). The rubble of a
destructible object is exported beside it and appears once the object breaks;
without `--destructibles` every object stays solid. Unresolved resources and invalid faces are counted in the sidecar;
render meshes never substitute for missing collision. The server reports
`gameplay_ready: false` and does not accept the existing protocol-5 mod.

Environment resources preserve signed 32-bit millimetre height samples, the
two-sample terrain borders and bounded water-cell transforms. The point-height
and point-hole kernels were inspected in the exact #1513 executable and audited
in a bounded x86 emulator. Height sampling alternates cell diagonals and uses
the client's scalar float32 arithmetic, including the PNG reader's int32-to-float
conversion followed by a float32 `0.001` multiply. Hole bits are row-major and
least-significant-bit first. Face normals describe the selected triangle; they
are not the stock smoothed-normal API. This does not yet implement native
vehicle ground support. `environment_query`
advertises `environment_query_v2` and reports `terrain_surface`, `terrain_hole`
or `missing_terrain`. Holes and missing chunks return `terrain: null` and
`water_depth: null`. A clear point in a chunk containing holes remains usable.
JSON numbers are parsed with exact float roundtripping so a coordinate does not
move across a float32 rounding boundary during transport. Water depth is
measured above the sampled terrain, so it does not establish depth above a
bridge or another supporting static surface. Native water alpha edges remain
unreviewed.

With environment resources loaded, `collision_query` advertises
`world_collision_query_v1` and returns `hit`, `clear` or `unknown_terrain`.
Hits identify `terrain` or `authored_static`; a missing chunk before a known
hit prevents claiming that hit. The older `raycast` remains a static-only
diagnostic. `launch_query` advertises `ballistic_query_v2` and uses the same
combined scene. Welcome and launch events publish `collision_scope`.
Missing terrain terminates only the affected projectile with `query_failed`
and `failure: missing_terrain`. A 65,536-visit query budget also fails locally;
neither missing data nor budget exhaustion means clear ground. Terrain faces
are generated on demand, without building another map-wide triangle mesh.
Collision holes use authored rectangular footprints with closed solid edges;
the separate native float32 point-hole lookup retains its reviewed semantics.

`shot_geometry` now ports the working Python adapter's gun transforms from
explicit descriptor mounts and the current stabilised model pose. Shot origin
uses the first turret mount; the separate barrel-water endpoint uses the active
mount and gun hit-tester maximum Z. `projectile::Launch::from_gun` freezes that
origin/direction with explicit selected speed, gravity and lifetime into the
existing flight owner. A 48-case Python reference corpus covers compound hull
rotation, turret rotation, gun pitch and both mount contracts. Regenerate it
with `python -B tools/audit_rust_shot_geometry.py
server-rust/tests/fixtures/shot-geometry-reference.json` and check it with
`cargo test --manifest-path server-rust/Cargo.toml --locked --test shot_geometry`.
This is a geometry-to-flight boundary; native aiming is connected separately.
The room builds a client shot from the native gun ray, as described next.

`tank_gun_v15` makes the room own ammunition, clip, reload, dispersion and range.
`tank_gun` takes the mounted shells (ammunition, speed, gravity, max distance
and `impact`: kind, caliber, hull and module damage, penetration and any HE blast)
and reload timing with a matching module selection, once per owner/generation;
it cannot refill a live generation. `tank_fire` carries the selected shell and a
trigger: gun origin, direction and displayed dispersion angle. The server
scatters it with the working `GunState` two-sigma cone, ends the flight at the
shell's travelled distance or 20 seconds, admits the projectile, then debits one
round. `tank_gun_setting` applies next-shell, current-shell and partial-clip
reload keys. A terminal query failure keeps debit/reload, and an identical
request replays its acknowledgement without another projectile. Snapshots and
gun replies include `gun_state`; its `revision` orders both, and `reload_cycle`
separates reloads. Launch and terminal records keep the admitted shell and
generation. Reload, shell-change and scatter cases match the working Python
source. Regenerate them with `python -B tools/audit_rust_gun_admission.py
server-rust/tests/fixtures/gun-admission-reference.json`; run
`cargo test --manifest-path server-rust/Cargo.toml --locked --test gun_admission`.

The client's `rust_gun.py` reads that definition from the live descriptor,
publishes server state through the stock ammunition and reload callbacks, and
presents launches and terminals with the stock muzzle effect and projectile
mover. The trigger opens only after the server acknowledged the gun; a refused
round releases the native wait locally. Ammunition uses the
`maxAmmo` split, because this detached selection has no garage layout.

Reload, laying and vision contain the client's own crew and device factors. By
default the controlled tank has the client's default full crew and no devices, and a
server crew has the level of its rating (90 for a regular one). `--loadout <file>` gives
the controlled tank another set:

```json
{"devices": ["mediumCaliberTankRammer", "improvedVentilation_class1"],
 "crew": [{"level": 100, "skills": ["brotherhood", "loader_intuition"]},
          {"level": 100, "skills": ["brotherhood"]},
          {"level": 100, "skills": ["brotherhood"]}],
 "consumables": ["lendLeaseOil", "removedRpmLimiter", "smallRepairkit"]}
```

`consumables` is optional; it is described with the consumables below.

`--garage` instead of `--loadout` takes the crew, devices, consumables and shells of the
saved garage vehicle which the profile names. Change them in the ordinary garage first. The
start stops in the lobby when that vehicle is missing, has an empty crew slot or mounts other
modules than the profile. Skills, devices and consumables without an effect here do not
stop it: the client log names them under `ignored`. The camouflage of the arena's season is
taken too, with its concealment.

`--garage-vehicle ussr:R04_T-34` instead of `--profile` and `--garage` also builds the
profile, for whatever modules that vehicle mounts. It needs `--runtime <observed globals
JSON>`, the exported `vehicles.json` and `physics.json` in `--exports` (by default
`server-rust/target`) and the built generator: `cargo build --manifest-path
server-rust/Cargo.toml --release --example selected_ms1_profile`. The client opens the
garage first and names the modules; the server starts when the profile is ready, about two
seconds later. A `--target` file keeps its place and orders, and its tank gets the same
modules. A refused vehicle leaves the client in the garage. The reason is in the client log;
a failed build also prints it in the console.

`crew` has one entry per crew slot of the vehicle, in client order; learned skills
are complete. Accepted devices are rammers, ventilation, aim drives, stabilisers,
coated optics, `stereoscope`, `camouflageNet`, toolboxes, reinforced suspensions,
wet ammunition racks, `carbonDioxide`, `filterCyclone` and spall liners. Accepted skills are `brotherhood`,
`camouflage`, `loader_intuition`, `loader_desperado`, `gunner_smoothTurret`,
`driver_smoothDriving`, `driver_virtuoso`, `commander_eagleEye`,
`radioman_finder`, `repair`, `commander_sixthSense`, `commander_expert`, `gunner_sniper`,
`gunner_rancorous`, `gunner_gunsmith`, `driver_rammingMaster`, `driver_tidyPerson`, `loader_pedant` and
`radioman_lastEffort`. Anything else, and a device the vehicle cannot mount, stops the start with an error. The stereoscope
and the net work after three seconds without movement. A trained driver lowers
rolling resistance, and `driver_virtuoso` raises the traverse until the driver is
knocked out. Grousers and `driver_badRoadsKing` are refused: they only change medium
and soft ground, which the map data never reports. A toolbox and the `repair` skill
shorten the repair of destroyed modules; each crewman's share of the skill counts
while he is conscious.

Mounted devices also change the body of the own tank. `take_tank` may carry
`build`: the complete `mass_kg` and the `health` factors of reinforced modules. The
server then starts a machine with that mass, its inertia and its springs, so a
loaded tank accelerates more slowly and rams harder. A profile made before this
change has no `compression` entry and refuses another mass; export it again. The
client checks the load limit when it mounts each device, so name a reinforced
suspension first on a tank which is near its limit.

A gun with a burst fires all its rounds on one trigger. `burst` in the definition
is the descriptor's round count and interval. Each round debits, scatters and
flies on its own; the reload follows the last. While `gun_state.burst` is set, the
client adds its present gun ray to `tank_aim`, and later rounds leave along it. A
launch names its place as `burst_index` of `burst_count`.

`--battle <file>` starts a battle of up to 30 vehicles (`battle_roster_v1`) instead of
`--tank-profile`. The manifest names each vehicle's exported profile and armour; paths are
relative to it. `player` marks a seat, `parked` a vehicle without a crew, and `rating` from
0 to 1 tells how good its crew is (0.34, a regular one, by default). Without `pose` a
vehicle takes the next place of its team's line-up in the navigation graph, and without
`orders` its team gives it a lane:

```json
{"format": "wot-development-battle-v1", "vehicles": [
  {"profile": "bt7-profile.json", "target": "bt7-target.json", "team": 1, "player": true},
  {"profile": "bt7-profile.json", "target": "bt7-target.json", "team": 2, "name": "B0"}]}
```

A team shares its sightings, divides the lanes and concentrates its fire. The battle starts
once the client has sent the guns of all crews, and ends by capture, by the loss of a whole
side or after `--battle-seconds` (900).

`--target <file>` adds one physical, damageable enemy to `--tank-profile`. Its
file joins a placement with the authored collision triangles and armour table of
one vehicle; both outputs stay under the ignored `server-rust/target/`:

```powershell
python -B tools/bake_vehicle_armor_0922.py --client "$env:WOT_0922_CLIENT" --vehicle ussr:R11_MS-1 --chassis T-18Bis --turret T-18_mod --gun _37mm_Gochkins --engine GAZ-M1 --fuel-tank Small --radio _71-TK-1 --output server-rust/target/ms1-armor.json
cargo run --manifest-path server-rust/Cargo.toml --release --example development_target -- server-rust/target/selected-ms1-lan-profile.json server-rust/target/ms1-armor.json server-rust/target/38_mannerheim_line.wotcoll server-rust/target/environment/38_mannerheim_line.json server-rust/target/ms1-target.json
```

`armor` ports the working `combat_rules.py` laws: penetration and damage rolls,
distance falloff, normalisation, ricochet, spaced and single-hit layers, HE
burst and splash. Regenerate its reference with `python -B
tools/audit_rust_armor.py server-rust/tests/fixtures/armor-reference.json` and
run `cargo test --manifest-path server-rust/Cargo.toml --locked --test armor
--test target`. A shell stopped by the vehicle ends with outcome `vehicle` and an
`impact` record; a ricochet keeps its projectile ID and continues once after a
`projectile_ricochet` event. Every `take_tank` restores the target. The client's
`rust_target.py` shows it as a stock enemy Vehicle and feeds hits, health and
the kill through the stock callbacks.

The target runs its own instance of the `--tank-profile` machine, so both must
select the same vehicle. `hull_contact` ports the working `tank_collision.py`
response: yaw-aware chassis boxes separate by inverse mass and lose their
closing speed after every physical step. A parked target blocks and can be
pushed; so does its wreck. Snapshots carry its current pose, track speed and
engine state. As in that source, contact adds no friction, torque or lift.

`scenery_contact` stops a hull at buildings, rocks and terrain cliffs. It keeps
the footprint, probe heights and drivable gradients of `world_collision.py`,
with closer lanes, and answers like `hull_contact` against an immovable body:
the tank loses its speed into the obstacle and slides along it. The profile's
`geometry` supplies the hull boxes; regenerate profiles written without it.
The optional map trial drives a tank at real objects:

```powershell
$env:WOT_0922_EXPORT_ROOT = (Resolve-Path server-rust/target).Path
cargo test --manifest-path server-rust/Cargo.toml --release --test scenery_map -- --ignored --nocapture
```

`ram` adds the damage of that contact. It ports `ram_damage` and the
contact-armour probe: closing speed along the first-impact face, the structural
plate behind the contact point, and the working server's 25% scale. One contact
hurts once, until the hulls part; without a plate at the contact there is no
damage. Buildings and rocks do not hurt a tank. Crew skills, spall liners and
equipment are absent, and a ram breaks no module. Regenerate the references
with `python -B tools/audit_rust_hull_contact.py
server-rust/tests/fixtures/hull-contact-reference.json` and `python -B
tools/audit_rust_ram.py server-rust/tests/fixtures/ram-reference.json`.

`--destructibles <file>` lets tanks and shells break fences, props, poles,
building modules and trees (`destructibles_v1`). The export joins the reviewed
map catalog with stock health and the collision instances:

```powershell
python -B tools/bake_destructible_scene_0922.py --client "$env:WOT_0922_CLIENT" --map 38_mannerheim_line --output server-rust/target/38_mannerheim_line.destructibles.json
```

`destructibles` checks the hull before every physical step. An object breaks when
the stock kinetic gate exceeds its health; everything but a pole also yields when
the tank's descriptor speed limit in the held direction would do it, as in the
working `destructibles_sensor.py`. The profile's `limits` supply those speeds;
older profiles must be regenerated. A broken object never slows the tank and
leaves only rubble that is solid in the client. Trees fall when the hull comes
within 0.5 m of their origin; bushes are ignored. A shell breaks the first intact
box on its path. AP, APCR and APHE pass an object of up to 19 health for 25 mm of
penetration; every other shell or object ends the flight. Shells fly through
trees, standing or felled, as native rays do. `destructibles_broken` events carry each item once, in
order, to every client; a late client receives the whole list. `take_tank`
restores the map. The client's `rust_scenery.py` replays the events through the
working native controller adapter. Regenerate the reference with Python 2.7:
`python tools/audit_rust_destructibles.py --client "$env:WOT_0922_CLIENT"
server-rust/tests/fixtures/destructible-reference.json`. Version 2 exports add
each tree's axes and fall parameters; rebuild older files.

`spotting` decides whether the player sees the target and the target's crew sees
the player. It ports the working `spotting.py` and `foliage.py`: both sides look
twice a second, always see within 50 m and never beyond 445 m, need a clear line
between, and remember for ten seconds. Movement, a shot and leaves on the line
change the distance. `--foliage foliage/<map>.json` supplies the leaves:

- bushes hide what is behind them, 15% each and 60% at most;
- a standing tree hides nothing; its crown does once the tree is felled;
- leaves within 15 m of the observer are transparent, and within 15 m of a
  vehicle that has just fired they stop hiding it.

`tank_gun` carries `spotting`: the vision range and camouflage of the live
descriptor with the default crew. A target requires it. Snapshots mark the target
`spotted`; the client hides an unseen target with its marker and muzzle flash, but
draws its tracers. Its wreck is always drawn. The crew fires only at a spotted
player. A falling crown follows the stock `_DestructiblesAnimator` and the native
lean limit. Regenerate the reference with Python 2.7:
`python tools/audit_rust_spotting.py --client "$env:WOT_0922_CLIENT"
server-rust/tests/fixtures/spotting-reference.json`.

An `orders` object in the target file gives it a crew: X/Z `route` waypoints
driven in a loop and `halt_seconds` at each. `development_target` writes a short
patrol after checking that its legs are dry, level and clear; delete `orders`
for a parked target. The crew drives with ordinary movement signals and fires
the same `gun` owner as the player, so `tank_gun` also carries `gunnery`: the
live descriptor's traverse, pitch limits and dispersion factors. A crewed target
rejects a gun without it. `gunnery` ports the working Bot gunner (ballistic
lead, slew, dispersion clock and the reaction and error of a crew's rating).
`opponent` holds fire (artillery aside) without a clear line to the player's hull or when the gun
limits cannot reach it. Regenerate its reference with
`python -B tools/audit_rust_gunnery.py
server-rust/tests/fixtures/gunnery-reference.json`.

`"orders": {"team": 1, "lane": "east_ridge"}` replaces the patrol by tactics:
the crew follows that lane of `--navigation navgraphs/<map>.json`, closes on a
player it can hit, holds at its engagement range and withdraws after hits or at
low health. `navigation`, `driver` and `tactics` port the working Bot path
search, local driver and planner decisions for one vehicle and one enemy;
`tank_gun` then also carries `crew_profile`, the planner's traits of the live
descriptor. Cover is not joined. A self-propelled
gun takes a position near its own base instead and shells any spotted player,
over obstacles when one of its two arcs clears them.
Regenerate the reference with `python -B tools/audit_rust_tactics.py
server-rust/tests/fixtures/tactics-reference.json`.

`--navigation` also brings the capture circles of the map (`base_capture_v1`).
`capture` ports the working server's law: 50 m, one point a second for each
invader and at most three, 100 points to win. Leaving, dying or taking damage
loses the points of that vehicle alone; an owner in its own circle stops nothing.
The player's tank fights for team 1, or for the side which the target's lane
leaves free. A crew with a lane captures a base which nobody known defends and
returns to its own while it is invaded. A capture ends the battle: both tanks
stop, no gun fires, and the client shows the result for five seconds before it
returns to the garage.
Regenerate the reference with `python -B tools/audit_rust_capture.py
server-rust/tests/fixtures/capture-reference.json`.

The controlled tank uses the target's armour table and full health for incoming
rounds, reported as `condition` in its snapshot. At zero health its engine, gun
and input stop with `tank_destroyed`; the client enters stock postmortem. A new
`take_tank` restores both vehicles.

`critical` adds modules, crew and fire to both tanks. It ports the working
`critical_damage.py`: a shell that gets through reaches what lies within ten
calibres of the first plate, an HE burst what lies in its cone. The armour export
carries the needed data, so older files must be regenerated.

- A broken engine or track stops the tank; a damaged engine or a lost driver
  slows it. Gun, turret ring, optics, ammunition rack and crew losses act on
  reload, traverse, aiming, dispersion and view range.
- Devices repair themselves to a damaged state. Crew members need a first aid kit.
- Fire takes health every second until it dies out. A destroyed ammunition rack
  destroys the tank and throws its turret, which lands as an obstacle.
- A tank whose turret ring is under water cannot fire and drowns after ten
  seconds. Landings faster than 10 m/s hurt.

Each `impact` lists its `critical` changes, `vehicle_critical` events carry fire
damage and repairs, and snapshots carry the state of both tanks. The client's
`rust_critical.py` shows them through the stock damage panel, voices and effects.

`stun` stuns the crew hit by a high-explosive artillery shell, or by its splash. The
client's shell and `items/stun` data give duration and losses; a first aid kit ends
it. Regenerate the reference with `python -B tools/audit_rust_stun.py
server-rust/tests/fixtures/stun-reference.json`.

`equipment` adds repair kits, first aid kits and fire extinguishers with the
working `equipment_mechanics.py` laws. `tank_gun` mounts them from the client's
own descriptors: a small repair kit, a small first aid kit and a hand
extinguisher for the player, the two large kits and an automatic extinguisher for
the target crew. `tank_equipment` uses one, on one chosen device or crewman where
the kit treats only one. The snapshot's `condition.equipment` carries remaining
uses (`null` is unlimited), the cooldown and whether it is on. `rust_equipment.py` fills
the stock slots and forwards the stock keys. A tank without `--target` has no consumables.

`consumables` in the `--loadout` file names up to three others for the own tank. An empty
list mounts none. The client refuses what does not fit the vehicle or its other
consumables: `lendLeaseOil` and `removedRpmLimiter` fit Soviet tanks, for example. Fuel raises the engine power, and that of some
nations the turret speed, for the whole battle. The RPM limiter is switched by its key: it
adds power while it is on and takes 1.5 engine health each second. Using another
consumable switches it off, as in the stock client. It stays on when the engine breaks.
Food (`ration` on a Soviet tank) adds ten levels to every crewman for the whole battle.

Each mounted consumable carries `power`, its engine power factor, and `engine_wear` in
health per second. For the limiter `tank_equipment` carries the wanted state as `active`;
for the others `active` is null. A request for the present state is refused with
`equipment_not_needed`, and one for fuel or food with `equipment_automatic_only`.
`level_increase` in `tank_gun` is what ventilation, brotherhood and food add to the own crew.

Regenerate the module, fire and consumable reference with `python -B tools/audit_rust_critical.py
server-rust/tests/fixtures/critical-reference.json`.

To export all supported maps and run the optional local resource audit:

```powershell
python -B tools/bake_environment_0922.py --client "$env:WOT_0922_CLIENT" --all --output server-rust/target/environment
python -m pip install --target server-rust/target/native-audit-deps -r tools/requirements-native-terrain-audit.txt
$env:PYTHONPATH = (Resolve-Path server-rust/target/native-audit-deps).Path
python -B tools/audit_native_terrain_0922.py --client "$env:WOT_0922_CLIENT" --environments server-rust/target/environment --output server-rust/target/environment/references.json
$env:WOT_0922_ENVIRONMENT_CORPUS = (Resolve-Path server-rust/target/environment).Path
cargo test --manifest-path server-rust/Cargo.toml --test environment_corpus -- --ignored --nocapture
```

The audit executes only the reviewed native point kernels and their small
getters, in read-only emulated code with a private scratch heap/stack and an
instruction budget. It never launches the game. It compares Rust sampling with
these independent kernel results across cell diagonals, terrain seams, hole
bits and water cells. This proves the isolated kernel contract, not full native
collision, suspension, driving feel or Windows frame pacing. Generated resources
and reference files remain local; normal CI uses synthetic contract and TCP
fixtures. Inspect one
export without starting a network listener with
`wot-offline-server.exe --inspect-environment <environment JSON>`.

To load the vehicle drive catalogue, export it once and add
`--vehicles server-rust/target/vehicles.json` to the server command:

```powershell
python -B tools/bake_vehicles_0922.py --client "$env:WOT_0922_CLIENT" --output server-rust/target/vehicles.json
```

The optional capability `bare_vehicle_query_v1` accepts `vehicle_query` with
`request_id` and an explicit `selection`: `vehicle`, `chassis`, `engine`,
`fuel_tank`, `radio` and `turrets` (one `{turret, gun}` pair per slot). Names
must belong to that vehicle and gun names to the selected turret. No stock
module is substituted for an invalid selection. Replies contain `bare_drive`
with scope `default_mode_bare_modules` and SI units. A zero-mass casemate turret
is legal. Equipment, crew, siege mode and detailed engine overrides are outside
this query; it neither spawns a tank nor changes the room's readiness.

The catalogue now uses `wot-bare-drive-prototype-v2`; re-export older files.
`client_physics_query_v1` accepts `client_physics_query` with the same explicit
selection and returns scope `client_detailed_projection`: the selected engine's
`smpl_engine_power` in its original model units and a map of material names to
`ground_rolling_friction`. These are separate from bare engine watts and the
three-element terrain-resistance vector. Missing projection data fails that
query explicitly. The projection follows the client reader's `medium` ground
entry preference, preserves source material names and supplies no invented
friction or engine defaults. Material-to-world collision mapping, full server
physics configuration and suspension remain unimplemented.

The optional local mass-composition audit uses CPython 2.7 to execute only
`VehicleDescriptor.__computeWeight` from the pinned package, with bare module
objects and no equipment. It does not import game modules or start the game:

```powershell
# Use an installed CPython 2.7 interpreter for the bytecode audit.
& $env:WOT_0922_PYTHON27 -E -B tools/audit_vehicle_mass_0922.py --client "$env:WOT_0922_CLIENT" --catalogue server-rust/target/vehicles.json --output server-rust/target/vehicle-mass-references.json
$env:WOT_0922_VEHICLE_CORPUS = (Resolve-Path server-rust/target).Path
cargo test --manifest-path server-rust/Cargo.toml --test vehicle_corpus -- --ignored --nocapture
```

This compares every available definition and every module option against the
original mass composer, varying one slot at a time. It does not independently
validate resource parsing or the native DataSection float boundary. Generated
vehicle data and audit references remain local build artifacts.

Pinned chassis scalar helpers are available with an additional `--physics`
resource. First validate the client, then use CPython 2.7 to export the reviewed
constants and original helper results:

```powershell
python -B tools/inspect_client.py "$env:WOT_0922_CLIENT"
& $env:WOT_0922_PYTHON27 -E -B tools/bake_physics_0922.py --client "$env:WOT_0922_CLIENT" --output server-rust/target/physics.json --references server-rust/target/physics-references.json
$env:WOT_0922_PHYSICS_CORPUS = (Resolve-Path server-rust/target).Path
cargo test --manifest-path server-rust/Cargo.toml --test physics_corpus -- --ignored --nocapture
```

Add `--physics server-rust/target/physics.json` alongside `--vehicles` to expose
`chassis_geometry_query_v1`. Its `chassis_geometry_query` command takes
`request_id`, an explicit module `selection`, and `geometry` containing
`chassis_bounds` (minimum/maximum XYZ), `hull_min_y` and `hull_position_y`.
The server uses the selected vehicle's bare mass and the query's dimensions
to compute clearance, static compression, spring length, track length and
hard-contact ratio. Replies explicitly mark `geometry_source: query_input`
and scope `native_scalar_helpers`. Invalid geometry fails only that request.

This is a diagnostic data contract using explicit query dimensions. The query
does not create an authoritative vehicle,
sample ground contacts, integrate suspension forces or implement hull aiming.
The original default physics dictionary is preserved in the local resource for
future configuration assembly; it is not yet applied as a complete solver
configuration. Python is used only for extraction/audits, never by Rust at runtime.

Server-owned chassis dimensions can instead be loaded from authored collision
BSP resources:

```powershell
python -B tools/bake_vehicle_geometry_0922.py --client "$env:WOT_0922_CLIENT" --output server-rust/target/vehicle-geometry.json
cargo test --manifest-path server-rust/Cargo.toml --test vehicle_geometry_corpus -- --ignored --nocapture
```

The optional corpus uses the existing `WOT_0922_VEHICLE_CORPUS` directory with
the vehicle, physics and mass-reference exports. Add
`--vehicle-geometry server-rust/target/vehicle-geometry.json` alongside
`--vehicles` and `--physics` to advertise `vehicle_chassis_query_v1`.
`vehicle_chassis_query` takes only `request_id` and module `selection`;
the server resolves hull/chassis bounds and the chassis's hull-position offset,
then computes its scalar layout. Replies mark
`geometry_source: authored_bsp_bounds` and include source model paths and face
counts. Extra client-supplied dimensions are rejected.

The exporter computes bounds from authored BSP faces, rejects missing collision,
placeholder models, unsupported transforms and conflicting package duplicates,
and preserves unavailable components explicitly. Visual visibility boxes do not
substitute for collision resources. This still does not prove the native
loader's exact bounding-box contract, full vehicle art availability, a finite
moving-hull collider, ground contacts or motion.

With environment, vehicle, physics and vehicle-geometry resources loaded,
`chassis_probe_query_v1` adds `chassis_probe_query` with `request_id`, module
`selection` and `pose` (`position` XYZ plus `yaw`, `pitch`, `roll` in radians).
The server samples five pairs of model-space segments, using the reviewed
track-length pattern and lateral offset, the computed clearance and spring
length, and the supplied orientation. Each segment reports its own `hit`,
`clear`, `unknown_terrain` or `query_failed`. Hits retain terrain/static source
identity and `length_fraction` along the segment. A hole can leave one side
clear while the other side hits terrain; missing data remains unknown.

The report scope is `five_pair_collision_candidates`. These are geometric
candidates from a regular model-space footprint, not a grounded-state verdict,
the native COM-relative float32 spring layout, hull-aiming support, a contact
patch, spring forces, contact memory or vehicle movement. The query does not
create a tank or update an authoritative pose.

The Rust `spring` module implements isolated native float32 arithmetic for
carrying load, per-wheel load shares/mass, projected compression, static
compression and implicit spring-row coefficients. These preserve the original
nonlinear threshold, operation order and small-load cancellation. Mode mass
inputs are in tonnes after the original Python conversion; wheel mass uses
the separately composed chassis mass. Projected compression requires already
transformed points and an axis in the native physics frame. These are library
kernels, with no LAN capability or conversion from probe fractions. Vehicle
settings assembly, native transforms, contact construction, body integration
and applied suspension forces remain unresolved.

With `pefile` and `unicorn` available to the audit interpreter, generate local
references without launching the game, then compare exact float32 bits:

```powershell
python -B tools/audit_native_suspension_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/spring-references.json
$env:WOT_0922_SPRING_CORPUS = (Resolve-Path server-rust/target/spring-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --test spring_corpus -- --ignored
cargo test --manifest-path server-rust/Cargo.toml --release --test spring_corpus -- --ignored
```

The Rust `solver` module adds one bounded or unbounded prepared-row impulse
update for two distinct bodies. It preserves native float32 reduction order,
accumulated impulse limits and signed-zero clamp behavior. Rows update both
linear and angular solver-space corrections; later rows see these accumulators.
Invalid rows leave their bodies and cached impulse unchanged. This single-row
API leaves phase scheduling and integration to separate modules and adds no
gameplay capability. Reviewed row preparation and callback-free passes are
described below.

Audit these row kernels without launching the game:

```powershell
python -B tools/audit_native_solver_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/solver-references.json
$env:WOT_0922_SOLVER_CORPUS = (Resolve-Path server-rust/target/solver-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --test solver_corpus -- --include-ignored
cargo test --manifest-path server-rust/Cargo.toml --release --test solver_corpus -- --include-ignored
```

`solver::prepare` constructs reviewed type-0/type-1 rows from explicit native
mass/inertia properties, registered free-motion terms, anchors and axes. It
seeds the supplied cached impulse once into registered accumulators, with
transactional failure. The caller owns registration/reset and contact selection;
type-2 split-position rows and full mode/resource composition are outside this API.
RCPPS uses the host x86_64 SSE instruction, with an explicit error on unsupported
architectures rather than a division fallback.

Unicorn rounds its emulated RCPPS like ordinary division. The preparation audit
therefore replaces that one instruction with host samples; other instructions
execute from the original image. Its corpus must be generated on the test host:

```powershell
cargo build --manifest-path server-rust/Cargo.toml --example reciprocal_audit
python -B tools/audit_native_row_prepare_0922.py --client $env:WOT_0922_CLIENT --reciprocal-helper server-rust/target/debug/examples/reciprocal_audit.exe --output server-rust/target/row-prepare-references.json
$env:WOT_0922_ROW_PREPARE_CORPUS = (Resolve-Path server-rust/target/row-prepare-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --test row_prepare_corpus -- --ignored
cargo test --manifest-path server-rust/Cargo.toml --release --test row_prepare_corpus -- --ignored
```

`body::StepBodies` owns each step's registration IDs and correction buffers.
The first registration composes native `velocity/dt + force*inverse_mass`
terms; duplicate IDs retain that snapshot and existing corrections. Angular
registration takes an explicit transformed torque response; alternatively,
`orientation::FrameState::body_input` computes it with the reviewed math profile.

`motion_terms` applies forces and solver acceleration corrections with the
native float32 `dt` order, separately computes the split-correction terms used
to drive pose, and returns a translation candidate. It enforces the reviewed
native extreme-motion guards with local errors. It does not rotate orientation,
recompute inertia, clear native force buffers or commit an authoritative pose.
The reviewed solver-dt selection is available through `PassSettings` below;
complete world phase policy remains external.

Audit the arithmetic around the supplied torque-transform boundary:

```powershell
python -B tools/audit_native_body_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/body-references.json
$env:WOT_0922_BODY_CORPUS = (Resolve-Path server-rust/target/body-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --test body_corpus -- --include-ignored
cargo test --manifest-path server-rust/Cargo.toml --release --test body_corpus -- --include-ignored
```

`orientation::FrameState` now produces a rotation/translation candidate and
world inverse inertia from an explicitly supplied basis and local tensor.
`StepBodies::frame_candidate` couples this to the pose-driving motion terms.
The reviewed profile reproduces SSE transform/normalization and PC53 x87
quaternion construction without a DLL dependency in the Rust runtime. Native
periodic orthonormalization resets its counter to 200, then decrements it;
normalization therefore repeats after 201 accepted calls.

The optional oracle loads only the installed x86 system `d3dx9_43.dll`
9.29.952.3111 in an owned math helper. Its observed CPU dispatch and FPU state
define the tested profile; this does not prove which module/profile the stock
game loads. Build the helper from an **x86 MSVC Developer Prompt**, at repository
root (the target directory must exist):

```cmd
cl /nologo /O2 /MT /W4 /WX /Fe:server-rust\target\d3dx_probe.exe /Fo:server-rust\target\d3dx_probe.obj tools\audit_d3dx_math_0922.c /link /MACHINE:X86 kernel32.lib
```

Capture and compare the profile on the same host, using Python with `pefile`
and, for the frame audit, `unicorn` installed:

```powershell
python -B tools/audit_d3dx_math_0922.py --helper server-rust/target/d3dx_probe.exe --output server-rust/target/d3dx-references.json
python -B tools/audit_native_frame_0922.py --client $env:WOT_0922_CLIENT --helper server-rust/target/d3dx_probe.exe --output server-rust/target/frame-references.json
$env:WOT_0922_D3DX_CORPUS = (Resolve-Path server-rust/target/d3dx-references.json).Path
$env:WOT_0922_FRAME_CORPUS = (Resolve-Path server-rust/target/frame-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --test orientation_corpus --test frame_corpus -- --ignored
cargo test --manifest-path server-rust/Cargo.toml --release --test orientation_corpus --test frame_corpus -- --ignored
```

The Engine, core and wheel mass/tensor audits use the same helper:

```powershell
python -B tools/audit_native_engine_reset_0922.py --client $env:WOT_0922_CLIENT --helper server-rust/target/d3dx_probe.exe --output server-rust/target/engine-reset-references.json
$env:WOT_0922_ENGINE_RESET_CORPUS = (Resolve-Path server-rust/target/engine-reset-references.json).Path
python -B tools/audit_native_core_mass_0922.py --client $env:WOT_0922_CLIENT --helper server-rust/target/d3dx_probe.exe --output server-rust/target/core-mass-references.json
$env:WOT_0922_CORE_MASS_CORPUS = (Resolve-Path server-rust/target/core-mass-references.json).Path
python -B tools/audit_native_wheel_mass_0922.py --client $env:WOT_0922_CLIENT --helper server-rust/target/d3dx_probe.exe --output server-rust/target/wheel-mass-references.json
$env:WOT_0922_WHEEL_MASS_CORPUS = (Resolve-Path server-rust/target/wheel-mass-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --locked --test engine_reset_corpus --test core_mass_corpus --test wheel_mass_corpus -- --ignored
```

The 2,051 primitive and 518 frame cases compare exact float32 bits. Hardware
approximation references remain local. Non-x86_64 normalization/trigonometry
and unsupported x87 control states fail explicitly. Complete force-buffer
lifecycle across world phases, vehicle inertia-resource production and world
phase ownership remain external. Frame candidates are not LAN vehicle gameplay;
`gameplay_ready` remains false.

`body::lifecycle::RigidBody` composes an accepted motion/frame step and owns
the reviewed three-slot history. Successful steps clear only split corrections;
external forces, torque and main corrections persist until the caller invokes
`clear_forces_and_main`. That clear leaves split corrections intact. History
records the old basis, center and physical velocities. A rewind clamps to
three slots and restores only those fields, retaining forces, selected dt and
the normalization counter. Errors leave the complete Rust body unchanged.

This is a body transition library, not a native world phase scheduler. Its
896 local transitions across 64 native sequences match exact bits, including
history disabled, ring wrap, zero/oversized rewind requests, split consumption
and the separate force clear. Audit it with the same optional x86 helper:

```powershell
python -B tools/audit_native_lifecycle_0922.py --client $env:WOT_0922_CLIENT --helper server-rust/target/d3dx_probe.exe --output server-rust/target/lifecycle-references.json
$env:WOT_0922_LIFECYCLE_CORPUS = (Resolve-Path server-rust/target/lifecycle-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --test lifecycle_corpus -- --ignored
cargo test --manifest-path server-rust/Cargo.toml --release --test lifecycle_corpus -- --ignored
```

`simulation::advance` now connects fresh body registration, constraint
preparation and warm-start seeding, all seven solver buckets, optional reviewed
track callbacks, and accepted rigid-body motion in one transaction. It takes
explicit forces, contact constraints and per-body timesteps; contact production,
force clearing and cross-frame contact identity remain caller-owned. A late
failure preserves every body's pose/history and callback state. This is a
generic rigid-body step, not the full Vehicle/TrackChassis driver or LAN tank
integration. The typed frame owner described below supplies track alignment and
dispatch for separately produced additional helper phases.

Run a complete generic-body scene (drive, coast, brake, hold, contact removal)
and print its successive poses as JSON lines:

```powershell
cargo run --manifest-path server-rust/Cargo.toml --locked --example rigid_body_scene
cargo test --manifest-path server-rust/Cargo.toml --locked --test simulation
```

The typed step and frame owner additionally support track alignment after core
integration, fresh contact production for each substep, and separately produced
additional-helper phases. `chassis` supplies wheel-ray/contact-point projection
and ordinary contact rows; `suspension` supplies current-frame implicit spring
constraints. Independent linear/angular constraints in `solver::mixed` support
motor coupling that cannot be represented by a point anchor. Full drivetrain,
locking/braking and detailed vehicle assembly are still being connected.

`machine::State::advance` assembles map contacts, ten current-pose spring rows,
sliding wheel joints, angular axle restraints, separate load-report groups, track callbacks,
substeps and accepted caches atomically. `Dynamics` must supply remaining drive
effects and selected control settings. `SelectedMaterials<Q>` now supplies the
concrete shared-ground/material owner from explicit resources and a point-query
provider; neither interface has an empty/default production implementation.
This module is not wired into room input or snapshots yet.
`motor` supplies native torque/loss curves, speed-limit descriptors, speed/history
reset and post-integration compensation. An external phase owner can publish
motor motion without integrating it twice. Native motor audits cover 256 curve,
torque and limiter cases plus 128 accepted body steps on the audit host.

`motor_limits` adds native Tank gear/direction-dependent speed-limit selection
and overspeed torque. All 768 original call-order/argument cases match in
debug/release. `motor_phase::State` composes refresh before control planning,
torque and limit rows afterward, separate soft/hard caches, and post-integration
compensation/buffer cleanup. The synthetic machine uses it before chassis rows
and after accepted motion; it never advances the motor twice. Failures roll
back pending motor state with the whole frame. Additional preparation skips
limit rows; genuine parent preparation, additional-body/helper eligibility and
effective selected resources remain explicit integration requirements.

`wheel_joint::SlidingJoint` reproduces the two unbounded ordinary transverse rows
and the unilateral suspension-travel stop at `0xf71360`. All 192 captured native
descriptor sets match by exact bits in debug/release, including both closed
travel boundaries. `axle_rows` adds both angular restraints at
`0xf877d4..0xf87994`, retaining native float32 dot products and the FPATAN
input/narrowing boundary. All 256 captured descriptor pairs match in debug and
release. Selected settings and remaining drive/lock effects stay explicit.

`transmission::Plan` now produces the native motor/wheel links at `0xf8de60`.
The machine appends them after chassis rows, in axle/side order, retains each
wheel's own cache, and applies the selected both-contacts admission rule.
All 256 captured native descriptor/admission cases match in debug/release.
The ordinary unbounded storage flag is preserved even though the native
descriptor carries torque-limit fields; no synthetic bounded clamp is added.
An integration test advances 20 synthetic machine frames through actual map
contacts, springs, wheel joints and motor links, confirming core displacement
and cache publication. This is not a stock-vehicle driving acceptance: motor
selected settings and remaining native parent/helper work still require their
genuine producers before room input/snapshots can call this path.

`drive_control` implements the full Tank side planner at `0xf8f6e0`, including
the direction-reversal predicate at `0xf91270`, idle/throttle selection,
counter-rotation, moving turns and asymmetric brake reset. Its 1,024 native
plans match by exact bits in debug/release; only the selected ground-record
lookup is supplied at the audit boundary. `Controller::set_signals` preserves
changed-input motor speed/history resets without restarting on every held-key
poll. `State::advance_motor` publishes control and motor/body changes atomically.
The machine creates native bounded wheel brake rows before its drive/axle rows;
128 original descriptors/admission cases match in debug/release.

Initial grip bounds now use warm contact caches before the first solver sweep,
as `0xf899f0` does. The intermediate callback then replaces them from current
normal impulses. Omitting that first publication allowed unlimited initial
tangent impulses and destabilized the synthetic pivot exercise. The composed
regression covers 20 frames each of forward, reverse, left pivot, right pivot
and neutral on an explicit skid-steering fixture. It also requires finite
tangent bounds before solving; stock vehicle handling is not established by
this synthetic layout.

`slip::Parameters` computes `0xf88e90`'s current contact velocity,
`0xf967a0`'s directional ellipse, lateral blending, gated boost and selected
material multipliers. The machine derives scales from current wheel state on
every substep instead of accepting final scale numbers. All 384 native scale
cases match in debug/release, and the composed movement test runs both fixed
and velocity-dependent profiles. Providers must still supply genuine selected
mode fields and live boost/control flags; no default material mapping or
remaining wheel torque effect is inferred.

`wheel_resistance` now implements the `0xf899f0` resistance tail: zero-brake
admission, direction-dependent contact slope, warm-load scaling, physical
axle torque and replacement bounds for an existing lock row. All 384 bounded
native cases match in debug/release, including both cache-handle forms.
The machine consumes mandatory explicit settings from its shared material owner before
wheel joints; replaced contacts discard old normal loads. Complete parent/helper
ownership and effective resource/global settings remain required.
To reproduce the isolated audit without launching the game:

```bash
python3 tools/audit_native_wheel_resistance_0922.py \
  --client "$WOT_0922_CLIENT" --output server-rust/target/wheel-resistance-references.json
WOT_0922_WHEEL_RESISTANCE_CORPUS="$PWD/server-rust/target/wheel-resistance-references.json" \
  cargo test --manifest-path server-rust/Cargo.toml --locked --release --test wheel_resistance_corpus -- --include-ignored
```

`transmission::lock_row` constructs the native static angular wheel lock when
the side brake is not positive and turning, low speed or explicit runtime
`0x2131b14` admits it. Contact does not gate construction: initial zero limits
receive the resistance update only for current contact and zero brake. The
machine owns its independent cache and includes it in frame rollback. All 256
native admission/descriptor cases match in debug/release; a physical regression
checks contact-limited spin reduction and no extra braking when airborne.

`slope_resistance` adds the shared forward resistance row from selected contact
material triplets and warm loads. Its anchor is the current mass-weighted wheel
center, using explicit original wheel masses. All 384 original COM, threshold,
contribution and shared-row cases match in debug/release. Core tilt comes from
the live core up-axis Y component; it is not an engine setting. Native cache
publication now clears absent motor/drive/brake/lock/joint-limit/shared-row
caches instead of retaining stale scalars; all 128 original owner-publication
captures match. These additions still require effective material and vehicle
resource assembly before a selected tank can use the standalone path.

`material_settings` converts an explicit selected `chassis` dictionary into
complete ten-scalar ground records, contact settings, slope resistance and
longitudinal/lateral grip profiles. Ground groups require every firm/medium/soft
record; native storage is soft/medium/firm. Effect-material IDs use the explicit
runtime map, with the native group-zero fallback. Contact kind remains separate
from ground firmness. The machine samples grip from each current contact normal,
replacing provider-supplied scales. All 744 original placement/selection/profile
cases match bit-for-bit in debug/release; 28 captures run in ordinary tests.
The audit replaces vector append with private storage and excludes Python
dictionary extraction. It does not establish effective stock settings: the
development physics model lacks complete grounds, and the current vehicle
export supplies only a narrow ground projection. Complete selected resources,
native hit-ID production and selected-machine construction remain required.

```bash
python3 tools/audit_native_material_settings_0922.py \
  --client "$WOT_0922_CLIENT" --output server-rust/target/material-settings-native.json
WOT_MATERIAL_SETTINGS_REFERENCE="$PWD/server-rust/target/material-settings-native.json" \
  cargo test --manifest-path server-rust/Cargo.toml --locked --release --lib material_settings::tests
```

`material_settings::GroundOwner` implements the shared chassis ground choice
after wheel acquisition. Fewer than five terrain-class wheels select explicit
native material 105/firm; five or more query material then firmness at the core's
X/Z position. Both point queries must succeed before replacing cached ground
coefficients. Firmness clamps as a signed integer to 1..3. Per-wheel contact
profiles use the current mode, while slip and rolling resistance consume the
retained shared record after a failed query, including across mode/map changes.
All 384 original owner cases match in debug/release; 28 captures run ordinarily.
The oracle supplies wheel acquisition/control and point-query boundaries, while
executing original counting, threshold, selection and copy instructions. This
library owner is now composed by the machine through `SelectedMaterials<Q>`.

```bash
python3 tools/audit_native_ground_owner_0922.py --client "$WOT_0922_CLIENT" \
  --output server-rust/target/ground-owner-native.json
WOT_GROUND_OWNER_REFERENCE="$PWD/server-rust/target/ground-owner-native.json" \
  cargo test --manifest-path server-rust/Cargo.toml --locked --release --lib material_settings::tests
```

The concrete `SceneGroundQueries` backend reproduces #1513's compiled-scene
`SceneObstaclesCollider`: material and firmness point methods are explicitly
unimplemented and return failure without changing caller output. The factory
and Vehicle-to-Chassis pointer chain establish this backend; geometric terrain
sampling is not substituted. With five or more terrain classes, `GroundOwner`
therefore retains its current record; below five, the original 105/firm branch
still refreshes it. `GroundOwner::native_initial` reproduces the native creation
state and is only for object creation, never recovery from a query failure.
This closes the point-query contract for that backend; effective complete
settings and selected-tank construction remain unfinished.

The native audit covers 128 direct point calls (including nonfinite coordinate
bits), 256 composed owner cases, and constructor words. Ordinary tests include
16 point calls and 18 composed captures. It executes original point methods,
constructor and owner instructions, excluding diagnostic emission and wheel
acquisition/control.

```bash
python3 tools/audit_native_scene_ground_0922.py --client "$WOT_0922_CLIENT" \
  --output server-rust/target/scene-ground-native.json
WOT_SCENE_GROUND_REFERENCE="$PWD/server-rust/target/scene-ground-native.json" \
  cargo test --manifest-path server-rust/Cargo.toml --locked --release --lib material_settings::tests
```

`SelectedMaterials<SceneGroundQueries>` now connects this state to machine
preparation. The machine acquires all contacts, retains each wheel's last
contact class, updates shared ground, then starts control planning and builds
rows. Loss of support clears contact caches while preserving the last class,
as the native reset does. Slip and wheel resistance read the same shared
record; `Dynamics::wheel_rows` no longer supplies independent resistance data.
`State::advance` takes mutable materials and publishes their state together with
bodies and dynamics after the entire frame succeeds. Early preparation failure
or a late additional-phase failure rolls all of them back.

`selected_drive::State` now joins held-input publication, pre-planner flags,
release timers, motor refresh, side planning, selected motor limits and the
accepted motor tail. Input publication and the turning timer advance precede
parent preparation, so helpers see current input and reset motor state.
`SelectedConstruction::drive_settings` reads its deferred
limits from the construction's immutable configured mode. The
`selected_dynamics::SelectedDynamics<P>` adapter implements `machine::Dynamics`
for this motor owner and a mandatory parent/helper implementation.
`selected_parent::State<A>` now supplies primary COM/helper preparation and cache
ownership; `selected_additional::State` implements the separate final body phase.
`selected_dynamics::Concrete::selected` joins both owners and rejects motor/helper
aliasing. Effective settings, state and eligibility remain explicit inputs.
`SelectedConstruction::dynamics` builds that concrete owner from its immutable
selected mode, explicit normal-mode helper source and runtime state. Primary
and additional rows share its selected wheel mounts. Its helper body follows
native `f91170`: copy current core state, reseed saved poses, clear force/main
and current/saved velocities while retaining core dt, ring and split buffers.

`SelectedMachine::build` now joins those products into one machine: core, ten
tracks, motor/helper, selected materials, original-mass gravity and the chassis
callback. `selected_chassis::Settings` reads gravity/fullMass and the selected
dry-friction/sinkage gains. Its load divisor is the native reader's five axles,
not ten track bodies. Runtime grip scales, report identities, wheel memory,
joint state, aim commands, helper eligibility and world iteration counts remain explicit
inputs; no complete stock runtime profile is implied. `WorldSettings` forwards
each actual frame dt to the existing owner timing kernel, and `advance` retains
whole-frame rollback and work budgets. Synthetic two-frame tests exercise
contacts and both phases, construction errors and late additional failure.
Mode application disables the motor as the native implementation does.
`SelectedMachine::set_engine_enabled` supplies the separate explicit engine
command with speed/history updates; movement signals alone do not enable it.
The command rejects an unfinished motor phase without changing body or state.

```powershell
python -B tools/audit_native_selected_chassis_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/selected-chassis-references.json
$env:WOT_0922_SELECTED_CHASSIS_CORPUS = (Resolve-Path server-rust/target/selected-chassis-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --locked --test selected_chassis_corpus -- --include-ignored
cargo test --manifest-path server-rust/Cargo.toml --release --locked --test selected_chassis_corpus -- --include-ignored
```

The audit runs original scalar publication, force clearing and gravity
instructions for 256 cases, including signed zero and distinct wheel masses.
It excludes dictionary conversion, helpers, contacts and world execution. The
installed MS-1 settings check also reads these chassis fields; its complete
runtime/creation inputs and actual map movement remain separate work.

`roller_friction::Settings` replaces the fixed chassis bound-scale input with
four explicit effective `ROLLER_FRICTION_GAIN_MIN/MAX` and
`ROLLER_FRICTION_ANGLE_MIN/MAX` globals. Each primary substep aggregates current
accepted terrain/static physical normals separately, validates both normalized
groups, and derives Chassis `+0x48/+0x4c` before initial grip and solver callbacks.
Lost or cancelling support returns 1; retained contact classes and proximity
planes do not enter this calculation. The range retains native degree conversion,
descending/zero spans and its lower-only MAXSS clamp. No stock runtime defaults
are supplied. A mixed-map regression covers support loss and restoration.

```powershell
# Rebuild the owned x86 helper with the command above, then:
python -B tools/audit_native_roller_friction_0922.py --client $env:WOT_0922_CLIENT --helper server-rust/target/d3dx_probe.exe --output server-rust/target/roller-friction-references.json
$env:WOT_0922_ROLLER_CORPUS = (Resolve-Path server-rust/target/roller-friction-references.json).Path
$env:WOT_0922_ROLLER_EXACT = '1' # exact sampled bound publications, not exact acos
cargo +1.85.0 test --manifest-path server-rust/Cargo.toml --locked --test roller_friction_corpus
cargo +1.85.0 test --manifest-path server-rust/Cargo.toml --release --locked --test roller_friction_corpus
```

The fenced original producer covers 384 contact configurations, excluding row
construction. Its D3DX and imported SSE2 UCRT acos calls run in the owned helper.
The Rust runtime uses double acos narrowed to float32: 16,390 isolated captures
include nine one-ULP differences from this installed UCRT profile. The sampled
final bounds match exactly on this host; ordinary CI uses a geometry tolerance.
This is not exact transcendental parity, particularly at branch thresholds, or
evidence of the stock game's loaded DLL profile or handling.

`hull_aiming` now owns the Chassis pitch/yaw errors and wheel-correction angle.
It reads the selected pitch settings and the selected Vehicle `gimlet.wPushedRot`
independently of normal-mode helper constants. Relative aim uses the target
basis times the inverse core basis, two native normalizations, FPATAN yaw and
the imported asin profile. Correction follows the native acceleration/stiffness,
angular-velocity/damping, yaw-capacity, rate and pitch-limit branches. Disabling
pitch returns correction toward zero instead of leaving a frozen wheel factor.
Concrete Dynamics publishes `tan(correction)` to all ten current spring axes
before row production; `correctionCenterZ` comes from the configured mode.
The previous physical angular acceleration is retained between primary
substeps and cleared by additional dispatch. Aim commands/eligibility and
resumed state stay explicit; `native_initial()` is for fresh construction only.

```powershell
python -B tools/audit_native_hull_correction_0922.py --client $env:WOT_0922_CLIENT --helper server-rust/target/d3dx_probe.exe --output server-rust/target/hull-correction-references.json
$env:WOT_0922_HULL_CORRECTION_CORPUS = (Resolve-Path server-rust/target/hull-correction-references.json).Path
cargo +1.85.0 test --manifest-path server-rust/Cargo.toml --locked --test hull_correction_corpus
cargo +1.85.0 test --manifest-path server-rust/Cargo.toml --release --locked --test hull_correction_corpus
```

The audit executes the original aim/correction/axis and angular-acceleration
instructions for 512 cases, supplying only the selected material lookup and
owned D3DX/UCRT math calls. Asin/tan captures qualify double math narrowed to
float32 with a one-ULP limit; composed geometry uses 2e-6 tolerance. Solver,
command ownership in the client and stock Windows handling are excluded.
Machine tests cover current-axis replacement, target inactivity, correction
relaxation across frames and rollback of aim state after late failure.

Fresh selected construction also follows the native constructor-owned arrays:
five load weights of 1 and five joint offsets of 10. The configured reader
replaces stiffness factors independently and leaves those arrays untouched.
`ModeConstruction` keeps the Vehicle's seven additional-phase fields in the
same labelled fresh-mode profile; its collision extension supplies both primary
queries and additional geometry. The audit verifies the original constructor
lanes and wrapper-to-wheel offset publication. Generic/resumed owners retain
explicit state; this profile does not claim an existing game's runtime values
and does not read the unused `swingCompensator*` projection keys.

`hydro_resistance` supplies Vehicle `f84090`'s linear and angular resistance
rows before motor rows. Its two properties, `hydroResistanceFactor` and
`hydroResistanceRotFactor`, remain explicit current inputs. The parent computes
the current full-vehicle COM before these rows; the linear anchor is that COM,
not core center or a retained previous frame. The angular bound intentionally
consumes the linear factor twice in the native grouping. Both rows keep strict
speed gates, ordinary reciprocal-square-root normalization, zero warm caches
and no contact-report group. No guessed water coefficients are supplied.

```powershell
python -B tools/audit_native_hydro_resistance_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/hydro-resistance-references.json
$env:WOT_0922_HYDRO_RESISTANCE_CORPUS = (Resolve-Path server-rust/target/hydro-resistance-references.json).Path
cargo +1.85.0 test --manifest-path server-rust/Cargo.toml --locked --test hydro_resistance_corpus
cargo +1.85.0 test --manifest-path server-rust/Cargo.toml --release --locked --test hydro_resistance_corpus
```

All 512 original descriptor sets match exact float32 order, including speed
threshold neighbors and independent admission. A separate original dispatch
trace places the minimum motor row before Anchor/Gimlet/Rail production.
`Parent::after_motor` follows that order and reads updated planner brakes and
motor state. Solver tests verify reduced physical translation/spin; machine
tests exercise active resistance and rollback after a late additional error.

For effective selected-machine globals, the read-only process capture now
supports `--dynamics`. It reads fifteen float32 parameters, the wheel-lock
consumer byte and the complete 256-entry ground-group map/count. It verifies
the added setter routes, live code anchors and relocated addresses, then
requires two consecutive byte snapshots to agree. This reads an explicitly
selected existing process; it does not launch, modify or debug the game.

```powershell
python -B tools/capture_live_physics_runtime_0922.py --pid $physicsClientPid --stage "replace-with-observed-stage" --dynamics --output server-rust/target/live-dynamics.json
cargo +1.85.0 test --manifest-path server-rust/Cargo.toml --locked --test live_dynamics_globals
```

`RuntimeParameters::apply_live_dynamics` validates every required key, address,
word/value pair and material-map index before publishing rail/resistance/map
state. It returns the typed chassis runtime, joint deadzone, alignment threshold and wheel-lock
flag for selected-machine assembly. Missing entries have no image/package
fallback, and any late import error preserves the complete previous runtime.
Stage labels remain caller observations, not proof of battle/vehicle identity.
`read_live_dynamics` constructs the complete runtime directly from a snapshot,
without requiring an initial-image resource. The synthetic import fixture stays
separate from the labelled 2026-12-27 visible-player and hidden-worker captures.
Those captures agree on all sixteen globals and the map: four zero resistance
words, a single group, and all 256 material IDs mapped to group zero. These are
observed process globals, not universal defaults or a selected-mode capture.

The installed MS-1 resource integration now advances `SelectedMachine` on the
exported static/terrain scene for `38_mannerheim_line`. It settles one shared
spawn, then compares neutral, forward, reverse and both pivots over 200 frames
each. Forward and reverse move about 7.4/7.5 m relative to the neutral trial;
opposite pivots produce opposite headings. The test uses explicit controlled
spawn/cache/eligibility state and the approved development ground model.
`development_grounds::uniform_single_group` explicitly reduces that model's
six indexed groups only after every native float32 field matches across all
groups in each firmness. It preserves the captured map; distinct records,
including one-ULP and signed-zero differences, fail. This is a lossless
development transformation, not an assertion about native configuration.

```powershell
python -B tools/bake_collision_0922.py --client $env:WOT_0922_CLIENT --map 38_mannerheim_line --output server-rust/target/38_mannerheim_line.wotcoll
# Also provide the baked physics.json and environment/38_mannerheim_line.json.
$env:WOT_0922_PHYSICS_CORPUS = (Resolve-Path server-rust/target).Path
cargo +1.85.0 test --manifest-path server-rust/Cargo.toml --locked --test selected_mode_settings stock_ms1_client_resources_assemble_complete_machine_settings -- --ignored --nocapture
```

Selected wheel geometry now comes from the same mode: `hullSize` supplies width
and height and `hullCOMShiftY` supplies the vertical offset. A separate bounded
audit executes original argument-copy/publication instructions for 256 cases.
Body pose/history, report identities and helper eligibility remain explicit.
The real-resource scenarios do not prove stock handling, dynamic vehicle
contacts, LAN tank input/snapshots or client presentation; `gameplay_ready`
remains false and the installed launcher is unchanged.

`ModeDescriptor::from_hull_aiming_resource` joins selected mass/mode availability
to the chosen vehicle's own hull-aiming descriptor. MS-1 now uses its actual
absent pitch/yaw sections rather than another vehicle's fixture. The exporter
preserves the original reader's missing-field defaults and float32-before-radians
conversion; importing another vehicle's descriptor is an error. This supplies
descriptor data, not active hull-aiming behavior or a playable machine.

```powershell
python -B tools/bake_vehicle_hull_aiming_0922.py --client $env:WOT_0922_CLIENT --vehicle ussr:R11_MS-1 --output server-rust/target/ms1-hull-aiming.json
python -B tools/bake_vehicle_hull_aiming_0922.py --client $env:WOT_0922_CLIENT --all --output server-rust/target/hull-aiming-stock-references.json
& $env:WOT_0922_PYTHON27 -B tools/audit_vehicle_hull_aiming_0922.py --client $env:WOT_0922_CLIENT --input server-rust/target/hull-aiming-stock-references.json
$env:WOT_0922_HULL_AIMING_CORPUS = (Resolve-Path server-rust/target/hull-aiming-stock-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --locked --test hull_correction_corpus -- --include-ignored
```
The adapter accepts the motor only in primary phases; a freshly produced
additional helper phase cannot integrate or accept that motor a second time.
Synthetic regressions exercise successful multi-substep frames, fresh additional
body integration, and rollback after a late parent failure.

Wheel memory separately retains the native first-boundary report load
(`+0x3a0`) for the next parent preparation. These loads come from the accepted
TrackChassis callback, not final row impulses. They commit and roll back with
the frame. `helper_rows` supplies the reviewed Anchor admission/forward row and
Rail lateral row geometry, including current full-vehicle COM and the Rail
offset bypass. The fenced native audit compares descriptors before registration:

```powershell
python tools/audit_native_helper_rows_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/helper-row-references.json
$env:WOT_0922_HELPER_ROWS_CORPUS = (Resolve-Path server-rust/target/helper-row-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --locked --test helper_rows_corpus -- --include-ignored
```

`helper_rows::gimlet` additionally implements native admission, the ordinary
material-scaled turn target, and both direct and softened hull-aiming yaw
branches. Its audit stops before registration and supplies only the virtual idle
answer and selected material pointer; the native field load and descriptor math
execute unchanged:

```powershell
python tools/audit_native_gimlet_row_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/gimlet-row-references.json
$env:WOT_0922_GIMLET_ROW_CORPUS = (Resolve-Path server-rust/target/gimlet-row-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --locked --test gimlet_row_corpus -- --include-ignored
```

These audits prove descriptor arithmetic and admission, not helper initialization,
initial bound publication, selected helper lifecycle or Windows handling.

`selected_helpers::State` joins these producers to their initial callbacks in
Anchor/Gimlet/Rail order and publishes independent caches after acceptance.
Initial callbacks use previous report loads, contacts and track values; current
profile factors and contacts are rebound for the intermediate callback. Settings
read helper constants from the explicit `normal` mode, as native Vehicle does,
while geometry/mass/yaw settings use the selected mode. `helper_settings` and
`parent_settings` therefore require the normal-mode dictionary explicitly.
The composed oracle verifies admission and initial limits against original
instructions, including inactive helpers and both yaw branches:

```powershell
python tools/audit_native_selected_helpers_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/selected-helper-references.json
$env:WOT_0922_SELECTED_HELPERS_CORPUS = (Resolve-Path server-rust/target/selected-helper-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --locked --test selected_helpers_corpus -- --include-ignored
```

Machine regressions cover the concrete primary parent, fresh/previous helper
inputs, independent cache clearing, skipped first-boundary loads and late rollback.
Wheel reset clears published friction before acquisition and restores profile
factor `+0x3b0` to one; initial parent helpers have already read the old values.
Planner/helper material lookup selects current mode records under the retained
ground identity, independently of the older cached Chassis ground record.
Machine settings require the effective raw braked/released grip coefficients
(`+0x1a5ba00/04`) separately from TrackChassis's selected per-side pair. Each
substep binds that pair after the current side plan; changing brake flags may
not reuse the previous substep's coefficients. The native selection audit
supplies explicit register inputs after the two global loads and preserves the
read-only image; it does not establish effective stock override values.
Complete effective stock inputs, room integration and Windows acceptance remain
required; these checks do not establish gameplay readiness.

The concrete additional owner runs after the last primary substep. It aligns
the helper pose, resets its saved motion lanes while preserving the history
ring and normalization counter, then creates angular locks, ten spring rows
and three translation locks. It publishes sixteen independent cache identities
and integrates only the helper. Primary force reset skips that body. Both
native entity skip flags suppress the phase without changing its buffers.
Wheel query results retain their raw provider plane before physical normal
policy, including proximity-only hits. A missing plane follows native `f803a0`
using current wheel position and core up, rather than an invented ground.

`additional_rows::Settings` requires effective native mode `+0xb8..+0xd0`
values; it does not assume the similarly named Python fields were read.
The reviewed Tank reader handles base fields, `shape` and `siegeModeAvailable`;
its shape reader stops at `+0xb0`. Native constructed sway values and runtime
overrides must retain their own evidence. The global zero vector is explicit.
Fenced audits cover 192 core-copy/reset and pose/history compositions and 512
angular/spring cases, including the no-plane branch and angle-threshold
neighbors. Exact bits are same-host evidence; included
geometry captures use the documented tolerance for CPU normalization estimates.

```powershell
python -B tools/audit_native_additional_pose_0922.py --client $env:WOT_0922_CLIENT --helper server-rust/target/d3dx_probe.exe --output server-rust/target/additional-pose-references.json
python -B tools/audit_native_additional_rows_0922.py --client $env:WOT_0922_CLIENT --helper server-rust/target/d3dx_probe.exe --output server-rust/target/additional-rows-references.json
$env:WOT_0922_ADDITIONAL_POSE_CORPUS = (Resolve-Path server-rust/target/additional-pose-references.json).Path
$env:WOT_0922_ADDITIONAL_ROWS_CORPUS = (Resolve-Path server-rust/target/additional-rows-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --locked --test additional_pose_corpus --test additional_rows_corpus -- --include-ignored
cargo test --manifest-path server-rust/Cargo.toml --release --locked --test additional_pose_corpus --test additional_rows_corpus -- --include-ignored
```

Synthetic machine regressions check current-ground delivery to planning,
actual grip scales and lock resistance bounds, terrain/airborne/static
transitions, unavailable airborne resistance globals, multi-substep rollback,
and persistence after successful and unsuccessful point queries. These checks
do not establish stock-tank handling or full native world phase ownership.

The next integration target is selected-tank construction: join the selected
mode, explicit geometry, complete chassis/engine settings and effective runtime
overrides into machine bodies/settings, motor state, `SelectedMaterials` and
`Dynamics`. The client vehicle export's partial ground data is insufficient for
that join; missing coefficients remain explicit errors. After this path works
with sourced inputs, room input/snapshots and client presentation can use it.
The installed launcher continues to use the existing playable implementation;
the Rust path still reports `gameplay_ready: false`.

The four wheel-resistance runtime parameters now have independent typed setup
publications in `physics_runtime`. All four explicit values are required before
`SelectedMaterials` can consume them; initial-image loading leaves them
unavailable. Invalid publication batches roll back together with other runtime
updates. The native audit checks their exact setter keys and destinations;
effective game values remain a separate required input.
`SelectedMaterials::from_configured_mode` now assembles the material owner from
one projected mode, explicit runtime, lifecycle ground snapshot, category
factors and query provider. It requires complete chassis records matching the
runtime group count and all four resistance publications before returning an
owner. Machine regressions use this assembly boundary; it does not construct
the selected tank's bodies or Dynamics implementation.
`engine_settings::EngineScalars` now reads mandatory projected engine scalars,
including the original float32 RPM conversion order. Native instruction captures
cover the three RPM stores. `EngineSettings::read` adds the original loss-curve
construction from `engineLoses` and produces the `MotorMode` consumed by the
motor kernels; its abscissae are the reviewed mode-constructor constants, not
configured RPM values. `MotorState::apply_mode` applies a mode to the motor
body with the reviewed D3DX scaling-inverse profile, and `core_mass::CoreMass`
derives the core body mass and inverse inertia from the selected mode fields.
`selected_mode::SelectedMode` joins these readers with the material owner.
Its `construct_core_and_motor` creates those two bodies from explicit motion
and motor state, and `reconfigure_core_and_motor` applies settings and the
reviewed core/motor mode block atomically. Failed motor application leaves
both bodies and all settings unchanged. `wheel_mass::WheelMass` joins the
separately narrowed chassis mass, radius and inertia factors to the native
wheel mass/tensor block. `construct_wheels` creates all ten wheel bodies from
explicit motion inputs, reporting the failing wheel without returning a partial
array. Wheel pose/mount production, spring/settings assembly, chassis application,
the native vehicle constructor and Dynamics remain unfinished.
The opt-in `selected_body_construction_matches_native_corpora` test uses both
`WOT_0922_CORE_MASS_CORPUS` and `WOT_0922_ENGINE_RESET_CORPUS` from the commands
above; its exact-bit comparison retains their same-host D3DX profile boundary.
The installed client lacks most ground-record fields, so
`development_grounds` joins the client's medium `rollingFriction` and classic
`terrainResistance` to an explicit development model in
`server-rust/development-ground-model.json`. Those friction values are
development tuning, not retail data. With the locally baked `physics.json`
the installed MS-1 resources assemble into complete engine, drive, core and
chassis-material settings:

```powershell
$env:WOT_0922_PHYSICS_CORPUS = (Resolve-Path server-rust/target).Path
cargo test --manifest-path server-rust/Cargo.toml --test selected_mode_settings -- --ignored
```

`drive_control::Mode::read` and `CoreMass::from_mode` take the same values
from a configured mode dictionary. Engine construction, mode selection and
joining these settings into a constructed machine remain unfinished steps.
`reconfigure_mode` validates replacement resources/runtime before publishing
them together, retaining the lifecycle ground snapshot and query provider.

`material_kinds` now reads an explicit export of stock
`misc.pkg/system/data/material_kinds.xml`. It reproduces the original Python
initializer's unique ID/name guards, optional ground strengths, effect grouping,
XML list order, `default: [0]` and synthetic water identity `-100`. Its named
effect indices feed `vehicle_modes::update_config`; these indices are distinct
from the mutable native material-ID map. All 257 original-bytecode cases match
in debug/release, including the installed resource's 94 records. Ordinary tests
include 28 synthetic captures; game resource data stays under `target/`.
The exporter handles both plain and packed base64 strings (including firm,
soft and sand). It exports stock package data rather than installed mod overrides.

```bash
python3 tools/bake_material_kinds_0922.py \
  --client "$WOT_0922_CLIENT" --output server-rust/target/material-kinds.json
"$PY27" tools/audit_material_kinds_0922.py --client "$WOT_0922_CLIENT" \
  --resource server-rust/target/material-kinds.json \
  --output server-rust/target/material-kinds-reference.json
WOT_MATERIAL_KINDS_REFERENCE="$PWD/server-rust/target/material-kinds-reference.json" \
  cargo test --manifest-path server-rust/Cargo.toml --locked --release --lib material_kinds::tests
```

This supplies material identity metadata, not complete chassis coefficients or
proof of an effective native map override. In particular, signed water IDs must
not be cast into native `0..255` ground-map input.

`tools/bake_vehicle_model_bounds_0922.py` supplies the reviewed native
NodelessModel embedded-BSP-v2 bounds path. Unlike the triangle-bounds exporter,
it reads the Visual box and BSP header box, then applies the loader's
fresh/cached-BSP branch. `--bsp-cache-state fresh|cached` is mandatory because
the original branches can produce different float32 corners. It also computes
the original `getBoundingBox` tuple radius. Both branches and radius match 256
bounded native arithmetic cases; the installed MS-1 chassis, hull and turret
export successfully. `tools/bake_vehicle_descriptor_geometry_0922.py` joins
installable chassis/turret choices and mounting positions into Rust's
`DescriptorGeometry` input for a default-mode single-turret vehicle. Both MS-1
cache-state outputs pass the original-bytecode/native-vector projector check.
Equipment/crew and siege overrides, settings conversion and live machine
creation remain incomplete.

`drive_frame::Input` derives the Tank pre-step flags from current core motion,
raw requests, existing brake flags, motor enablement and selected reverse-speed
threshold. Transmission plans carry this pre-planner snapshot. The machine
uses it to select paired grip, fixed/dynamic contact slip and owner boost
flags; material providers cannot select those live owner states. All 1,024
native flag cases match, including reverse+right's numeric mask comparison and
the strict speed threshold. Remaining parent/timer/rolling-lock effects and
production settings assembly are still required.
The two control `+0xd` flags aggregate active wheel contacts by side. The machine
acquires all contacts before producing grip rows and rebuilds the flags every
substep. A last-wheel contact therefore affects the first wheel's lateral boost
immediately, and lifting that wheel clears the boost on the next preparation.

The protocol-6 development adapter is
`gui.mods.offline_lan_0922.rust_client.RustConnection`. It uses bounded,
nonblocking polling on its caller's thread and validates the exact standalone
handshake before admitting requests. It is not selected by the installed
launcher. A local CPython 2.7.18 process has exchanged a welcome and selected
vehicle query with the Rust executable; that does not prove BigWorld
presentation or gameplay.

An optional `--tank-profile <JSON>` now connects one explicit selected machine
to that room. The welcome advertises `tank_control_v2` only when the matching
profile and map are loaded. `take_tank`, `tank_input` and `release_tank` enforce
host/owner, generation and monotonic input identity; held input survives polls.
Snapshots include the accepted basis/center, velocities, physical time and
applied input sequence. Physical steps retain accumulated time, and a failed
frame emits a tank-local fault. Profiles are labelled controlled development
scenarios; `cargo run --example selected_ms1_profile -- <export directory>
<observed globals JSON> <new profile JSON>` prepares the MS-1 resource bundle.
Another single-turret vehicle takes two more arguments: a selection file and the
prefix of its exports, `<prefix>-descriptor-geometry.json` and
`<prefix>-hull-aiming.json`. A sixth argument names another map's environment file. A BT-7
with a burst gun was prepared this way.
Speed limits, traverse and pivot kind come from the vehicle itself; export
`vehicles.json` again if it lacks `rotation_is_around_center`, and regenerate older
profiles, which drive with shared default limits.
`tank_input` signals are the client's movement flags: four directions in bits 0-3,
half-speed cruise control 16 and quarter-speed 32.
The generator now reuses the working server's ordinary suspension setup from
`vehicle_physics.derive_suspension_params` through `copied_suspension`, rather
than retaining common placeholder springs and geometry. Regenerate older
development profiles to receive this correction. This reuses existing
mass/geometry laws and coefficients; it does not claim retail tuning parity or
port the entire Python contact integrator. Ordinary Rust tests cover ten-second
flat-ground pivots/diagonals with the corrected checked-in profile. A separately
exported profile can be checked with `WOT_0922_TANK_PROFILE` and
`cargo test --manifest-path server-rust/Cargo.toml --locked --lib
tank::handling_tests::selected_ms1 -- --include-ignored --nocapture`.

`rust_tank.TankSession` polls and presents on the client thread. Its scoped
Avatar input hook bypasses the old native filter/mailbox for that actor.
Python 2.7 has driven the selected tank through the actual TCP server on the
exported map and received presentation callbacks. `FactoryPresentation` now
owns one existing `RemoteVehicleFactory` actor: frame polling detects resource
completion, load errors, timeout and model loss even without new snapshots.
Snapshots received during loading update the pending actor's pose. An explicit
initialized arcade camera can follow the ready compound's matrix; teardown
restores its previous provider before destroying the actor, preserving a later
camera owner's assignment. Failed native destruction retains the entity ID
for a subsequent `TankSession.close()` retry. The map owner still releases
shared factory resources with `destroy_all()` afterward.
The snapshot now supplies `model_origin_from_core` from the reviewed configured
COM producer. Its height uses normal-mode `clearance`, `bodyHeight` and
`hullCOMShiftY` with Python double arithmetic before one float32 conversion;
its longitudinal component is the native selected chassis's five-axle mean.
The client requires this field and fences changes inside a generation. An
explicit presentation expectation can additionally check it. No offset is
inferred from a bounding box or terrain fit.
The explicit `rust_development` process mode now connects native map/Avatar
startup, bootstrap and the own-Vehicle adapter. The normal launcher still selects
the existing player/worker path. A matching development package has now been
installed through the launcher for Windows trials. User playtesting confirms
working Rust MS-1 track animation and stable turning after the suspension fix.
The normal battle GUI needs a native own Vehicle. `rust_own_vehicle.OwnVehiclePresentation`
now joins `AvatarServerBridge` creation/readiness to the compatibility pose overlay
and external-motion claim. It installs scoped Rust input before creation, claims
the actor before stock visual startup, binds the ready model and stock pose
providers, and keeps unsupported firing locked before publishing PERIOD.
Frame polling interpolates received poses without prediction and rebinds providers
after model or control-mode changes. Teardown restores providers before native
destruction and retains failed cleanup ownership for retry; partial native entry
requires complete map retirement. Avatar bridge startup rollback also retains
unfinished arena/entity/selection cleanup. These are fake-engine lifecycle tests;
`RustViewer` now owns the separate native map startup and main-thread frame loop.
The installed launcher does not select this path. The user-confirmed Windows
checks cover track animation and the reported turning/roll fix.

The development entry requires a matching package installed through the launcher,
an explicit selected-tank profile and the matching exported collision/environment
resources. `NativeBattleLifecycle` shares the existing GUI, Account retirement,
stock map creation, visibility, identity and retained-space cleanup boundaries
with the playable runtime; it owns no simulation. The profile's complete named
module selection is installed into a detached client descriptor and checked
before retiring the lobby.
Leaving retires the native map before deferred Account restoration. Failed
cleanup retains ownership for retry and cannot retire a replacement player.
Keyboard updates preserve a pending explicit engine command across synchronous
PERIOD input.
The first Windows trial exposed stock input startup's autorotation preference.
The presenter now validates and acknowledges that UI setting without changing
the selected physical resources. A subsequent bounded trial reached native own
Vehicle readiness and active engine-enabled Rust snapshots without a tank fault.
On 2026-12-29 the user reaffirmed that the tracks work and the tank is stable,
noting that this had already been reported the previous day. These two checks
are accepted user playtest evidence; complete gameplay and retail handling
parity remain outside this confirmation, with `gameplay_ready: false`.

Native aiming now keeps #1513's own `VehicleGunRotator` in charge of angular
limits, speed and gun matrices. After PERIOD, the presenter publishes the
selected bare-module targeting fields through `Avatar.updateTargetingInfo`,
which supplies speeds and starts the native rotator. A scoped `AvatarFireLock`
blocks only this Avatar's shoot entry before native timers/effects, leaving
aiming and sniper entry unlocked. Its
current-angle echo uses the existing packed Vehicle property, and measured
relative yaw/pitch are coalesced into `tank_aim` under `tank_aim_v2`. Rust checks
owner, generation and an aim sequence independent of movement, then publishes
`gun_angles` and `aim_sequence` in snapshots. The initial angles remain absent
until a real sample arrives; delayed own snapshots never rewind the local
rotator. A launcher-installed Windows trial reached live controls and delivered
the first native sample to Rust. The initial join omitted targeting startup;
the user reported that aiming did not work. The corrected package reports a
started native rotator and Rust receives changing nonzero angles, rather than
only an initial zero pair. On 2026-12-29 the user confirmed that mouse aiming
and sniper entry work with this correction. Firing uses the
server-owned gun described above.

`tools/run_rust_development_0922.py` starts an owned Rust server, waits for a real
protocol acknowledgement, and launches the visible starter with
`--rust-development`, without a hidden worker. It leaves shared config and the
saved garage unchanged. `--check` validates the exact installed client, package,
starter and explicit inputs and prints the commands without starting processes:

```powershell
python -B tools/run_rust_development_0922.py --check --game-root $env:WOT_0922_CLIENT --server server-rust/target/debug/wot-offline-server.exe --profile server-rust/target/selected-ms1-lan-profile.json --collision server-rust/target/38_mannerheim_line.wotcoll --environment server-rust/target/environment/38_mannerheim_line.json
```

After installing the matching development package, omit `--check` to run the
controlled movement slice. The helper stops only its owned Rust server after
the visible session ends; the existing starter retains ownership of its client
job. This is still `gameplay_ready: false`.

The origin audit executes original #1513 `configurePhysics` bytecode for the
constructor arguments, then bounded native conversion, axle-mean and sign
instructions. It excludes native orientation quantization and the D3DX transform.
To reproduce the corpus and Rust comparison:

```powershell
python -B tools/audit_native_model_origin_0922.py --client $env:WOT_0922_CLIENT --python27 $env:PY27 --output server-rust/target/model-origin-references.json
$env:WOT_0922_MODEL_ORIGIN_CORPUS = (Resolve-Path server-rust/target/model-origin-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --locked --test model_origin_corpus -- --include-ignored
cargo test --manifest-path server-rust/Cargo.toml --release --locked --test model_origin_corpus -- --include-ignored
```

The scene uses explicit synthetic loads and a supplied centered surface
constraint. It proves composition across successive steps, including falling
after contact removal; it does not prove terrain contact acquisition, tank
engine behavior or Windows gameplay. `gameplay_ready` remains false.

`solver::surface::SurfaceRow` provides the reviewed prepared one-body bounded
row update for static-surface constraints. It preserves the native eight-lane
projection and clamp order, with exact-bit native-emulation coverage.
`SurfaceConstraint::prepare` supplies type-0/type-1 coefficients and cached
impulse seeding using the reviewed D3DX transform profile, scalar diagonal sum
and ordinary division. It takes explicit native-frame body properties and
registered free-motion terms. Contact production, cross-frame cache ownership
and complete world phase ownership remain external; these kernels
do not make the standalone server gameplay-ready.

```powershell
python tools/audit_native_surface_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/surface-references.json
$env:WOT_0922_SURFACE_CORPUS = (Resolve-Path server-rust/target/surface-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --test surface_corpus -- --include-ignored
cargo test --manifest-path server-rust/Cargo.toml --release --test surface_corpus -- --include-ignored
```

Preparation can be audited with the owned x86 math helper described above.
This validates the selected installed D3DX profile, not the stock game's loaded
module or driving behavior; the Rust server itself does not load D3DX.

```powershell
python tools/audit_native_surface_prepare_0922.py --client $env:WOT_0922_CLIENT --helper server-rust/target/d3dx_probe.exe --output server-rust/target/surface-prepare-references.json
$env:WOT_0922_SURFACE_PREPARE_CORPUS = (Resolve-Path server-rust/target/surface-prepare-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --test surface_prepare_corpus -- --include-ignored
cargo test --manifest-path server-rust/Cargo.toml --release --test surface_prepare_corpus -- --include-ignored
```

`solver::passes::PassSettings` schedules all seven prepared constraint buckets.
It selects solver dt with the native `0.0001` minimum, takes explicit first/total
iteration counts and computes `second=max(total-first,2)`. The first phase runs
surface, bounded pair, unbounded pair, split surface and split pair buckets.
The second phase adds surface and pair friction, preserving order in each bucket.
An enabled first phase publishes corrections then clears the body's main buffer;
solver accumulators and cached impulses carry into the second phase. Final
publication adds main and split accumulators. Forces/torque persist.

The reviewed object-body path uses original dt separately from clamped solver
dt; complete vehicle phase timing remains under review.
`solve_constraints_without_callbacks` requires an empty callback list;
the older two-body/surface convenience calls use the same scheduler.
`solve_with_track_callbacks` executes reviewed report-group and TrackChassis
grip updates between publication and main-buffer clearing. Per-Vehicle Anchor
helpers follow the chassis callback; Gimlet and Rail follow in native order.
Stored track friction factors flow from TrackChassis into Rail in that same
phase. Complete resource/control/global production and world phase ownership
remain external. Iteration underflow, exhausted
caller-supplied work budget and numeric failures leave the whole batch unchanged,
including callback state and row-limit changes. This is not LAN tank gameplay.

`solver::split` prepares type-2 rows and advances both channels transactionally.
The original two-body executor multiplies the old split impulse by positive
zero; its prepared split feedback is not used. `solver::friction` prepares
supplied-axis rows and freezes directional limits once from published normal
caches at the beginning of the second phase. Later normal-row changes do not
refresh those limits. Neither module invents contact axes or material settings.

The optional audit executes original solver bytes without D3DX or a game process:

```powershell
python -B tools/audit_native_passes_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/passes-references.json
$env:WOT_0922_PASSES_CORPUS = (Resolve-Path server-rust/target/passes-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --test passes_corpus -- --ignored
cargo test --manifest-path server-rust/Cargo.toml --release --test passes_corpus -- --ignored
```

The all-bucket and composed Vehicle/TrackChassis audits also run entirely in
bounded emulation, with an explicitly empty Vehicle helper list:

```powershell
python -B tools/audit_native_constraints_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/constraints-references.json
python -B tools/audit_native_callbacks_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/callbacks-references.json
python -B tools/audit_native_track_passes_0922.py --client $env:WOT_0922_CLIENT --constraints server-rust/target/constraints-references.json --callbacks server-rust/target/callbacks-references.json --output server-rust/target/track-passes-references.json
$env:WOT_0922_CONSTRAINTS_CORPUS = (Resolve-Path server-rust/target/constraints-references.json).Path
$env:WOT_0922_TRACK_PASSES_CORPUS = (Resolve-Path server-rust/target/track-passes-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --test constraints_corpus -- --include-ignored
cargo test --manifest-path server-rust/Cargo.toml --release --test constraints_corpus -- --include-ignored
```

The same composed audit accepts `--with-anchors` to exercise native Anchor
helpers after the chassis callback. Its output uses the same corpus reader;
point `WOT_0922_TRACK_PASSES_CORPUS` to that output to compare the full sequence.

Gimlet control/interpolation arithmetic uses explicit build-specific state,
including distinct report loads and track factors. Its native audit also checks
the controlled PC53 projection/midpoint profile; this does not establish the
stock game's loaded FPU state or complete vehicle-mode assembly.

```powershell
python -B tools/audit_native_gimlet_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/gimlet-references.json
$env:WOT_0922_GIMLET_CORPUS = (Resolve-Path server-rust/target/gimlet-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --test gimlet_corpus -- --include-ignored
cargo test --manifest-path server-rust/Cargo.toml --release --test gimlet_corpus -- --include-ignored
```

Add `--gimlets server-rust/target/gimlet-references.json` to the composed audit
command above to execute the actual Vehicle Gimlet helper thunk as well.

Rail material selection and callback arithmetic have a separate optional audit:

```powershell
python -B tools/audit_native_rail_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/rail-references.json
$env:WOT_0922_RAIL_CORPUS = (Resolve-Path server-rust/target/rail-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --test rail_corpus -- --include-ignored
cargo test --manifest-path server-rust/Cargo.toml --release --test rail_corpus -- --include-ignored
```

Add `--rails server-rust/target/rail-references.json` to the composed audit to
exercise Rail after Gimlet, including the updated friction fields. This audit
supplies mutable global reads at exact MOV boundaries; it does not claim the
production of those runtime globals or a complete material catalogue.

`modes::build_configurations` reproduces the client's independent mode copies
and recursive mapping overrides on explicit JSON-shaped configuration input.
The CPython 2.7 audit runs the original two helper code objects without importing
game modules. Descriptor projection, derived mode arithmetic and native settings
conversion remain separate from this copying/merging boundary.
`vehicle_modes` adds the scalar configuration arithmetic using explicit
descriptor fields and preprojected native geometry. Its CPython 2.7 oracle
skips two documented Math.Vector3 blocks; genuine geometry and native settings
conversion are still required.
`configure_modes` joins expansion and per-mode projection, requiring explicit
geometry for every resulting mode and publishing no partial configuration on
failure.

```powershell
python -B tools/inspect_client.py $env:WOT_0922_CLIENT
& $env:PY27 tools/audit_mode_assembly_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/mode-assembly-references.json
$env:WOT_0922_MODES_CORPUS = (Resolve-Path server-rust/target/mode-assembly-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --test modes_corpus -- --include-ignored
cargo test --manifest-path server-rust/Cargo.toml --release --test modes_corpus -- --include-ignored
```

Additional mode, owner-timing and runtime-global audits are available:

```powershell
& $env:PY27 tools/audit_vehicle_modes_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/vehicle-modes-references.json
python -B tools/audit_native_owner_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/owner-references.json
python -B tools/bake_physics_runtime_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/physics-runtime-initial.json
python -B tools/audit_native_physics_runtime_0922.py --client $env:WOT_0922_CLIENT --output server-rust/target/physics-runtime-references.json
$env:WOT_0922_VEHICLE_MODES_CORPUS = (Resolve-Path server-rust/target/vehicle-modes-references.json).Path
$env:WOT_0922_OWNER_CORPUS = (Resolve-Path server-rust/target/owner-references.json).Path
$env:WOT_0922_PHYSICS_RUNTIME_CORPUS = (Resolve-Path server-rust/target/physics-runtime-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --test vehicle_modes_corpus --test owner_corpus --test physics_runtime_corpus -- --include-ignored
```

The runtime resource is explicitly PE-loader initial state, with typed later
overrides. It does not prove effective game configuration. Owner timing covers
the distinct object/Vehicle/track timestep paths and the final additional-pass
request; additional bodies and rows require fresh preparation after reset.

Track contact tangent construction has an isolated native audit. It preserves
the second tangent's normal scale and uses the reviewed D3DX normalization
profile; it does not produce contacts or complete suspension rows.
Exact-bit replay requires a corpus captured on the same processor; ordinary CI
checks geometry with a documented tolerance for processor-dependent RSQRTSS.

```powershell
python -B tools/audit_native_contact_tangents_0922.py --client $env:WOT_0922_CLIENT --helper server-rust/target/d3dx_probe.exe --output server-rust/target/contact-tangents-references.json
$env:WOT_0922_CONTACT_TANGENTS_CORPUS = (Resolve-Path server-rust/target/contact-tangents-references.json).Path
cargo test --manifest-path server-rust/Cargo.toml --test contact_tangents_corpus -- --include-ignored
cargo test --manifest-path server-rust/Cargo.toml --release --test contact_tangents_corpus -- --include-ignored
```

Development newline-JSON queries include `hello`, `ping`, `set_team`, `raycast`,
`environment_query`, `launch_query` and `leave`. For example, connect over TCP to `127.0.0.1:28783`
and send one JSON object per line:

```json
{"type":"hello","protocol":6,"client_build":"wot-0.9.22.0.1-cn-1513","name":"Player"}
{"type":"raycast","request_id":1,"start":[0,100,0],"end":[0,-100,0]}
{"type":"environment_query","request_id":2,"x":0,"z":0}
```

After `hello`, request IDs must increase. Retrying a recent identical request
returns its original acknowledgement. `launch_query` requires explicit
`position`, `velocity`, `acceleration` vectors and `lifetime_us` (1..120000000);
it is a geometry probe, not a vehicle shot or an ammunition transaction.

### Existing Windows launcher

The `Build Windows launcher` GitHub Actions workflow builds the server, client
package and x64 launcher together and publishes the complete ZIP as one
artifact. For a local build, use this order from the repository root:

```bash
# Windows server, with x64 Python 3.11 and the pinned packager
python -m pip install -r server/requirements-windows-build.txt
pwsh -NoProfile -File server/build_windows_server.ps1
# Client package, with CPython 2.7
python2.7 build_wotmod.py
# Windows launcher, after the client package exists
pwsh -NoProfile -File launcher/build_launcher.ps1
```

The launcher carries the matching LAN server and client mod. It writes the
server address into the client configuration, installs the mod, starts the
game and stops the server when the game closes.

Tests:

```bash
python3 -m unittest discover -s tests
cd launcher && python3 -m unittest discover -s tests
```

Project code is distributed under [`GPL-3.0`](LICENSE). World of Tanks and its
assets are not included; this project is not affiliated with or endorsed by
Wargaming. See [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) for lineage
and bundled runtimes.
