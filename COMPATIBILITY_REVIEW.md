# Compatibility review: World of Tanks 0.9.22.0.1 #1513

This review is pinned to the Chinese HD client whose `version.xml` reports
`v.0.9.22.0.1 #1513`. The executable is 32-bit x86. Packaged client modules use
CPython 2.7 bytecode magic `03 f3 0d 0a`; the embedded build identifies itself
as Python 2.7.7.

The repository, launcher, server payload and installable package support only
this #1513 client. References below to the retired 0.8.2 line identify
historical algorithm provenance only; no code, assets, payload, installer path
or runtime for that client remains. Repository-relative paths use the current
root layout, including `client_overlay/`, `server/`, `src/`, `tools/` and
`tests/`. Paths under `mods/` and `res_mods/` below describe the installed
client or package layout.

## Standalone Rust bare-module drive catalogue

The current machine assembler couples the core and ten wheel bodies to current
map queries, spring rows, sliding wheel joints, angular axle restraints and
TrackChassis callbacks on every substep. Whole-frame failure also rolls back
wheel caches, motion history and controller state,
including a failure in the additional phase after successful primary phases.
Sliding joints reproduce `0xf71360`'s two transverse unbounded ordinary rows and
optional ordinary travel-limit row, with 192 native descriptor sets matching
by exact bits in debug/release. Their first two caches enter the wheel's separate
`+0x3b8` report group, not its contact `+0x3b4` group.
The two angular axle rows at `0xf877d4..0xf87994` are also assembled from the
current core/wheel frames, and preserve separate caches. Native descriptor
initialization and angle fragments yield 256 matching pairs in debug/release.
Both transverse and angular restraints use ordinary unbounded rows: descriptor
`+0x5c=2` is a storage flag, distinct from the correction kind at `+0x44`.
Motor/wheel transmission links at `0xf8de60` now follow chassis constraints,
matching the call order at `0xf91870..0xf91877`. They select each wheel's actual
control record and maintain its own `+0x648`-array cache. Mode `+0x99` gates a
whole axle on both contact flags using the original `0xf87e60` predicate.
Native audits cover 256 descriptor/admission cases, including zero/negative
ratios, zero/finite/MAX torque fields, independent control indices, empty
axle lists and asymmetric contacts. The links have correction kind zero and
unbounded storage flag 2. Inactive bias fields and descriptor torque bounds do
not become invented active corrections or bounded solver clamps.
An explicit synthetic assembly advances 20 complete frames with motor torque,
contacts, springs, wheel joints and transmission links. It publishes drive and
normal caches and moves the core; failure tests preserve all state, including
drive caches, after a late additional-phase error.
It requires explicit `Dynamics` and `Materials` implementations; the latter now
has the concrete `SelectedMaterials<Q>` owner described below. Complete selected
resource assembly and remaining drive/parent effects are still required before
this assembler can drive a selected tank; room input/snapshots do not call it
yet. No production implementation supplies empty drive/joint work.

The `motor` module separately implements Engine cache publication (`0xf7ec00`),
PointCurve evaluation (`0xf78b50`), angular torque application (`0xf7e940`),
minimum/maximum speed descriptors (`0xf7e6e0`/`0xf7e7e0`), speed/history reset
(`0xf560d0`), enable transitions (`0xf7f1c0`) and accepted-step compensation
(`0xf7f040`). Native audits compare 256 cache/torque/limiter cases and 128
accepted motor steps by exact same-host bits in debug and release. The motor
is a rotating body; none of this substitutes a chassis traction force for a
missing transmission. External phase owners can publish the post-step tail
without integrating the motor twice. `gameplay_ready` remains false.

`motor_limits` now implements Tank `0xf9159d..0xf9182c`, including the actual
selected-mode helpers `0xf857b0` and `0xf90fe0`: gear-specific engine/vehicle
limits, requested-direction and cruise-control adjustments, overspeed torque production,
soft-then-hard or gear-3 hard-only call order and the final minimum-speed row.
The direction adjustment retains the original x87 PC53 divide/multiply before
its single float32 store. Additional preparation bypasses every limit row.
`tools/audit_native_motor_limits_0922.py` captures 768 cases against original
instructions and both original selector helpers. It records refresh, virtual
control, torque and row calls at their reviewed boundaries; it does not execute
parent preparation, chassis pose work or native integration. All captured
arguments and order match in debug/release.

The input at Vehicle `+0x10` is `cruiseSignals`, not effective movement:
`0xf52bc6..0xf52bcf` copies physics `+0x4c` (property getter `0xf54340`) there,
while `movementSignals` (`+0x48`) goes to decoder `0xf85a30`. Bit 0 halves the
limit; any other cruise takes at most a quarter of it and 1.39 m/s. An earlier
reading passed the held keys here, so plain forward drove at half speed. That the
client's flags 16 and 32 become cruise bits 0 and 1 is an inference: the server
code which splits them is not in the client.

`motor_phase::State` owns refresh before control planning (idle inclusion uses
the old gear), torque after planning (compensation uses the new nonzero gear),
limit rows before chassis rows, separate soft/hard caches and the accepted
motor tail. It captures pre-integration speed and publishes compensation from
the actual hard-row cache, then clears force/main buffers without integrating
again. Duplicate produce/accept calls are contained. A failed selection or
cache lookup publishes neither partial body changes nor partial rows/state.
Phase-producer acceptance now has mutable staged bodies so this native cleanup
belongs to the accepted substep and rolls back with a later phase failure.
The synthetic machine control path composes this owner for all movement cases;
late-phase rollback includes its pending state, buffers and caches. Focused
tests check a single history-slot advance, real limiter-cache publication and
the additional-preparation row bypass. Effective selected resources, parent
preparation and native additional-body/helper eligibility remain caller
contracts; this is not a playable selected vehicle or native-world acceptance.

The Tank control planner at `0xf8f6e0` and reversal guard at `0xf91270` are now
implemented in `drive_control`. The audit executes original movement decoding,
gear selection, speed/reversal guards, idle PointCurve sampling, side setters,
brake reset and motor disabling against private native state. Only the selected
ground-record lookup is supplied as a resource input. All 1,024 plans match by
exact bits in debug/release, including blocked vehicle states, low/threshold
power, raw high input bits, opposing translation, on-spot counter-rotation,
inverted bounds and asymmetric brake latch/timer state. The consumer applies
motor disabling through its genuine speed/history setter; held input does not
repeat a changed-input restart. Invalid output changes no control/motor/body.

Wheel brake resistance at `0xf8738d..0xf87448` now produces bounded ordinary
angular core/wheel rows before other wheel drive work. All 128 native admission
and descriptor cases match; a physical test distinguishes limited braking from
an instantaneous stop. Transmission/control records are prepared before wheel
rows, with motor links still appended after chassis rows.

The machine also publishes warm-cache grip bounds before the first sweep,
reusing the audited `0xf89090` arithmetic through `TrackChassis::grip`. The
existing intermediate callback still publishes report loads and current-cache
bounds. New contact identities supply zero warm normal caches. Previously the
first sweep saw wide tangent descriptors; this missing `0xf899f0` publication
destabilized the synthetic pivot experiment. Regression now checks finite
tangent bounds before solving and advances 20 frames for each direction,
opposite pivots and neutral. The chosen synthetic axle span permits lateral
skid; these tests do not prove stock settings, remaining drive torque effects
or actual Windows handling.

The `wheel_resistance` tail at `0xf89bb7..0xf89dbd` multiplies by Chassis `+0x14`,
the ground category factor stored by `0xf82145`. An earlier reading took it for the
time step, which made rolling resistance a hundred times too weak. The tail consumes each
current wheel's warm normal cache before integration. It runs only on a
contacting wheel with an exactly zero side brake; positive and negative
nonzero brakes both bypass it. It preserves the raw direction-dependent
normal/axle slope ramp, strict current-core-up-Y threshold, unclamped upper ramp,
absolute cached load and native float32 grouping. Without wheel `+0x4a0`,
it accumulates physical axle torque opposing current spin (including the
negative-zero stationary sign); otherwise it replaces that existing row's
bounds without changing its cache or inventing a lock constraint.
`tools/audit_native_wheel_resistance_0922.py` compares 390 native cases,
including constant and descriptor-backed normal-cache reads, both output
branches and threshold equality. The audit seeds explicit runtime globals
only in private emulated memory; it does not establish stock global values.
The machine obtains selected resistance fields from its shared `Materials`
owner and owns the lock-row reference itself. It applies the
effect before wheel joints; new contact identities cannot reuse old loads.
Effective resource/global assembly and complete parent/helper ownership remain
required; this is not stock handling evidence.

Six added native cases cover flat contacts, negative core up-Y and observed
zero-span slope globals. The division produces NaN, then original MAXSS picks
its second operand +0; the final scale is one. Rejecting that intermediate
NaN previously terminated prolonged development turns as UndefinedResult.
Rust now preserves this selection while still rejecting nonfinite final torque
or bounds. Both lock-row and torque outputs match the original instruction
captures. This numerical correction does not stabilize the tank.

The original controlled MS-1 profile retained common suspension placeholders:
bodyHeight 2.5, stiffness0/1 1 and a five-metre axle span. A strictly flat test
reproduced core roll about 33 degrees at two seconds and 56 at four seconds;
helper roll was also large. The working Python server already derives a
descriptor-sized suspension in `vehicle_physics.derive_suspension_params`.
`copied_suspension` now ports its ordinary shipped-client setup and applies it
in `selected_ms1_profile` before native mode configuration. Height and clearance
come from loader geometry, the five axles from the existing track-length law,
spring stiffness/damping from mass and static compression, inertia factors from
the existing [1,1,1.8] setting, and gravity from the existing 1.25 factor. Native
linear spring fields receive one kg-to-tonne conversion; the quadratic field
is zero because the reused spring law is linear. The source's progressive
bump-stop, force cap, reduced contact integrator and optional server-only
refinements are not ported by this setup. The independent Rust constraint
solver remains responsible for forces and contacts. This is not retail tuning
parity or a replacement of that solver.

`audit_copied_suspension.py` executes the existing repository function and its
helpers with explicit descriptor geometry and an already resolved mass boundary.
Eight retained fixtures match in Rust to the documented double-precision
tolerance. The checked-in profile is fenced to those same derived settings.
`tank::handling_tests` now runs ordinary CI coverage for held neutral, forward,
both pivots and both diagonals for ten seconds each on a horizontal heightfield.
The updated resource-backed profile passes too, with maximum core roll about
3.3 degrees. The optional explicit-profile test still requires
`WOT_0922_TANK_PROFILE`. No new fitted coefficients or changes to the approved
ground model were needed. On 2026-12-29 the user reaffirmed the previous day's
Windows playtest result: the Rust MS-1 tracks work and the tank is stable.
This accepts the reported track-animation and turning/roll fixes, without
claiming complete retail handling parity or gameplay readiness.

Selected motor composition now lives in `selected_drive::State`: input
publication and the `0xf85975..0xf85981` turning timer precede parent helper
preparation and the pre-planner flag snapshot, release timers consume
solver dt, motor refresh precedes side planning, and selected limits/torque
follow it. `motor_limits::Settings::read` joins the reviewed Vehicle, Engine
and Chassis fields from the same configured mode. Deferred construction uses
its immutable configured-mode snapshot through `drive_settings`.
`selected_dynamics::SelectedDynamics<P>` implements the machine boundary while
requiring a separate `Parent` for uncompleted force/helper production and
additional eligibility; it has no empty default implementation. Primary
acceptance consumes the motor tail once, while additional acceptance belongs
only to the supplied parent. Synthetic composed tests cover two primary
substeps, explicit additional helper integration and rollback after late failure.
This is a selected motor adapter, not complete stock Dynamics construction.

`selected_parent::State<A>` now implements its primary parent contract, using
the existing native full-vehicle COM kernel and original selected core/wheel
masses. `selected_helpers::State` registers Anchor/Gimlet/Rail rows and applies
their initial callback limits before any sweep. It owns independent caches,
clears inactive handles, prevents duplicate preparation/acceptance and stages
all publications. Current contact bits and raw longitudinal profile values
(`wheel +0x3b0`, from `0xf80065`) are rebound for the later callback. They are
distinct from report load `+0x3a0`, velocity-scaled grip and `+0x38c/+0x390`.
The normal-mode source is explicit: `0xf85c9f..0xf85cc9` selects `modes.normal`
before reading Anchor/Gimlet/Rail constants, even for another selected mode.
Selected mass, geometry, mode scalars and yaw fields retain their own readers.
The yaw assignment block `0xf88972..0xf88ae7` maps force, stiffness, damping,
precise restitution, dampingYawDist and preciseYawDist to `+0x1bc..+0x1d0`.
`audit_native_selected_helpers_0922.py` joins the original admission/descriptor
and callback oracles; all 192 initial limit/admission compositions match exact
bits. It supplies explicit normal/selected settings and snapshots, without
allocators, registration, integration or a game process. Synthetic machine
tests exercise two successful primary frames and rollback after late failure.
`selected_additional::State` implements the mandatory final-body component;
`selected_dynamics::Concrete::selected` joins it with the primary owner and
rejects motor/helper aliasing. It requires effective sway settings, mounts,
eligibility flags and the runtime zero vector. These inputs have no guessed
defaults and do not assert complete stock-resource or Windows acceptance.
`SelectedConstruction::dynamics` joins this concrete owner, the constructed
motor state and one shared set of selected wheel mounts. Fixed storage places
motor/helper after the ten wheels. Its initial helper follows `0xf91170`
through `0xf6fb90/0xf6fbf0`: copy the current core physical state and reseed
saved poses, preserve core last dt/ring/counter/split, clear forces/main and
replace every current/saved velocity with the explicit global vector. It does
not create an independent guessed mass/tensor or borrow a new helper pose.
The original copy/reset composition matches all 192 same-host captures; a
separate lifecycle regression covers a nonzero ring/dt and copied split state.

The final owner follows `0xf58462..0xf584c0`: either entity `+0xb8` or `+0x38`
skips work; eligible helpers prepare fresh rows after the last primary step.
`additional_pose` matches `0xf8e085..0xf8e34e`, including negative zero in the
near-zero angle branch, FPATAN, rotation about old helper up, current core
center and angular projection using the NEW rotated up row. Setter `0xf80870`
replaces all saved motion lanes and clears last dt `+0x1c0`, while preserving
the ring position, buffers, local tensor and normalization count `+0x1d8`.
The original pose/history oracle matches all 192 same-host captures.

`additional_rows` follows `0xf8e5f0`, `0xf8ebd0` and the three translation
locks in `0xf8e34e..0xf8e5c8`: yaw lock, optional pitch/roll bounds, ten spring
rows, then translation. The angular descriptors use the one-body bounded
bucket even with storage flag 2 (`0xf7240c..0xf7241e`); surface selection tests
correction kind at descriptor `+0x44`, not storage `+0x5c`. Mount transform
`0x11c3bdc` imports D3DXVec3Transform, matching the existing affine kernel.
Spring planes retain raw provider point/normal before contact admission and
normal policy; proximity-only hits are valid planes. No hit uses `0xf803a0`
with current wheel center, core up and radius plus effective collision extend.
The scalar audit executes original angular descriptors and spring tails,
including normal adjustment, fallback plane, stiffness branches and correction
terms, while excluding allocation, mode copies and registration. All 512
cases, including strict angle-threshold neighbors, match exact bits on the capture host. Included captures use a geometry
tolerance because RSQRTSS estimates may differ by CPU.

Effective sway fields are native Vehicle mode `+0xb8..+0xd0`. Constructor
`0xf9079c..0xf907de` supplies initial values; `0xf8fd60` reads base settings,
shape (`+0x94..+0xb0`) and siegeModeAvailable (`+0xb4`). The implementation
requires explicit effective fields for generic/resumed owners. Fresh selected
construction now uses a separately labelled `ModeConstruction`: these fields
retain their original constructor values after the reviewed dictionary reader.
Python projection keys are not treated as consumed native values, and this
does not establish the effective state of an already running game world.
Acceptance `0xf8b7e0` publishes six base and ten wheel caches, clears absent
pitch/roll identities, integrates only the helper and clears its forces/main.
Primary force reset now excludes this body, including skipped final phases.
Composed tests cover two frames, skipped first pass, both eligibility guards,
cache clearing, duplicate lifecycle calls and whole-frame rollback after a
last-wheel additional failure. This completes the concrete selected Dynamics
phase owner with explicit inputs; resource export, full world/vehicle assembly,
LAN integration and native Windows handling remain separate requirements.

Brake-factor ownership correction: `0xf89256..0xf89297` loads effective raw
globals `0x1a5ba00/04`, then independently selects each side's coefficient
using the CURRENT control `+0xc` flag. The old machine copied a configured
already-selected pair and could retain stale values after a side plan changed.
`machine::Settings::brake_factors` now requires separate raw braked/released
values, and every substep selects the pair after planning and before initial
grip limits. Unused factors retain the consumer's branch-specific validation.
The native callback audit now also captures 128 selections with explicit SSE
inputs supplied after the two global loads; the image is never modified and
this does not establish effective stock overrides. Signed zero and all four
flag combinations are covered. The composed two-substep regression alternates
the braked side, starts with a stale NaN pair, and executes both first-boundary
callbacks successfully with the current coefficients.

Publication-order corrections: `0xf89792` calls wheel reset `0xf80760` before
acquisition. Reset clears `+0x38c/+0x390` and restores `+0x3b0=1`; the earlier
parent helpers have already consumed previous values. TrackChassis callbacks
still preserve their supplied inactive values, but those values are zero after
reset. Skipping the first solver pass preserves the old `+0x3a0` report loads;
the machine now initializes callback loads from memory instead of an empty list.
Finally, helper/planner `0xf96860` lookups use current mode records under the
retained material/category identity, even if failed point queries preserve the
older record copied at Chassis `+0x68`. Regression changes the mode record,
retains the cached ground after an unsuccessful query, and checks fresh helper
selection. Cached ground remains authoritative for its existing wheel consumers.

The machine now retains wheel `+0x3a0` first-boundary report loads separately
from final row caches. Parent preparation receives the previous accepted
callback's loads; current callbacks replace them only with the accepted frame.
The regression checks delivery between substeps, final publication and late
rollback. Native Anchor/Gimlet side sums read these stored loads, so rebuilding
them from the later final solver impulses would cross the publication boundary.

`helper_rows` implements Anchor admission and its forward surface descriptor
at `0xf96f46..0xf97085`, plus Rail's lateral descriptor at
`0xf977d3..0xf97911`. Anchor requires the native idle/motor/control predicate
and absolute float32 Y+X+Z forward speed strictly above `0.0001`. Its power
threshold is `0.001`; disabled motors bypass the power field. Rail starts from
the current full-vehicle COM and, unless Vehicle `+0x610` is set, subtracts
`up * (wheelPenetration + clearance) * comFrictionYOffs` in native grouping.
`audit_native_helper_rows_0922.py` runs these original instruction ranges in
bounded read-only-image emulation, supplies the explicit virtual idle result,
and stops before registration/allocators/callbacks. All 384 descriptor cases
match exact bits. The included captures cover ordinary and non-axis-aligned
frames. Initial callback bounds and complete selected helper construction are
outside this audit.

Gimlet row construction (`0xf974c4..0xf97774`) is separately implemented by
`helper_rows::gimlet`. Disabled motor, any brake, the virtual idle predicate or
Vehicle mode 2 suppress the row. The ordinary branch loads ground-record
`+0x24` through `0x9e7430`, multiplies the selected Chassis category factor,
then helper push, input-dependent sign and solver dt in native order. It reads
the helper push fields only while turning. Hull-aiming admission uses
Chassis `+0x111/+0x118`, mode `+0x1cc`, and Vehicle `+0x730`. Its direct branch
uses mode `+0x1d0/+0x1c8`; its softened branch uses separately narrowed
stiffness/damping/fullMass, the dt-scaled spring term and reciprocal sum.
Both aiming branches bypass ordinary material lookup. The resulting angular
row uses the current core up axis, position correction with zero deadzone,
the independent helper cache and initially zero bounds. The original code
registers the row and immediately invokes the helper callback; that initial
bound publication remains required before any solver sweep.
`audit_native_gimlet_row_0922.py` compares 384 exact descriptor cases, including
inactive admission, ordinary movement/pivot signs and both aiming branches.
Only the virtual idle result and selected material pointer are supplied;
the native yaw predicate, material field load and arithmetic execute unchanged.

Static wheel-lock construction at `0xf87452..0xf874e0` is now implemented by
`transmission::lock_row` and owned by the machine. Positive numeric side brake
selects the separate core/wheel brake; otherwise turning (`+0x137`), low forward
speed (`+0x139`) or explicit runtime `0x2131b14` admits a static angular row.
Contact is not an admission guard. The row starts with zero bounds, correction
kind zero, bounded storage and the wheel's independent `+0x49c` cache.
Its `+0x4a0` handle receives the audited resistance bounds for a contacting,
exactly zero-brake wheel. Negative brake can admit a lock but bypasses that
bound update. The machine publishes the current lock row's cache, or zero if
no row was produced, and preserves state during whole-frame rollback. All 256 native
admission/descriptor cases match in debug/release, including signed-zero and
negative brake, each flag combination, independent sides and absent contact.
The audit `tools/audit_native_wheel_lock_0922.py` runs original initialization
and stops before native row preparation. A composed physical test confirms
bounded spin reduction with contact and no additional braking in the air,
including an old nonzero cache. Synthetic machine motion still does not prove
stock control settings or Windows handling.

The contact-slope tail `0xf874f9..0xf87649` and selected material triplet helper
`0xf969d0` now feed one shared Chassis forward row (`0xf86bb0`). Core forward
velocity chooses slope/bound direction; both configured threshold comparisons
are strict. A positive narrowed coefficient creates the row even with zero
warm load. Contributions accumulate in wheel order into that one row's bounds.
`0xf82150` supplies its anchor from current wheel positions weighted by their
original body masses; neither the core center nor inversion of rounded inverse
masses reproduces this contract. `WheelSettings::body_mass` is mandatory, and
the contact material provider supplies the actual selected triplet without a
guessed native material-ID mapping. The machine owns the shared `+0x13c` cache.
All 384 native COM/selector/contribution/row cases match in debug/release.
The audit captures surface-row preparation, while executing original row
binding and subsequent additions; no native world or allocator runs.

Source ownership correction: Chassis `+0x94` points to the current core frame.
Its `+0x14` is the up-axis Y component, not an Engine mode scalar. This source
is now derived from the core pose for both wheel-resistance and shared-slope
calculations. The older `engine_field_14` input was incorrectly named and
owned; the arithmetic corpus alone could not establish its producer.

Cache publication correction: `0xf78b00` copies a current row's scalar and
clears its handle; with no current handle it writes positive zero, even if an
old scalar was nonzero. Vehicle `0xf84000` applies it to transmission records
and both Engine limit caches; wheel `0xf7f99b..0xf7fa34` applies it to normal,
spring, joint, axle, lock, brake and tangent caches. Chassis `0xf86ce0` also
publishes the shared forward row. This supersedes the earlier assumption that
an absent drive/motor/lock row retains its old cache. Rust's common
`solver::cache::publish` now clears absent motor, drive, brake, lock, optional
joint-limit and shared-row caches. The 128 native publication captures cover
both owner dispatch fragments, existing/inactive handles and signed zero;
all match in debug/release. Machine tests check disabled rows with nonzero old
caches, live core tilt, weighted anchors and current-contact warm loads.

Selected chassis materials now have an explicit conversion boundary in
`material_settings`. The `0xf830d0` record schema requires all ten named scalars;
`0xf83340`/`0xf968d0` install contiguous groups as soft/medium/firm in 120-byte
records. `0xf96860` uses `0xf600d0`'s explicit runtime effect-material map,
falls back to group zero for an invalid mapped index, and selects soft for
category 3, medium for 2, firm otherwise. This is separate from contact kinds
1/2/3 (terrain/static/dynamic), which select mode grip and resistance profiles.
Raw BSP material IDs are not converted by assumption.

`0xf788b0` inserts the second configured grip point before the first, without
sorting; it drops the first configured point only when squared distance is
strictly below float32 `1e-8` at `0x14d6300`. The contact consumer
`0xf8000d..0xf800ba` uses the stored final x, not peak x, to choose curve sampling
versus scale 1. The machine now recomputes both scales from the current contact
normal before slip, overriding stale provider scales. Wheel resistance settings
join selected rolling friction and wheel radius with four explicit runtime
globals; image defaults are not substituted.

All 744 original table-installation, mapping, selection, curve-construction and
contact-consumption cases match exact same-host bits in debug/release, with
28 captures in ordinary tests. The audit replaces vector append with bounded
private storage; Python dictionary lookup, numeric extraction, allocation and
native world execution are excluded. Rust tests cover incomplete/noncontiguous
groups, narrowing overflow, profile shapes and explicit settings joins. Complete
effective stock grounds and native hit identity are still required. The narrow
vehicle exporter and development physics model do not prove those inputs;
selected-machine construction and Windows gameplay acceptance remain open.

The shared Chassis ground owner at `0xf81ff0` counts wheel `+0x3f0 == 1`,
independently of active flags and other contact classes. The TrackChassis vtable
slot `0x174dd28` points to `0xf82aa0`, which reads selected mode `+0x19c`.
The reader initializes that field to five at `0xf823b1` and rejects another
value at `0xf82a31`. The unsigned branch at `0xf82072` selects material 105/firm
when the terrain count is below five; otherwise provider slots +0x18 and +0x1c
query material and firmness at current core frame X/Z. Failure of either query
retains all prior selected-ground fields. Success clamps the signed firmness to
1..3, selects the mapped record, copies all ten scalars into Chassis +0x68 and
loads factor +0x14 from the explicit Chassis category-factor array.

`material_settings::GroundOwner` preserves that shared record and factor.
Its material/resistance consumers reuse the cached ground on a failed update,
even after a mode/map change; contact grip/slope profiles still come from the
current mode. Explicit one-shot `ChassisMaterials::material` projection is not
a replacement for this lifecycle. Rust contains failed table selection and
nonfinite consumed factors atomically instead of publishing a partial update.

All 384 original counting/threshold/query-admission/clamp/selection/copy cases
match exact bits in debug/release; 28 captures run in ordinary tests. The oracle
executes the actual threshold initializer/helper and material selector/map,
with wheel acquisition/control and the two point-query callbacks supplied as
boundaries. It does not prove terrain point-material lookup, dynamic contacts,
world traversal or machine-provider integration. State-retention tests also
check current-mode profiles with old ground coefficients and failed updates.

The compiled-scene point provider is now established separately. WG creation
calls `0xf64730` at `0xf48a72`, stores its result at +0x7d4, and forwards that
provider through `0xf4fe8d` to Tank creation. `0xf8abe9` stores it in Vehicle
+0x1b0; `0xf90345..0xf90351` installs it in Chassis +8. For the compiled-scene
factory branch, `0xf6479d` assigns vtable `0x174d088`. Slots +0x18/+0x1c point
to `0xf5f740`/`0xf5f6e0`, whose diagnostics explicitly name
`SceneObstaclesCollider::getTerrainMatKind/getGroundType: UNIMPLEMENTED`.
Both methods return false and leave output words untouched, independently of
coordinates. Thus original shared-ground selection retains its prior record
when at least five wheels are terrain class; it does not sample heightfield
textures or substitute a material name for that backend.

`SceneGroundQueries` implements that concrete failure contract, not a generic
missing-resource fallback. `GroundOwner::native_initial` reproduces constructor
`0xf81380`: category 1, material 105, factor 1, and the ten initial ground
scalars at Chassis +0x68. These are creation values, not effective selected-tank
configuration. Never reset to them after unsuccessful queries or mode changes.

All constructor words, 128 original direct point-query cases and 256 composed
owner cases match in debug/release; ordinary tests include 16 point calls and
18 composed captures. The audit verifies factory/forwarding/vtable anchors and
executes actual point methods, constructor and owner instructions. Only
diagnostic emission and the previously separated wheel acquisition/control
boundaries are replaced. No allocator, scene traversal or game process runs.
Other provider implementations, complete selected settings and selected-tank construction
remain separate work; no Windows driving-feel acceptance is implied.

The machine now composes the shared-ground owner through
`material_settings::SelectedMaterials<Q>`, including `SceneGroundQueries`.
Every primary preparation acquires all contacts before material selection and
control planning. Native `0xf7f4a0` initializes wheel +0x3f0 to zero; accepted
projection at `0xf801af` replaces it. The reset at `0xf807ad..0xf8080b` clears
active support and wheel factors without clearing +0x3f0. `WheelMemory` therefore
retains a separate last contact kind when its contact identity/caches are lost.
The native terrain/static provider flags establish current classes 1/2; raw BSP
material indices do not supply those classes or a guessed ground ID.

`Materials::prepare_ground` receives core position and all retained wheel
classes, and returns the shared snapshot passed to primary/remaining-wheel
dynamics. Its cached factor +0x14 is distinct from planner input +0x18;
ground-record +0x24 remains rotationFactor. Slip and wheel resistance consume
one selected record. Resistance settings have moved out of `WheelWork` into
the material owner, and are requested only for supported zero-brake wheels.
The frame stages mutable materials and their query state alongside bodies,
dynamics and wheel memory, publishing them only after every phase succeeds.

Synthetic integration tests check selection before planning, current grip
coefficients and lock-row resistance, retained terrain classes without support,
replacement by static classes across the threshold, and state persistence after
point-query failure. Early query errors and late additional-phase failure roll
back both primary substeps, including material/query state and contact classes.
These are composed Rust checks; the isolated native corpora still establish
their documented kernels, not full native world or Windows gameplay parity.

For continuation, the focused machine regression entry point is:

```bash
cargo test --manifest-path server-rust/Cargo.toml --locked --lib machine::tests
```

The completed material integration was checked with formatting, all-target
Clippy with warnings denied, the full debug test suite, and release library
tests with the full material-profile, shared-ground and compiled-scene reference
corpora. The pushed implementation's Rust CI also passed. Recheck the current
commit before reusing that evidence for a later change. No game was launched;
selected stock settings, selected Dynamics construction, full world ownership
and Windows driving behavior remain outside this acceptance.

Material identity metadata now follows `scripts/common/material_kinds.pyc`'s
original `_init`. Its stock resource is `system/data/material_kinds.xml` in
`misc.pkg`. Each record requires a nonnegative unique int32 ID and nonempty
unique name; optional ground strength is firm/medium/soft and optional effect
material is one of ground/stone/wood/metal/snow/sand/water. Effect lists retain
XML order. The initializer first installs `default: [0]`, then overwrites the
name water with ID -100, adds its effect index 6 and replaces the water effect
list with `[-100]`. Existing resource water IDs keep their own effect-index
entries; these assignments are not a generic unknown-ID fallback.

`tools/bake_material_kinds_0922.py` projects that stock XML, preserving plain
and type-5 packed base64 strings. `material_kinds::MaterialKinds::read` validates
the explicit resource identity and publishes complete maps atomically. The
seven named indices feed the existing selected-mode ground projection without
an invented material-name table. These metadata IDs, ground strengths and effect
indices do not establish BSP-to-native contact identity or the effective native
ground-map override. The synthetic signed water ID cannot be cast to its unsigned
0..255 domain. Complete chassis ground coefficients remain unavailable in the
narrow client vehicle resources and must not be manufactured from this metadata.

All 257 original `_init` bytecode cases match in debug/release, including the
installed resource's 94 records; 28 synthetic captures run in ordinary tests.
The oracle supplies DataSection scalar results and records XML errors at their
raise boundary; it does not import client modules or execute native ResMgr.
Python tests cover packed base64 words, missing scalar boundaries, ambiguous
fields and incorrect scalar types. Rust also checks resource identity/size,
structural errors and the join into `vehicle_modes::update_config`.

Velocity-dependent scale production at `0xf88e90` and its directional ellipse
at `0xf967a0` now run in `slip::Parameters`. Current physical velocity at the
contact point is `linear + angular cross arm`, projected onto the stored
unnormalized/normalized tangents in their original order. The fixed branch,
strict `0.01` slip-sum threshold, dominant-axis ellipse, lateral blend, both
owner/side boost predicates and per-wheel material scales retain native
float32 grouping. All 384 captured cases match in debug/release; the synthetic
machine movement checks exercise both policies through actual contacts and
solver limits. Material providers supply raw selected fields and live flags,
not precomputed final scales. Those inputs and actual material-ID composition
remain explicit required ownership, with no guessed default mapping.

`tools/bake_vehicles_0922.py` reads default-mode definitions advertised in each
nation's `list.xml`, plus the corresponding `components/*.xml` shared tables.
Missing/unsupported definitions remain explicit unavailable records. These are
definition records, not proof of usable visual/collision resources or a complete
mounted compact descriptor. No generated game data is committed.

Reviewed #1513 bytecode in `scripts/common/items/vehicles.pyc`:

- `_readInstallableComponents` lines 3576–3599 resolves `shared` through cached
  shared descriptors and local definitions through their own readers. The local
  engine/chassis/default readers do not change the exported drive fields.
  `_readTurretLocals` can replace a shared turret's available gun list; preserve
  that list when resolving compatible gun choices.
- `VehicleType.__init__` lines 2115–2116 multiplies both speed limits by
  `component_constants.KMH_TO_MS`, exactly `0.27778`, rather than dividing by
  3.6. `_readEngine` line 4183 multiplies source power by `HP_TO_WATTS=735.5`.
  `_readChassis` line 4002 applies `math.radians` to the traverse rate; lines
  4017–4021 preserve the ordered three-element terrain resistance vector.
- `_readTurret` line 4556 uses `readNonNegativeFloat` for mass: zero-mass
  casemate turrets are legal. Chassis, engine, gun, hull, fuel and radio masses
  use positive fields. `_xml.readPositiveFloat`/`readFloat` call the native
  DataSection `readFloat`; `readVector3` calls DataSection `readVector3`.
  Exported resource scalars/vectors are normalized to float32 before Python
  binary64 unit conversion. Native DataSection parsing bit parity has not been
  independently exercised by this audit.
- `VehicleDescriptor.__computeWeight` lines 1646–1664 sums hull, chassis,
  engine, fuel tank and radio, then each `(turret + gun)` pair. Optional devices
  subsequently apply their weight fractions/additions and load changes. The
  Rust query deliberately supports bare modules only, preserving summation order.

`bare_vehicle_query_v1` exposes these partial parameters from an explicit
selection. It rejects incompatible modules and turret-slot counts locally;
it does not choose a replacement, apply crew/equipment, switch siege mode,
apply `xphysics` overrides, or instantiate vehicle motion. A parsed definition
does not bypass the existing unusable-art blacklist for future game integration.

`tools/audit_vehicle_mass_0922.py` runs the original CPython 2.7 mass-composition
code object with private attribute-only module objects and an empty equipment
list. It imports no client module and launches no game. Its optional Rust corpus
compares all module choices while varying one slot at a time. That proves mass
composition from supplied component numbers, not independently decoded fields,
the native DataSection boundary, complete descriptors, suspension or dynamics.
REA package inventory `ev_e45dac9b40508b3266c8bc20cadf01db3b3a75d18502ff2c170e170183be3e28`
identified the shipped package; instruction inspection used the pinned Python
2.7 code objects, separately from that static archive inventory.

The v2 catalogue also preserves the client-side detailed projection, separately
from bare-module SI parameters. `VehicleType.__init__` lines 2311–2319 routes
the cell application through `_readXPhysics` and ordinary game clients through
`_readXPhysicsClient`. The latter selects `physics/detailed/engines` and
`physics/detailed/chassis`, returning flat `engines`/`chassis` dictionaries.
`_xphysicsParseEngineClient` lines 4511–4516 reads `smplEnginePower` with NaN
as its missing sentinel and rejects the sentinel. `_xphysicsParseChassisClient`
lines 4504–4506 retains only `grounds`; `_xphysicsParseGroundClient` lines
4492–4500 selects `medium/rollingFriction` when `medium` exists, otherwise
direct `rollingFriction`, and rejects a missing NaN value. It does not read a
wheel layout, spring stiffness or body inertia.

`client_physics_query_v1` resolves this projection only for installable engine
and chassis names. Original model power units and material names are preserved;
no claim that this power is bare engine watts is made. Missing projection,
engine or chassis entries cause local query errors with no generic-power or
friction substitution. Existing bare-module queries remain available when
projection data is unavailable. The optional resource corpus checks projection
coverage for every mass selection, but this does not independently audit its
native DataSection parsing. Full `_readXPhysics`/`configurePhysicsMode` assembly,
surface-material mapping and dynamics remain required for autonomous driving.

## Standalone Rust scalar chassis kernels

The exact `scripts/common/physics_shared.pyc` contains
`g_defaultTankXPhysicsCfg` (source lines 161–367), not merely references to
missing external XML. `tools/bake_physics_0922.py` locates its 43-section literal
initializer and evaluates only maps, tuples, constants, reviewed names and
the original pure `_cosDeg`/`_sinDeg` helpers. It does not import/execute the
client module. Unexpected initializer opcodes or calls fail closed. The
dictionary is retained as data, not treated as an assembled native configuration.

The scalar port follows these original functions:

- `linearInterpolate`, lines 847–855: subtract/divide, clamp to [0,1], then
  multiply/add in the original order; mass endpoints are intentionally reversed.
- `_computeSuspCompression`, lines 874–882: interpolate from 60 tonnes/0.85
  to 30 tonnes/0.88. `initVehiclePhysicsClient` line 732 first multiplies the
  descriptor's kilogram mass by `WEIGHT_SCALE=0.001`.
- `_computeTrackLength`, lines 885–895, and `_computeHardRatio`, lines 898–905:
  interpolate over clearance/length; track-length ratios run from MAX to MIN,
  while hard-contact ratios run from MIN to MAX.
- `initVehiclePhysicsClient`, lines 734–737: clearance starts at
  `(hullPosition.y + hullMin.y) * CLEARANCE`, then clamps to
  `[CLEARANCE_MIN * chassis_height, CLEARANCE_MAX * chassis_height]`.
  Static carrying-spring length is clearance divided by suspension compression.

The exporter writes independent reference results by executing only the reviewed
original scalar code objects with controlled globals. Opcode/dependency fences
exclude module imports and native calls. Rust debug/release comparisons require
exact binary64 values; they do not exercise native vector arithmetic or the
rigid-body solver. The retained package identity matches the archive inventory
recorded above.

`chassis_geometry_query_v1` combines mounted bare mass with explicitly supplied
geometry. Responses identify `geometry_source: query_input` and scope
`native_scalar_helpers`; they are not authoritative native model bounds, a tank
spawn, a support/contact verdict or a suspension-force integration. Full native
collision bounds, descriptor-specific configuration assembly, hull aiming,
surface mapping and the rigid-body solver remain separate unresolved boundaries.

## Standalone Rust authored chassis bounds

`tools/bake_vehicle_geometry_0922.py` resolves each default-mode hull and chassis
`hitTester/collisionModelClient` through its `.model` `nodelessVisual` reference,
checks the processed visual's root transform is identity, and reads the
associated `.primitives_processed` `bsp2` faces. Explicit primitive-resource
overrides and unsupported transforms fail locally rather than being guessed.
Finite nondegenerate authored triangles establish the component-local AABB;
render vertices, visibility boxes and visual AABBs are not proxy inputs.

The source chassis offset comes from `hullPosition`, which `_readChassis` in
`scripts/common/items/vehicles.pyc` lines 3990–3991 reads with `_xml.readVector3`
and stores on the chassis descriptor. Shared-component resolution follows the
already reviewed default-mode reader. Vector data preserve float32 resource
values widened to JSON numbers. Missing resources and retired R00_Placeholder
models remain explicit unavailable records per hull/chassis. Identical package
duplicates are accepted; conflicting payloads have no guessed precedence.

`vehicle_chassis_query_v1` validates every selected bare module, uses the
server-owned BSP bounds and hull offset, and applies the scalar chassis helpers.
It accepts no geometry dimensions in the command. Responses label the source
`authored_bsp_bounds`, expose source model paths/triangle counts, and retain the
scalar-only scope. Resource failure affects only that query.

The local corpus exercises all mass-reference module selections against real
geometry resources, including unavailable cases. It does not compare against
`WGBspCollisionModel.getBoundingBox`, native DataSection/vector arithmetic or a
moving rigid body. BSP-derived bounds are not asserted to be the native loader's
exact padded bounds. Turret/gun presentation, complete vehicle collision and
suspension contact/force integration remain unresolved boundaries.

## Standalone Rust chassis collision candidates

The regular client footprint follows `physics_shared.initVehiclePhysicsClient`
lines 802–805: `stepZ=trackLen/(pairs-1)`, `begZ=-trackLen*0.5`, and left/right
X at `-/+width*0.45`. The exact module defines both NUM_SPRINGS_LONG and
NUM_SPRINGS_NORMAL as five (lines 44–45). The Rust prototype expresses these
five pairs at scalar clearance in the model frame and traces for the computed
spring length along negative local Y. YPR transforms follow the repository's
reviewed `tank_collision.pose_axes` rotation order.

This is a standalone model-space probe pattern. Native lines 806–823 instead
construct float32 mount vectors in the COM-relative physics frame, with a
collision-box height, indent and hull-aiming branches. No bit-equivalent native
mount coordinates or hull-aiming behavior are claimed by this probe API.

`chassis_probe_query_v1` requires terrain coverage resources and resolves every
module and BSP bound on the server. It accepts only an explicit diagnostic pose,
not spring dimensions. Each probe uses the combined static/terrain scene;
`hit`, `clear`, `unknown_terrain` and local `query_failed` remain distinct.
One missing tile or failed trace cannot discard the other probes' results.
Hit sources, normals and normalized segment fractions are retained, without
interpreting two-sided collision hits as valid supporting surfaces.

Scope `five_pair_collision_candidates` deliberately does not publish a
grounded state, spring force, contact persistence or authoritative vehicle pose.
Native collision masks/material mapping, COM-vector rounding, contact patches,
spring-force integration and driving acceptance remain unresolved.

## Standalone Rust native spring arithmetic

`vehicle_preparation::center_of_mass` reproduces parent setup
`0xf858a1..0xf8596f`: multiply current core center by original core mass,
accumulate all ten current wheel centers times their original masses in storage
order, then multiply by the float32 reciprocal of selected fullMass. The
denominator is not a recomputed mass sum. `release_timers` reproduces
`0xf8969e..0xf89701`, including inactive signed zero and below-zero clamping.
`tools/audit_native_vehicle_preparation_0922.py` executes only these fenced
original arithmetic intervals against private objects; 256 COM/timer cases
match Rust bit-for-bit, with nine captures in ordinary CI. Parent helper
dispatch, core/wheel force-buffer setup and complete Dynamics remain separate.

`wheel_layout::WheelLayout` reads the five `roadWheelPositions` and
`trackGaugeFactor` used by `0xf87ee4..0xf880a1`. It preserves ordered float32
centering (`0xf82b30`), negative/positive X pair ordering, and the setup Y
expression `height * -0.5 - offset` (image constant `0x14beeb8`). Dimensions
and vertical offset remain explicit caller arguments. `world_centers` uses
the reviewed affine transform with an explicit placement frame;
`SelectedMode::construct_placed_wheels` replaces only body centers before
constructing selected wheel bodies, including their initial histories.
The generic adapter retains caller ownership of the placement frame and motion.
The original wheel constructor at `0xf7f674..0xf7f6e4` builds a translation
matrix from its explicit position argument, multiplies it by the matrix
pointed to by `Chassis +0x94` through `0xf527b0`, then assigns the body frame
through `0xf80870`. The later `0xf7f7a4..0xf7f836` block zeros angular and
linear velocity and their three retained history slots. The generic placed
wheel adapter deliberately retains explicit caller motion; it is not this
complete native creation lifecycle. The producer is now traced: Vehicle
`0xf90115..0xf90144` passes `this+0x1c8` and `this+0x308` to TrackChassis
constructor `0xf86a50`, which forwards both arguments to Chassis constructor
`0xf81380`. Stores `0xf8144d`/`0xf81456` retain them at `+0x90/+0x94`.
Vehicle `+0x1c8` is the core body, and `+0x308` is its frame at body `+0x140`.
`construct_wheels_for_core` therefore uses the current core frame and basis,
with both velocities zero. History allocation and normalization count remain
explicit; complete native construction and gameplay acceptance remain open.

`selected_chassis::Settings` supplies selected callback fields from the reviewed
reader stores: Vehicle gravity/fullMass at `0xf84720/0xf84753`, Chassis
wheelSinkageResistFactor at `0xf82681` and wheelDryFrictionFactor at `0xf826b8`.
The unconditional `0xf823b1` assignment stores five at mode `+0x19c`; virtual
slot `+0x20` reads it for the callback divisor. This is five axles, not the ten
individual track bodies. Effective impulse cap `0x1a5ba30`, Chassis `+0x48`
bound scale and raw brake factors keep separate mandatory runtime owners.

Vehicle `0xf8598f..0xf859de` and TrackChassis `0xf8971c..0xf8977c` clear forces
then subtract original body mass times selected gravity from positive-zero Y.
`gravity_forces` preserves that operation order, including signed zero, using
the original selected core/wheel masses rather than inversions of inverse mass.
The original reader-publication/gravity audit covers 256 cases with exact bits
in debug/release; it seeds narrowed source floats, excludes dictionary
conversion, and runs original force clear and scalar instructions from the
read-only image. Installed MS-1 configured settings also pass the new reader.

`selected_machine::SelectedMachine::build` now joins selected body/settings and
concrete Dynamics products with selected materials, these forces and the
callback. Body order is core, ten pair-major tracks, motor, additional helper.
Track factor identities come from selected side controls. Report/group IDs,
warm wheel memories, slope/frame identity, runtime scales, joint/aim inputs,
normal policy, helper eligibility and owner iteration counts stay explicit;
there is no Default or substitute physical profile. Construction validates
group bounds, supported static policy and runtime scales before returning any
product. Its synthetic two-frame test exercises actual scene contact
acquisition and both owner phases, then proves whole-frame rollback after a
last-wheel additional failure. Individual tracks may separate after solving;
retained contact class is distinct from current active contact identity.
`WorldSettings` validates the owner header and forwards actual frame dt to the
existing audited `OwnerTimeSteps`; no new timestep or iteration policy is
invented. Complete effective stock/creation inputs, dynamic vehicle contacts,
room/client integration and Windows handling remain outside this composition.

The separate protocol-6 `tank` owner now joins an explicit development profile
to the room. `take_tank` admits only the host, input checks owner/generation/
sequence, and release/disconnection removes the actor. Each profile supplies
physical step and work budgets; the session retains elapsed-time debt and
held keyboard state. Snapshots publish physical time and the last applied
sequence; tank-local frame failure does not stop room time or other peers.
TCP tests exercise movement, retries, stale input/generation, spectators and
host transfer. A Python 2.7 process also drove the exact selected MS-1 profile
against exported 38_mannerheim_line and received main-thread callbacks.

The new client `AvatarInput` targets exact `PlayerAvatar.moveVehicle(self,
flags,isKeyDown)` in `scripts/client/Avatar.pyc`. Original bytecode offsets
314..329 call `filter.notifyInputKeysDown`; 378..390 then send
`base.vehicle_moveWith(flags)`. The scoped Rust hook bypasses both for its
controlled Avatar and forwards other Avatars to their original implementation.
The low four WASD flags are 1/2/4/8. This code is not wired into bootstrap or
the installed launcher. `FactoryPresentation` now composes the existing
`RemoteVehicleFactory.create/error/is_ready/get/destroy` lifecycle with the
authoritative binding. It polls readiness every client frame independently of
snapshot arrivals, forwards poses while resources load, and contains load
failure/timeout or lost readiness by closing the standalone session. Native
destroy failure retains actor identity for retry, including after session
closure. The existing factory fences late resource callbacks after removal.
The optional initialized arcade camera uses the reviewed writable
`vehicleMProv` property, following the ready compound's matrix provider. Its
previous provider is restored before actor destruction, unless another owner
has already replaced the assignment. This does not initialize the stock Avatar
or select an input-handler mode. Tests cover synchronous/delayed completion,
generation replacement, camera rejection, model loss and teardown retry; a
composed test exercises the actual factory/binding with deferred resource
completion. Native startup still requires its reviewed join; these tests and
the TCP trial do not establish native rendering acceptance.

The origin now has an explicit server-side producer in `model_origin`.
`scripts/common/physics_shared.pyc` `configurePhysics` offsets 335..410 assigns
`physics.centerOfMass = Math.Vector3((0., normal.clearance +
normal.bodyHeight * .5 + normal.hullCOMShiftY, physics.hullCOMZ))` after
native configure. The first arithmetic is Python double precision, with one
native float32 conversion per component. `WGVehiclePhysics.hullCOMZ` getter
`0xf5065a..0xf5067a` selects the current chassis mode and calls `0xf82b30`:
five narrowed road-wheel positions are summed in order and divided by its
fixed five-axle count. The same reviewed mean now feeds wheel layout and origin.
Normal-mode height and selected-mode axle center are separate owners; the
creation-time COM assignment is not rerun by a subsequent mode change.

The native `centerOfMass` property routes to wrapper `+0x7a8` (getter
`0xf502c0`, setter `0xf542e0`). Output `0xf56df1..0xf56e84` copies the current
physical center from Vehicle `+0x338`, negates those stored three COM words,
rotates the offset and adds it to the output translation. The standalone
snapshot carries that configured local `model_origin_from_core`; the client
requires it and rejects geometry changes within a tank generation. It retains
the server's selected output basis for presentation, without claiming the native
wrapper's separate orientation quantization path.

`audit_native_model_origin_0922.py` executes only original CPython 2.7 bytecode
335..413 with an argument-capturing constructor, then the reviewed native
Vector3 narrowing, selected axle mean and sign-XOR slices. Executable pages
remain read-only; the game, allocators, native object construction, D3DX
transform and orientation quantization do not run. Full corpus debug/release
checks and included ordinary captures cover exact bits, including signed zero.

The wrapper's output orientation selector is now explicit. Reader
`0xf84add..0xf84afb` reads the exact key `enableSabilization` into Vehicle mode
`+0x88`; fresh construction `0xf9072d` initializes it true. Output
`0xf56c42..0xf56c70` selects the CURRENT mode and takes its basis from Vehicle
`+0x880` (the additional SwayCompensator body) when enabled, or `+0x308`
(the physical core) otherwise. Translation remains physical core `+0x338`.
`tank::Session` therefore publishes separate `basis` and `presentation_basis`:
physical speed/rspeed projections retain the former, while the own/factory
presentation pose and configured model-origin rotation consume the latter.
No world-up clamp or independent visual physics is introduced. The profile must
provide the configured boolean; missing values are errors.
The camera-only model-point velocity estimate uses successive rotated origin
offsets at accepted physical timestamps, added to core linear velocity. It does
not substitute the helper's angular velocity, which excludes preparation-imposed
yaw, for the physical speed/rspeed getters. Teardown clears this sample history.

`audit_native_presentation_basis_0922.py` checks the reader key, reader and
constructor stores and core-center output anchors, then executes only the
original bounded current-mode selector for twelve selections, including mode
changes and nonzero byte flags. It excludes native orientation normalization,
quantization, allocation, the D3DX transform and rendered acceptance. Rust tests
cover both configured selectors with distinct non-world-up core/helper bases,
retained core position/velocity and missing/invalid settings. Client tests cover
required finite output bases and model-origin rotation on a slope. These checks
do not establish stock physical stability or complete game acceptance.

The Rust own presenter also requires the independent `track_scroll` pair.
Native getters `0xf509e0`/`0xf50e10` read TrackChassis `+0x128`/`+0x12c`;
after-pass publication `0xf8943c..0xf89455` calls `0xf897b0` for each side.
That producer visits five pair-major wheel bodies, projects each physical
angular velocity onto the current core axle, multiplies by selected
`wheelRadius`, sums in axle order and divides by five. Contact state, hull
translation and commanded speed do not replace wheel spin. `track_scroll.rs`
retains that float32 operation order; the bounded original-instruction audit
`audit_native_track_scroll_0922.py` captured 256 cases, with eight retained
ordinary fixtures and the complete optional corpus passing exact-bit checks.
The audit excludes simulation, native Python conversion and rendering.

After native own-Vehicle readiness the presenter feeds
`CompoundAppearance.updateTracksScroll(left, right)`, the exact stock own
aux-data consumer. `changeEngineMode(mode, True)` runs before scroll and again
after model refresh, because the native animator suppresses scroll in modes
zero and one. The development presentation gate selects off for a disabled
engine, idle for two zero belt speeds and running for physical wheel motion;
its second mode word is zero. This is not a retail RPM/sound producer. Loading
retains the latest pair and model refresh reapplies it. No unattached native
filter motion method is called. Fake-engine tests cover this ordering, loading,
opposite belt motion with a stationary hull, refresh and shutdown state.
Windows track animation is also confirmed by the user's playtest, reaffirmed
on 2026-12-29 as already reported the previous day.

Normal battle startup remains a distinct join. Exact lifecycle tracing shows
`configure_battle` selects stock Avatar input/GUI, whereas the map viewer uses
`_OfflineInputHandler`. Normal own-Vehicle entry requires a real native Vehicle
created and published by `AvatarServerBridge` before asynchronous world entry;
the copied `FactoryPresentation` cannot replace that readiness owner. The Rust
path must reuse the existing pose-overlay/own-matrix/steady-camera bindings
without entering `BattleRuntime.start` or its legacy simulation and Bot loops.
`NativeRemoteVehicleFactory` independently creates/registers remote actors and
replaces gun targets; it cannot adopt this own actor without duplicating owners.

The dormant compatibility API `claim_external_vehicle_motion(avatar, vehicle)`
now fences stock native body construction for exactly one current native own
Vehicle. It requires native battle/map/Avatar/id/space identity and an active
pose overlay before Vehicle startup, then blocks `__startWGPhysics` on initial
and repeated visual activation. Drift fails the claimed operation without
silently introducing a second physics owner. Unrelated remote actors retain
their original physics setup. The token remains owned through engine teardown;
`release_external_vehicle_motion(token)` rejects pending entry or an engine-owned
actor, and stale releases cannot clear a new map's claim. Map deactivation and
compatibility shutdown clear the final fence. This does not install Rust input,
create an actor, attach pose providers, or activate the new startup path.

`rust_own_vehicle.OwnVehiclePresentation` now consumes that claim through
`AvatarServerBridge`, without adopting the own actor into a remote factory.
It requires exact mounted compact descriptors, installs `AvatarInput` before
creation, and prepares the overlay/claim before stock own-Vehicle entry.
After native readiness and client-ready publication, it binds the compound,
consistent/stabilised/steady providers and initialized arcade camera. PERIOD
is explicit and follows gun locking, since Rust v1 has no firing contract.
Core speed and turn use independent float32 forward/up projections; camera
velocity includes the model-origin angular offset. Received poses interpolate
on the main thread without extrapolation. Model refresh and control-mode changes
rebind sources without repeating initial camera alignment or replacing own gun
targets. Identity drift fails locally; restoration/destruction failures retain
cleanup ownership for retry. A pending motion claim requires full map retirement.
Bridge rollback independently tracks arena removal, entity destruction and
selection reset so a failed reset cannot destroy an already-retired actor twice.
Focused tests exercise deferred entry, partial binding, synchronous PERIOD
input/failure, model refresh, identity drift and cleanup retries using engine
fakes. These tests do not prove native rendering or physics-free appearance safety.

The explicit development startup now uses `rust_viewer.RustViewer` and the shared
`NativeBattleLifecycle`. The latter contains the existing playable runtime's
unchanged Account retirement, normal GUI ordering, stock map-creation window,
standard mapping/typed visibility, player/marker identity and retained-space
cleanup methods. Both runtimes inherit those reviewed methods; Rust startup
does not import or construct BattleRuntime, local physics or a worker.
The process-local scenario comes from a labelled selected-tank profile. Before
retiring the Account, the client fits every named component through the existing
VehicleDescr installComponent/installTurret boundary and checks the complete
postcondition. The exact map/capability and room host are checked first.
Native promotion precedes bridge attachment, the Rust take request and deferred
own-Vehicle entry. Full map and own-Vehicle readiness precede explicit PERIOD.
Keyboard state now preserves queued engine-enable/disable intent, including
synchronous PERIOD re-entry before the first engine request reaches Rust.

The native starter's separate `--rust-development` argument uses the visible
player job/engine configuration and selects the new mode only for that process.
The ordinary player and paired-worker modes retain their selection. Launcher
helpers clear inherited Rust scenario data on normal visible launches. The
development command-line helper verifies the exact installed client and presence
of the new package/starter entry, runs an owned Rust server and waits for a
protocol-6 map/capability acknowledgement before starting the visible client.
It performs no installation. Fake-engine startup/teardown tests and a real owned
Rust TCP readiness/engine trial establish these boundaries.

Authorized Windows trials with a package installed through the launcher exposed
`InputHandler.start -> PlayerAvatar.enableOwnVehicleAutorotation ->
base.vehicle_changeSetting(AUTOROTATION_ENABLED, enable)` during GUI startup.
Original #1513 bytecode assigns setting code 2; the enable producer already
invalidates AUTO_ROTATION UI state, and updateVehicleSetting acknowledges the
same UI state without changing descriptor resources. The Rust presenter now
validates the exact own actor, explicit setting identity and boolean value, then
allows the bridge's stock acknowledgement. Other settings remain rejected and
firing remains locked. Lifecycle audits pin the producer and consumer order;
the native fake now emits this startup mailbox before declaring readiness.
A subsequent bounded native trial reached the own identity/readiness boundary
and active engine-enabled Rust snapshots with no tank_fault observed. An earlier
post-fix session returned to lobby with a generic operation failure; its exact
server reason was not retained and its cause remains unknown. The viewer now
logs the actual terminal payload and readiness transitions. No native crash dump
was produced. These observations establish startup/input receipt, not rendered
vehicle/camera behavior, driving feel or complete gameplay readiness.

The lifecycle audit now checks exact `Vehicle.startVisual` appearance activation
and `isStarted` before `__startWGPhysics`; that producer constructs/configures
`WGVehiclePhysics` before attaching it to the filter and speed provider.
`__stopWGPhysics` only resets the optional speed source, and the Python suspension
consumer checks an absent body before spring updates. These are Python/static
contracts. A native appearance/filter without an attached physics body, and the
new own-Vehicle/Rust provider combination, still require Windows acceptance.

The Rust aiming join now distinguishes the two #1513 locks: `Avatar.shoot`
checks `isGunLocked` before the fire mailbox, whereas `VehicleGunRotator.__rotate`
uses its separate lock before applying the descriptor's yaw/pitch limits and
rotation speeds. The initial presenter kept the former true, which also
prevented stock sniper entry; the user reported that aiming did not work.
The corrected presenter uses a scoped `AvatarFireLock` at this Avatar's shoot
entry, before waiting timers/effects, while leaving both aiming locks open once
controls are live. It retains the working adapter's current packed-angle
echo and samples the native rotator on the main thread; own network snapshots
never overwrite that local angular owner. `tank_aim_v2` carries measured relative
angles through an independent monotonic sequence, with owner/generation checks,
atomic rejection and reliable request-ID retries. New generations start with no
sample. TCP tests cover publication, spectator rejection, stale commands and
independence from movement. The installed package
`development-rust-native-aim-327608ba-r2` reached native controls on
`38_mannerheim_line`; an independent TCP observer saw `aim_sequence=1`,
`gun_angles=[0,0]`, `status=active`. This proves initial native-to-Rust delivery;
smooth visible mouse aiming was not established by that zero sample.
The missing initialization was reproduced with original #1513 bytecode:
`VehicleGunRotator.start` returns when its maximum turret speed is None, even
if its lock is open. The corrected path publishes selected descriptor speeds,
dispersion factors and aiming time through `Avatar.updateTargetingInfo` after
PERIOD and on model/control rebind. The development scenario is explicitly bare
modules, using an identity dispersion multiplier; no crew/equipment effects or
rotation coefficients are invented. The package
`development-rust-targeting-f7ec4a5b-r2` reports `started=True` and a TCP observer
received `aim_sequence=45` with yaw `0.002371425274759531` and pitch
`-0.10464728623628616`. This proves native startup and changing-angle delivery;
on 2026-12-29 the user also confirmed working mouse aiming and sniper entry
with this corrected package. These checks are accepted Windows playtest
evidence and are no longer pending. No shot is admitted.
Teardown relocks native rotation after identity checks and before model/pose
destruction; mode/model rebinding reapplies the current rotation access state.

Chassis `0xf86d00..0xf86de6` is the producer of `+0x48/+0x4c`, not a fixed
creation/runtime setting. `roller_friction` now derives it each primary substep
before initial tangent bounds and callback registration. `f83830` sums active
physical normals from `f802f0` in wheel order, separately for classes 1 and 2;
both sums must normalize within the image's 0.1 squared-length tolerance. It
ignores class 3, retained inactive classes and raw proximity planes. `11bb100`
normalizes the terrain sum again and core up, clamps their dot to [-1,1] and
calls imported `__libm_sse2_acosf`. With both valid groups and angle at least
the converted minimum, the producer interpolates the two gains with a lower
MAXSS clamp; otherwise it publishes 1 to both lanes. Degrees convert by two
separate float32 multiplications (1/180, pi). Reversed/zero spans retain native
arithmetic, including unordered MAXSS selection.

The setter branches at `f6065d..f606dc` map the four named
`ROLLER_FRICTION_GAIN_MIN/MAX` and `ROLLER_FRICTION_ANGLE_MIN/MAX` parameters to
globals `1a5b9f0/4/8/c`. All remain explicit effective inputs; packaged
`updateCommonConf` arguments alone do not establish the last runtime override.
The read-only-image oracle executes full aggregation, angle and publication,
substituting those globals after their loads and using owned system-D3DX/UCRT
math helpers. It stops before `f87000` and excludes security-cookie checks.
All 384 sampled bound publications match on this host. Double-acos/narrowing
has nine one-ULP differences in 16,390 direct installed SSE2 UCRT captures;
these are explicitly tested with a one-ULP limit, not claimed exact. Normal
CI allows a 2e-6 geometry tolerance for composed bounds. Threshold-adjacent
transcendental parity and the stock process's loaded math profile remain
unproved. Mixed-scene tests cover scale reset/reacquisition and publication to
both initial tangent bounds and the registered callback.

`hull_aiming` implements Tank `f91560 -> f89de0` before motor refresh and
helper row preparation. If either Chassis `+110/+111` flag is active, it
multiplies target `+d0` by inverse current core frame `body+180`, normalizes
the relative forward twice and publishes yaw via FPATAN and pitch via negative
`__libm_sse2_asinf`. With pitch active, `f86e00` additionally requires Chassis
`+b0` and absolute pitch error above 0.0001. Its correction combines previous
physical angular acceleration projected onto core right / correctionStiffness,
pitch error, projected angular velocity * correctionDamping and correctionScale.
Selected Vehicle `gimlet.wPushedRot` (`+8c`), selected ground rotationFactor and
the Chassis category factor bound the correction speed through yaw error. Native
0.01 gates, rate limiting, ordered sign and descending pitch limits are retained.
With pitch inactive, `f89f01` relaxes correction to zero, with its 1e-6 gate.

Chassis pitch reader `f88778..f8892e` supplies correctionCenterZ, correctionSpeed,
pitchMin/Max, correctionStiffness/Damping/Scale; scalar stores narrow separately.
`f872b5..f87375` calls imported `__libm_sse2_tanf` on correction `+130` and
publishes the same result to all ten wheel `+3bc` lanes. Concrete Dynamics now
replaces each phase's spring-axis lanes before implicit spring generation;
selected construction no longer accepts unrelated reference-axis/factor arrays.
Aim target/flags, Chassis +b0 eligibility and resumed state remain explicit.
`native_initial()` reproduces only fresh constructor state, never a mode reset.

Vehicle `f855e3..f85669` computes `+62c` from the physical angular velocity
change / solver dt after primary integration; split pose-driving terms do not
enter it. Parent acceptance retains that acceleration for the next substep,
and additional dispatch clears it as `f8569d..f856b1` does. These fields, current
aim errors and correction all participate in machine frame rollback.
The fenced original-code oracle covers 512 complete aim/correction/axis and
acceleration cases. It supplies material selection, excludes security-cookie
checks and uses owned D3DX/UCRT helpers. Direct math samples have a one-ULP
qualification and composed geometry a 2e-6 tolerance, not exact transcendental
or stock loaded-module parity. Machine tests poison old axis lanes, exercise
active aim and relaxation, and reject late additional errors without publishing
new aim state. The client command/eligibility producer and Windows handling
remain outside this local phase contract.

Vehicle base preparation `f84090..f84327` now has its own `hydro_resistance`
producer. Python setters `f54a40/f54a90` publish hydroResistanceFactor and
hydroResistanceRotFactor at Vehicle `+604/+608`; both remain explicit current
properties. Linear and angular admission are independent positive-coefficient
tests followed by speed strictly above 0.0001. Linear normalization is ordinary
`1/sqrt(x*x+y*y+z*z)`, not D3DX RSQRT. Its symmetric bound is
`((hullSize.z*hullSize.x)*linearFactor)*speedSquared`. The angular row's base is
`(((hullSize.z*hullSize.x)*0.5)*linearFactor)*angularSpeed`; its symmetric bound
is `(angularFactor*base)*base`. In particular, a zero linear factor can produce
an admitted angular row with zero bounds. Both descriptors have zero warm
caches and no contact-report group.

The linear anchor is CURRENT full-vehicle COM: World `f57e31 -> f528c0`, then
`f52c24 -> Tank f910d0 -> f85890` prepares it before row construction.
The parent now derives it from current core/wheel masses and poses for each
substep; it neither guesses a missing anchor nor substitutes core center.
The read-only-image oracle executes 512 original descriptor sets with exact
bit equality, intercepting only registration. It also executes the helper
dispatch at `f9182c..f9186a`, recording minimum motor row, Anchor, Gimlet, Rail
and FakeGearBox order. `Parent::after_motor` now produces physical helper rows
after motor planning/limits, so admission sees CURRENT side brake flags rather
than the preceding plan. FakeGearBox `f970b0..f97498` updates its readout state
without producing physical rows; engine display state is a separate boundary.
Physical solver tests check drag, and composed machine tests check active
coefficients with current COM and full rollback after a late failure.

`capture_live_physics_runtime_0922.py --dynamics` joins the reviewed effective
global boundary into one read-only snapshot: four SLOPE_ROLL_RES words, four
ROLLER_FRICTION words, TRACKED_FRICTION_MODIFIER_BROKEN/INTACT,
NORMAL_FORCE_EXCESS_MAX, CONTACT_PENETRATION, both RAIL_SLOPE_FACTOR arguments,
ROLLER_CORRECTION_EPSILON, the byte consumed at `2131b14`, and the entire `21316f8` map / `1a5b968` count.
The capture verifies the exact added string/setter destinations and live code
anchors, rebases addresses to the loaded main image and rejects disagreement
between consecutive snapshots. It uses QUERY_INFORMATION/VM_READ only.
No process is launched, paused, injected into or modified by the collector.

The complete importer validates all sixteen entries and the map together,
including exact float32 bit/value consistency, native nonzero-byte truth,
relocated addresses, group count and signed mapped-index bounds. Only then
does it replace rail/resistance/map state and return `DynamicsGlobals` for the
remaining selected chassis, joint and lock inputs. It retains the old
four-word capture/import path. Tests cover complete and rebased imports,
duplicates, missing/invalid words and late map failure without partial state.
`read_live_dynamics` also constructs the complete runtime without an initial
image resource. The synthetic import fixture remains separate from labelled
2026-12-27 captures of visible PID 32872 and hidden-worker PID 23844. Their
sixteen globals and 256 map entries agree. Both show group_count=1 and every
mapped entry zero; both retain zero for all four resistance words. These are
process-global observations, not a six-group selected native configuration.
They do not supply World headers, creation state, eligibility or handling.

The development model's six selected MS-1 groups have identical native words
within each firmness. The opt-in `uniform_single_group` checks all ten words
in every firmness across every group before reducing that table to group zero.
It does not alter the observed runtime map or invent material identities or
coefficients. Any distinct native word, including signed zero, rejects the
reduction. The ordinary native table reader still rejects count mismatches.

The installed-resource integration now advances selected MS-1 against exported
`38_mannerheim_line` static BSP and terrain, with controlled spawn/lifecycle
inputs and the approved ground model. After 100 neutral settling frames it
compares 200-frame neutral/forward/reverse/two-pivot trials from identical
state. Both travel directions and opposite pivot headings are exercised.
No game process is needed during those Rust trials. Dynamic vehicle contact,
complete creation/eligibility ownership, room transport and native handling
acceptance remain separate integration boundaries.

The first trial exposed a missing explicit engine command: native mode
application disables the motor and movement publication does not enable it.
`SelectedMachine::set_engine_enabled` now calls the reviewed f7f1c0 transition
through the motor phase owner, publishing body/history and enabled state
together. Pending phases reject the command without partial writes.

`SelectedConstruction::read` now stages selected settings, static suspension,
layout, core/motor and all ten wheel bodies from one configured dictionary.
Selected dimensions and vertical offset now follow the original caller:
f843ec copies `hullSize` to the local vector, then f84506 forwards mode +20
(`hullCOMShiftY`, reader f847d5..f847f8) beside that vector to TrackChassis.
`SelectedGeometry::read` joins these fields to `WheelLayout::from_selected_mode`;
they are no longer unrelated `ConstructionInput` arguments. The bounded
`audit_native_wheel_setup_0922.py` executes both publication slices and checks
the offset's key/storage route. Its corpus covers 256 selected-mode cases.
Body/history creation state remains explicit. Any reader or body/placement error
returns no construction product. This bundle is not `machine::State` and does
not supply contact caches, joints, helper eligibility or selected Dynamics.
`SelectedSuspension::spring_mounts` joins pair-major setup coordinates and
per-pair static compression/stiffness with selected `wheelPenetration`,
`clearance`, `wheelRadius` and `hullAiming.pitch.correctionCenterZ` (reader stores
`0xf825b5`, `0xf82368`, `0xf8243d`, `0xf887a8`). Concrete Dynamics replaces each
wheel's phase-owned axis factor from current hull correction. Sliding-joint
settings and runtime query/limit parameters retain their separate owners.
`SelectedConstruction::wheel_settings` bridges these spring products and the
original selected wheel mass to `machine::WheelSettings`, preserving pair-major
side control identities (`wheel % 2`). `WheelPhaseSettings` requires report
identities and effective limit deadzone. Joint offsets, carrying weights and
the shared primary/additional collision extension now have constructor owners.
Finite checks reject invalid deadzone before publishing the settings array.
Deferred wheel settings read an immutable configured-mode snapshot owned by
`SelectedConstruction`; the method cannot accept a second mode dictionary.
This prevents travel geometry from silently changing independently of the
already-created mass, layout and static compression. A focused regression
mutates the original mode after construction and verifies retained geometry.

`selected_suspension::SelectedSuspension::from_mode` joins the reviewed
carrying-load, weight-share and static-compression kernels with selected
`fullMass`, `gravity`, `chassisMassFraction`, `stiffness0`, `stiffness1`,
`damping` and all five `stiffnessFactors`. Generic/resumed load weights remain explicit
settings-owner inputs, independent of stiffness factors. Per-wheel shares and
rest compressions repeat on both sides of each pair. Missing fields and
non-finite or undefined setup results fail without supplying fallback values.
`SelectedMode::read_with_suspension` reads both outputs from the same mode and
returns neither on failure. This is static setup composition, not wheel
placement, chassis mode application, dynamic damping or Windows acceptance.

Static analysis of the exact x86 image identifies the TrackChassis vtable at
`0x0174dd08` (setup slot `0x00f87e90`). The configuration reader at
`0x00f824b9`/`0x00f82524` narrows the stiffness/damping settings to float32:
settings offsets `+0x7c` (stiffness0), `+0x80` (stiffness1), `+0x84` (damping),
with per-pair factors at `+0x2c`. Ghidra analysis used an analysis-only PE
slice preserving original addresses and source bytes; it is not an executable
game build. Emulated references below execute bytes from the original image.

`spring::Spring::static_compression` follows `0x00f82200`:

- Load is the float32 product of chassis field `+0x64` and the supplied share.
  The producer is the carrying-load block described below; descriptor mass in
  kilograms or an SI weight must not be substituted directly.
- Linear and quadratic coefficients multiply each stiffness by the pair factor.
  The quadratic branch tests **unscaled** stiffness1 against float32 `0.01`.
- In that branch the discriminant is `((quadratic*4)*load)+(linear*linear)`;
  compression is `(sqrt(discriminant)-linear)*(0.5/quadratic)`, in that order.
  Small-load cancellation is retained. The other branch uses x87 division,
  narrowed to float32 on return.

`constraint_terms` follows the isolated range `0x00f87cf1..0x00f87dc0` within
`0x00f87bf0`. Its input is the already-computed compression residual. Positive
compression selects `stiffness1*compression+stiffness0`; otherwise stiffness0.
Multiply by the wheel factor **before** multiplying by dt. The row stores
`inverse=1/(damping+timed)` and `bias=timed*inverse` at offsets `+0x30/+0x34`.
These are implicit solver coefficients, not an applied force in newtons.
Non-finite inputs/results produce local Rust errors without fallback values.

`tools/audit_native_suspension_0922.py` validates the client, vtable, reviewed
instruction anchors and constants, maps the original PE read/execute-only and
uses private emulated objects/stack. An instruction fence and budget permit
only these arithmetic ranges and a private result-store bridge. No game,
allocator, callbacks or contact solver run. Its deterministic corpus compares
617 static and 532 coefficient cases bit-for-bit in Rust debug/release,
including both sides of the native threshold, zero/nonpositive compression
and zero dt with nonzero damping. Selected native cases also run in normal CI.

The carrying-load producer `0x00f8554c..0x00f85591`, within `0x00f84e80`,
writes chassis `+0x64` as `((1-chassisMassFraction)*fullMass)*gravity`, with
float32 rounding at each step. `0x00f846c0` reads gravity and fullMass into
mode offsets `+0/+4`; `0x00f822a0` reads chassisMassFraction at chassis-settings
`+0x68` and chassisMass at `+0x64`. Original
`physics_shared.configurePhysicsMode` lines 554 and 656 first compose
`fullMass=typeDesc.physics['weight']*WEIGHT_SCALE` and
`chassisMass=fullMass*chassisMassFraction` in Python. WEIGHT_SCALE is `0.001`:
native mass is in tonnes. Each composed field is narrowed separately by its
native reader; recomputing chassisMass from narrowed fullMass/fraction can
change its bits. Library inputs retain this distinction.

The five-weight sum at `0x00f837f0` adds in order and doubles its result;
setup `0x00f87f95` takes the reciprocal before `0x00f87ff8` multiplies each
weight. These are per-wheel shares, duplicated on both sides, not five pair
totals. Weights at settings `+0x40` are separate from stiffness factors at
`+0x2c`; their native constructor initializes both arrays to ones. The helpers
accept explicit weights rather than infer them from stiffness or geometry.
For fresh `SelectedConstruction`, `selected_chassis::ModeConstruction` follows
`f8150f..f81545`: five joint offsets of 10 and five load weights of 1, with
stiffness factors independently replaced by the configured reader. The
`f8805e..f880a1 -> f86734..f867b9 -> f7f2b2..f7f2f8` argument chain stores each
pair's offset at wheel +0. The native audit executes the constructor lanes,
wrapper dereferences and wheel scalar stores; it does not infer offsets from
mount coordinates or choose them to tune travel. The same fresh-mode profile
retains Vehicle constructor `+b8..+d0`: .2, 1, 1, 1, .1, 0, .8. The shared +b8
feeds both wheel query extension and additional spring geometry, so callers
cannot provide conflicting values. This profile is creation-specific, not a
fallback for resumed runtime data or an interpretation of unused
`swingCompensator*` projection keys.
`0x00f8802e..0x00f8805e` divides separately composed chassisMass by ten
(five pairs) for the individual native wheel mass.

`CompressionGeometry` reproduces `0x00f87c1f..0x00f87cf1`, after native anchor
transformation. Its raw correspondence is:

| Rust input | Native source |
| --- | --- |
| mount_axis / reference_axis / axis_factor | wheel `+0x340` / settings `+0x1b8` / wheel `+0x3bc` |
| penetration / clearance / radius | settings `+0x74` / `+0x6c` / `+0x60` |
| rest_compression | wheel `+8`, populated from the static-compression helper |
| anchor | transformed local mount returned before this arithmetic range |
| wheel_point | native wheel body vector `+0x18c..+0x194` |
| axis | caller's three-component constraint axis |

Offset is `((mount_axis-reference_axis)*axis_factor +
((penetration+clearance)-radius)) + rest_compression`. Subtract the projected
anchor-to-wheel-point displacement to obtain the residual consumed by the
stiffness branch. Product component 1 is added to component 0, then component
2, preserving float32 rounding. The axis is neither normalized nor flipped;
negative residuals are retained. The library supplies no native frame
conversion, transform, contact-axis selection or hull-aiming state.

The v2 audit corpus additionally executes 512 load/mass, 512 share and 512
compression cases against the original image in the same bounded emulator.
All outputs compare by exact float32 bits in debug/release. Selected load,
share and geometry outputs also run in normal CI; invalid arithmetic returns
explicit errors rather than substitute support data.

No protocol capability or authoritative motion is added by these kernels.
Complete per-vehicle mode settings, COM-relative mounts/transforms, hull-aiming
state, contact Jacobians, warm starting and rigid-body integration still need
their producers/consumers resolved. Existing footprint hit fractions are not
passed off as native residuals. Windows driving and FPS remain unproved.

## Standalone Rust prepared two-body row sweeps

`solver::Row::solve` reproduces the isolated bounded range
`0x00f73d70..0x00f73e65` and unbounded range `0x00f73ea0..0x00f73f79`
inside world solver `0x00f73c20`. Static Ghidra analysis used a derived PE
slice with original addresses/source bytes; instruction and emulation audits
read the original client image. These are one-row updates, excluding outer
loop traversal and world-phase scheduling.

Native prepared rows have stride `0x9c`. The exposed correspondence is:

| Rust field | Native row offset |
| --- | --- |
| velocity_coefficients (12 float32 values) | `+0x00..+0x2c` |
| impulse_response (12 float32 values) | `+0x30..+0x5c` |
| lower / upper (bounded only) | `+0x60/+0x64` |
| rhs / feedback / cached impulse | `+0x80/+0x84/+0x88` |
| body_a / body_b indices | `+0x90/+0x94` |

Both arrays pack A.linear, A.angular, B.linear, B.angular. Body accumulator
records have stride 100 bytes and six acceleration-correction components at
`+0..+0x14`, initialized to zero by registration `0x00f711a0` before warm-start
impulses. Original/external velocity terms are held separately for row setup.
Rust calls these acceleration corrections `BodyAccumulator`; the body arithmetic
below applies dt separately from world velocity and pose. Unused packed-store padding is
not body state. The SSE loop
multiplies three groups of four coefficients by the corresponding velocities,
adds group 2 to group 0, then group 1, and reduces with SHUFPS `0x4e/0xb1`.
The resulting scalar sum is `(lane3+lane1)+(lane2+lane0)`.

The candidate impulse is `(rhs+oldImpulse*feedback)+sum`. Bounded rows apply
MINSS with upper, then MAXSS with lower; each returns operand 2 for ties,
including opposite signed zeros. Unbounded rows skip these clamps. Apply only
`newImpulse-oldImpulse` through the impulse-response arrays, updating both
linear/angular correction accumulators. Later rows observe earlier updates.
The caller must supply already-prepared coefficients and velocity/cache state;
these APIs do not manufacture a native warm start or normalize raw Jacobians.

Rust rejects invalid indices, self-body rows, non-finite inputs, invalid bounds
and non-finite arithmetic. Validation/updates are transactional per row; a
failure preserves both velocities and the cached impulse. These error paths
are standalone containment behavior, not native invalid-memory acceptance.
Two distinct body records are the audited numerical domain.

`tools/audit_native_solver_0922.py` validates the pinned client and reviewed
anchors, maps the original image read/execute-only and initializes private row,
body and stack buffers. Its instruction fence/budget permits only the two
arithmetic ranges. It executes 1,024 deterministic synthetic prepared rows
(both bounded and unbounded), plus two signed-zero clamp cases. All thirteen
outputs (twelve velocities and cached impulse) compare by exact float32 bits
in Rust debug/release. Four small synthetic native-reference cases run in
normal CI, alongside momentum, accumulated-limit, sequential-coupling and
failure-containment tests.

The native row builder `0x00f71ed0` registers bodies, forms lever-arm Jacobians,
applies inverse inertia/mass and uses RCPPS at `0x00f722ac`. Replacing that
approximate reciprocal with ordinary division is not established as equivalent.
The reviewed subset of that builder is now covered below. Body registration,
full warm-start lifecycle, split-position passes, phase/iteration policy,
friction coupling and pose integration remain outside this sweep kernel. No
protocol capability, complete contact solver, authoritative tank motion,
Windows driving acceptance or FPS gain is claimed.

### Type-0/type-1 two-body row preparation

`solver::prepare::Constraint::prepare` follows the numerical body of
`0x00f71ed0` for correction type 0 (none) and type 1 (position bias). Both
body centers, inverse mass/inertia, anchors, axis, softness, reciprocal dt and
registered free-motion terms are supplied explicitly in the native physics
frame. Free-motion fields are the already-composed native accumulator values
at `+0x44..+0x58`; passing an ordinary velocity here is not equivalent.
`body::StepBodies` now supplies the registration force/time arithmetic below.

Lever arms are `anchor-center`. Linear Jacobians are `-axis/+axis`; angular
Jacobians are `axis cross armA` and `armB cross axis`. Inverse inertia uses
three native row-major lanes at body `+0x88/+0x98/+0xa8`, multiplying and adding the
Z, Y, X terms in that order. The resulting response and Jacobian arrays use
the same four-lane dot reduction as the sweep. Add `softness*inverse_dt` to
the response/Jacobian diagonal. An absolute diagonal at or below float32
`0.0001` masks its inverse to positive zero; no synthetic effective mass is
substituted. Otherwise the host executes RCPPS. Negative finite diagonals
retain the native sign; these low-level APIs do not invent physical clamps.

The forcing term negates the Jacobian/free-motion projection. Type 1 adds
`((inverse_dt*inverse_dt)*factor)*error` only when absolute error is strictly
greater than absolute deadzone. The inverse diagonal produces the normalized
negative Jacobian, RHS and `1-inverse*(softness*inverse_dt)` feedback. Cached
impulse contributions are added to both registered accumulators in source
order. The caller must reset/register buffers and seed each constraint once;
this is not a complete cross-frame warm-start owner. Failed preparation commits
no accumulator updates. Type-2 split-position state is deliberately not accepted.

The only host instruction wrapper is x86_64 RCPPS, with no pointers, dynamic
machine code or game invocation. Other architectures report an explicit local
unsupported-architecture error when a reciprocal is needed. The approximation
is not specified as universally bit-identical across different processors.

An observed audit boundary matters here: Unicorn 2.1.4 produces rounded
`1/3` for RCPPS input 3, whereas this host's SSE produces an approximate
reciprocal. Unmodified emulator output cannot prove hardware RCPPS equivalence.
`tools/audit_native_row_prepare_0922.py` therefore runs a two-pass hybrid audit:
original bytes execute up to RCPPS, the owned Rust `reciprocal_audit` example
samples all four lanes on the host, and original execution resumes after that
single replaced instruction. The image stays read/execute-only; only private
preallocated registered objects/rows and stack are written. Instruction fences
exclude allocation and registration initialization; no game or callback runs.

The same-host corpus covers 517 preparations: 512 deterministic cases with
nonzero off-diagonal inertia, both correction branches and cached impulses,
plus zero/threshold/deadzone cases. It compares 39 float32 outputs by bit pattern
(coefficients, response, RHS/feedback/cache and two accumulator updates) in
Rust debug/release. The test checks the host reciprocal samples and asks for
regeneration when they differ. Normal CI checks the preparation-to-sweep chain,
cached seeding, strict deadzone, disabled rows and transactional errors, without
shipping CPU-specific approximate-reference tables.

These are supplied native-frame contact/mass inputs, not server-generated
terrain contacts or a full vehicle body. COM/mode composition, actual inertia
production, complete integration, contact masks and native phase ordering
remain unresolved. No new LAN capability or gameplay readiness is advertised.

## Standalone Rust body registration and motion terms

`body::StepBodies` follows numeric registration `0x00f711a0` and the reviewed
pre-orientation arithmetic of `0x00f70010`, called by body step `0x00f6ffa0`.
The Tank/Vehicle vtables at `0x0174deb4/0x0174de74` select `0x00f855c0` for
the update that calls this body step. Static analysis used an original-address
PE slice; numerical replay reads the original client image. No game is launched.

The native body correspondence is:

| Input / output | Body offset |
| --- | --- |
| inverse mass / inverse inertia row-major lanes | `+4` / `+0x88/+0x98/+0xa8` |
| linear force / torque input | `+0xc8..+0xd0` / `+0xd4..+0xdc` |
| solver linear/angular acceleration corrections | `+0xe0..+0xf4` |
| split linear/angular corrections | `+0xf8..+0x10c` |
| physical angular / linear velocity | `+0x110..+0x118` / `+0x11c..+0x124` |
| pose-driving linear / angular velocity | `+0x128..+0x130` / `+0x134..+0x13c` |
| center / registration index | `+0x170..+0x178` / `+0x1c4` |

Registration stores `force*inverse_mass + velocity*inverse_dt` for linear
free-motion terms, and `angular_velocity*inverse_dt + torque_response` for
angular terms. It initializes corrections to zero only when the body's native
registration index is -1; repeated registration skips all numeric reads and
buffer resets. Rust owns a fresh ID-to-index map per `StepBodies`, retaining
the first snapshot until that step is discarded. Invalid first registrations
leave no partial record. The caller still owns cross-frame constraint caches.

Motion arithmetic preserves float32 order: linear external force first uses
`inverse_mass*dt`, then adds the old velocity and the solver correction times
dt. Angular velocity adds `torque_response*dt` and its solver correction times
dt. Split corrections times dt affect only the pose-driving velocities, not
the physical velocity fields. Center proposal is `dt*pose_linear_velocity +
old_center`. This establishes the main accumulator's acceleration scaling;
it must not be added directly to a physical velocity.

The exact extreme-motion guards require pose-driving linear speed squared
strictly below `1e10` (constant `0x0151e588`) and angular speed strictly below
`10000` (`0x014bf328`). Rust returns a local `NativeMotionLimit` instead of
performing the native failure branch's clearing/reset calls. Non-finite inputs,
arithmetic failures and invalid selected dt also return explicit errors without
inventing a stationary body. Motion prediction commits no pose or input mutation.

Both registration and motion call executable thunk `0x011c3c06`, bound through
IAT `0x0149214c` to `d3dx9_43.dll!D3DXVec3TransformNormal`. This import is a
numerical boundary in this arithmetic audit: `torque_response` is supplied
explicitly. The separately reviewed profile below can now produce this value.
`tools/audit_native_body_0922.py` validates this binding, source anchors and
guard constants. It executes the original arithmetic in read-only-image x86
emulation, with private preallocated objects/stack. The excluded stdcall receives
the supplied float32 output vector, then original execution resumes. No DLL,
allocator, game callbacks, orientation update or force-reset branch runs.

The corpus matches 512 registrations (including repeated-registration guards)
and 516 motion predictions by exact float32 bits in debug/release. Four motion
cases check equality and just-inside values at the native guards. Small synthetic
references also run in normal CI, with registration-to-row-to-motion coupling,
split/physical separation, duplicate ownership and transactional failure tests.
This proves the supplied-transform arithmetic boundary, not native D3DX parity.

## Standalone Rust orientation and installed-system math profile

`orientation::FrameState` composes motion into an immutable frame candidate.
The original #1513 magnitude prefix `0x00f70248..0x00f702b1` and orientation
prefix `0x00f70377..0x00f7056b` establish the strict float32 `1e-6` rotation
threshold, divided axis, angle `dt*magnitude`, and `old_basis*delta_basis`.
The axis-quaternion function normalizes the divided axis again. Body `+0x1d8`
resets from zero to 200 and otherwise decrements: normalization repeats after
201 accepted calls. It normalizes row 2, rebuilds/normalizes row 0 from
`cross(row1,row2)`, then rebuilds row 1 from `cross(row2,row0)`.

The wrapper `0x00f6ffc7..0x00f6fffa`, rigid affine inverse
`0x011bb940..0x011bba2b`, and matrix multiply `0x00f705c0..0x00f70661`
produce `world_inverse_inertia = transpose(basis)*local_inverse_inertia*basis`.
This uses the native transpose operation, not a general inverse. Products
preserve SSE Y+X then Z order and row-major lane layout.

The original executable's D3DX imports alone do not establish math dispatch.
An owned x86 helper instead loads only the installed system math DLL,
`SysWOW64/d3dx9_43.dll` version 9.29.952.3111. After warming lazy dispatch,
the observed transform/normalize targets are RVAs `0x1baf1a`/`0x1bca21`,
axis-quaternion/matrix targets `0x332d6`/`0x31d96`, with x87 control word
`0x027f` and MXCSR control bits `0x1f80`. The audit rejects other profiles.
This is installed-system-DLL evidence, not stock-game loader acceptance.

Rust implements that profile without loading D3DX: normalization uses hardware
RSQRTSS and the original Newton step, including the small-vector cutoff
`0x28800000`. Axis quaternions use FSINCOS with PC53, narrowing sine/cosine to
float32. Quaternion matrix products narrow to float32; diagonal subtractions
retain the reviewed wider intermediate. The x87 wrapper restores the caller's
control word and balances its stack on success and C2 range failure. Unsupported
control states/architectures and invalid arithmetic return explicit local errors.

`audit_d3dx_math_0922.py` compares 512 transforms, 515 normalizations,
512 axis quaternions and 512 matrices against actual helper execution.
`audit_native_frame_0922.py` executes the reviewed original client prefixes in
bounded read-only-image x86 emulation; only the D3DX imports are serviced by
that helper, plus a private zero-fill stub. Its 518 cases compare frame,
center, rotated tensor and torque-response bits, including rotation-threshold
neighbors and normalization-counter edges. No game process is launched.
Both corpora match in debug and optimized release on the audited host;
hardware approximation tables and native binaries are not shipped.

`FrameState::body_input` closes the supplied torque-transform boundary for
this profile; the raw supplied-result API remains available for diagnostics.
`StepBodies::frame_candidate` uses the pose-driving velocities, preserving
split correction separation. Cross-body phase ownership, full force-buffer lifecycle,
minimum dt/phase policy, native contacts and vehicle inertia-resource
composition remain unresolved. No authoritative tank pose is committed by the
room, no new LAN gameplay capability is advertised, and no Windows FPS claim
is made.

## Standalone Rust body buffers and motion history

`body::lifecycle::RigidBody` now composes the reviewed motion/frame arithmetic
into accepted body transitions. The full integration prefix starts at
`0x00f70010`; when body flag `+0x1dc` is set it first calls `0x00f70780`
to save the old frame and physical velocities. It then records selected dt at
`+0x1c0`, updates motion and frame, and clears only the six split-correction
floats `+0xf8..+0x10c` at `0x00f70570..0x00f705a5`. The wrapper subsequently
recomputes world inverse inertia. External force/torque and main corrections
survive accepted integration; clearing all buffers here would change behavior.

The separate `0x00f4e330` clears twelve floats at `+0xc8..+0xf4`: force,
torque and main correction. It leaves split corrections intact. Vehicle callers
at `0x00f8599e` and `0x00f89746` call it separately from integration. Rust
exposes `ForceBuffers::clear_forces_and_main` for the eventual phase owner;
it does not infer a whole-world clearing schedule from these local calls.

The native constructor seeds all three history frames/velocities from its
initial state and sets cursor `+0x2e8` to zero. Saving at `0x00f70780`
writes the frame at `+0x1e0 + cursor*64`, linear velocity at
`+0x2c4 + cursor*12`, angular velocity at `+0x2a0 + cursor*12`, then advances
the cursor modulo three. Rust takes explicit body properties and an explicit
recording flag; it does not invent a vehicle inertia tensor or initial pose.

Rewind `0x00f70670` does nothing for disabled recording or request zero.
Otherwise `selected=(cursor+3-min(request,3))%3`, and the new cursor is
`(selected+1)%3`. It restores basis/center, recomputes inverse inertia from
the current local tensor, and restores physical velocities. It does not restore
the normalization counter, selected dt, external/main/split buffers, or the
history slots themselves. This is motion history, not whole-world rollback.

`tools/audit_native_lifecycle_0922.py` executes the original accepted-step
prefix (stopping before the cookie-check epilogue), clear, history-save and
rewind routines in fenced x86 emulation. The existing owned system-D3DX helper
services the four reviewed math imports; only private heap/stack outputs are
writable. The corpus covers 64 multi-step sequences and 896 transitions,
including 512 steps, 256 rewind requests and 128 force clears. It compares
frame, world tensor, physical velocities, all force/correction buffers, selected
dt, all recorded motion slots, normalization counter and history cursor by
exact bits in debug/release. Six normal-CI tests cover persistence, one-use
split corrections, partial rewind, ring selection and transactional failure.
No game process, game callbacks or original executable epilogue runs natively.

Rust deliberately reports invalid arithmetic/extreme motion without mutating
the body or history. The native failure branch instead zeroes velocities and
all correction/force buffers and, when enabled, records a second history entry;
that recovery policy is not replayed as a plausible stationary tank. Invalid
state remains a local explicit failure. Full vehicle/world phase scheduling,
complete timestep policy, contact/friction passes and LAN tank ownership remain
unimplemented; `gameplay_ready` remains false and no FPS result is claimed.

## Standalone Rust callback-free two-body solver phases

The two-body convenience call `solver::passes::PassSettings::solve_without_callbacks`
uses the owner header at
`0x00f57dc0..0x00f57e20`. Solver dt is the float32 MAXSS of the request and
`0x38d1b717` (`0.0001`, constant `0x014b24f4`); inverse dt is scalar division.
First iterations come from owner `+0x10c`, and second iterations are
`max(owner[+0xe0]-first,2)` using unsigned counts. Rust requires a finite
request and rejects count underflow rather than accepting native wrapping.
Negative/zero finite requests follow the original minimum-selection operation.
No default iteration settings or vehicle resource settings are invented.

The reviewed executor is `0x00f73c20..0x00f768a8`. The separate vtable executor
`0x00f768b0` has different storage and is not substituted for it. This convenience
call accepts only prepared two-body bounded (`world+0x58`)
and unbounded (`world+0xa0`) row buckets. Their stride is `0x9c`; they run in
that order, preserving order inside each bucket. All other buckets, callback
lists and impulse-report groups must be absent. Empty input represents no
constraints and skips publication. Registration and warm seeding remain
explicit caller responsibilities.

For a nonzero first count, the executor performs that many sweeps, writes
cached impulses back to constraint `+0x4c`, and adds solver corrections to
body main buffers. At `0x00f74b3c` the native callback-list boundary begins;
`0x00f74b80..0x00f74bd3` then zeroes only body main correction. Solver
accumulators and row caches are retained. Rust returns the intermediate main
corrections/cache in `FirstBoundary` for inspection and supports only an empty
callback list; it does not run or approximate vehicle callbacks.

The executor then performs the second count of sweeps. Final publication adds
the solver's main and supplied split buffers to bodies; cached impulses are
written back again. With no first phase, preexisting body main corrections
are retained and added to the final solver corrections. External forces/torque
are untouched throughout this subset. No split rows are generated or solved.

Owner calls at `0x00f58318`/`0x00f583db` pass the original requested timestep
to vehicle/object update entry points separately from the solver's clamped dt.
The object update forwards it to body integration at `0x00f7cc21`. Vehicle
entry `0x00f51610` does not read that argument; its actual chassis timestep
producer is a separate contract. The Rust APIs keep body and solver timesteps
explicit rather than asserting a single timestep for every owner phase.

`tools/audit_native_passes_0922.py` validates native anchors and executes the
owner header and complete executor prefix in fenced read-only-image x86
emulation. Synthetic registered bodies/rows, caches and buffers are private;
other row buckets, callbacks and report groups are empty. No allocator, D3DX,
game process or game callback runs. Its 256 batches compare intermediate main
publication/cache, final row impulses, registered accumulators, all body force/
correction buffers and header values by exact bits in debug/release. Forty
additional headers cover zero/negative/small dt, threshold neighbors and the
two-pass minimum. Six normal-CI tests cover row ordering, publication/clearing,
cache continuity, budget/error rollback and composition into body integration.

The work budget is an explicit caller-supplied bound on row updates, not a
physical parameter. A failed batch commits no row cache, solver accumulator
or body-buffer change. The full prepared-bucket API below extends this subset;
complete world ownership and vehicle contact/resource production remain separate.
No new LAN capability or FPS claim is made.

## Standalone Rust prepared one-body surface rows

`solver::surface::SurfaceRow` implements the bounded one-body main-correction
kernel at `0x00f73ca0..0x00f73d33` in the `world+0x40` bucket. It consumes an
already prepared row and a registered body; it does not create contacts,
prepare coefficients, seed warm starts or extend `PassSettings` scheduling.
The six physical coefficients occupy row `+0x00..+0x14`, RHS is `+0x18`,
feedback is `+0x1c`, response starts at `+0x30`, bounds at `+0x60`, cached
impulse at `+0x88`, and the body index at `+0x90`.

The native eight-lane projection uses `[linear.xyz, angular.xyz, 1, impulse]`.
Four products from the second group are added to the first group before the
SHUFPS `0x4e`/`0xb1` reduction. Folding RHS and feedback into the two-body
kernel's scalar expression changes rounding. Bounds use MAXSS then MINSS,
choosing the second operand on equality, including signed zero. Delta impulse
updates only the selected body's six main-correction lanes. Body padding is
not a physical input. Rust rejects invalid indices, nonfinite arithmetic and
inverted bounds transactionally rather than publishing invalid body state.

`tools/audit_native_surface_0922.py` checks the exact client, instruction
anchors and the packed-one constant at `0x014b0590`, then executes only this
kernel in bounded x86 emulation with read-only executable memory and private
scratch state. Its 1028 cases each execute four consecutive sweeps; all six
body lanes and cached impulse match by exact bits in Rust debug and release.
Sixteen representative cases are included in normal CI, including all four
signed-zero bound combinations. Unit tests also cover unchanged unrelated
bodies, cache continuity and rollback after invalid input or overflow. This
does not establish contact production, complete world phases or Windows
vehicle behavior; `gameplay_ready` remains false.

`SurfaceConstraint::prepare` now follows `0x00f72770..0x00f72c00` for type 0
and type 1. It takes one already registered body, an axis and one world-space
anchor in the native physics frame, explicit softness/inverse dt/bounds and a
cached impulse. The linear Jacobian is `-axis`; the angular Jacobian is
`axis cross (anchor-center)`. Linear response is inverse mass times Jacobian.
Angular response calls the existing reviewed `orientation::transform_normal`
profile, using the native row-major inverse inertia. No DLL loads in Rust.

This producer differs from two-body preparation: its diagonal is a sequential
six-term scalar dot, starting with Y plus X, then Z and the angular terms.
It adds `softness*inverse_dt`, uses ordinary scalar `1/diagonal` when absolute
diagonal exceeds float32 `0.0001`, and otherwise selects positive zero.
It does not use RCPPS or a SIMD dot reduction. Free-motion projection follows
the same scalar order and is negated. Type 1 adds the position-bias term only
when absolute error strictly exceeds absolute deadzone. Type 2 is not accepted.
Cached response is added to the selected body's six main lanes even when the
diagonal threshold disables solving; registration/reset and exactly-once
preparation remain caller responsibilities. Invalid arithmetic, properties or
bounds fail without publishing any warm-start contribution.

`tools/audit_native_surface_prepare_0922.py` executes the original preparation
prefix/suffix and four original one-body sweeps in fenced read-only-image x86
emulation. Registration is preseeded; allocation is fenced out. The transform
call at `0x00f729a0` is bound through thunk `0x011c3c06`/IAT `0x0149214c` to
`D3DXVec3TransformNormal`. Only that call runs in the owned system-D3DX helper,
validated against the previously reviewed x86 9.29.952.3111 dispatch profile.
All 522 preparations compare six coefficients, six responses, RHS/feedback,
cached impulse and six seeded lanes by exact bits, then compare all six lanes
and impulse after each of four sweeps, in debug/release. Fourteen representative
cases run in normal CI. Coverage includes threshold neighbors, zero diagonal,
negative diagonal, strict deadzone, nonzero inertia coupling and cached impulse.
Four additional unit tests cover preparation/sweep composition, scalar division,
selected-body ownership, disabled-row seeding and transactional early/late
failures. This is installed-math-profile evidence, not stock-game dispatch,
contact generation, full world scheduling or native Windows driving acceptance.

## Standalone Rust complete prepared buckets and TrackChassis boundary

`solver::passes::ConstraintRow` retains original constraint-list identity while
`PassSettings::solve_constraints_without_callbacks` sweeps native buckets in
stable order: `+0x40,+0x58,+0xa0,+0x4c,+0x64` in the first phase, followed by
`+0x7c,+0x88` only in the second phase. These are surface, bounded pair,
unbounded pair, split surface, split pair, surface friction and pair friction.
The existing main-row convenience calls use this same implementation.
All caches, main/split accumulators and body buffers commit transactionally.
The explicit work budget counts both channels of a split row and excludes
friction from first-phase work. Only main impulses publish to constraint caches;
split impulses remain local to the prepared rows. Intermediate clearing affects
body main buffers only; solver main/split accumulators survive the boundary.

`solver::split` prepares native type-2 rows and solves both channels. Main
preparation receives free-motion forcing without position bias; split RHS gets
the reviewed strict-deadzone bias and starts with zero split impulse. Main
cached seeding is committed only after split preparation succeeds. One-body
split uses its prepared feedback. In the two-body executor, MOVSS at
`0x00f7424a` zeros the upper lanes before SHUFPS `0x55`, so the previous split
impulse multiplies positive zero; row `+0x74` is not used by this executor.
Native emulation verifies this behavior rather than substituting an expected
solver formula. `audit_native_split_0922.py` covers 1035 rows, four sweeps each;
`audit_native_split_prepare_0922.py` covers 278 type-2 preparations. Both match
exact bits in debug/release; pair preparation retains the host-RCPPS boundary.

`solver::friction` follows wrapper `0x00f73970`: supplied axes/anchors, type 0,
zero cache/softness and provisional finite MAX bounds. It does not generate a
tangent or contact. Initial second-phase producers `0x00f75280` and
`0x00f75394` take the referenced constraint's PUBLISHED cache `+0x4c`, absolute
it, multiply supplied directional coefficients and negate the lower product.
They do not use the normal row's newer in-flight impulse. Bounds freeze once
for all second-phase sweeps, including the final sweep. An absent first phase
therefore uses the original cache. `audit_native_friction_0922.py` compares
1088 prepared rows (including signed-zero combinations) and 512 complete native
wrapper preparations, each followed by four sweeps, in debug/release. Only
the transform and RCPPS boundaries use the previously reviewed owned helpers;
CPU-specific reciprocal tables remain local artifacts.

`solver::callbacks` and `solve_with_track_callbacks` implement the reviewed
TrackChassis part of the intermediate Vehicle callback. Native callback-list
dispatcher `0x00f74b50` invokes vtable slot 0; Vehicle/Tank tables `0x0174de74`
and `0x0174deb4` resolve to wrapper `0x00f84e30`. The wrapper invokes chassis
slot `+0x18`, TrackChassis `0x00f89250`, before its helper vector. Report groups
sum absolute published caches sequentially, preserving repeated indices.
Track `+0x3a0` copies that report sum; the grip calculation separately reads
its impulse handle at `+0x430`. Native `0x00f89090` uses explicitly supplied
selected modes, load divisor, control/brake flags and global coefficients to
rewrite longitudinal/lateral limits before the second phase. Rust keeps these
settings explicit and includes callback results in the solver transaction.
Final report sums use final caches; skipped first phases preserve track loads.

`audit_native_passes_0922.py` checks 513 one/two-body batches and 40 headers;
`audit_native_constraints_0922.py` checks 384 all-bucket batches;
`audit_native_callbacks_0922.py` checks 256 isolated callbacks. The composed
`audit_native_track_passes_0922.py` executes the entire native executor plus
actual Vehicle/TrackChassis dispatch on 256 batches, comparing intermediate
main/cache publication, final caches, both accumulator channels, all body
force/correction buffers, track loads and report sums. It uses an explicitly
empty Vehicle helper list. Representative portable cases run in normal CI.
All these audits run bounded original bytes with a read-only executable image,
private synthetic state and no game process.

`solver::helpers::Anchor` follows helper `0x00f98060`, reached through the
actual Vehicle helper thunk `0x00f91010`. Disabled/unbound helpers skip numeric
reads. Native `0x00f82de0` sums even and odd track-load lanes separately in
float32, excluding an unmatched final lane; the helper combines those side
sums, applies its supplied gain/offset/cap and rewrites one constraint's bounds.
`TrackPhaseState::anchors` preserves per-Vehicle order after that Vehicle's
chassis callback. `audit_native_helpers_0922.py` compares 512 isolated cases;
`audit_native_track_passes_0922.py --with-anchors` additionally compares 256
complete executor/Vehicle/TrackChassis/Anchor sequences in debug/release.
The audit runs the actual virtual wrapper and thunk, not an injected bound write.

`solver::gimlet::Gimlet` follows `0x00f98100..0x00f983d8`, reached by the
Vehicle helper thunk `0x00f91020`. The caller supplies the thirteen helper
coefficients at `+0x18..+0x48`, exact Vehicle/chassis flags and selected-mode
scalars; the API does not invent their resource/control producers. It runs
after Anchor for that Vehicle and rewrites one constraint's limits. Unbound
helpers read no numeric state. The locked branch bypasses interpolation and
track-factor averaging. Other paths preserve the three control coefficient
branches, the all-controls byte-`+0xd` fold, and one-sided direction-dependent
limits. Track factors at `+0x3b0` are averaged separately from report loads.

`0x00f979a0` supports ascending/descending intervals and a strict small-span
threshold of float32 `1e-8`. The small-span branch uses the PC53 x87 midpoint,
then narrows at the caller's FSTP. Two independent scalar profiles feed the
third, projected-velocity interpolation. `0x00f97940` sums Y/X/Z products at
the reviewed PC53 width before float32 narrowing. The Rust implementation
reproduces that explicit profile without an x87 or DLL runtime dependency.
The emulation audits set FPCW `0x027f` and MXCSR `0x1f80`; stock-game control
word acceptance is not inferred from this controlled audit profile.

`audit_native_gimlet_0922.py` executes original bytes, records every interpolation
argument list and compares 780 complete callbacks, including 118 interpolating
cases. Coverage includes control branches, signed-zero limits, descending
intervals, threshold neighbors, zero spans and wide finite midpoints.
`audit_native_track_passes_0922.py --with-anchors --gimlets <corpus>` additionally
executes 256 complete solver/Vehicle/TrackChassis/Anchor/Gimlet sequences.
Debug/release compare exact constraint limits/caches, both solver channels,
body buffers, reports and track loads. Thirty-two isolated and four composed
cases run in normal CI. Unit tests include rollback of earlier chassis/Anchor
bound changes when a later Gimlet fails.

`solver::rail::Rail` follows `0x00f983e0..0x00f9860d`, reached through helper
thunk `0x00f91030` after Gimlet. It uses the Vehicle's `+0x31c` scalar and two
explicit runtime globals for its reverse blend. The control byte-`+0xd` fold
guards material lookup. Native `0x00f96860` maps configured material records of
stride `0x78`: category 3 selects `+0`, 2 selects `+0x28`, and other categories
select `+0x50`. Invalid mapped indices select configured record zero; Rust
reports a missing record zero rather than manufacturing coefficients.

Rail uses a float32 Y+X+Z projection, unlike Gimlet's widened x87 projection.
Its material interpolation preserves COMISS/CMOVBE's unordered behavior: a
zero-span `0/0` selects the upper normalized endpoint. Intermediate division
infinities/NaNs that the native clamp consumes are not rejected prematurely.
The fixed branch and disabled-control branch do not require unused numeric
material/projection inputs. All final published limits must remain finite and
ordered; missing required material data is an explicit local failure.

The composed audit exposed a producer/consumer gap in the earlier callback
model: TrackChassis writes native track factors `+0x38c/+0x390` as well as row
bounds. Rail then sums the CURRENT `+0x390` values. `Track::friction` and
`TrackCallbackResult::track_friction` now retain both factors; active tracks
replace them and inactive tracks preserve them. The phase commits those writes
before Rail evaluates. Callback errors roll back these fields together with
reports, helper state, row limits/caches and body buffers. Replaying Rail against
its pre-callback input array is not equivalent to the native helper sequence.

`audit_native_rail_0922.py` executes original Rail and material-selection code
for 780 cases. Only the two runtime-global float MOV reads and the selected
material-ID mapping MOV read are supplied at their exact instruction boundaries;
the executable remains read-only and all table/track/owner state is private.
This proves arithmetic around supplied runtime state, not those globals' or
the material map's production. `audit_native_track_passes_0922.py --with-anchors
--gimlets <corpus> --rails <corpus>` additionally checks 256 full native
solver/Vehicle/TrackChassis/Anchor/Gimlet/Rail sequences, including stored track
factors. Both corpora match exact bits in Rust debug/release; 28 isolated and
four composed cases run normally in CI. The isolated TrackChassis audit now
also compares factor writes and preservation of inactive tracks.

This is complete prepared-bucket support, not a complete Vehicle/world owner.
Selected-mode/resource composition, runtime global/material-map production, contact
production and the optional owner post pass remain under investigation.
The launcher retains the existing playable implementation, Rust still reports
`gameplay_ready: false`, and no Windows driving/FPS result is claimed.

## Standalone Rust JSON-shaped mode expansion

`modes::build_configurations` ports `physics_shared.__buildConfigurations`
and `__deepUpdate` from the pinned CPython 2.7 module. It takes an explicit
configuration, creates independent deep copies and returns the original
`vehicleType` plus a `modes` mapping. A non-null source `modes` mapping is removed
only from the initially created normal copy. Each named override starts from
the complete original configuration, recursively merges mapping entries and
retains the original `modes` field in that copy. A named `normal` override
replaces the initial normal entry. Null/absent/empty modes follow their distinct
Python branches; arrays/scalars replace values rather than merging elements.

The source helper has an important empty-map edge: merging an empty mapping
over an existing scalar returns that scalar unchanged. A nonempty mapping over
a scalar instead raises. Rust preserves the resulting value/error distinction
without modifying its input. JSON values do not represent Python object aliases,
cycles, arbitrary Mapping subclasses or non-string dictionary keys; those are
outside this boundary.

`tools/audit_mode_assembly_0922.py` runs only the original two function code
objects with closed reviewed globals/opcodes, plain JSON inputs and standard
copy/collections helpers. No client module is imported. Its 522 cases include
nested mode overrides, arrays, nulls, normal override, mapping conflicts and the
original extracted default configuration with and without supplied overrides.
Rust debug/release output matches the complete JSON result or local failure;
sixteen synthetic cases run normally in CI. This proves mode expansion only.
The additional scalar/configuration boundary below does not establish native
geometry or complete descriptor/equipment/crew production. Rust runtime has no
Python or game dependency, and the gameplay capability remains unchanged.

## Standalone Rust scalar vehicle-mode projection

`vehicle_modes.rs` ports `updatePhysicsCfg`, `applyRotationAndPowerFactors`
and the scalar/configuration part of `configurePhysicsMode`. Explicit inputs
include selected engine/chassis names, configuration mappings, material-name
IDs, descriptor mass/name/siege/hull-aiming fields and gravity factor. It
preserves Python double arithmetic before the native settings-reader boundary,
including power/rotation factors, speed/overspeed limits, engine-torque gravity
scaling, native tonne conversion, chassis mass and wheel dry-friction settings.
Values are copied transactionally; Python object alias identities and destructive
partial-write exception handling are outside this JSON-shaped boundary.
Duplicate material IDs are rejected because JSON map ordering does not prove
CPython 2.7 dictionary collision precedence.

The caller supplies `GeometryProjection`: float32 hull size, hull-box Z offset,
turret-top position, and scalar turret-top width. The oracle executes the exact
CPython 2.7 code objects with two explicitly skipped native-Math blocks
`[692,864)` and `[952,1166)`, preseeded with those same projection outputs.
It does not implement or fake Math.Vector3 or claim that BSP AABBs are native
padded hitTester bounds. `tools/audit_vehicle_modes_0922.py` checks 256 scalar
mode projections, 256 unmodified module updates and 256 unmodified factor
projections. `configure_modes` also composes independent mode expansion with
per-mode scalar projection in the reviewed `configurePhysics` 246..307 order;
every resulting mode requires explicit geometry. Another 64 composed sets
check complete outputs, normal overrides, independent engine/radius changes
and missing-geometry rollback. Complete JSON values match in debug/release. Genuine geometry
production, full selected descriptor/equipment/crew data and native settings
conversion still remain before this can assemble a playable vehicle.

## Standalone Rust initial runtime globals and explicit overrides

`engine_settings::EngineScalars::read` projects the scalar portion of Engine
reader `0x00f7ecd0` from an explicit already projected engine dictionary.
`smplMinRPM`, `idleRPM` and `startRPM` narrow to float32 before multiplication
by the exact image constant `0x3dd67750` at `0x0174bbe0`; target speeds are
already angular values and are not converted again. Inertia, choker fields,
power and join ratio are mandatory separate scalar inputs.
`tools/audit_native_engine_settings_0922.py` executes the three original RPM
publication blocks with explicit float32 input words and a read-only image.
The local corpus contains 408 publications, with eight cases retained in CI.
This excludes Python dictionary conversion.

The reader first rebuilds the mode loss curve (`0xf7ed31..0xf7eda8`): tuple
reader `0xf7e3e0` requires exactly two `engineLoses` items and narrows each to
float32, `0xf78ae0` clears the curve, and `0xf789b0` appends
`(mode+0, a)`, `(mode+0xc, b)` and `(mode+0xc * 3, b * 6)`, skipping a point
whose squared distance from the stored tail is below the word at `0x14d6300`.
Mode `+0` and `+0xc` are read before the same call overwrites them with the
configured `smplMinRPM` and `engVelMax`. The image has one call of the reader
(`0xf90d25`), and it passes the 0x50-byte mode object constructed inline at
`0xf90ba0`, so both abscissae are the constructor immediates `0x42517084` and
`0x43517084`, not configured values. `engine_settings::loss_curve` keeps the
two abscissae explicit; `EngineSettings::read` supplies those constructor
words and `motor_mode` joins power (`+0x4c`, copied from `+0x2c`), inertia,
the curve and the `0x174d678` argument minimum into `MotorMode`. Its
`idle_speed` is mode `+8`, which the reader stores from `startRPM`; `idleRPM`
is mode `+4`, the separate idle-throttle target of `0xf7f220`.
The audit executes the original clear, comparisons and products for 206 loss
curves (22 retained in CI), including explicit non-constructor mode words that
reach the duplicate-point branch, and exports the three image words. The
allocating vector append `0x8a2210` is replaced by a fixed-capacity store of
the same eight bytes. The curve peak pair at `+0x10/+0x14` is not represented.
This does not cover Python tuple conversion, the preceding `engineTorque`
projection, or engine-body construction and mode selection.

Mode application `0xf7ea60` (called from `0xf844e9` after the core tensor
setup) disables an enabled motor and stops it through `0xf560d0`, stores one
in body mass and inverse mass, builds `D3DXMatrixScaling` of mode `+0x18` on
all three axes, inverts it with `D3DXMatrixInverse` into the local inverse
inertia, and refreshes the world tensor with the stored transposed basis and
two `0xf705c0` products. A disabled motor keeps its body speed.
`orientation::scaling_inverse` reproduces the installed SSE inverse
(`d3dx9_43` +0x1bcb61) for a scaling matrix: minors and determinant in
float32, an RCPSS estimate refined by one Newton step, and zero cofactors
that take the reciprocal's sign. It is therefore not an ordinary division and
is same-host evidence like the other D3DX profiles. `MotorState::apply_mode`
composes it with the existing speed setter and publishes nothing when the
inertia is rejected. The helper's op 5 supplies 581 scaling inverses to the
orientation corpus, and `tools/audit_native_engine_reset_0922.py` executes
the original reset, setter and products for 256 cases with that helper; all
match bit for bit on the reviewed host. The transposed basis is an explicit
audit input, and mode selection, engine construction and the stock game's own
D3DX load remain outside this evidence.

The same Vehicle mode application `0xf84370` (one direct call at `0xf8b8a3`
and one `.rdata` slot) first sets the core body. Mass is
`(1-chassisMassFraction)*fullMass` from selected chassis mode `+0x68` and
vehicle mode `+4`, and inverse mass is an ordinary float32 division. Reader
`0xf846c0` stores `hullInertiaFactors` at vehicle mode `+8..+0x10` and
`hullSize` at `+0x14..+0x1c`. Each inertia axis is the sum of the other two
squared extents, times its factor, times the hull mass, times the word
`0x3daaaaab` at `0x150ea34`, in that order; the three values go through the
same scaling and inverse pair. `core_mass::CoreMass::read` reproduces this
with explicit narrowed inputs and rejects a zero mass or inertia.
`tools/audit_native_core_mass_0922.py` executes `0xf8438a..0xf844e0` for 256
cases with the reviewed D3DX bridge; mass, local and world tensors match bit
for bit on the reviewed host. The leading virtual call, the later chassis
call and the callback registrations of that function are not covered.

Wheel mass/tensor production now has its own selected-mode boundary.
`wheel_mass::WheelMass::from_mode` reads the independently narrowed
`chassisMass`, `wheelRadius`, `wheelInertiaFactor` and
`wheelFwdInertiaFactor` from chassis offsets `+0x64/+0x60/+0xa4/+0xa8`.
Setup `0xf8802e..0xf8805e` divides chassis mass by ten; the vector insertion
at `0xf866f0` dereferences the two factor arguments in order before calling
wheel constructor `0xf7f280`. Its `0xf7f6e9..0xf7f7a4` block stores mass and
ordinary float32 inverse mass, then forms
`Ix=(((mass*wheelFwdInertiaFactor)*radius)*radius)*0.5` and
`Iy=Iz=(((mass*wheelInertiaFactor)*radius)*radius)*0.25`. The two D3DX calls
produce the local inverse tensor; two `0xf705c0` products refresh world
inertia. Rust retains this product order and the existing scaling-inverse
profile, rather than squaring radius first or reconstructing chassis mass
from already narrowed vehicle fields.
`tools/audit_native_wheel_mass_0922.py` checks reader/argument anchors and
executes both original arithmetic blocks with the reviewed D3DX bridge.
All 256 mass/local/world tensor cases match exact bits on the reviewed host.
Ordinary tests retain 18 captures, with a small relative/absolute tensor
tolerance for cross-host reciprocal rounding; the full opt-in corpus remains
an exact-bit same-host check. Missing, nonfinite and degenerate fields fail
without substituting a mass or tensor.
`SelectedMode` owns this reader and constructs ten wheel bodies from explicit
`BodyMotion` inputs. A failure reports its wheel index and returns no partial
array. This supplies body mass/tensors only: native pose/mount production,
spring settings, caches, chassis mode lifecycle and Dynamics remain open.

The Tank planner's mode inputs have three native owners, already fixed by the
field offsets of the drive-control audit. Engine mode supplies `+0x28`
`smplEngJoinRatio`, `+4` `idleRPM` speed, `+0x1c` `idleChoker`, `+0x20`
`rotationChoker` and `+0x24` `rotationByLockChoker`. Chassis reader
`0xf822a0` stores `brake` at `+0x88`, `rotationBrake` at `+0x8c`,
`trackToBeLockedDelay` at `+0x90` and `wheelRadius` at `+0x60`. Vehicle reader
`0xf846c0` stores `isRotationAroundCenter` at `+0x38`,
`centerRotationFwdSpeed` at `+0x3c`, `movementRevertSpeed` at `+0x40` and
`angVelocityFactor` at `+0x4c`. Each number is an x87 return narrowed by
`FSTP` with no arithmetic before its store. `drive_control::Mode::read` and
`CoreMass::from_mode` read these keys from one configured mode dictionary and
fail on any missing key; a test applies them, with `EngineSettings::read`, to
the original configured-mode fixtures. Boolean conversion `0xf81a60` and the
three-number reader `0xf83d20` are represented as a JSON boolean and a
three-item array; their Python-object handling is not audited.

`tools/bake_physics_runtime_0922.py` exports exact PE-loader initial state,
with section/address/storage provenance. Rail ARG_ONE at `0x01a5ba38` is the
initialized `.data` float32 0.5. ARG_ZERO at `0x02131b10` and the 256-entry
material map at `0x021316f8` lie in that section's virtual zero-filled tail;
group count `0x01a5b968` is initialized to 1. This is not a separate `.bss`
section and is NOT evidence of effective configuration after game startup.

`physics_runtime::RuntimeParameters` requires this explicitly exported resource,
validates the pinned initial values/provenance, and has no Default fallback.
Typed overrides implement the two reviewed `wg_setupPhysicsParam` keys and
the valid integer-domain `wg_setupGroundMaterialsMap` publication: replace
the map with -1, assign each material ID to its outer group index in order,
and let later groups overwrite repeated IDs. IDs above 255 fail. Lookup
`0x00f600d0` returns -1 outside that domain. Rail receives ARG_ONE as blend
start and ARG_ZERO as blend end, and existing material selection uses the
mapped record index. Rust invalid overrides preserve prior state; native
invalid-call reset/decref and Python sequence conversion are not reproduced.

The native audit executes fenced original group-count/assignment/lookup
instructions and the native scalar-narrowing suffix. Global data pages are
private writable shadows with a write-address fence; executable pages remain
immutable. The native memset call's arguments are checked and its clear is
seeded explicitly. It checks 133 group publications and 522 narrowings.
Later dynamic/configuration callers remain an unresolved boundary: absence of
literal Rail/map names in scripts.pkg is not proof that no override occurs.

Wheel resistance now has four independent typed setup publications, in consumer
address order: `SLOPE_ROLL_RES_HULL_TILT_COSINE_SLACK` (`0x02131b00`),
`SLOPE_ROLL_RES_ARG_ONE` (`0x02131b04`), `SLOPE_ROLL_RES_ARG_MAX`
(`0x02131b08`) and `SLOPE_ROLL_RES_VAL_MAX` (`0x02131b0c`). The audit checks
each exact key string, comparison branch, destination and shared float-converter
call at `0x00f60d99`; the scalar corpus covers each publication's narrowing.
`RuntimeParameters` retains each explicit value separately and exposes the
consumer tuple only after all four have been supplied. Duplicate keys replace
their earlier value; invalid batches preserve all prior runtime state.
The v1 initial-image resource does not export these four globals, so reading it
leaves them unavailable rather than interpreting zero-fill as effective tuning.
`SelectedMaterials` reads resistance globals from this runtime owner instead of
keeping an independent array. Inactive wheel resistance still does not request
unavailable globals. The stock scripts.pkg contains no literal references to
these four keys, and `physics_shared.updateCommonConf` does not publish them;
this is a static search boundary, not proof against dynamic/native callers.
Live observation on 2026-12-26 now supplies the four wheel-resistance words
for one installed offline #1513 session: all are positive zero (`0x00000000`).
`tools/capture_live_physics_runtime_0922.py` opens only QUERY_INFORMATION and
VM_READ access, verifies the exact executable and four live setter anchors,
relocates addresses against the main module base, and reads the 16-byte block
at preferred VA `0x2131b00`. Visible player PID 30064 and worker PID 32928
matched in hangar and twice during `38_mannerheim_line`; current player/worker
logs independently established the battle stage. Raw captures with timestamps
remain under ignored `server-rust/target/live-runtime-*.json`. This is observed
runtime state for this session, not an inference from image zero-fill, a
universal retail default, or proof against later changes. Complete selected
ground resources retain their separately documented development-model scope.
`RuntimeParameters::apply_live_wheel_resistance` imports an explicitly selected
capture, checks build/format, four unique keys, finite words and matching numeric
values, then publishes all four overrides together. Missing captures remain
missing inputs. The actual worker battle repeat capture passed the ignored
`live_capture_applies_explicit_wheel_resistance_words` integration test; ordinary
tests cover explicit zeros and transactional rejection of a mismatched word.
`SelectedMaterials::from_configured_mode` joins an already projected mode to
the existing native material reader and runtime owner. It rejects missing
chassis data, incomplete material groups, unavailable resistance globals and
invalid explicit initial-ground/category-factor state before returning an
owner. The ground snapshot is supplied by the lifecycle caller; assembly does
not reset it or select a replacement from the new mode. Synthetic machine
regressions now enter through this boundary. This proves assembly validation,
not provenance of still-missing effective resources or complete tank creation.
An exhaustive packed-XML traversal of the pinned scripts.pkg's 790 vehicle
item-definition XML members found 6,090 `rollingFriction` fields and no occurrences
of the other nine GroundRecord field names. This bounds the missing-resource
problem across the installed vehicle catalog, rather than only MS-1 or the
narrow exporter: those XML members cannot supply complete ground records.
This search does not cover other packages, native constructor state or later
runtime publications, and does not justify synthesizing the missing fields.
The original full parser bounds the gap further. `_xphysicsParseGround`
(`items/vehicles.py` lines 4345–4362 in the pinned bytecode) reads seven
fields through `_parseFloatList`, whose `_xml.readFloat` call has no default
and raises on a missing subsection: `dirtCumulationRate`, `dirtReleaseRate`,
`dirtSideVelocity`, `maxDirt`, `sideFriction`, `fwdFriction` and
`rollingFriction`. It then multiplies `dirtSideVelocity` and
`dirtCumulationRate` by `component_constants.KMH_TO_MS` (0.27778) and reads
`hbComSideFriction` (default 0.0), `hbSideFrictionAddition` (default 0.0) and
`rotationFactor` (default 1.0). Those three defaults are original code, so a
resource without them still yields a reviewed value. The other six missing
fields have no producer in the installed client: the stock XML holds only
`rollingFriction`, the full parser fails on it, and
`g_defaultTankXPhysicsCfg` has no `grounds`. They are server-only data, and
choosing values for them is a product decision rather than a porting step.

`tools/audit_ground_resource_shape_0922.py` reports what the client does ship.
All 1,015 installed detailed chassis have one shape: six materials (`ground`,
`metal`, `sand`, `snow`, `stone`, `wood`), each holding only
`medium/rollingFriction`. There is no `soft` section, which
`updatePhysicsCfg` requires, and no `firm` record, so the gap is the six
fields of every record plus the whole soft and firm records. Within a chassis
all six materials carry the same value. Its ratio to the same chassis's
classic medium `terrainResistance` is 0.0805 for 926 chassis, about 0.1006 for
69, and one of 14 other values for the remaining 20.

On 2026-12-19 the user selected an explicit development model for this gap.
`development_grounds::DevelopmentGrounds` reads a separate approved resource
(`server-rust/development-ground-model.json`) holding the six missing fields
per firmness, and builds a chassis `grounds` section from genuine client
inputs: the client medium `rollingFriction` is kept unchanged, and firm and
soft rolling friction keep the chassis's classic `terrainResistance` ratio to
medium. That ratio rule is an inference from the catalogue relation above, not
a reviewed producer. The section then goes through `parse_grounds`, a port of
the original `_parseSectionList`/`_xphysicsParseGround` pair including its
three defaults and `KMH_TO_MS` scaling, and through the existing
`update_config` and `GroundTable::read`. The model rejects an empty approval
record, materials that disagree and a zero medium resistance. Its friction
values are development tuning: they are not retail data, were not measured on
a client, and the four dirt fields are zero because no implemented kernel
consumes them and their native consumer is untraced.

`development_grounds::selected_grounds` performs that join for one installed
selection from the vehicle catalogue. The other detailed chassis and engine
fields need no model: `_readXPhysicsClient` returns only `smplEnginePower` and
`grounds`, and `updatePhysicsCfg` shallow-updates the shared
`g_defaultTankXPhysicsCfg` copy with them, so the shared values are what the
original code itself uses for client data. An ignored test with the locally
baked 43-section `physics.json` assembles installed MS-1 this way: catalogue
resources and development grounds enter `assemble_configuration`, the
reviewed loader bounds enter `configure_modes_from_bounds`, and the normal
mode then satisfies `EngineSettings::read`, `drive_control::Mode::read`,
`CoreMass::from_mode` and `ChassisMaterials::read` with six ground groups.
The same client data without the model is rejected. Its hull-aiming descriptor
now comes from the MS-1 resource itself. The test proves settings assembly
only: no body is constructed and nothing is simulated.

`tools/bake_vehicle_hull_aiming_0922.py` projects the exact VehicleType reader
`_readHullAimingParams` (lines 6959..6978). Pitch availability tests existence
of `hull_aiming/pitch`; yaw availability independently tests `hull_aiming`.
Enabled uses DataSection.readBool's absent false result. Correction center
defaults to zero. Speed and angles narrow resource values to float32 BEFORE
the Python radians conversion; absent speed defaults to zero, but a PRESENT
nonpositive speed is rejected by `_xml.readPositiveFloat`. Angle signs are
preserved here and inverted only by the existing configuration projector.
Empty leaf sections still count as available and have no child fields.
MS-1 has neither section, so both availability flags are false and normal-mode
`enableSabilization` is true. These are original-reader results, not a physical
development model or evidence that the hull can actively aim.

`audit_vehicle_hull_aiming_0922.py` executes the original reader and its two
original `_xml` scalar validators over explicit narrowed DataSection inputs.
It imports no game module and excludes source parsing/native DataSection
conversion from its evidence. All 680 advertised vehicle definitions match,
including the four Swedish types with hull aiming. Ordinary Rust tests retain
MS-1 and all four aiming types; Python tests cover absent/empty sections,
float32-before-radians, malformed inputs and present-zero speed rejection.
`ModeDescriptor::from_hull_aiming_resource` validates build, vehicle identity,
complete typed shape, finite radians and positive selected mass before joining
independently resolved weight and siege availability. Cross-vehicle resources
are explicit errors. This removes the borrowed descriptor from the installed
MS-1 settings integration test; full machine construction remains separate.
`selected_mode::SelectedMode` now joins the engine, drive, core-mass and
material readers at one reusable boundary. Runtime overrides, retained ground,
category factors and the query provider remain explicit inputs. Reconfiguration
publishes the complete candidate only after every reader succeeds, preserving
the retained ground and query state. Focused tests cover late material failure,
successful replacement and missing effective runtime overrides. This is settings
ownership plus the reviewed core/motor mode block: `construct_core_and_motor`
creates the two bodies from explicit `BodyMotion` and `MotorState` inputs,
using selected mass/tensors and the existing motor reset. Its creation inputs
do not claim to reproduce the untraced native vehicle constructor.
`apply_core_and_motor` stages core mass/tensor publication before motor-mode
application, validating both world tensors before committing. The combined
`reconfigure_core_and_motor` transaction retains all settings and bodies on a
late motor failure. Successful application preserves core pose, velocities,
history, normalization state, buffers and dt; the existing motor reset owns
the enabled/disabled angular-speed and recorded-history behavior. Tests cover
both enable states with/without history, invalid motion, zero motor inertia
after valid core settings, and successful replacement after body advancement.
An opt-in test replays 256 saved core-mass and 256 saved engine-reset native
cases through selected-body construction, checking mass, local/world tensors,
motor compensation, angular speed and history by exact bits on the reviewed
host. It reuses the two independent audited blocks; it does not execute the
complete Vehicle mode function. The leading virtual call, later chassis setup,
wheel pose/mount production, concrete Dynamics owner and complete machine remain open.
`tools/audit_physics_resource_sources_0922.py` makes the wider stock-package
search reproducible after pinned-client inspection. Across 125 packages and
3,426 XML/JSON/settings/cfg members, it finds only `rollingFriction` among
the ten ground field names, and none of the four wheel-resistance setup keys.
The report counts raw name bytes (packed XML interns names, so this is not a
count of parsed field occurrences). Candidates require reader/consumer review;
absence does not cover PYC code, other suffixes, external resources, native
state or dynamic runtime values. Reports remain generated local artifacts.

```bash
python3 tools/audit_physics_resource_sources_0922.py \
  --client "$WOT_0922_CLIENT" \
  --output server-rust/target/physics-resource-sources.json
```

## Standalone Rust owner timing and reset boundary

`WorldSettings::native_creation` is an explicit fresh-owner profile, not an
effective live-world default. Original constructor stores at `f56fad`,
`f56fb7` and `f57056` initialize one substep, ten total iterations and four
first-pass iterations. The owner audit executes these stores on poisoned
scratch memory; the corpus checks the typed creation profile independently
of the timing cases. Exposed `numSubsteps`, `numIterations` and
`midSolvingIterations` setters can replace the header, so configured/resumed
worlds must continue to provide their actual values through `new`.

`solver::owner::OwnerTimeSteps` preserves the outer owner's float32 frame-dt
division by its explicit `+0xdc` substep count (`0x00f57cbb`). The primary
solver clamps each requested substep. Object update `0x00f7cc00` passes the
unclamped substep to its body, while Vehicle/Tank wrapper `0x00f51610`
dispatches through `wrapper+0x910`, vtable slot `+0x18`, to `0x00f855c0`.
RTTI identifies vtables `0x0174de74/0x0174deb4` as WGPhysics Vehicle/Tank,
not TrackChassis. Their core loads solver `+0x20` through core `+0x1ac`
and forwards that clamped dt to core body `+0x1c8`. Internal TrackChassis
(`0x0174dd08`, slot `+0x14`, `0x00f893f0`) likewise reads solver dt and
forwards it to each track's `0x00f80430`. Track-body integration contains
additional cross-axis alignment beyond the generic body kernel; timing parity
does not establish that missing behavior.

The last outer substep requests an additional phase. Its header reconstructs
dt as float32(substeps)*requested_substep_dt (`0x00f5841e`), which may differ
from the original frame request by rounding. Its solver uses zero first-phase
iterations and the explicit total count. Additional helper-body integration
also reads this additional solver's clamped dt. `OwnerTimeSteps::advance_frame`
now dispatches explicit `PhaseProducer` inputs for every primary substep and
requests fresh additional-helper work only after the final integration. Bodies,
producer state and published caches commit together. The producer must establish
contact inputs and helper eligibility; this API does not manufacture them.

Registration reset `0x00f718e0` runs before ordinary body updates and after
the optional pass. It clears body/constraint/bucket/report-group registration
and sets registered body `+0x1c4` to -1, preserving physical/main/split body
buffers. The callback list is cleared separately. The additional phase creates
fresh registrations and constraints, including the separate core `+0x740`
helper body via `0x00f8e060`; solving primary rows a second time is incorrect.
The native owner audit fences original timing, vtable dispatch and reset code
before integration/contact calls. This remains an ownership contract rather
than a complete world driver or Windows driving acceptance.

`simulation::advance` composes the previously audited registration,
preparation, prepared-bucket sweeps and generic rigid-body integration. Each
call owns fresh registration/row storage and publishes bodies, histories and
optional track callback state only after every body accepts its motion. It
supplies the selected solver inverse dt to all constraint preparations while
retaining explicit per-body integration timesteps. Synthetic multi-step tests
exercise support, drive/coast/brake, friction, split-only pose correction,
contact removal and rollback after a late body failure. This is composition
evidence, not a new native world-phase audit: force clearing, contact generation,
contact-cache identity, internal track alignment and additional helper-body
eligibility/preparation remain external. The executable `rigid_body_scene`
example deliberately supplies loads and contacts rather than claiming those
missing Vehicle contracts. Typed integration now distinguishes generic bodies
from track bodies; core motion completes before the track-specific alignment
reads its first basis row, independently of their storage order.

The track update at `0xf80430..0xf80608` is implemented in `track.rs` and
audited through `tools/audit_native_track_motion_0922.py`: generic integration
is followed by a cross-axis correction whose angle is the cross magnitude,
not `asin` of that magnitude. The runtime squared threshold remains explicit.
The spring producer at `0xf87bf0` is in `suspension.rs`; it transforms the
COM-relative mount using the native affine SSE grouping, combines the existing
compression/stiffness kernels and emits the actual unbounded type-1 core/wheel
constraint. Native captures cover complete track updates and spring descriptors.

`chassis.rs` implements wheel-ray preparation and normal/contact-point
projection from `0xf7fba0`, ordinary unlocked contact-row production from
`0xf881a0`, and common movement-signal decoding from `0xf85a30`. The ray's
extension is proximity-only: a hit beyond nominal wheel reach does not support
the wheel. Unknown terrain coverage is an explicit failure. Scene provider
RTTI/dispatch establishes that `Terrain2SceneFeature` writes a true normal flag
at `0x6c911a`, while `StaticModelFeature` writes false at `0x6c109e`; static
normal policy therefore comes from core mode and its runtime blend setting.
Raw BSP flags are not silently converted to a terrain material. The reviewed
no-destructible BSP callback (`0xf5e600`) rejects flag bits `0x50` and material
IDs `0x47..0x64`. Its Rust filter is checked against all 65,536 native flag
decisions and continues traversal past rejected faces to the next surface.

BSP triangles hold a material index, and a compiled BSMO model names the indices
it owns with their flags. Several models share one BSP: `bld000_base` has three
intact modules and three wrecks. On `38_mannerheim_line` and `06_ensk`, 91 of
124 models with foreign triangles match their compiled collision bounds
within 2 cm only after selecting rows by index value; the other bounds are looser
than any BSP selection. The exporter therefore writes the selected flags. The
flag half of the predicate (`0x50`) also applies to intact destructibles; its
kind half belongs to the destruction callback.

The Rust server's destruction state follows the original
`Vehicle._isDestructibleMayBeBroken` bytecode: `0.5 * mass * speed^2 * 0.00015`,
scaled by `(mass / unitVehicleMass) ^ kineticDamageCorrection` for everything but
structure modules, must exceed `ceil(scale^2 * health)`. The audit runs that code
object and `scaledDestructibleHealth` on 240 synthetic cases. Contact, reachable
speed, tree and shell rules come from the working `destructibles_sensor.py`, not
from a native capture. Trees stop no native ray: on 06_ensk, mask-128 segments
across every trunk at four heights hit none of 66 apple, 44 birch, 77 dry, 11
horse-chestnut and 108 maple trees, and only 11 of 289 lindens, oaks and spruces,
probably on other geometry beside them. `StaticTreeFeature` tests a BSP which its
constructor clears and for which no writer was found. So the Rust server lets
shells and sight through trees, and only a felled crown conceals, as in the
working `foliage.py`. Its fall runs the original encoder and
`_DestructiblesAnimator` bytecode law on 24 synthetic trees. The lean limit ports
`wg_getDestructibleFallPitchConstr` (`0x6b4ad0`): two probe rays, then a bisection
for the lowest free angle. With the no-destructible face filter 2301 of 2380
answers captured on 06_ensk agree within 0.001 rad; the rest are unexplained. A
compiled destructible names its replacement model in
`fragile_model_info_items.destroyed_model_index`; rubble faces with normal
destructible kinds `71..86` are dropped, because the client controller reports
the item broken. On `06_ensk`, 2,284 material rows of intact fragile objects carry
flag `0x80`, so a shell must be tested against the item's reviewed box.

`solver::mixed` adds the independent linear/angular coefficients consumed by
motor/track preparation at `0xf71af0` and its one-body form `0xf723a0`. They
cannot be represented by the existing point-anchor constraint. The original
pair RCPPS profile and one-body scalar division remain distinct; native captures
check both forms, cached seeding, coefficients, forcing and subsequent surface
sweeps. Ordinary unlocked contacts and decoded controls do not complete the
engine, transmission, braking/locking or full vehicle producer.

Resource investigation also separates two native owners. The retail
`Vehicle.__startWGPhysics -> initVehiclePhysicsClient` path constructs the
legacy presentation wrapper, center of mass and damper springs; its constructor
leaves wrapper `+0x910` null. It does not configure the detailed Vehicle/Tank
core at `0xf855c0`. The full `physics_shared.configurePhysics` path belongs to
server/editor/forced initialization. Client `_readXPhysicsClient` exports
selected engine parameters and chassis grounds, but omits the individual full
server suspension/drive records. Shared detailed defaults are present, and can
be used as an explicitly selected development model; their presence is not
evidence of retail per-vehicle server settings. `vehicle_modes` now implements
the original installed-module selection prefix and native-vector projection
from supplied genuine descriptor bounds. The loader bounds producer is now
reviewed for the embedded BSP v2 NodelessModel path below; connecting it to
complete selected descriptors and constructing the detailed core remain separate
boundaries.

## Standalone Rust model bounds source

`ModelHitTester.loadBspModel` bytecode in the exact `ModelHitTester.pyc` stores
the unmodified tuple returned by `WGBspCollisionModel.getBoundingBox`. The native
wrapper at `0xf44a60` calls model vtable slot `+0x2c`; NodelessModel's implementation
at `0x919a20` returns its loaded Visual's `+0x30` box. The wrapper returns the two
corners plus the larger corner norm. It does not add a padding constant. Its
radius arithmetic at `0xf44b12..0xf44b66` is not an AABB half diagonal or the
distance of an independently selected farthest corner.

The Visual loader reads `boundingBox/min` and `boundingBox/max` at
`0x9786de..0x97876a`. Its following branch can union that box with the loaded
BSP tree's box. For embedded `bsp2`, `0x9794c0` returns true on a fresh load,
suppressing the union. A BSP cache hit in `0x979210` returns false and permits
it. A model cache hit instead reuses that model's existing Visual. The BSP v2
reader at `0x1178230` copies header bytes `+0x1c..+0x33` into tree `+0x20..+0x37`;
these are not recomputed triangle extrema. On the installed MS-1 resources,
Visual decimal rounding and BSP header values differ by a few float32 units,
so these branches must not be collapsed into a single guessed box.

`tools/bake_vehicle_model_bounds_0922.py` exports the reviewed embedded BSP v2
path and requires an explicit `--bsp-cache-state fresh|cached`. It reports the
Visual box, BSP header box, resulting box and radius separately. A separate
`_bsp.visual_processed`, primitive override, absent/invalid box or unsupported
BSP fails instead of supplying dimensions. This does not replace the existing
authored-triangle exporter or establish the cache history of a running client.
The selected MS-1 chassis, hull and turret resources export successfully without
launching the game. No consumer yet feeds this export into live machine creation.

`tools/bake_vehicle_descriptor_geometry_0922.py` joins those boxes to the selected
installable chassis/turret and the authored hull/turret mounting positions. Its
output is directly deserializable as Rust `vehicle_modes::DescriptorGeometry`.
This producer is explicitly default-mode and single-turret; it rejects other
turret layouts and missing/uninstallable components. `VehicleType.__init__`
bytecode 2183..2201 reads `useHullZ` with a false default; the producer preserves
that contract. The installed MS-1 fresh/cached exports both pass the Rust
geometry projector against original CPython bytecode plus native Vector3
operations using explicit shared development dimensions (bodyHeight 2.5,
clearance 0.25). Equipment, crew, siege override selection and live machine
construction are still outside this resource-to-projection check.

`tools/audit_native_model_bounds_0922.py` checks both reduction branches and
radius arithmetic against 256 bounded original-instruction cases, including
signed-zero equality and asymmetric boxes. Eighteen captures run in ordinary
Python tests. This proves those arithmetic intervals, not execution of the full
resource manager, native object allocation, or Windows gameplay acceptance.

## Standalone Rust Tank pre-step flags

`drive_frame.rs` ports Tank `0xf910e2..0xf91159`, the complete turn-response
predicate at `0xf85820`, and chassis flag stores at `0xf895f3..0xf89699`.
The snapshot belongs before the control planner rewrites its side records.
Engine enablement, effective requested flags and existing brake flags select
chassis `+0x134` (paired mode). Core mode selects `+0x135`; angular velocity
projected on current core up selects `+0x136`. The turn predicate compares
the masked numeric values `requested & 2` and `requested & 8`, not their Boolean
truth values. Raw turn/move bits select `+0x137/+0x138`. `+0x139` compares twice
the selected reverse-speed threshold strictly against absolute forward speed.

`transmission::Plan` now requires the pre-step flag snapshot. The machine sets
the Chassis callback's paired mode and derives each contact's fixed/dynamic
slip choice and owner boost flags from it. Material coefficients remain explicit
provider data. Control `+0xd` is an aggregate of current side contacts, not a
persistent slip/material setting: parent preparation clears it at `0xf82bc0`,
then `0xf82020..0xf82035` ORs each wheel's acquired `+0x3c8` contact into its
selected side. The machine now acquires all ten contacts before producing rows
and grip scales, rebuilding those two flags on every substep. It requires two
Tank side controls. Material-provided fixed/owner/side flags cannot override
live phase ownership. A regression makes wheel 9 the only second-side contact:
wheel 0 must already receive lateral boost, and lose it when wheel 9 lifts again.
Synthetic input regressions now
run with conflicting provider profile requests and require identical motion
outputs, in addition to bounded forward/reverse/pivot/neutral behavior.

`tools/audit_native_drive_frame_0922.py` captures 1,024 cases against the original
bounded intervals, without replacing native functions. It explicitly supplies
the motion/settings snapshot after the excluded parent preparation. All flags
match in debug/release; 26 captures run in ordinary CI. The oracle excludes the
preceding parent preparation, COM aggregate, release timers and subsequent
wheel effects. This does not complete those producers or live machine creation.

## Standalone Rust track contact tangent frame

`solver::contact::tangents` ports `0x00f8839c..0x00f884a5` within the
TrackChassis contact-row producer. Inputs are the existing track direction at
`+0x15c` and contact normal at `+0x3e4`, already in the same physics frame.
The first tangent (`+0x374`) normalizes the cross of direction and negated
normal. The second (`+0x380`) crosses the first tangent with the negated normal
WITHOUT another normalization. Nonunit normals therefore retain their scale
in the second direction. Parallel and small-vector cases use the reviewed
D3DX zero-vector branch; Rust does not invent a replacement axis.

`tools/audit_native_contact_tangents_0922.py` executes only this instruction
interval with private track/stack storage and an immutable executable image.
It verifies the imported normalization thunk and services that call using the
previously reviewed owned x86 system-D3DX helper. All 532 cases match exact
float32 bits in debug/release on the capture host, including signed zero,
parallel directions, nonunit normals and tiny crosses. Ordinary CI checks 36
reference geometries with a 2e-6 absolute/relative tolerance because hardware
RSQRTSS estimates differ between processors. It does not assert cross-host bit
identity. This is the
same installed-D3DX profile boundary as orientation, not evidence of the stock
game's actual DLL dispatch. Contact acquisition, spring/drive preparation,
cached row ownership and full track-body integration remain separate work.

## Standalone Rust base-LOD terrain point kernels

The standalone server's terrain sampler is checked against the exact #1513
executable without starting a game process. `tools/audit_native_terrain_0922.py`
validates RTTI/vtable identities and reviewed instruction anchors, then executes
only the following small routines in an isolated x86 emulator. PE memory is
read/execute-only, scratch objects and stack are private, control flow is fenced
to the reviewed procedures, and each call has an instruction budget. This is
isolated client-kernel evidence, not a Ghidra decompilation or Windows gameplay
acceptance result.

- `TerrainHeightMap2` vtable `0x0150d2ac`, slot 20, points to `0x00ad4d80`.
  It divides local X/Z by float32 grid spacing, adds the base-LOD two-sample
  border, floors the image coordinates and tests `(ix ^ iz) & 1`. Even cells
  use the `00 -> 11` diagonal; odd cells use `01 -> 10`. Each side is a plane,
  not a bilinear patch. The constructor at `0x00ad3980` selects the border by
  LOD; the v4 load path at `0x00ad69d2` computes cell counts as image dimensions
  minus twice the border minus one. The server exports only base `terrain2/heights`
  images, not lower-LOD files.
- The v4 PNG consumer at `0x00ae89f0` reads packed signed int32 pixels. The
  SIMD loop at `0x00ae8c04` and scalar tail at `0x00ae8c52` convert int32 to
  float32, then multiply by the float32 `0.001` constant at `0x014b24fc` and
  `0x0150de90`. Double division by 1000 is not bit equivalent. Height-plane
  operations remain separate scalar float32 additions/multiplications, without FMA.
- `TerrainHoleMap2` vtable `0x0150d9c0`, slot 11, points to `0x00ae09c0`.
  Its point lookup truncates `dimension * ((1.0f / block_size) * local_position)`.
  Helper `0x00ae0960` clamps each index, uses row stride `ceil(width / 8)` and
  tests `1 << (x & 7)` in byte `row * stride + x / 8`. Load code at
  `0x00ae10a0` copies row bytes from the decoded `hol` image into that layout;
  all-hole/no-hole flags are cached optimizations of the same bitmap.

The Rust environment query capability is `environment_query_v2`. It returns a
selected triangle and geometric face normal at a clear point, `terrain_hole`
with no support/depth at a hole, and `missing_terrain` when the chunk is absent.
The face normal does not claim to reproduce the client's smoothed normal API.
Water depth is relative to this terrain face, not a bridge or other static body.
Native water-alpha edges, terrain collision traversal, suspension, complete
vehicle support, movement and timing remain outside this kernel audit.

An actual Redshire water-cell centre exposed a transport precision defect:
the approximate JSON decoder changed `-167.43717765808105` by one binary64 ULP,
which crossed a local float32 rounding tie and changed the height result. Exact
float roundtripping is enabled globally for both resources and LAN commands.
The optional resource corpus contains independently emulated client results;
the exporter no longer emits bilinear reference answers.

The standalone collision scene now combines authored static BSP triangles and
base-LOD terrain faces. Its time-domain grid traversal splits accelerated
paths at X/Z extrema and solves grid boundaries and triangle-plane crossings
analytically, including both plane roots. Terrain vertices use the reviewed
pixel conversion and checkerboard diagonals; this does not establish native
BigWorld collision traversal parity. Collision holes use rectangular bitmap
footprints with closed solid-cell edges, separately from the audited float32
point lookup. Native collision edge ownership remains unverified.

`world_collision_query_v1` returns the earliest known static/terrain hit,
clear coverage, or the first missing-terrain frontier. Missing coverage before
a later static hit prevents claiming that hit. `ballistic_query_v2` applies
this scene to accepted point projectiles; missing coverage or exhaustion of
the 65,536-visit traversal budget produces a local terminal failure rather
than silently discarding a shot or stopping the room. TCP fixtures cover
terrain hits and failure containment; exhaustive synthetic face comparisons
cover curved traversal and hole filtering. Vehicle hulls, suspension and
native material/mask behavior remain outside this collision model.

The Rust `shot_geometry` port reuses the existing Python adapter's transform
order: local roll, pitch, then yaw, with negative-up gun pitch. Its physical
shot pivot uses `hull.turretPositions[0]`, independent of the active mount;
the barrel-water endpoint instead uses `activeTurretPosition` and the gun
hit-tester bbox maximum Z. All mount/pose inputs are explicit, with missing or
non-finite geometry rejected. `projectile::Launch::from_gun` feeds the existing
frozen-flight owner from this pivot and selected speed/gravity/lifetime.
The Python-generated 48-case synthetic corpus tests both mount contracts,
compound poses and inverse aiming; the integration test moves the source tank
after launch and checks one terminal event at the frozen trajectory endpoint.
These are working-source comparison and local integration evidence, not a new
native oracle, real resource export, ammunition admission or client firing.

Crew effects on mobility come from the exact client's factors on the detached
descriptor. The driver's level gives `chassis/terrainResistance`, applied to the
selected rolling friction; `driver_virtuoso` gives `vehicle/rotationSpeed`, applied
to the six machine settings which a mode's `rotationFactor` reaches. A local test
compares that scaling with a mode configured with the factor. The development
profile fills the server-only `smplFwMaxSpeed`, `smplBkMaxSpeed`,
`angVelocityFactor(0)` and `gimletGoalWOnSpot/OnMove` from the same vehicle's
authored limits, and `isRotationAroundCenter` from its chassis; that mapping follows
the names and the measured result, not a captured server configuration. On flat
ground the MS-1, T-46 and BT-7 then reach their authored limits. No client resource
gives `centerRotationFwdSpeed`, and its shared default of 1 m/s let the hull centre of
a light tank with one track held pass it, so the planner left the pivot gear: the T-46
turned at 1.4 instead of 0.96 rad/s, the BT-7 at 1.8 instead of 0.94. By the user's
decision of 2027-01-01 the profile uses `smplRotSpeed` instead, hull width times
traverse, which is the outer track's speed in such a pivot. This is a rule of our own,
not game data; with it all three tanks keep the authored traverse. A 2027-01-01 installed-client session on a
T-46 drove, reversed at 5.5 m/s and used stock cruise control (1.5 m/s, then half
speed, released by S). A second session with this threshold and `driver_virtuoso`
turned the T-46 on the spot at 1.013 rad/s, its authored 0.96 with the skill's 1.055.

Repair speed is `factors['repairSpeed']` over 0.57, times
`miscAttrs['repairSpeedFactor']` of a toolbox, times an unused kit's passive, as in
`device_damage.repair_seconds`. `VehicleDescrCrew._calculateSkillEfficiencies` sums
the active carriers' levels over the whole crew, so every carrier owns an additive
share; the client computes each share with only that carrier trained. A knocked out
commander does not take his bonus on the others' levels along. The same method
returns zero for this skill when its `isFire` flag is set. The working adapter never
sets it, so the room does not either. The base times stay the adapter's own
reconstruction, because the client strips `healthRegenPerSec`. In installed-client
sessions of 2027-01-01 an MS-1 with a toolbox and two repairmen repaired its track in
5.25 s (5.36 expected, sampled each 0.25 s), a bare one 12.0 s after its last hit.

Device weight is `descriptor.physics['weight']`, which
`VehicleDescriptor.__computeWeight` sums over the modules and then over
`weightOnVehicle` of each device: a share of the vehicle plus kilograms.
`EnhancedSuspension` weighs nothing; its `chassisMaxLoadFactor` raises only the
limit which `_isWeightAllowedToChange` checks at mounting. Module health follows the
working adapter's `device_max_hp`: the descriptor's value times `chassisHealthFactor`,
`ammoBayHealthFactor`, `engineHealthFactor` or `fuelTankHealthFactor`, rounded.
`EnhancedSuspension` also halves `vehicleByChassisDamageFactor`. Only
`items.vehicles` and `items.artefacts` name that key, and nothing reads it, so its
server law is unknown and not joined.
`Definition::loaded` sets `fullMass`, `chassisMass`, `stiffness0` and `damping`; with 500 kg
added its complete modes equal those which the profile generator produces from the
heavier resource, for three tanks, up to one unit in the last place. Resting height
and pivot rates stay the same. On flat ground 600 kg take a T-46 from 7.15 to
7.00 m/s after two seconds and from 13.67 to 13.33 m/s after ten. In an
installed-client session of 2027-01-01 a BT-7 with a Christie suspension, ventilation
and a toolbox was taken at 14,381 kg instead of 14,181 kg with both tracks at 1.2,
drove, reversed and turned at its authored 0.942 rad/s. No track was hit in it.

The room joins explicit `gun::Definition` data to `gun::State` under
`tank_gun_v19`. Owner, generation and selected module identity are checked before
one immutable setup; neither a second configuration nor a stale command can
refill the gun. Initial full reload, intra-clip delay, shell changes, partial
clip reload and next-shell-on-exhaustion are ported from the working Python
`GunState`, as is its two-sigma scatter cone; 48 scatter cases use explicit
draws. Synthetic captures compare working source, not a native distribution.
Range is solved once at launch from the travelled path length, so it does not
depend on tick cadence. A launch must enter `Projectiles` before ammunition is
debited. Real TCP tests prove acknowledgement replay without another
launch/debit, foreign/stale rejection, shell identity and contained terminals.

`rust_gun.OwnGun` joins the stock trigger. Reviewed #1513 bytecode fixes its
order: `PlayerAvatar.shoot` needs a current shell, ammunition and no reload,
then sends `base.vehicle_shoot` and only afterwards starts its shot wait and a
two-second refire guard. `updateVehicleGunReloadTime` clears that guard and
announces completion on a transition to zero. `Vehicle.showShooting` presents an
own shot only while that wait is active, then cancels it. The adapter therefore
publishes ammunition, current shell and reload in that order, closes an
interrupted reload before starting another, and defers a refused trigger's
cancellation past the stock call. Older coalesced snapshots cannot rewind a
newer reply. The fire gate opens after the first acknowledged state, and shot
visuals are retired before the native map. Fake-engine tests cover this order.

One trigger of a burst gun is one group. `gun::State` ports `GunState`'s burst
rounds and `BurstClock`: the group is clamped to the loaded clip and carried
ammunition, the first round leaves at once and each later one after the
descriptor interval, with its own debit, scatter sample, projectile and terminal.
A late tick launches every owed round and credits the lateness to the reload,
which starts after the last round. A queued shell waits for the clip as before;
changing the shell now, a broken gun, death or a refused launch drops the rest.
The room launches later player rounds along the newest native ray, sent with
`tank_aim` while a burst runs; the target crew uses its own barrel and
`afterShotInBurst` bloom. `projectile_launch` names `burst_index` and
`burst_count`. The adapter calls `Vehicle.showShooting(count, False)` for the
first round only, and draws a tracer for each. The reference covers both source
owners edge by edge; it is not a native capture.
A launcher-installed #1513 session on 2026-12-31 used a BT-7 with the 23 mm VJa
(three rounds, 0.2 s, clip of twelve). A second connection counted three
debits and launches per trigger at 0.2 s, a clip interval after the last and a
full reload after the clip. 36 triggers under fire gave 108 rounds. While driving
at about 7 m/s each round started 1.4 m further on. Frames show the stock clip
drawn in groups, the counter falling by one per round and the clip interval. In
one earlier session the native trigger went silent after two bursts, with no
refusal in either log. Opening the in-game menu reproduces exactly that; whether
it was open then is not known. Muzzle sound was not checked.

The full reload is `gun.reloadTime` times the working adapter's `reload_factor`:
`miscAttrs/gunReloadTimeFactor` of the mounted devices and `gun/reloadTime` of
#1513's `VehicleDescrCrew`, both read on a detached descriptor. Tankmen are built
like `items.utils.generateDefaultCrew`, with skills added. The interval inside a
clip has no factor. The client's `loader_intuition` data gives a 0.17 chance; its
text lets two loaders add up. `GunState.sync_shell_index(instant=True)` is the
reference for its result and `BattleRuntime` for the exclusion of clips and bursts.
`loader_desperado` has no consumer in the client and none in the Python adapter:
the server applies its `gunReloadTimeFactor` 0.909 strictly below
`vehicleHealthFraction` 0.1, once, as the exact skill text says, together with a
rammer. The behaviour exactly at ten percent is an inference from that wording.
Launcher-installed #1513 sessions on 2026-12-31: a T-46 with rammer, ventilation
and brotherhood reloaded in 3.969 s (factor 0.8629; its commander loads and has no
commander bonus). 46 shell changes gave 8 loaded shells, each fired at once, with
the stock notification on screen. A BT-7 with ventilation showed 4.031 s against
4.123 s without it. With 14 of 230 health its running reload became 3.664 s and
kept its progress.

Laying uses the same factor dictionary: turret and gun speed, `shotDispersion` and
`gun/aimingTime` with `miscAttrs/gunAimingTimeFactor`. They enter
`Avatar.updateTargetingInfo` together with the server's module and crew losses.
`getOwnVehicleShotDispersionAngle` multiplies the whole bloom sum, the shot's part
included, by `miscAttrs/additiveShotDispersionFactor` squared. It reads that value
from the mounted descriptor, so the own Vehicle carries its devices. #1513's crew
chain has no processor for `gunner_smoothTurret` and `driver_smoothDriving`; their
`shotDispersionFactorPerLevel` (0.00075 and 0.0004) at level 100 equal the working
adapter's 0.925 and 0.96, applied without a crew bonus.
Vision follows the working `loadout.spotting_profile` and `spotting.py`.
`stereoscope` replaces the optics factor and `camouflageNet` adds
`camouflageNetBonus`, each after its `activateWhenStillSec` of 3.0; turning in place
does not count as movement. The share of each spotting skill is the difference
between native runs with only that carrier and with none, and is lost while he is
out. `syncVehicleAttrs` and `updateVehicleOptionalDeviceStatus` present the result.
A launcher-installed #1513 session on 2026-12-31 used a T-46 with aim drives,
stereoscope, net, both bloom skills, both view skills and camouflage. The server
reported 325.7 m, 407.1 m after three still seconds and 325.7 m again on moving
off; frames show the view circle and both slots follow. The native gun ray held
0.03585 rad at 7.4 m/s against 0.03739 without the set, the 0.96 of smooth driving,
and 0.0061 against 0.0077 about 4.5 s after stopping. One run without the set showed
0.039 there; it did not repeat and its cause is unknown. No exported vehicle can
mount a stabiliser, so that path has only bytecode and unit evidence.

A launcher-installed #1513 session on 2026-12-30 armed the MS-1 gun. A second
connection observed six native triggers producing six one-round debits, full
reloads, two shell changes, and terminals on terrain, static geometry and range
without a client error. That is server-side evidence; the rendered muzzle,
tracer, impact and HUD still need the user's visual confirmation.

`armor` and `target` add one damageable vehicle. The laws are a port
of the working `combat_rules.py`, compared over 320 contacts, distance falloff
and 160 HE blasts produced by that source; this is parity with the existing
adapter, not a native or retail capture. Collision uses the authored client BSP
triangles with their material kinds, and the armour table reproduces
`_readArmor`: declared kinds only, common defaults plus local overrides. Gun
armour comes from the turret's own gun section. Spall liners are not joined.

`critical` and `interior` join modules, crew and fire. Their fixture replays
interior rays, burst cones and complete strike, fire and repair sequences of the
working `critical_damage.py` with its explicit random draws; this is parity with
that source, not a native or retail capture. Material rows keep the `_readArmor`
extra, damage channel and hit chances, and interior surfaces are the decoded ones
already used by that adapter. `rust_critical` resolves each extra by its index in
the mounted descriptor and calls `PlayerAvatar.showVehicleDamageInfo`,
`updateVehicleMiscStatus` with `DESTROYED_DEVICE_IS_REPAIRING`, the `fire`
extra, `addCrashedTrack`/`delCrashedTrack` and `showAmmoBayEffect`.
Launcher-installed #1513 sessions on 2026-12-31 showed, without a script error, a
knocked-out driver, a thrown and repaired track with its countdown, a broken
engine, gun and turret ring, critical rows in the damage log, and a burning target
with fire damage. The exact MS-1 data produced the driver hit with all chances set
to one; the other sessions used probe data which moved devices into reach.
Rack detonation and driving with a thrown track have local tests only.

`equipment` joins the consumables. The same fixture replays charges, cooldowns,
passives, commands and automatic use from `equipment_mechanics.py`. The #1513
descriptors give all six mounted kits `reuseCount` -1, so they are unlimited with
a 90 second cooldown; the server keeps finite charges for descriptors which have
them. `rust_equipment` publishes `(quantity, stage, seconds)` through
`PlayerAvatar.updateVehicleAmmo` on transitions only, because every stock update
resets the open device selector. `_EquipmentItem.activate` answers with
`ACTIVATE_EQUIPMENT`: equipment ID in the low 16 bits, extra index above them. The
extra matters only for a kit without `repairAll`.
Launcher-installed sessions of build d6a88640 on 2026-12-31 used all three by their
stock keys on a burning own tank with probe data: the fire stopped, the driver
returned, the engine was repaired and each slot counted down from 90. The target
crew's automatic extinguisher and large kits worked after one hit and stayed on
cooldown after the next. Large kits and an automatic extinguisher on the own tank
have local tests only.

Fuel and the RPM limiter follow `passive_effects`. #1513's `Fuel` scales `engine/power`
and `turret/rotationSpeed`; the server multiplies the native motor power factor, which a
local test compares with the configured `smplEnginePower`. `RemovedRpmLimiter` would
scale the same key whenever it is passed to the client, so it stays out of the factors.
A `_TriggerItem` in the READY stage sends extra index 1. In the PREPARING stage
`EquipmentsController.__doChangeSetting` calls its `deactivate`, which sends the bare
equipment ID, and every activated consumable first deactivates items in that stage.
While on, the limiter takes `engineHpLossPerSecond` without a saving throw or a fire, as
in `damage_device_over_time`; #1513 has the ENGINE_CRITICAL_AT_UNLIMITED_RPM and
ENGINE_DESTROYED_AT_UNLIMITED_RPM damage codes for it. In an installed-client session of
2027-01-01 a BT-7 with `lendLeaseOil` switched its limiter on, off and on by key 5. The
105-health engine turned damaged after 35.0 s at 1.5 health each second. A second session
left it on: damaged after 35 s, destroyed after 70 s, both with the stock limiter messages.
The slot of an active limiter looked the same as an idle one in the captured frames.
Fuel with a turret speed factor has no native run, nor has switching the limiter off by
using another consumable; that follows from the reviewed bytecode.

#1513's `Stimulator` has one field, `crewLevelIncrease`, 10 for the food reviewed here.
`updateVehicleAttrFactors` sums it into `factors['crewLevelIncrease']`, and
`VehicleDescrCrew` adds it, `miscAttrs['crewLevelIncrease']` of a mounted ventilation and
the brotherhood bonus to every level; a conscious commander adds a tenth of his own
raised level. So with an increase b a role works at 0.57 + 0.0043 * 1.1 * (100 + b), at
0.57 + 0.0043 * (100 + b) without the commander, and at 0.57 when its only man is out.
The working adapter weighs a lost crewman against the crew without any increase;
`critical::State::factors` uses b, which changes nothing at b = 0. In installed-client
sessions of 2027-01-01 an MS-1 with ventilation, brotherhood and `ration` reloaded in
2.302 s, had a resistance factor of 0.8790, which is 1 / (0.57 + 0.0043 * 1.1 * 120), and
fell to 0.501 of its mobility when its driver was knocked out. The ration filled stock
slot 4 and its key did nothing. A lost commander with an increase has local tests only.

`--garage` reads `IItemsCache.items.getVehicles(REQ_CRITERIA.INVENTORY)` in the ready
lobby and picks the profile's vehicle by type name. Each crewman is rebuilt from
`TankmanDescr` (`vehicleTypeID`, `roleLevel`, `skills`, `lastSkillLevel`), so the client
applies its own penalty for another vehicle and the level of an incomplete skill. The
perks among the joined skills count only when complete, as #1513's `PERKS` do. An empty
slot of `regularConsumables.getIntCDs(0)` is published as item 0:
`PlayerAvatar.updateVehicleAmmo` sends it to the equipment controller, whose
`setEquipment` appends an empty slot. In installed-client sessions of 2027-01-01 with a
prepared save an MS-1 started with 40, 0 and 12 shells, a ration on key 4, an empty key 5
and a repair kit on key 6, weighed 4,959 kg with ventilation and a toolbox, and its
commander's 40% repair gave a share of 0.2263, which is 0.43 * 60 / 200 / 0.57. The default
garage mounts the 45 mm gun and was refused in the lobby for a 37 mm profile. A crewman
trained for another vehicle has local tests only.

Battles of the usual room use the stock interfaces already reviewed for the older runtime:
PREBATTLE with the raised `isOnArena` and `CONTROL_ENABLED` marker flag, the arena Chat2
channels of `BattleRadioAdapter`, and `onBattleEvents`. #1513 sends a minimap square only
while `avatar_getter.isForcedGuiControlMode()` holds. In the 2027-01-02 session with two
clients, `onBattleEvents` carried SPOTTED once per player for one enemy and both result
screens counted one discovery. RADIO_ASSIST, TRACK_ASSIST and STUN_ASSIST have local tests only.

A vehicle with `hasSiegeMode` is a composite: `defaultVehicleDescr` and `siegeVehicleDescr`
each name their own speed limits, gun pitch limits, reload, aiming time and dispersion, and
`type.siegeModeParams` the switching times and `engineDamageCoeff`. Its suspension leans the
hull inside `type.hullAimingParams['pitch']['wheelsCorrectionAngles']`. The server's change
reaches the client through `Vehicle.onSiegeStateUpdated`, or for the own one through
`Avatar.updateVehicleMiscStatus`, which also selects the descriptor; targeting must be
published again after it. `CMD_CM_VEHICLE_SWITCH_AUTOROTATION` shares the siege key, and
`SiegeModeControl` sends `VEHICLE_SETTING.SIEGE_MODE_ENABLED`.

`--garage-vehicle` builds the profile from the modules which the client reports. Of the 680
exported vehicles, each with its last listed modules, 663 gave a profile, and all 663 passed
the flat-ground trials of `tank::handling_tests`. The other 17 were refused: seven retired
placeholders, four Swedish siege-mode tanks whose packed `useHullZ` the exporter does not read, three without
one turret position, two with BSP bounds outside the reviewed layout and one without its
chassis model. Those two, the Tortoise and the F89 Canon d'assaut de 105, have a fixed turret
whose BSP holds no triangle and an inverted FLT_MAX box. The exporters now accept exactly
that, for a turret only, with the bounds of its visual; both vehicles pass the same trials.
The exporter reads the base64 `useHullZ` and the first of two `turretPositions` since
2027-01-02, and 672 vehicles outside the blacklist passed with their first and with their last
modules. All 663 of the first sweep can also be a target, and `development_target` accepts each of them.
`material_kinds.xml` stores `transmission` (32) and `fuelTank` (29) as packed base64 words;
Tiger I needs the first. A repeated `drivingWheels` field reads as its first value, as
`DataSection.readString` does. 23 vehicles have no decoded interior. They get no interior
zones, the working server's rule: outer devices such as tracks and gun keep their own
contacts, but nothing inside is hit. Two of them, the AMX 13 F3 AM and the T28, have a
retained reconstruction in the working server which is not exported. In installed-client
sessions of 2027-01-01 the default MS-1 (45 mm gun), T-34 and Tiger II started this way with
their own shells, mass and health, and the target of the same type hit them. Driving and
firing by the player were not exercised in these three sessions. Later sessions fired and
drove a Tiger I, which took penetrations, a ricochet and track damage. A Tiger 131 pierced
its twin three times for 639 health without an interior hit, as it has no decoded interior.
A T28 only started and drove: neither side fired.

`Gunnery::hull_turn` ports `combat_hull_aim` of ai/driver.py: when the target lies outside
the yaw arc of a limited gun, less 0.04 rad on each side, the crew stops and turns the hull
towards it, unless its driver is getting clear of an obstacle. One difference: the yaw is
that of the gun solution instead of the bearing from the hull centre, so a muzzle beside or
ahead of the centre cannot leave the gun waiting just outside its arc. On a patrol, a rule
of our own keeps such a vehicle standing while it has a shot; driving on would turn the gun
away again. In an installed-client session of 2027-01-01 a T28 on patrol stopped and fired
after every reload, where it had not fired before. Its four rounds did not penetrate.

Artillery ports artillery_controller.py and the SPG branch of server_bot_ai.py. The crew
solves the low arc, then the high one, for a spotted player; the gun must reach it, its
path must fit the shell range, and `shell_ballistic` must find it open or blocked only
within its last 0.2 s and 7 m of the player. It fires below 0.05 m/s with the gun laid
within 1e-7 rad. `tactics::battery` selects the gate of its lane by `_artillery_anchor`.
Differences: the arc is queried whole on every tick, without the render-frame queue, its
cached answers and its re-leading after a late one; the scattered path is not proven,
because the gun owner rolls the scatter at admission; and a gun still driving to its
position does not stop to turn its hull. In installed-client sessions
of 2027-01-01 an M7 Priest hit the player from 110 m on a patrol, and another one drove
from its base to its gate, turned and hit from there. Both used the low arc; the high arc
has only local tests, over a wall which stops the low one.

Stun follows `stun_mechanics.py` of upstream commit 513e5435. `tools/audit_rust_stun.py`
reads that file from Git history and exports 80 synthetic cases, which `src/stun.rs` repeats
within 1e-6. #1513 supplies the data: `items.vehicles` gives a shell with `hasStun` a
`shell.stun` component, and `items.stun.g_cfg` holds the minimum duration and eleven factors
at full strength. Duration is `stunDuration * (guaranteed + damage share * coefficient)`,
less the resistance of linings and unspent first aid kits. `VehicleDescrCrew` of the client
confirms how reload, aiming, dispersion and both gun speeds take their factors; the client
has no law for the duration, so that one is the working adapter's. Speed limits scale with
their engine targets, as the native half-speed cruise does. Stock `Vehicle.updateStunInfo`
subtracts `BigWorld.serverTime()` from `stunInfo` and feeds both the own countdown and the
marker. The stock medkit item names the commander when it treats only a stun.

In installed-client sessions of 2027-01-01 an FV3805 with 130 mm probe armour lost 293 of
450 health to its twin and was stunned for 18.5 s: the stock panel counted down, marked the
worsened characteristics and offered the kit, whose key ended the stun. Its own shell then
took 308 health from a parked twin and stunned it for 18.8 s under the stock marker. With
its real armour the same vehicle died from one direct hit, so it was never stunned.

The player's artillery needed no change. In an installed-client session of 2027-01-01 the
stock key opened the strategic view of an M7 Priest, the native rotator followed the mouse
and the trigger ray carried its elevation: a shell aimed at 782 m landed 779 m away after
2.8 s. A hit at 95 m took 115 of 140 health, its fire the rest. The second view by the G
key aimed and fired too, and the arcade view returned. The client log had no exception.

Base capture follows `_update_capture`, `_drop_capture_for_vehicle` and the result of
`lan_battle_server.py`; `tools/audit_rust_capture.py` runs that source and `tests/capture.rs`
repeats its cases. The crew's capture, defence and screening orders come from
`server_bot_ai.py` through `tools/audit_rust_tactics.py`. The stock
`ArenaTeamBasesListener` reads `arena.onTeamBasePointsUpdate(team, baseID, points, timeLeft,
invadersCnt, capturingStopped)` and `onTeamBaseCaptured(team, baseID)`, and removes its bars
when the period becomes AFTERBATTLE. One difference: a crew stands on the drivable cell
nearest to the middle of the circle, at most 8 m away on all 41 maps, because the middle of
38_mannerheim_line's second base has no drivable ground.

In installed-client sessions of 2027-01-02 an MS-1 drove into the enemy circle: the stock bar
counted one point a second with its time left, 100 points brought the stock victory screen
with "base captured", and the client was in the garage five seconds later. An MS-1 crew
captured the player's base the same way. Another crew turned back from 260 m when its base
was invaded and fired on the move; every hit, also one without a loss of health, dropped
the player's points to zero.

Local flat-ground speeds under full throttle after 5 and 10 s, in m/s, by power factor:

| Vehicle | 1.0 | 1.05 (oil) | 1.155 (oil and limiter) |
|---|---|---|---|
| MS-1 | 7.14, 8.89 | 7.36, 8.89 | 7.81, 8.89 |
| T-46 | 10.54, 13.67 | 10.85, 14.11 | 11.49, 15.00 |
| BT-7 | 13.90, 18.17 | 14.28, 18.17 | 15.05, 18.17 |

These use the development ground model and are not retail measurements. MS-1 and BT-7
reach their speed limit within 10 s, so power only shortens their acceleration.

`ram` joins ram damage. 300 synthetic pairs reproduce `obb_impact_contact`,
`_ram_obb_overlap_point` and `ram_damage` from the working adapter; this is not
a native or retail capture. `rust_target` presents one ordered `vehicle_ram` with
#1513 attack reason 2 (`ATTACK_REASONS`: shot, fire, ramming) and
`NONE_SHELL_TYPE`, and calls the target's stock `showVehicleCollisionEffect`, as
`PlayerAvatar.handleVehicleCollidedVehicle` does for a native collision.

`rust_target.TargetVehicle` creates the enemy through the existing native remote
factory only after the own Vehicle is live, so its asynchronous entry cannot be
taken for the player's. #1513 owns the wreck and marker: the adapter writes
`health`, calls `onHealthChanged`, then the crew edge, `setVehicleHealth` and
`VEHICLE_KILLED` once, in that order. A terminal precedes the snapshot of the
same tick and `revision` rejects an older one, so a kill keeps its attacker. A
failed effect is reported without losing damage; failed creation disables only
this presentation. The entity retires before the own Vehicle and map.
A launcher-installed #1513 session on 2026-12-30 destroyed an MS-1 target with
four aimed rounds (health 100, 70, 42, 11, 0). Its screenshots show the enemy
marker and percentages, floating damage, the damage log, the burning wreck, the
kill message and a 1:0 score. The client logged no script error and exited
normally. That session exercised hull penetrations only; ricochet, resisted
hits, HE splash and hits on a wreck have local tests but no native run.

A crewed target fires back. `rust_target.OwnCondition` presents the damage in
the working adapter's order: hit direction, sticker, armour effect, damage log,
`Vehicle.onHealthChanged`, the crew edge, `PlayerAvatar.updateVehicleHealth` and
`VEHICLE_KILLED`. Reviewed bytecode fixes two consequences of that Avatar call at
zero health. It stops `VehicleGunRotator`, so targeting data must not be
published again: `VehicleGunRotator.update` would restart it. It also enters
`PostMortemControlMode`, which takes the attached live matrix and may start its
killer view; rebinding the pose providers would fire
`onVehicleMatrixBindingChanged` and end that view. After death the own presenter
therefore follows only the wreck model and tracks, and sends no input. A
received hit also feeds the stock hull impulse, a quarter of it for a splash:
`rust_own_vehicle.BodySwinging` binds the own `swingingAnimator` to an identity
compensation matrix and the drawn model matrix. A launcher-installed #1513 session on 2026-12-30 left
the MS-1 parked: the crew drove its patrol and fired eleven rounds, and six hits
took the tank from 100 to 0. Screenshots show the hit direction, health panel,
damage log with blocked rounds, burning wreck, 0:1 score and observer mode. The
client raised no session error and kept running after death.

A crew with a lane was driven on 38_mannerheim_line by the same installed client
on 2026-12-31. It followed `east_ridge` for about 850 m without a stop. In a second
session it met the player's MS-1, continued past a crest until its gun could be
laid, halted at 141 m and destroyed the player with four of seven rounds. An
earlier run had exposed a missing rule: the working solver refuses a pitch
outside the gun limits, while the port halted nose-up and shot over its target.
The driver has one law without a source: it turns in place when its next point
lies inside the turning circle, because the native machine keeps its pace
through a turn and orbited such points. Withdrawal has local tests only. The hull
impulse raised no client error, but the captured frames moved by at most one
pixel under the red hit flash, so visible rocking is not established.

Tactical authoring contains route sketches, not a duplicate set of base
coordinates. The navigation baker applies the reviewed route overlay once to
the original sketches, using #1513 arena-decoded team starts for orientation
and hard-gate selection. Arena-decoded `objective_bases` remain a separate
capture contract; only the pinned baker's private adapter exposes them under
its historical `bases` field. Production BotRuntime consumes validated baked
routes, never the provisional import-time sketches. A complete 41-map rebake
changed geometry on 15 routes across eight maps and synchronized pre-existing
route metadata on two others. This proves the data path and graph contracts,
not the cause of an observed stationary Bot or exact-client driving behavior.

Version 0.4.0 adds only release, local-configuration and lobby-presentation
adapters around the existing battle runtime. The copy-ready configuration
always begins at `127.0.0.1:28782`; a user edit is atomically stored in
`mods/configs/offline_lan_0922/server_endpoint.json`, outside the files shipped
by later overlays. Malformed user data fails safely to loopback. Exact #1513's
CN lobby opens an automatic server-announcement browser at zero battles; the
scoped adapter suppresses only that `onLobbyInited` automatic call before
creation. It does not replace explicit `showBrowser`, disable
`BrowserController`, affect the training-settings picker or intercept browsers
opened later by the player.

The explicit offline battle GUI transition now drains the stock
`IBrowserController.onAvatarBecomePlayer` owner before `showBattleLoading`
disposes the lobby. Exact #1513 `WebBrowser.destroy` reads the lobby's `movie`
to reset native Scaleform rendering; waiting until Avatar promotion can access
an already disposed `LobbyEntry.component` and abort promotion. The later stock
callback safely sees the drained registry. A Windows startup reproduced this
ordering failure; lifecycle audits and a live-movie regression cover the fix.
A launcher-installed development package then reached native own-Vehicle
controls on `38_mannerheim_line` without the browser exception. This confirms
startup recovery. Track animation and the reported turning/roll fix have
separate user-confirmed Windows playtest evidence, reaffirmed on 2026-12-29;
they are no longer pending checks.

The x64 Windows server artifact is a PyInstaller deployment of the same Python
3 service. Its launcher fixes `0.0.0.0:28782`, `server_random` and 30 players;
the Windows CI gate checks the PE architecture, listener and v5 welcome. This
does not change the client/server protocol or the 32-bit x86 game client. The
artifact is currently unsigned, so SmartScreen trust remains a distribution
boundary rather than a compatibility claim.

Version 0.3.76 restored exact #1513's frozen PREBATTLE aiming boundary. After
one initial camera/gun alignment, the physical gun, stock marker and server
marker remain frozen until the single native BATTLE period transition starts
stock aiming and opens the existing movement/fire fence.

Exact resources expose vehicle mass, speed and terrain resistance, but not the
native C++ W-release curve. The neutral-coast share therefore moves
conservatively from `0.55` to `0.65`, without an exact-retail claim. Type 62
regression covers 30, 60 and 120 FPS; native feel remains a Windows #1513
acceptance item.

Version 0.3.75 repairs a lifecycle mismatch introduced by deliberately usable
PREBATTLE camera controls. Exact #1513's period transition clears the private
`PlayerAvatar.__isOnArena` flag and stops `VehicleGunRotator`; the enabled
input handler could therefore move the gun marker while the physical turret
remained at its spawn angle. The port now supplies native targeting parameters
before calling the exact rotator `start()` surface, temporarily sets only the
guard flag, restores it in `finally`, and verifies the rotator's private
started/maximum-turret-speed state. It does not call the full arena-start
gameplay transition. `_battle_live` continues to fence movement and fire until
the server's ordered BATTLE barrier.

The navigation change is confined to shared strategic route A*. It adds a
small cost derived from the baked cell's existing link completeness, and its
smoother rejects a shortcut that would increase mean missing-link exposure by
more than 0.25. Spawn joins and local recovery do not request the preference.
No collision, shallow-water, grade or link-validity predicate is weakened, so
an unavoidable one-cell passage remains the same passage rather than being
made artificially wider.

The full-pair observation period is 0.40 seconds and its phased lane-refresh
window is 0.20 seconds. The ordinary no-query envelope is 585 m: the server's
560 m assignment ceiling plus a conservative 25 m two-vehicle travel margin
across the longer window and presentation phases. This does not change
`SHOT_LANE_SECONDS = 0.20`; a selected target must still have an independent
final-fire lane result within that freshness bound. At the compatibility
boundary, lower periodic probe frequency is therefore allowed to delay shared
tactical knowledge but not to authorize fire from an older proof.

Bot inventory uses the installed descriptor capacity and at most five
descriptor-order shell summaries already admitted by protocol v5. Because the
stable descriptor seam does not expose store price, the first non-HE round is
the standard baseline and a later non-HE round is classified as premium only
when its representative penetration is at least 1.03 times the baseline.
Category weights are
`3:2:1` for ordinary vehicles and `1:1:4` for SPGs, redistributing any absent
category. Server planning prefers standard, selects HE only for a safely soft
or bounded finishing case, selects premium when normal penetration is below
the target-armor margin, and never requests an exhausted category. Human
contacts obtain armor/class from `build_vehicle_profile()` over the installed
descriptor and cache that result by vehicle name. Render-frame live overlays
update pose, health and team fields only, so they cannot replace this immutable
profile with an authority-wire armor claim.

Bot `shell_index`, `next_shell_index`, `ammo_reload_pending` and
`ammo_remaining` form one atomic snapshot. The authority consumes the
physically loaded round at launch and may promote only the previously planned
round at a completed reload boundary.
The server checks inventory shape, exact one-round conservation and the
loaded/next transition; canonical snapshots preserve all fields for authority
takeover. This is trusted-LAN Bot admission, not a new player reload validator
or a reconstruction of retail store economics.

Lakeville's compiled space contains CTF and assault2 base instances with
different visibility masks. The initial client-only space selection correctly
writes CTF bit `0x00000001`, but exact #1513's late
`ClientVisibilityFlags.SERVER_MASK` update may overwrite it with `0x000fffff`
before deferred client readiness completes. `_finish_entity_startup()` now
idempotently reapplies the selected gameplay bit after that stock boundary. In
the exact Lakeville data, CTF mask `0xffffff89` intersects bit 0 while assault2
mask `0xffffffc0` does not, so the observed write sequence
`1 -> SERVER_MASK -> 1` leaves only the CTF base visible. XML, capture rules,
minimap, team assignment
and the one-base-per-team CTF objective are unchanged. Windows #1513 remains
required to accept native prebattle turret motion, realised corridor traffic,
sustained frame pacing, base visibility and ammunition presentation.

Version 0.3.74 keeps full authority-Bot state inside the client but projects the
v5 `bot_state` wire copy to the server sanitizer's consumed fields before the
immutable outbound snapshot. This does not move projectile launch or Bot
simulation to the server: `BattleRuntime` continues to consume the original
complete update locally. The optional shot yaw/pitch pair remains atomic at the
projection boundary.

A Bot checkpoint that cannot be encoded now publishes an identity-only
`[bot_id]` row. The complete manifest roster and unique identities remain
mandatory. The server retains that actor's last admitted pose and combat ACK;
other rows advance normally. Frozen launches and ram reports involving that
actor stay in the worker outbox until its checkpoint becomes encodable. The
Bot/Bot ram report carries both frozen contact positions so recovery movement
cannot invalidate an already observed collision. The server checks bounded
finite coordinates, contact proximity, and immutable retry identity. An actor
with an unavailable checkpoint holds new fire triggers until recovery, while
its accepted burst continues; this preserves the burst identity needed to
admit its frozen launches. If recovery spans the completed reload, the server
validates the shot debit and reload completion as two ordinary ammunition
transactions. The worker logs the round, actor and codec reason at a bounded
cadence. Integration tests cover failure, retained ACK/state, frozen launch
and contact recovery, and duplicate delivery.
This contains the `223753` field report's whole-round failure; its discarded
original codec reason cannot be reconstructed from the report. Windows #1513
acceptance of the recovery path remains outstanding.

The short 0.0975-second generic planning cache remains a steering and slope
refresh. A typed exact 3x3 receipt has an independent containment contract and
may cross that refresh only under its exact origin, yaw, travel sign and
actual-`dt` forward-coverage checks. Any vertical, lateral or angular drift,
coverage exhaustion or sign change restores proof. The navigation adapter now
uses the driver's 1.5-metre arrival radius when rejecting a parked near target,
and an intentional traffic wait suppresses recovery for no more than 1.5
seconds. These are pure Python control boundaries; realised native frame pacing
and congested movement still require Windows #1513 acceptance.

Version 0.3.73 fixes one compatibility gap between the local spawn planner and
the 0.3.71 asynchronous sender. The planner intentionally returns a dictionary
keyed by integer team ids `1` and `2`, while the immutable sender rejects any
mapping whose keys are not already JSON text. `LANClient.send_battle_ready`
now converts only those known team keys to `"1"` and `"2"` at the protocol
boundary. The formation payload and server load-barrier contract are otherwise
unchanged.

Version 0.3.72 replaces the previous fire-time terminal ray with a shared
elapsed-time projectile law for player and authority-Bot shells. The canonical
launch records origin, velocity, gravity and lifetime. Its parabola is tested
in adaptive chords no longer than 50 ms and with at most 5 cm sagitta,
including a relative sweep for each moving vehicle, so an already-fired shell
does not follow a target and the target may dodge it.
Direct fire and SPG fire use moving-target lead before launch. The same launch
record drives local and relayed tracer presentation.

The matching server advertises and requires `projectile_ledger_v2`. Version 2
also freezes the mounted shell law in every launch, so clients and servers
with the older mandatory launch shape fail during capability negotiation
instead of accepting a battle and rejecting its first shot. It owns
launch identity, checked-through progress, active snapshots, authority epochs
and terminal tombstones. A launched shell remains live if its shooter leaves;
an elected successor restores active records and continues only from the
server-accepted cursor. One terminal resolution validates and commits direct
or bounded splash HP effects and shot-destructible receipts atomically. The
server still trusts the map-aware authority client for proprietary BSP,
destructible, vehicle and armor intersection results; the durable ledger does
not turn those local geometry queries into server simulation.

SPGs retain their server-owned rear deployment anchor. A bounded authority-
client controller evaluates low and high ballistic families against exact
world collision through a fair queue capped at four native rays per rendered
frame. It freezes a proved moving-target aim/flight intent through the matching
native muzzle launch, preventing target motion from replacing the pending proof
every tick. A receipt that finishes more than 1.5 metres from the target's
newly projected impact pose may wait only while the same identity and full 3-D
velocity will cross its proved endpoint, with that condition rechecked every
frame; otherwise it is rejected and re-led through another frozen exact proof.
The whole proof lifecycle has a 120-second absolute bound. The exact descriptor
survey finds 52 SPGs, 133 installed shell entries
and 43 distinct physical tuples. Speed spans 265--510 m/s and gravity spans
125--190 m/s2. Across installed elevation limits and the baked maps' 89.106 m
maximum terrain drop, the longest reachable grounded trajectory is the
FV3805's 440 m/s, 146 m/s2, 70-degree high arc at 5.872907831 seconds. Stun
remains disabled because the pinned client fragments do not
supply this port with a complete canonical penalty/duration ledger and
medical-kit recovery transaction. Python verification does not prove #1513
tracer visuals, projectile/arc-probe frame pacing, artillery feel or native
round cleanup; those remain Windows acceptance items.

Version 0.3.71 imports a constrained set of mechanisms proven in the retired
predecessor source history without changing #1513 native ownership. The
caller-facing LAN path freezes plain JSON and appends every accepted message
to a bounded reliable FIFO; it neither
serializes nor calls `sendall` on the game thread and it never coalesces ordered
input, Bot-state or combat payloads. Hello remains the synchronous first wire
message. The sender and receiver are fenced by one transport generation.
Invalid input is rejected before admission; overflow or sender failure closes
that transport rather than losing an ordered message silently.

The copied vertical integrators now distinguish first terrain placement from a
later centre-support jump. A rise above `min(frame climb, 0.85 m) + 0.02 m`
rolls the current tick back and reuses the established hard-wall response rather
than lifting the hull onto a wagon, roof or large prop. Bot support rejection,
realised navigation rollback and hard motion resolution all invalidate the
affected decision and typed motion receipt before remembering the attempted
yaw. The driver chooses one finite escape side around a broad obstacle and
aligns before applying forward torque to a meaningful ascent. The navigation
guard preserves a turn immediately before a climb in baked smoothing, live
reach, lookahead and partial-path continuation.

No native predecessor `WGVehicleFilter`/physics experiment is present here.
The SPG boundary also remains unchanged from 0.3.70: a rear route anchor and
arrival hold are implemented, but open-sky proof, ballistic trajectory and arc
collision, indirect-hit resolution and stun are not. Exact Windows #1513
remains the acceptance boundary for native motion/contact feel, viewpoint
switching and repeated-round lifecycle safety.

The goal of version 0.3.70 is a complete playable vertical path, not another
login-only probe: local Account -> stock Lobby/join/map selection -> native map and
Avatar -> native local Vehicle plus remote presentations -> local movement/aim/fire -> synchronized
humans and bots -> damage/death/result -> cleanup -> a second round.

Version 0.3.70 narrows the copied horizontal-collision fast path to a
continuous bounded height profile whose actual collision normal is ground-
like. Unlike the previous one-direction rise test, the predicate is direction-
neutral, so a continuous downhill profile is not reclassified as a wall. Level
streets, step discontinuities, flat walls and raised walls still reach the
original hull rays. In the copied longitudinal law, neutral coasting preserves
the established flat-road drivetrain share and progressively unloads only that
share when current motion is downhill. At or beyond the static-hold tangent,
only descriptor rolling resistance remains. Uphill coasting gets no downhill
relief; opposite throttle, handbrake and the zero-speed hold still apply their
existing laws.

The destructible contact seam retains the exact descriptor filename and #1513
mass/speed/health gate. At physical speed, exact swept-hull/OBB contact supplies
the real kinetic input and an accepted fragile/module crush can advance without
the hard-wall speed response. At low speed or from rest under matching drive,
the forward/reverse descriptor top speed is only gate evidence. It can trigger
native submission only when the exact leading hull face, a 0.075-m margin and
this frame's real travel intersect the item. That submission holds the current
pose and restores pre-step real speed; the cap never enters copied vehicle,
LAN or ram state. On following ticks, a pending native skin can clear only by
advancing through its unique registered OBB exit and recasting the remainder.
Falling items, backing walls, expired-but-still-solid skins, ambiguous identity,
native rejection and under-threshold contacts remain blocking.

Authority-Bot planning uses the same strict catalog boundary without moving
authority to a distance probe. The existing staggered driver cadence retains
its three-lane 15-metre low-speed and 20-metre above-5-m/s corridor. A pure read
may classify a segment as soft only by resolving unique stock-crushable OBBs
and advancing past each exact exit. At most four adjacent items may be skipped;
a fifth fails closed. Generic planner alternatives retain their six horizontal
rays. Only the finally selected flat, straight, powered motion sample adds an
exact read-only 3x3 receipt: commit-width lateral lanes, all three commit heights
and 15 metres of forward coverage, bound to origin, yaw and direction. An
ordinary straight frame may skip a fresh world query only when its actual-`dt`
leading-hull sweep remains strictly inside that typed receipt and no catalog
OBB touches the hull. A hard proof blocks; a deferred proof is not cached.
Missing or stale proof, vertical/lateral/yaw drift, catalog contact, coasting,
braking, turning and airborne motion remain world-first. Destruction and LAN
publication occur only at exact hull contact, and the directional cap remains
gate-only. Final-motion receipts have a hard 13-job render-frame budget. The
waiting rotation retains only Bots that actually made the eligible final-motion
request; idle, hard-blocked, turning or airborne Bots drop out. Unattempted
receiptless work keeps initial-backlog priority over refreshes. Once its native
callback itself defers, it loses that priority and rotates behind the other
enrolled requests, so neither a persistent callback deferral nor a refresh can
starve the other. Initial deadlines cover the full 0.0975-second decision
interval. A deferred eligible Bot pauses for that frame at pre-step real speed,
does not call route-failure recovery, does not cache the deferred result and
does not substitute an authoritative world sweep. The strict 24-FPS scheduler
test drains 29 startup
jobs as 13/13/3 and grows the receipt cache as 13/26/29; native Windows frame
time remains outside this deterministic proof. A bounded
low-rate zero-speed scan merely registers the streamed chunk. This supplements
the older native sensor without restoring the retired predecessor's permissive
pivot workaround.

The server macro planner now stages each SPG at one cached rear-side point
chosen from direction-neutral own/enemy route geometry, then emits a zero-
throttle hold inside the arrival radius. This is a portable server order, not
proof of an open ballistic corridor. The client-side arc solver, arc collision
budget and indirect-hit loop are not yet claimed by this review; native Windows
#1513 placement remains a release acceptance item.

Version 0.3.69 adds two constrained adapters without moving proprietary
terrain or camera law into the Python server. The canonical base state gives
the server macro planner an `invaders` trigger and the exact threatened base.
It retains a stable one-to-three-Bot response chosen by distance/profile-speed
ETA, normally leaving one living Bot on its previous task. Responders keep the
normal contact and firing-lane gates; capture-contributor identity can rank
only an already visible and individually shootable contact, so no hidden pose
crosses this boundary.

The postmortem switch mailbox now delegates to a local server-style attachment
only after the stock postmortem delay. It admits living friendlies, changes
the attached matrix, and invokes the exact `PlayerAvatar.onSwitchViewpoint`
callback transactionally. A selected synthetic remote entity is exposed to
native lookup only for that observation; death/removal selects the nearest
living ally and cleanup revokes the exposure. Windows #1513 remains required
to accept the native switch controls, camera continuity and repeated-round
teardown.

The destructible boundary is pinned to a schema-v8 destructible
catalog and schema-v4 foliage catalog baked from all 41 exact #1513 map
packages; the exact-instance runtime shape starts at schema version 4. A
checksum-pinned whole-map directory maps
61,625 unique world-matrix signatures to fragile, falling and structure-module
resources plus transformed BSMO bounds. This recovers identity for native
chunk slots whose name is absent from the compacted native list while
preserving the engine's chunk/item index. Eleven ambiguous signatures covering
28 candidates fail closed.

The baker follows the exact WGDE row contract. Table 1 partitions table 2 into
per-chunk ranges and resets the native item index for each chunk. Each non-empty
table-2 row owns an inclusive table-3 reference span; an authored empty span
references no scene instance and does not consume a native index. SpeedTree and
BSMI references share that one index sequence. Multiple references in one row
collapse structure modules into one item, while a referenced BSMO entry whose
effect type the gameplay baker ignores still consumes the row's native index.
Correcting the old empty-row count changed 1,455 destructible wires and 357
foliage wires across the only six affected maps: `07_lakeville`,
`11_murovanka`, `18_cliff`, `23_westfeld`, `34_redshire` and
`36_fishing_bay`; the other 35 map censuses and wires are unchanged.

Live #1513 matrix/signature reports pin the corrected non-empty-row reading at
Murovanka `(32124, 7)`, Cliff `(32893, 6)` and Redshire `(33148, 58)`, with
Karelia `(31610, 0)` as a control that is identical under either reading.
Lakeville, Westfield and Fishing Bay still require exact-Windows confirmation.
Local-player movement does not infer a dynamic prop from a nearby pivot: its
swept OBB must intersect the exact item OBB, then the stock mass/speed/health
kinetic gate decides whether native destruction may be requested. Native
fragile/module acceptance retains a synthetic block through the stock
0.2-second hiding delay. Falling items refresh their catalog OBB from the
native animator only until the first touchdown callback; that coarse OBB then
retires while the moving/final native BSP and ground support remain
authoritative. Static world rays and backing collision remain authoritative
after a hiding interval; the catalog is a strict contact/identity source, not
permission to bypass an intact wall. The broad object-origin proximity workaround used by
the retired predecessor is deliberately not transplanted.
Authority Bots retain the existing streamed proximity/native contact sensor;
the new dynamic-only OBB supplement is not wired into Bot movement.

The catalog retains normalized keys for deterministic indexing, but native
`DestructiblesCache.getDescByFilename` receives the resource's case-preserved
descriptor filename. This is an exact-build ABI requirement: the cache lookup
is case-sensitive and rejecting a lowercase synthetic filename occurs before
the unchanged stock mass/speed/health kinetic gate. Version 0.3.68 neither
lowers that gate nor restores the predecessor's broad pivot-proximity
workaround.

The shot path also retains native material identity as its first choice. If a
#1513 native slot is anonymous, only the nearest unique catalog OBB on the
bounded shot segment may supply identity. The first static collision and
nearest vehicle cap the search, while ambiguity fails closed. Traversal resumes
from the exact registered OBB exit plus a small epsilon, not a fixed jump that
could skip a thick structure or its backing geometry.

An item the round has already broken is not part of the collision scene. #1513
`Vehicle._isDestructibleMayBeBroken` reports an item as broken as soon as its
chunk controller does, whatever the delayed hide callback still draws, and a
falling atom keeps its native skin in the world for the whole round. Vehicle
movement and the HE blast rays already hide those skins through the exact
`(chunk, item, material)` native keep-callback. The solid-shell ray now uses
the same law: a proved-broken surface is filtered out and the ray is re-cast,
so a felled pole or a broken wall panel no longer stops later shells while
intact sibling modules and backing walls stay authoritative. A shell that has
just destroyed an admitted item and cannot resolve that item's registered OBB
exit resumes before the nearest remaining native or catalog surface rather
than ending on debris. The filtered re-cast is also capped by the live catalog
intersection, because a clear mask-128 ray does not exclude a dynamic-only
prop. Every scenery stop now carries a `stop_reason`, so a
Windows report can distinguish the legal `above_threshold_hp` and
`shell_family` refusals from an identity failure such as `catalog_miss`,
`catalog_ambiguous` or `native_reject`.

The exact #1513 `destructibles.xml` supplies both numeric shooting-through
contracts: `maxHpForShootingThrough` is `19`, and every listed material has
`projectilePiercingPowerReduction` factor/minimum values `(0, 25)`. Version
0.3.68 therefore lets AP, APCR and APHE continue only through an item whose
scale-adjusted health is at most 19. Each accepted item leaves damage unchanged
and adds a fixed 25 mm penetration loss; multiple items accumulate. Each launch
freezes one shell factor and reuses it, while the range-dependent mean is
evaluated at each tested obstacle distance and again at the vehicle. Scene
queries without an admitted projectile sample lazily only when penetration is
needed. A sampled remainder below 1 mm makes
the shell disappear at that
obstacle. An above-threshold item may be destroyed but stops traversal. Under
the pre-1.13 HE mechanics used by #1513, HE and HEAT stop at the first
destructible, and HE explodes at that point. Stock
`vehicle_items.Shell.isAmmoPercingType` names exactly the same
ARMOR_PIERCING/ARMOR_PIERCING_HE/ARMOR_PIERCING_CR family, so the split is the
client's own set rather than a guess.

The local `DESTR_TYPE_TREE` adapter currently applies the same numeric law.
This is an implementation policy, not a proved retail tree-projectile contract.
The shared XML proves the threshold and material values, and
`DestructiblesCache.scaledDestructibleHealth` proves the scale calculation.
However, `Vehicle._isDestructibleMayBeBroken` consumes vehicle speed and mass:
it is a vehicle-ram path and cannot establish which tree health the original
server uses for shell traversal. Large-tree AP behavior therefore still needs
independent #1513 projectile evidence; the presence of a shared XML table does
not prove that every tree must stop AP.

The official [8.10 release notes](https://worldoftanks.eu/uk/content/docs/release_notes/release-notes-810/)
establish AP/APCR traversal through some small objects with penetration loss.
The [1.13 release notes](https://worldoftanks.com/en/content/docs/release_notes/update-1-13-list-of-changes/)
introduce non-SPG HE traversal through destructible objects. Stopping an old HE
shell does not preclude explosion damage to nearby scenery. The exact #1513
`AreaDestructibles.DestructiblesManager.onProjectileExploded` receives an
already selected destruction list; it does not implement the server's radius,
occlusion or damage selection. The local projectile path currently destroys
directly hit scenery but lacks authoritative HE area destruction of nearby
scenery, so tree-root splash parity is not established.

Trees own no catalog OBB, so neither their item scale nor their exit distance
can come from the baked catalog. Both come from the native item:
`wg_getDestructibleMatrix` shares one native index space with
`wg_getChunkDestrFilenames` and `wg_getDestructibleEffectCategory`, so a slot
already proved resolved and named by the tree identity gate resolves there
too, and `_matrix_item_scale_1513` reads the stock scale convention from it.
The scale is frozen while the tree still stands, before the native fall can
move its matrix, and the shell family is tested first so HE and HEAT never pay
for the query. A tree the round has already felled keeps the broken-skin rule:
it is not collision, costs no penetration and is never felled twice.

Two boundaries remain unproved on this path. A native matrix query that fails
for a resolved, named tree leaves no scale, which stops the shell and records
`health_unavailable` rather than guessing a scale. And soft vegetation below
health `10` -- 177 of the 498 entries, all bushes, shrubs and ferns -- is still
excluded by the existing vegetation gate, so it is never felled and never
tested against the cap; whether such an item can produce a mask-128 shell
contact at all has not been observed on the exact client.

The threshold and material reduction are exact pinned-resource evidence.
Official same-family mechanics descriptions support the shell-family split,
cumulative penetration reduction and unchanged damage. The proprietary retail
0.9.22 server implementation and its exact operation order are not published,
however. The one-factor, per-tested-hit-range, then cumulative-reduction
order above is therefore documented as a high-confidence reconstruction rather than an exact
server-source copy. The resulting fragile/module payload preserves its encoded
shot bit, but the local manager order is unsynchronized: the copied projectile
path does not deliver the retail server's later `damagedDestructibles` payload
required to release a projectile-synchronized native order.

Shell penetration and vehicle-damage rolls use a reconstruction of the public
normal-distribution rule. The former uniform draw inside +/-25% overproduced
both high and low rolls. [WG's May 2013 explanation for 8.6](https://wot-news.com/track/post/ru/HuKoguM/1369231089)
explicitly changes damage and penetration from two to three sigma;
the [North American 8.6 release notes](https://worldoftanks.com/en/news/general-news/86-update-notes/)
confirm the reduction of extreme damage and penetration rolls. That entry is
absent from the European release-notes page. The earlier 2011 recollection
of 2.5 sigma does not establish the law for a client released after 8.6.
[MrConway's June 2017 answer](https://wot-news.com/track/post/eu/MrConway/1497292760)
still explicitly describes nonuniform penetration and damage. Accordingly,
the shell value has mean equal to its descriptor value, standard deviation
equal to one twelfth of that value, and limits of +/-25%. Out-of-interval
samples are redrawn. **Resampling is an explicit reconstruction choice:**
the published three-sigma cutoff does not specify the generator's exact
outlier algorithm. The versioned announcement and release notes support this
reconstruction, but do not expose the proprietary #1513 server. No claim of
proprietary-server RNG equivalence
follows from local distribution tests. This change covers the armour-damage
channel even when a track material selects it; the separate devices-damage
channel and aiming dispersion retain their existing laws.

Aiming dispersion is a separate unresolved version gap. The implemented
radial two-sigma law follows the [8.6 accuracy explanation](https://worldoftanks.com/en/news/general-news/some-changes-coming-86-update/),
including uniform radial redistribution of outliers. It gives about 16.3%
of shots within the innermost tenth of the radius. The [9.6 accuracy update](https://worldoftanks.com/en/news/general-news/9-6-accuracy-changes/)
reduces central hits; the [retained Russian support explanation](https://lesta.ru/support/ru/products/mt/article/35718/)
states the historical change from 16% to 10%. The official 3,000-shot diagrams
do not publish a complete sampling law. The 9.6 reweighting is not implemented;
the current scatter model must not be described as verified #1513 accuracy.
Matching the client-owned cone angle and armour preview cannot establish
matching weak-spot hit probabilities. No guessed ring weights have been added.

One accepted penetration factor remains frozen across range, obstacles,
ordered vehicle layers and a ricochet continuation. AP/APCR continuations
preserve penetration spent on external plates, use the selected ricochet
plate's actual trajectory position/time/distance, and apply their retained
base multiplier to later destructibles. The native query may be in a moving
target's frozen frame; its selected collision fraction is mapped onto the
corresponding projectile chord before creating the reflected segment.

Independent affine and moving-plane tests exercise the real component adapter,
chord, armour resolver and wire-effect parser for ordinary player/Bot AP/APCR
hits. They check component transforms, impact points, material identity,
relative incidence and reuse of the frozen roll. They establish local geometry
and data flow, not the exact Windows native BSP implementation, presentation
timing or parity with a live retail server. The stock penetration preview and
AP/APCR normalization/material laws are unchanged.

The complete streamed-slot boundary comes from the exact #1513 native path:
`game.onChunkLoad(spaceID, chunkID, numDestructibles, isOutside)` writes
`numDestructibles` into the active `DestructiblesManager`. Version 0.3.68 reads
that manager count and enumerates every native index.

`wg_getChunkDestrFilenames` is not a per-slot surface, and the earlier
"filename prefix" reading of it was wrong. Read from the exact module
(`WorldOfTanks.exe`, x86 PE timestamp `0x5a6edca4`, image size `0x206a000`,
PE checksum `0x019a5229`), its implementation at `0x006b1a10` walks item
indices `0 .. numDestructibles(chunk) - 1` and appends one name per item only
when the item resolves, its native type owns a name handler, and that handler
returns a non-NULL pointer. The code does not test the first byte: a non-NULL
pointer to `\0` becomes the legal Python string `''`. An unresolved item, a
missing handler or a NULL pointer appends nothing, so the returned list is only
*possibly* compacted in item order. When its length equals the exact native
item count, the one-append-per-item bound and loop order prove that every
position is that native item, with `''` carrying no filename evidence. When
the list is shorter, its positions are not native item indices; indexing it by
the item index can therefore return another item's resource.
The two old `05_prohorovka` reports captured only that direct lookup at list
position `70`, not the complete name list and per-item categories needed for
reconstruction. They prove the old lookup was unsound; they do not prove that
the reconstructed native name of chunk `31875` item `70` is `poplar.spt`, or
that the live item truly conflicts with `env014_Toilet.model`. The unit
regression using those two filenames is consequently a generic synthetic
conflict test. The real Prokhorovka `(31875, 70)` identity and its crash
correlation remain a bounded exact-Windows diagnostic boundary. The retained
`+0x6bb0aa` crash site is consistent with an engine-side null read in a
`(uint32, uint8)` keyed lookup whose sibling entry point checks for a missing
record, but static executable review does not prove which gameplay object
caused that miss or that the old misindexed name caused the crash.

`wg_getDestructibleMatrix` (`0x006b2a90` through `0x006b3f90`) and
`wg_getDestructibleEffectCategory` (`0x006b1f10`, module index below zero)
resolve an item through the same provider entry (vtable `+0x10`) that the name
loop uses, so matrix, per-item name and effect category share exactly one item
index space of length `numDestructibles(chunk)`. That call fails for an
unresolved item and returns `-1` through `or eax, 0xffffffff` at `0x006b20b8`
for a resolved item whose native type owns no handler - precisely the two
cases the name loop skips. Enumerating it reconstructs the name list after
every live item is typed. A full-width list is aligned by position, while each
usable non-empty name's descriptor type must still equal that slot's live
effect category. Its positional proof also contains the first per-name
descriptor lookup or shape failure, malformed per-item category, and
descriptor/category mismatch to that exact slot; that slot is isolated while
its neighbours finish alignment. A previously recorded slot-local catalog,
matrix, or descriptor quarantine likewise stays local when the mapping is
rebuilt. A missing shared descriptor-cache or category-query surface still
invalidates the chunk contract. For a shorter list, empty strings carry no
descriptor evidence and the remaining names are reconstructed per native
type: an item is typed by its live effect category and a name by the client
descriptor it resolves to,
then both filtered sequences are paired in item order. This is sound only
under the pinned-client bridge that a descriptor's `type` is the same native
category returned for that item, and only after every resolvable native item
has been enumerated. A whole category with zero non-empty names is known to be
unnamed. A nonzero unequal name/item count is only a partial alignment.
The schema-v9 catalog also supplies exact WGDE/SpTr tree wires, resource
names, and quantized initial transforms for every supported map. A compacted
category can use those authored identities when its surviving names form an
ordered subsequence; each consumer still verifies the live slot and matrix.
Standard-battle admission now follows bit `0x1` in every SpTr and BSMI
visibility mask, after assigning the original WGDE item indices. Mode-excluded
slots remain explicit in `excluded_instances`, but never enter descriptor
recovery, native query/animation admission, collision boxes, or standing/fallen
concealment. Name alignment skips those absent scene objects without shifting
later native indices. The exact #1513 crash at `0x00ABB0AA` accessed a missing
tree scene object for Prohorovka `(32639, 31)`, whose SpTr mask is `0x7fff4000`.
The matched dump's scene registry omitted exactly the trees excluded by bit 0.
All 41 source maps have been audited against that mask; Windows replay remains
the acceptance boundary for the repaired native animation lifecycle.
An unresolved category is isolated only at its own item indices, preserving
independently aligned types in the same chunk. An unknown or malformed
non-empty descriptor or malformed category payload that prevents typing the
compacted sequences still invalidates their shared alignment contract. A category-query exception is the native resolver's
skipped-item case:
that exact slot is isolated before any matrix, effect or destruction call,
while other resolvable slots may finish alignment. Native category `-1` is a
resolved handlerless item, not that exception case: alignment leaves it
resolved and unnamed and does not isolate it. Filename reconstruction does
not reinterpret `-1` as a category mismatch. A registered native effect
category must match the exact admitted descriptor; `-1` leaves only that
effect channel unverified, so admission still requires the exact live matrix
and wire plus the exact native filename when one is present.

Stock `__launchTreeFallEffect` and `_DestructiblesAnimator.showFallTree`
return immediately when `getDestructibleDesc` yields `None`; they do not wait
for an incremental chunk-name scan. The safe descriptor adapter therefore
resolves a catalog tree synchronously from its exact wire, live native tree
category, and initial matrix. It keeps this identity through native animation
and invalidates both name and descriptor caches on chunk unload. The XML
spelling is retained for the case-sensitive Python descriptor dictionary,
including compiled resource names that differ only by case. The original
scalar filename wrapper remains unused. All-map resource joins and local
lifecycle tests establish coverage and guards, not Windows animation or
contact acceptance; those still require exact-client playtesting.

`wg_getDestructibleFilename` (`0x006b2580`) is deliberately not used as a
per-item probe. It resolves the same item and returns `Py_None` for an
unresolved one, but for a resolved item whose type owns no name handler it
reaches `PyString_FromString(NULL)` at `0x006b270c` and faults natively, which
no Python handler can contain.

The reconstruction is incremental and cached by `(space, chunk)` plus the
native count/name-list fingerprint. `wg_getChunkDestrFilenames` itself walks
the complete native chunk, so the first call is not constant-time; one
validated list snapshot is shared by all human, Bot and streamed-shot callers
until unload or a known native mutation invalidates it. Those callers then
share one battle-local allowance of at most 16 category probes for each exact
`BigWorld.time()` value. One focused incomplete chunk consumes the allowance;
completion or a terminal result releases it, and an abandoned focus becomes
replaceable after an intervening tick. Exhaustion returns
`pending_alignment`; the whole chunk stays solid and outside every registry
until a later tick completes it. The LRU cache prefers evicting completed
entries but can evict the oldest abandoned incomplete entry, so a full cache
cannot permanently starve a newly active chunk. A changed fingerprint
restarts reconstruction and a completed mapping is reused. This adds bounded
native category traffic; it does not support the earlier claim that ordinary
catalog matching adds none. Exact Windows observation still has to confirm that
all Python callers in one render tick observe the same `BigWorld.time()` value,
and measure both the first whole-chunk name snapshot and bounded category-probe
cost under real streaming load.

With an exact per-item name available, a live/catalog filename disagreement is
real evidence rather than an alignment artefact. Equal normalized names match;
an unnamed item has no filename evidence. Every different exact filename is a
conflict by default, even when both descriptors share the same broad kind,
because kind equality does not prove identical geometry, modules or health.
There is currently no data-proven alias allowlist. A conflict is isolated
before native effect or destroy calls. The unique matrix signature, exact
native wire, exact filename when present and native effect category remain the
fail-closed identity boundary. A missing native count or an incomplete shared-
budget alignment is retried after streaming rather than guessed. Direct
material-hit and shell paths cannot bypass that admission with a globally
known same-kind resource; a structure hit must also name a material module
present in that exact admitted instance.

Damage does not imply removal of collision. The compiled BSMO destroyed-model
reference identifies modules with a solid replacement BSP; map catalogs retain
that per-box fact. Such contacts cannot skip the original whole-item OBB, and
destroyed-model materials 87–100 remain eligible for native motion, support and
shell queries even after an item-wide destruction receipt. After replacement,
the native BSP, rather than the original bounding box, owns collision.

For physical fragile/module crushing, the exact stock manager starts effects
before scheduling its collision replacement after 0.2 seconds. The adapter
completes only the matching current-space bound callback immediately, then
cancels its scheduled copy. Exact callback arguments, module identity and
non-shot/non-Havok guards are required; failure preserves the scheduled owner.
Projectile timing and falling-body animation retain their stock lifecycle.
Pinned-bytecode ABI checks and focused tests cover these contracts; exact
Windows playtesting remains necessary for effect continuity and contact feel.

Physical-contact destruction reports retain their original identity, position,
yaw and speed until transport accepts them. A refused report does not repeat
native destruction or turn an already accepted crush into a motion hold for
that vehicle or unrelated vehicles. Space changes retire the old backlog
before the scanner retries it. Shot destruction receipts remain inside their
projectile transaction and never enter the standalone contact retry ledger.
Focused tests prove publication and motion-result isolation, not native feel.

The matrix boundary is contained at the scope of its evidence. A thrown chunk-
matrix query isolates that chunk, while a successfully returned matrix whose
translation is temporarily `None` remains solid and retries after streaming.
Once the chunk transform exists, an item-matrix, signature, OBB or scale
failure isolates only that exact slot. Ambiguous signatures, unnamed misses in
an exact-instance catalog, catalog-governed named non-tree placement misses,
named non-tree resources absent from the catalog, and non-empty native
filenames without a descriptor are terminal slot evidence. A legal exact-named
tree absent from the catalog may continue through the native tree path. An
empty filename is different: #1513 can legally return an anonymous
destructible material, so it remains solid until an exact registered
matrix/wire can supply identity.

Contact and shell descriptor reads use the same slot-local boundary. An
exception or malformed descriptor for a non-empty native filename isolates
that exact wire; an anonymous lookup failure remains retryable. If a second
descriptor/health read fails after native destruction was already accepted,
the typed shell result conservatively stops at that destructible instead of
escaping the projectile callback.

For Windows verification, bounded `DESTR` lines report one aggregate for each
newly scanned chunk plus each first distinct contact stage. The logger itself
reuses the same enumeration/contact result; the reconstruction queries are
separately constrained by the shared per-tick budget above. Logging caps
chunk/contact identities per battle and emits at most one line every 0.25
seconds. Isolation lines also include the catalog map and the first divergent
operation, wire, resource/kind and native result when those fields exist. Frame
diagnostics retain callback-stage timing and logical probe counts, but version
0.3.68 does not install the optional per-query Bot probe clock. Removing those
two clock calls per native probe is behavior-preserving: the probe sequence,
return values, freshness windows, deadlines and 110-pair safety budget are
unchanged. Straight-line Windows driving remains the frame-pacing acceptance
test; this source review cannot claim that the visible hitch is eliminated.

The current hidden worker also supports bounded combat timing beyond its
five-second startup probe sample. `worker_diagnostics.py` captures up to three
30-second windows per round, with a 30-second cooldown. A live battle frame
with active projectiles or pending supplemental shot lanes can arm a window;
slow loading or travel alone cannot exhaust the captures before combat.
Owned Python stages report call
count, inclusive total, self time excluding measured children, and maximum
single-call duration. `bot.probe.*` measures logical probe boundaries;
`native.projectile.armour/world/material/sticker` counts the actual calls at the
instrumented `localHitTest`, `wg_collideSegment`, and material-query seams,
including calls that raise. These are not a census of all BigWorld calls.
The existing `PERF` records remain; `PERF combat_trace` adds JSON detail for
the three slowest intervals and up to three neighbouring frames on either
side of the worst interval. Schema 2 emits each frame separately, identifying
its `relation` (focus/previous/following) and `index` within that relation.
Each line stays below 7168 ASCII bytes: an oversized trace or summary becomes
ordered `combat_trace_part` or `combat_summary_part` records. Concatenate their
`data` strings in `part` order (checking `parts`) before parsing the complete
JSON record. This preserves evidence across the observed #1513 8 KiB native
log-line limit. Neighbours at a reporting or round boundary may
be incomplete. `PERF combat_summary` reports each closed capture's stage
totals, frame/time span, queue maxima, and counters. Detailed clocks are
inactive between captures; the small frame ring remains available.

The deeper Bot probes sample one callback per group of four control callbacks,
rotating the selected slot across groups and including every Bot and catch-up
slice in that callback. Selection follows actual Bot control work, so
render-frame cadence cannot alias away all samples; rotation also spreads
samples across slower decision phases. Existing
coarse stages and lane-ledger accounting remain active throughout each capture.
`detail_sampled` labels individual frames; a capture's `detail.frames`,
`detail.stages` and `detail.counts` describe only that matched sample. Use these
matched totals for the detailed cost breakdown; do not compare a sampled child
total directly to an all-frame parent total or treat sampled counts as a census.
The sampling reduces average observer cost; it cannot remove observer overhead
from an individual sampled frame. An unsampled slow frame retains coarse timing.

The new scopes separate Bot state/critical/parameter preparation, pose copying,
longitudinal and traverse integration, publication, route selection, shared A*
work, local driving, world-collision preparation, ground profiles, and
destructible registration/candidate scans. `native.motion.ray/ground` and
`native.destructible.*` time existing native calls with their original arguments
and exception behavior. Reason counters distinguish expired or geometrically
invalid motion receipts, superseded/failed/retained path requests, A* expansions,
streaming misses, and empty-cell reuse. Same-geometry counters identify repeated
ray or hull-box inputs within a Bot slice; they do not prove that intervening
world mutations made reuse safe.

`slices` records elapsed authority time, control refresh and publication intent
at slice entry; a later contact barrier can still require an extra publication.
The bounded `actors` rows identify Bot IDs and slices, with at most six reported
per frame and 64 Bots in a capture summary. A frame tracks at most 128 Bot/slice
pairs and 2048 geometry keys; overflow counters expose dropped diagnostic detail.
`bot.actor` self time is residual work inside that Bot's block. Shared navigator
batch time is attributed to its initiating caller, not exclusively to that
Bot's own search. Pure-helper observation is bound only during synchronous owned
calls on the current thread and restored on return, exception or reentry; it
installs no native hooks and retains no entities or native vectors.

`tools/benchmark_bot_workload.py --scenario combat` runs the real copied Bot,
world-collision, ground and destructible-scan Python paths with deterministic
native test seams, a finite hard wall, and nearby opposing teams. It includes
spotting, lanes and acknowledged fire admission; projectile terminal processing
has separate human/Bot pipeline parity tests. `--diagnostics` enables the shipped
one-in-four detail sample; `--diagnostic-stride 1` measures full-detail overhead.
Identical snapshot output includes every native collision call's geometry. This
synthetic workload is not a captured-battle replay or a Windows performance test.

The supplemental-lane shadow ledger retains at most 1024 identities and
records actual enqueue-to-completion wait separately from phase-deadline
overdue time and the existing whole-refresh-cycle overdue metric. It counts
admission, deduplication, cache/probe/distance completion, invalid retirement,
materialization, budget deferral, and cover-work pauses. Selected-target waits
and oldest pending identities are separate. With cover work blocking service,
`eligibility_checked=false` means the pending gauge includes identities whose
current eligibility was not checked. Capture wait percentiles cover the last
512 completions; `count` and `kept` expose that sampling boundary. Positive
receipt publications distinguish repeated exports, distinct captured results,
selected targets, replacement, and expiry before export. Publication means
inclusion in worker observations, not acknowledgement or proof of a server
planner decision; `shootable_by_bot_ids` feeds server target/position choices.
The diagnostic cannot label every unselected result wasted, since alternative
lanes also inform movement. Identical-input tests cover queue order, Bot
outputs, player/Bot volleys, progress acknowledgements, and local query or
clock failure without changing simulation outcomes. Timings include diagnostic
overhead; exact #1513 Windows logs are still required to attribute a real
combat stall or measure that overhead in the embedded runtime.

Supplemental lane service rejects due, currently out-of-range pairs before
copying full source/target jobs or spending the bounded service cohort. It
uses the same ordinary/SPG distance rule as the final shot gate and records
the negative receipt at service time. The independent incoming enemy-to-own
probe retains its one-job budget even when the outgoing source cannot reach
the enemy. Selected-first service and round-robin completion remain bounded
by the existing native query budget. A pending cover job reserves a lane
window only when its phase is due and its source/remembered target are still
current; a future or stale cover job no longer pauses the entire queue.

Countdown frames may prepare one ready, non-local worker vehicle's internal
hit layout. All component hit-tester bounds must exist before the ordinary
layout builder may populate its configuration cache; incomplete descriptors
stay eligible and do not poison that cache. The normal hit path retains the
same builder, configuration key, damage rules, and failure handling. Combat
timings separately report armour resolution, sticker validation, equipment
projection, and direct/explosion critical proposals. Cold preparation can be
moved out of a first hit, but this does not establish the cause of a captured
Windows terminal spike.

`tools/benchmark_bot_workload.py` exercises the copied 29-Bot control loop
with real local drivers and a selected shipped navgraph. It can record complete
outputs for cross-checkout parity and optional cProfile data. Native queries
use deterministic test seams, so its CPU results do not measure Windows FPS
or native collision cost. Baked A* reads each expanded cell's link mask once,
preserving neighbour order, costs, hazards and expansion budgets; empty
failed-edge tables no longer require per-edge key construction.
Hidden contact projections reuse the removal of live pose fields only within
one authority slice and template/remembered-pose identity. Each observer keeps
its own contact object and visibility flags; new poses and slices invalidate
that reuse.

The previous 0.3.65 schema-v2 catalog supplied transformed OBBs but joined
runtime slots by native filename taken from the chunk list. A slot may be
present as `''`, while an unresolved, handlerless or NULL-name slot is absent;
therefore only a full-width list preserves native indices. Indexing a shorter
list by the item index silently returned a neighbour's resource. The
exact-instance runtime shape introduced at schema v4 closes that identity gap
with the whole-map matrix signature, and the per-item name is now recovered
from the full-width or reconstructed compacted alignment. The coherent shipped
batches are destructible format v8 and foliage format v4.

The stock `BigWorld.entity`/`entities` facade is an AOI surface, not the LAN
authority registry. Unspotted or dead synthetic vehicles remain private there;
only the injected pose/aim resolver reads them for simulation. Native visual
startup, local Avatar binding, drive and readiness continue through the stock
facade, so an internal update cannot accidentally reveal an enemy.

The local Account inventory is derived from the pinned client's initialized
vehicle catalogue. Only definitions that can produce a complete stock vehicle,
crew, module and ammunition record are published; event, IGR-only and observer
types are excluded. Inventory ids start at one, tankman ids are globally unique,
and every crew foreign key, installed item, unlock and shop-price entry is
validated before native lobby consumers receive the snapshot.

## Exact-build evidence reviewed

The following groups were extracted from the local `scripts.pkg` and reviewed
at their call sites and lifecycle boundaries:

- connection and Account: `connection_mgr.py`, `Account.py`, `PlayerEvents.py`,
  the Account sync helpers and lobby requesters listed in the consumer matrix
  below, server settings and lobby context;
- lobby and map selection: `gui/app_loader`, `LobbyHeader.fightClick`, Scaleform
  view loaders, `TrainingSettingsWindow`, arena cache and the generated
  prebattle aliases;
- battle entry and exit: `OfflineMapCreator.py`, `Avatar.py`,
  `AvatarInputHandler.py`, battle session/controller repositories and arena
  listeners;
- entity contracts: `Avatar.def`, `Vehicle.def`, `Vehicle.py`,
  `ClientArena.py`, `constants.py`, filters, gun rotation and item descriptors;
- presentation and combat calls: vehicle ammo/reload/targeting callbacks,
  `getCurShotPosition`, `showShooting`, health callbacks, kill arena updates
  and collision methods;
- copied-motion camera consumers: `AccelerationSmoother.update` plus arcade
  and sniper `__calcCurOscillatorAcceleration`; these read filter velocity
  and acceleration independently of the compound root matrix;
- resources: all standard arena definitions exposed by the local cache and the
  tank descriptors/models used by the playable and bot vehicle pools.

This matters because commonly available public 0.9.22 decompilations are from
different builds. For example, a similarly named API may exist in another
revision while being absent in `#1513`.

## Account and lobby lifecycle

The mod installs narrow, reversible adapters around the exact Account, Avatar,
Vehicle and connection boundaries. The fake connection constructs a real
`PlayerAccount`, supplies the server settings and RPC shapes consumed by the
lobby repositories, and then calls the native player and GUI lifecycle.

Exact build `#1513` unconditionally calls `BigWorld.clearAllSpaces()` at the
start of `PlayerAccount.onBecomePlayer()`. A client-only Account created inside
its own temporary space would therefore delete itself during promotion. The
offline wrapper suppresses only that one call while the native method executes
and restores the engine function in `finally`; online Accounts and later space
cleanup retain stock behavior. Delayed Account RPC callbacks also re-check the
current player identity before delivery, so a retired Account cannot receive a
late response during a battle/lobby transition. The lifecycle regression fake
uses destructive `clearAllSpaces()` semantics rather than a logging-only stub.

BigWorld entity destruction also clears the Python Entity's entire instance
dictionary. The exact Account repository survives across replacement Account
entities, while `AccountSyncData.setAccount()` saves its persistent cache
through the old weak proxy before rebinding that cache to the new Account. The
offline constructor therefore prebinds that one cache before native repository
reuse. The initialization sentinel is set only after the native constructor
returns. A separate retirement token is opened immediately before native
`onBecomePlayer()`, because that method can attach global helpers and chat and
then fail; the ready sentinel is set only after the complete promotion passes
validation. FakeServer and uncancellable Avatar resource callbacks require the
ready sentinel and current-player identity, so a zombie object cannot receive
a late mailbox callback even during the destruction tick.

The LOGGED_ON notification, Account construction and promotion are one
transaction. Any listener or constructor failure clears client-only spaces,
resets connection status, invokes every disconnect boundary independently and
deletes the retained Account repository even if an earlier event listener
raises. Shutdown restores every patched class and host entry in `finally`.

Before any bulk entity clear, the current offline Account or Avatar now runs
its complete native `onBecomeNonPlayer()` method exactly once. This detaches
`ChatManager.playerProxy` and every Account/Avatar helper while the entity
fields still exist; the later engine callback is ignored by the closed
retirement token. If native retirement itself raises before its late chat
detach, the wrapper still clears `ChatManager.playerProxy` and preserves the
first error. The regression fake clears the retired object's entire `__dict__`,
exercises Account -> Avatar -> replacement Account, and injects failures after
partial Account/Avatar promotion, reproducing the native failure mode in which
`ChatManager.switchPlayerProxy()` first cleans the old proxy.

The Account surface was checked consumer-first against the local `#1513` PYC,
not inferred from another 0.9.22 build:

| Producer | Exact consumer contract covered |
| --- | --- |
| `CMD_SYNC_DATA` / `AccountSyncData` | Complete snapshots carry `rev` and omit `prevRev`; every initial `Account._update` subscriber receives an explicit cache value instead of depending on a missing-key fallback. The exact `AccountSyncData.__onSyncResponse` enables events after first sync, and `Account._update` treats any non-`None` `prevRev` as incremental, replaying all supplied `eliteVehicles`. Only actual pushed deltas carry `prevRev`; research captures its post-command stats before deferred publication so queued commands cannot repeat later unlock/elite events. |
| `Stats` / `StatsRequester` / lobby controllers | Zeroed money and account scalars; mapping-shaped restrictions, referral data and clan locks; a non-empty `dailyPlayHours`; and full daily/weekly `playLimits`. Zero periods mean exhausted parental-control time in this build. `mayConsumeWalletResources` starts true because false is the native wallet's `SYNCING` state, and `tutorialsCompleted` carries the completed offline bitmask. |
| `Inventory` / `InventoryRequester` | All item-type indices exist; vehicle `compDescr` and crew maps exist; `repair` is a two-item tuple and `shellsLayout` is a mapping. |
| `QuestProgress` / personal-mission requesters | `quests`, `tokens`, and `potapovQuests`; both `regular` and `training` contain `slots`, `selected`, and `lastIDs`, while `compDescr` is always present. |
| goodies, vehicle rotation, recycle bin, ranked, badges, New Year | Readable empty caches exist. `groupLocks` contains both directly indexed lists, the ranked helper can directly index an empty `ranked` cache, and `ClientNewYear` plus the New Year controller accept the empty sync/goodie mappings without fabricated event data. |
| `Shop` / `ShopRequester` / `RefSystem` | Mandatory `sellPriceFactor`; all directly read item/goodie collections; currency-mapped `paidRemovalCost`; exact berth, slot, and free-XP tuple arities; and the four-key disabled referral configuration, including integer `posByXPinTeam = 0`. |
| `DossierCache` / `DossierRequester` | The stream body is the exact `(revision, dossierChanges)` pair; an empty change list completes synchronization without fabricating dossier data. |
| `ClientChat` and BW Chat2 | The legacy `ClientChat.chatCommandFromClient` mailbox remains a one-way no-op so `CHAT_COMMANDS` indices are never misreported as `CHAT_ACTIONS`. The battle Avatar's BW Chat2 mailbox translates stock team text and all 18 fixed battle messages to reliable LAN messages, then returns validated same-team broadcasts through the stock Chat2 receive path. |
| initial server settings / lobby controllers / `ClientRanked` | `file_server`, regional settings, the four-item roaming tuple and the directly indexed two-item `wallet` retain their native shapes; roaming item 3 is the host list consumed by `predefined_hosts`, while `ranked_config` is present and explicitly disabled because `ClientRanked` indexes it directly. `elenSettings` and the server-owned tutorial are explicitly disabled because their exact missing-section defaults start unsupported event-board or tutorial GUI lifecycles. |

The BW Chat2 adapter covers the complete fixed-message range in the reviewed
archive: `HELPME=23`, `FOLLOWME=24`, `ATTACK=25`, `BACKTOBASE=26`,
`POSITIVE=27`, `NEGATIVE=28`, `ATTENTIONTOCELL=29`, `SPG_AIM_AREA=30`,
`ATTACKENEMY=31`, `TURNBACK=32`, `HELPMEEX=33`,
`SUPPORTMEWITHFIRE=34`, `RELOADINGGUN=35`, `STOP=36`,
`RELOADING_CASSETE=37`, `RELOADING_READY=38`,
`RELOADING_READY_CASSETE=39`, and `RELOADING_UNAVAILABLE=40`. These are
stock messages; the adapter adds neither arbitrary command names nor speech
recognition. CPython 2.7 marshal and disassembly confirm the outgoing chain
from `RadialMenu.onAction` through `ChatCommandsController` and
`BattleChatCommandHandler.send` to
`Avatar.base.messenger_onActionByClient_chat2(actionID, requestID, args)`, and
the inverse server path through
`Avatar.messenger_onActionByServer_chat2(actionID, requestID, args)`. The
argument mapping has exactly `int32Arg1`, `int64Arg1`, `floatArg1`, `strArg1`,
and `strArg2`; `int32Arg1` carries the target vehicle entity id or minimap cell,
while `int64Arg1` carries the sender account DBID on reception.

The SPG area producer packs exactly `<fffif` into the 20-byte `strArg1`:
desired world `x/y/z`, integer cell index, and reload time. Its consumer
unpacks the same layout for the stun-area marker, minimap cell text and optional
reloading text. The SPG target form of `ATTACKENEMY` carries the target entity
id in `int32Arg1` and reload time in `floatArg1`. Reload messages use
`floatArg1` for positive remaining seconds and `int32Arg1` for positive
cassette quantity: `RELOADING_CASSETE` has both,
`RELOADING_READY_CASSETE` has quantity only, and the ordinary ready/unavailable
forms have default arguments. These status messages are same-team information
broadcasts and do not create Bot orders.

Targeted commands retain their stock relationship: `FOLLOWME`, `TURNBACK`,
`HELPMEEX`, and `STOP` address a living ally, while `ATTACKENEMY` and
`SUPPORTMEWITHFIRE` address a living enemy. `FOLLOWME` asks that ally to follow
the sender. The four ally-targeted actions retain the stock private filter, so
only sender and receiver render them after the same-team relay; enemy-targeted
actions retain their public markers. Every reviewed command has a five-second
stock cooldown except `ATTENTIONTOCELL`, whose cooldown is 0.5 seconds. The
adapter resolves the stock BigWorld entity id to a separate LAN identity kind
and logical id before transmission, then performs the reverse mapping for
display; account DBIDs are resolved independently and are never assumed to
equal entity ids. A same-team server broadcast owns the original stock command
display, marker, and sound. Its acknowledgement closes the stock request and
displays each assigned Bot's stock `POSITIVE` reply, up to three distinct
responders; an empty assignment produces no Bot reply. Expiry, issuer death or
departure, round completion, and replacement at the bounded command-history
limit are cancellation terminals, not claims that a Bot completed the order.

The stock BW Chat2 provider enables and flushes its action queue only in battle
scope, and disables and clears it on scope exit. The stock chat-command
controller registers its event consumers on `startControl` and removes them on
`stopControl`. The LAN adapter adds current-Avatar and current-round fences,
clears pending request identities during Avatar teardown, and ignores duplicate
or late acknowledgements and relays.

In the inspected Chinese HD `0.9.22.0.1 #1513` bytecode,
`TeamChannelController.isEnabled()` additionally requires
`sessionProvider.getArenaDP().getAlliesVehiclesNumber() > 1`; its base guard
keeps `g_settings.userPrefs.disableBattleChat` effective for random battles.
The runtime therefore waits for the real `ArenaDP` reader after
`VEHICLE_ADDED` before issuing action 19, and retries on subsequent frames
until that native roster condition is visible. It does not write the user chat
preference.

Team text uses stock actions `INIT_BATTLE_CHAT=19`,
`DEINIT_BATTLE_CHAT=20`, `BROADCAST_BATTLE_MESSAGE=21`, and
`ON_BATTLE_MESSAGE_BROADCAST=22`. Outgoing TEAM messages carry channel marker
`int32Arg1=0` and text in `strArg1`; `int32Arg1=1` is COMMON and is rejected
locally because the LAN service is same-team only. The Chinese client applies
a three-second text cooldown. Its outgoing filter strips, performs its own
runtime's NFKC normalization, slices to 140 characters, UTF-8 encodes, and
collapses byte-string whitespace. On the supported 32-bit Windows Python 2.7
runtime that slice counts UTF-16 code units. LAN validation checks valid
non-blank Unicode and the 140-unit bound without applying NFKC a second time:
Python 2.7's Unicode database and a modern server runtime can normalize the
same character differently. Incoming `ArenaMessageVO` preserves Unicode, and
the locked stock incoming filter performs the single HTML escape for `&`, `<`,
`>`, double quote and apostrophe. The server relays raw plaintext; the adapter
passes Unicode rather than invoking the consumer's lossy byte decode fallback.

Action 19 carries a level-1 zlib-compressed protocol-2 pickle of an empty
history list. It creates both TEAM and COMMON channel controllers. A second
stock gate is also required: `_EntityChatHandler` starts disabled and queues
every action 22 message until `onUsersListReceived` contains `IGNORED` or
`IGNORED_TMP`. Retail produces that event from XMPP cache restore, successful
contacts sequence initialization, or its battle retry fallback. The offline
account has no dependable XMPP producer, so the adapter publishes only those
two roster-ready tags after action 19. It does not clear or replace users,
ignored state, or mute state. Teardown sends action 20 before stock GUI exit;
partial initialization retains teardown ownership and both start/close paths
are idempotent.

The stock provider calls the base mailbox synchronously and only appends the
request id to its response deque after that call returns. A local rejection or
LAN admission failure is therefore returned through a zero-delay BigWorld
callback. The callback validates the current Avatar and adapter generation;
chat teardown rotates the generation so a late response cannot reach the
retiring UI or a replacement battle. A later LAN acknowledgement can respond
directly because the stock request has already been registered.

For `ATTENTIONTOCELL`, the exact archive computes
`cellIndex = column * 10 + row`. With arena bounds
`(bottomLeft(x, z), upperRight(x, z))`, its stock marker point is
`x = bottomLeft.x + column * width / 10` and
`z = upperRight.z - row * height / 10`; this is the cell's northwest boundary,
with a placeholder `y = 0`. Bot navigation instead targets the center of the
same proven cell bounds. The worker selects a passable point within that cell,
preferring dry ground, and obtains its height from the baked navigation data. The stock minimap feedback path creates the cell flash, runs its
animation, and plays the `minimap_attention` sound.

The complete Chinese HD `0.9.22.0.1 #1513` client root was inspected with
`tools/inspect_client.py`. It passed the regional build, 32-bit x86 executable,
mod-path, CPython 2.7 bytecode, entity-definition, representative asset, and
reviewed native-method checks. The bytecode results above were then reproduced
from that root's packaged `res/packages/scripts.pkg`, so the Chat2 contracts
belong to the same client installation. Static inspection still does not prove
native UI rendering, audio, lifecycle behavior, or frame pacing on Windows.

The controller chain itself was enumerated from `game_control.__init__` and
`new_year.__init__`. `NewYearController` is invoked first, followed by the
registered stock controllers through `GameStateTracker.onLobbyStarted`; among
that complete chain, `wallet` is the only direct `serverSettings[...]` lookup.
The later lobby-loaded consumers read Trade-In and restore configuration through
`ShopRequester` objects whose exact `#1513` defaults are disabled and complete,
so the offline producer deliberately does not invent those optional schemas.

The machine-readable source for these assertions is
`tools/account_lobby_consumer_contract.json`. Consumer-contract tests
deserialize the same extended and compressed payloads used by the fake mailbox
and exercise its direct keys, tuple arities, mailbox arities and callback
ordering. This is static and simulated Python coverage; it is not a claim that
every optional stock lobby view or server command outside the map-picker path
is implemented.

The EULA save path uses the exact `CMD_ADD_INT_USER_SETTINGS = 1600` and
`CMD_DEL_INT_USER_SETTINGS = 1601` commands. The offline Account persists those
integer settings in `mods/configs/offline_lan_0922/account_state.json` and
returns them in the next `syncData.intUserSettings`, so accepting the EULA is
not lost across client restarts. A malformed settings request fails without
mutating the last valid state.

`tools/audit_lobby_consumers.py` also scans every code object in the exact
`scripts.pkg` for literal subscripts rooted at the raw Account
`serverSettings` mapping. The build fails if that complete consumer inventory
changes or if a hard producer path is absent. This caught the separate
`predefined_hosts` use of `serverSettings['roaming'][3]`; the typed
`ServerSettings` wrapper only consumes the first three values, so a three-item
test fixture was insufficient even though the wrapper itself initialized.

It also caught a multi-round boundary. `OfflineMapCreator.destroy()` calls
`BigWorld.clearEntitiesAndSpaces()`, which removes the fake Account as well as
the battle entities. Its broad exception handler can fall back to `cancel()`,
which resets ids without clearing entities or spaces. Cleanup now records every
map-create attempt, runs the stronger stock destroy even after a rejected map,
verifies that no Avatar remains, and retries the engine clear directly before
it considers ownership released.

After a clean teardown, the offline Account is recreated through the same
patched constructor. The native `Account.showGUI` synchronization coroutine,
not BattleRuntime, owns the eventual `g_appLoader.showLobby()` call. The next
picker waits for native Lobby space, HangarSpace and the current vehicle model;
opening it synchronously after Account construction would race cursor and
Scaleform ownership. A server-initiated next `battle_start` uses the same gate:
the message is retained and fenced by round id until the native lobby is ready,
so a waiting roster and next start delivered in one network poll cannot replace
an Account while its hangar is still assembling.

`PlayerAvatar.onBecomePlayer()` removes the prebattle dispatcher. On a failed
battle start, exact `#1513` broadcasts IGR state to the still-live Hangar before
normal `Account.onAccountShowGUI` would recreate that dispatcher. Recovery now
creates and verifies the stock dispatcher before constructing the replacement
Account, closing that observable `getFunctionalState()` gap. During final game
shutdown, `guiModsFini` still runs before `SoundGroups.destroy`; a one-shot
instance guard hides only a retired Account/Avatar missing `inputHandler` for
that late call and then removes itself.

The required order is:

```text
OfflineMapCreator.destroy()
  -> restore_lobby_account()
  -> Account.showGUI() / native synchronization
  -> native g_appLoader.showLobby()
  -> wait for Lobby + HangarSpace + vehicle model
  -> if local player is room host, open the next TrainingSettingsWindow
```

### Atmosphere ownership across space replacement

The visible-client reports `20260906-024450-e765af0dd37c` and
`20260906-154953-e243bc3cc617` contain the same native failure after lobby
Account restoration, before the hangar geometry finishes loading. The latter
full termination dump retains the original exception context and heap:
`AtmosphereSupport[+0x24][+0x10]` still points to `0x453BE640`, while the
environment being ticked owns settings at `0x44BCDA40`. The stale block is
interpreted as a texture-name string with size `0x1F726428`, producing a
527,246,376-byte `memcpy` and an access violation. This is a stale-owner
failure, not evidence of an ordinary allocation failure.

In the exact EXE (image base `0x00400000`), `0x00A35DC2` binds the atmosphere
settings during environment load. The destructor frees its settings at
`0x00A34B65`. A new environment has dirty settings before load completes;
its tick at `0x00A363F8` tests `[ESI+0x510]+0xF4`, but the atmosphere update
at `0x00A854F0` consumes the renderer's separate borrowed pointer. Deferring
Account restoration by a callback does not establish this pointer's validity.
Stock `OfflineMapCreator.destroy()` already resets the camera before clearing
spaces; our retained-space cleanup also calls space APIs, so the absence of
Python frames in this crash does not exclude the offline transition as a
trigger.

The existing exact-build bridge replaces only the call at `0x00A36419` with
a process-lived x86 thunk. Before tail-jumping to the stock update, it copies
the current tick's `[ESI+0x510]` into `[ECX+0x10]`. It never dereferences the
old pointer, does not fabricate settings, and leaves the stock material update
and subsequent dirty-flag clear in control. The caller prologue, complete
dirty-test/call/clear sequence, and callee prologue are byte-validated in
addition to the existing PE identity gate. The thunk preserves the thiscall
stack, ECX, flags and nonvolatile registers; EAX is scratch at this seam.
Repeated installation verifies the existing patch. Protection/cache failures
roll back the call and report a distinct status. Installation precedes offline
callbacks on the native tick's main thread. The patch and its extension remain
alive through lobby transitions until process exit; the EXE on disk is unchanged.

`tests/native_atmosphere_owner_guard.c` executes the production installer and
thunk in a 32-bit Windows process: an inaccessible old owner faults without
the patch and is untouched with it, including replacement and already-current
owners. It also checks calling convention, dirty clearing, signature refusal,
repeat installation and injected protection/cache failures. The native harness
and package checks do not substitute for repeated battle-to-hangar acceptance
on the exact Windows game client.

## First-chance exception trail

#1513 installs its own `__try/__except` around the whole main loop at
`0x00602F00`. Its filter formats the crash text on the faulting stack
(`"The BigWorld Client has encountered an unhandled exception ..."`), routes
it through the registered debug-message handlers at `0x00687E80`, then calls
`_set_abort_behavior` and `abort` at `0x00685D6A`/`0x00685D73`, which is where
this port's `exit code 3` comes from. Because the engine handles the exception
itself, nothing reaches second chance: ProcDump's `-e` trigger cannot fire, so
every collected dump is a `-t` termination dump. Whether it is usable is then
luck: the 2026-09-08 16:00 worker report kept the main thread and its crash
text, while the 16:16 report kept only an audio worker thread and no evidence
at all.

The sidecar therefore records the fault itself. `install_exception_trail`
snapshots the module table with `CreateToolhelp32Snapshot` while it is still a
normal Python call — resolving names inside the handler would take the loader
lock the faulting thread may already hold — then installs a vectored handler
as first in the chain. Vectored handlers run before any frame-based handler,
so it observes the exception with the faulting thread's own registers and
frames intact.

The handler only records. It always returns `EXCEPTION_CONTINUE_SEARCH`, never
writes to the context, and restores the thread's last-error value, so
first-chance exceptions used as control flow behave exactly as before. It
records the fatal status codes unconditionally, and a C++ throw
(`0xE06D7363`) only when `ExceptionInformation[0]` is the MSVC magic
`0x19930520` and its ThrowInfo lies inside `WorldOfTanks.exe`, `msvcp140.dll`
or `vcruntime140.dll`: `SogouPY.ime`, `nvgpucomp32.dll` and `wgc_api.dll` all
throw and catch their own C++ exceptions while the game runs normally. Each
record carries the code, faulting address, thread, registers, an EBP frame
walk resolved to module and RVA, and — only when every byte up to its
terminator is printable — the `std::exception` message. A shared buffer and a
try-lock keep the handler off a stack that a stack overflow has already
exhausted.

The trail retains at most 512 record slots per process. A repeated code and
address refreshes the last slot, including its latest context and message,
with a `repeats=` count: different C++ throws can share RaiseException's
address. Once all slots are used, later faults replace the final slot rather
than being discarded. The launcher keeps the tail of an oversized trail.
Arbitrary object and frame reads use `ReadProcessMemory` so a stale address
can fail the read without raising another access violation in this handler.
The session header is written before the handler is published, avoiding a
race over its shared output buffer. This remains best-effort evidence:
concurrent faults can lose the try-lock, writes can fail, and fast-fail paths
may bypass vectored handlers entirely.

The trail is diagnostics, so `instance_guard` never fails startup over it: an
older sidecar without the method, an unconfigured path, and a refusing handler
all leave the atmosphere guard and the game untouched.

`tests/native_exception_trail.c` runs the production handler in a 32-bit
Windows process built by `tools/build_native_exception_trail_probe.sh`, and CI
executes it on `windows-latest`. It asserts the module filter, the ThrowInfo
gate, rethrow and foreign-magic rejection, the access-violation fields, the
record limit, and that the handler leaves both the disposition and the
last-error value unchanged. None of that proves what the recorder writes
during a real #1513 crash; only a Windows session that produces a report can.

## Battle-result presentation

The exact #1513 `gui/battle_results/context.pyc` constructor takes
`(arenaUniqueID, showImmediately, showIfPosted, resetCache)`.
`BattleResultsService.requestResults` opens the window before yielding the
result fetch, so retrying a failed fetch must not repeat `showImmediately`.
The LAN session grants that flag once, for a receipt belonging to its live
round and transport, after the waiting barrier naturally returns it to the
garage. Login recovery, early departure, reconnect and an explicit Battle
click cannot inherit that permission. Durable receipt facts such as
`premature_leave` never grant popup permission by themselves. Recovery still
caches the result and publishes its clickable notification without reapplying
the settlement. Pure-data lifecycle tests cover this request contract;
Windows acceptance remains necessary for the actual window transition.

## Post-battle achievements

Wargaming's battle server, not the client, decides which medals a battle
awards, so `res/packages/scripts.pkg` ships the thresholds without the
predicates. `scripts/common/arena_achievements.py` of `#1513` holds
`ACHIEVEMENT_CONDITIONS`, and `getAchievementCondition` only consults
`ACHIEVEMENT_CONDITIONS_EXT` when `ARENA_BONUS_TYPE_CAPS.checkAny` accepts the
arena bonus type. That build answers `False` for every bonus type, so the
regular battles this product packs (`bonusType` 1) use the base table. Those
numbers are copied verbatim into
`src/res/scripts/client/gui/mods/offline_lan_0922/battle_achievements.py`; the
predicates around them combine one exact constant with the documented shape of
the medal. The full table holds 62 entries across every mode this build ever
shipped, so `scripts/item_defs/achievements.xml` selects the subset that
matters: each achievement there carries a `mode`, and only `mode="random"`
belongs to the battles this product packs.

A threshold is not an award rule. The rest of each rule is in the client's own
description text, `res/text/LC_MESSAGES/achievements.mo`, where every medal
carries a `<name>_descr` summary and a `<name>_condition` clause list. Those
clauses decide the class fences, the friendly-fire exclusions, the win and
survival requirements and the tier floors that no constant carries: Cold-Blooded
ships only a distance and a kill count while its description also demands
light-tank victims and a Tier IV gun, and Rock Solid's constant bounds the
rammer's speed while its description also requires the victim to have been
faster. Each predicate quotes the clause it enforces, so the code and the
client cannot drift apart.

The same text settles two questions a threshold cannot. Cool-Headed has no
survival clause, so a vehicle that dies still keeps a ten-bounce run. The
Billotte family says "击毁数将在受到所有伤害后计算" — frags are counted after
all damage is received — which makes the final totals the rule and rules out
any per-event ordering requirement.

`UNAWARDED_ACHIEVEMENTS` in the same module records every medal this product
deliberately does not award and why, so no later change closes a gap by
inventing a coefficient. Every one of those reasons comes from the pinned
client rather than from documentation:

- `gui/shared/gui_items/dossier/factories.pyc` registers `sniper` and
  `medalWittmann` as `DeprecatedAchievement`, whose `checkIsValid` returns
  `validators.alreadyAchieved`. The client itself treats both as historical
  and will not accept a newly earned one.
- `alaric` and `lumberjack` have conditions and record IDs but no entry at all
  in `item_defs/achievements.xml`, and no name, description or condition in
  `achievements.mo` either. They were cancelled before release and no account
  has ever held one.

The deprecation is stated in the text as well: Sniper reads "从0.8.11版本后将
无法获得" and Bölter's Medal "从0.8.0版本后将无法获得".

The remaining three are product decisions, not missing data: the two platoon
medals have no platoon to award to, and Mark of Mastery needs the per-vehicle
experience distributions retail computes.

The LAN server owns the decision. `_finish_battle` freezes the complete public
roster first, awards from it, and stores the resulting names on every roster
row, humans and Bots alike. The three consumers of that wire field — the
server's persisted-receipt validator, the client receiver and the durable
post-battle store — accept only names from that table, and a receipt written
before achievements shipped still loads with an empty list.

| Producer | Exact consumer contract covered |
| --- | --- |
| `VEH_FULL_RESULTS.achievements` / `VEH_PUBLIC_RESULTS.achievements` | Record database IDs from `dossiers2.custom.records.RECORD_DB_IDS`. `gui/battle_results/reusable/shared.py` maps each one through `DB_ID_TO_RECORD`, so a name the pinned client does not register is dropped before packing rather than raising inside the results window. |
| `VEH_FULL_RESULTS.dossierPopUps` | `makeAchievementFromPersonal` reads `(recordDBID, value)` pairs for the personal results medals. `AchievementBlock.setRecord` renders `value` as the badge counter for every non-series achievement, so the value carried is the account's running total after the battle. |
| `VEH_FULL_RESULTS` / `VEH_PUBLIC_RESULTS` `directHitsReceived`, `potentialDamageReceived` | The results screen shows both columns, and Steel Wall reads them. The server accumulates the hit count and each hit's `potential_damage` where it already resolves the shot. |
| `VehicleInteractionDetails.crits` | `gui/shared/crits_mask_parser.py` reads bits 0-7 as critically damaged devices, 12-23 as destroyed devices and 24-31 as destroyed crew, indexed by `VEHICLE_DEVICE_TYPE_NAMES` and `VEHICLE_TANKMAN_TYPE_NAMES`. Both server track devices map onto the single `track` slot and each numbered crew role onto its base type. The field is a mask, so distinct modules accumulate with `or` and a repeated crit stays one bit. |
| vehicle and account `achievements` dossier blocks | `getVehicleDossierDescr` and `getAccountDossierDescr` carry one counter per medal plus the aggregate `battleHeroes`. An unregistered name raises `KeyError` inside the native block, so the writer skips it. `StatsRequester.accountDossier` reads the `stats` cache key `dossier`, which the account snapshot and the post-battle diff now publish. |

Two statistics the server never recorded are now canonical round state, because
`#1513` displays both and the conditions read them: each vehicle's own
accumulated `capturePoints`, and the `droppedCapturePoints` credited to the
enemy whose damage reset a capture. Without them Invader and Defender could
never be awarded and both results columns stayed at zero.

`spotted` is a detection count, not a sighting count. A vehicle is detected
when it becomes visible to a team that could not see it a moment earlier, and
every direct observer on that team at that instant detected it. The statistic
counts distinct enemies per observer, so re-acquiring a target that observer
already revealed adds nothing, while an enemy that goes dark and reappears
credits whoever finds it that time. This replaces a count of every enemy the
vehicle had ever directly seen, which had no team fence and could never drop.
Patrol Duty (`scout`) reads the same number, and earned experience moves with
it. `scripts/common/battle_results_shared.py` fixes the per-enemy half of that
rule exactly: `VEH_INTERACTION_DETAILS` declares `('spotted', 'B', 1, 0)`, so a
detail row cannot carry a second detection of the same vehicle, and the
in-battle ribbon agrees because `_MultiVehicleRibbon.getCount` is
`len(self._hits)` keyed by vehicle id.

The same decision owns the in-battle ribbon. The visible client used to raise
it from a local presentation edge — the enemy's model appearing while this
client's own line of sight was clear — but that edge is the 565 m entity AOI,
which an enemy a teammate revealed across the map crosses long after the team
detected it. The ribbon therefore appeared for detections the results column
never counted. A client cannot close that gap alone: it knows its own line of
sight and the team's merged spot lease, never whether its own sighting is what
revealed the enemy. `_commit_detections` now publishes a `detection` event to
the human observer it credited, and the client draws the stock `SPOTTED` and
`TARGET_VISIBILITY` pair from that event alone. `TARGET_VISIBILITY` reaches
only `TriggersManager.PLAYER_DETECT_ENEMY` in #1513 — `feedback_adaptor` does
not forward it to `onPlayerFeedbackReceived` — so no damage-log or ribbon
consumer loses anything by moving with it.

Ammunition belongs to whoever owns the gun, so Fadin's medal takes the shell
total from the producer rather than inferring it. The visible client puts
`shells_before_shot` on its fire intent, read before the local gun debits the
round; the worker puts the same field on a Bot launch, computed from the
inventory it has just debited. The server freezes the flag on the projectile
and awards the medal only when that shot also left no living enemy.

That one optional field crosses four exact contracts on its way, and each had
to be widened for it: the fire-intent key set in `submit_fire_intent`, the
`launch_projectile` allowlist, the worker's `on_fire_intent` relay check, and
`_local_launch_record`, the projection that decides which Bot fields reach the
launch publisher at all. The first three reject an unknown field outright; the
fourth drops it silently, which would have left Bots unable to earn the medal
with nothing to show for it. Each of the three rejecting validators has a test
that an unknown field is still refused.

Battle-hero medals go to one actor per battle, ordered by the medal's own
metric and broken by earned experience, which is Wargaming's documented
tie-break. Bots are ordinary participants and can take one.

This is static and pure-data coverage. It proves which fields reach the native
packers with which values; only acceptance on the exact Windows client can show
the results window rendering those ribbons, counters and tooltips.

### Critical-hit ribbons and shot-result voices

The pinned `Avatar.PlayerAvatar.showShotResults` selects voices independently
of `onBattleEvents` ribbons. Its `IS_ANY_PIERCING_MASK` includes
`DEVICE_PIERCED_BY_PROJECTILE` and `DEVICE_PIERCED_BY_EXPLOSION`, but not
`DEVICE_DAMAGED_*`. Confirmed device/crew damage supplies the piercing bit;
otherwise a module hit followed by a ricochet selects the ricochet voice.
External explosions set the positive-damage-factor material bit only when
they damage vehicle HP, so a module-only explosion selects the no-HP-damage
voice instead. The exact extracted method was executed under CPython 2.7
with old/new flags to verify both selections, empty splash and killing shots.

`BATTLE_EVENT_TYPE.packCrits` packs a critical count. The adapter counts device
damage transitions and crew knockouts, excluding repair, fire-state and
ammo-rack-death effects. Both outgoing and received critical ribbons use this
count. Stock `ribbons_aggregator` excludes `CRITS` when the same target has a
destruction ribbon; the adapter leaves that filtering and voice priority to
the client. These checks prove RPC input and Python voice selection, not
audible Chinese voice playback or the original server's hidden module-HP
notification thresholds.

### Mastery badges and Marks of Excellence

Both awards rank one player against every other player who drove the same
vehicle, so #1513 receives only the outcome. The client carries every field
needed to render them. `battle_results_shared.VEH_FULL_RESULTS_UPDATE` holds
`prevMarkOfMastery`, `markOfMastery`, `marksOnGun`, `movingAvgDamage`,
`damageRating` and `battleNum`, all typed `int` with aggregation `skip`.
`dossiers2/custom/records.py` registers the four durable records in the vehicle
`achievements` block: `markOfMastery` (`B`, max 4), `marksOnGun` (`B`, max 3),
`damageRating` (`H`, max 10000, hundredths of a percent) and `movingAvgDamage`
(`H`, max 60001). `arena_bonus_type_caps.REGULAR` — this product's `bonusType`
1 — already grants `DOSSIER_MARK_OF_MASTERY` and `DOSSIER_MARKS_ON_GUN`.

The two badges reach the results window by different paths.
`gui/battle_results/reusable/personal.py` calls
`shared.makeMarkOfMasteryFromPersonal(results)`, which needs only
`markOfMastery`, `prevMarkOfMastery` and `typeCompDescr`;
`MarkOfMasteryAchievement._getIconName` then picks the `markOfMastery%drecord`
icon when the previous best is lower. A new gun mark instead rides
`dossierPopUps`, because `dossiers2/ui/layouts.py` puts only
`MARK_OF_MASTERY_RECORD` in `IGNORED_BY_BATTLE_RESULTS` and leaves
`marksOnGun` (record 295) on that path, where `makeAchievementFromPersonal`
also reads `damageRating` for the badge tooltip.
`DictPackers.DictPacker.pack` coerces each value with its transport type, so
`damageRating` crosses the wire as whole percent while the dossier keeps
hundredths — the same split retail produces, since its dossier updater applies
`int(results['damageRating'] * 100)` to the unpacked float.

The marks are also drawn in the world, and that path is separate from both
results and the garage. `vehicle_systems/CompoundAppearance.__createStickers`
reads `self.__vehicle.publicInfo['marksOnGun']` and passes it to
`VehicleStickers(typeDescriptor, insigniaRank, outfit)`; the hangar's
`ClientHangarSpace._VehicleAppearance.__setupEmblems` builds the same object
from `itemsCache.items.getVehicleDossier(...).getRandomStats().getAchievement(
MARK_ON_GUN_RECORD).getValue()`, and the carousel card reads the same record
through `getTotalStats`. This port supplies that field from its account store:
`PostBattleStore.marks_on_gun`
returns the row `account_rpc.data.dossiers` already publishes as the garage
badge, the LAN client carries it in `hello` and `select_vehicle`, and
`_public_player` republishes it on every roster row — including the lean rows
that omit the much larger outfit and effective-parameter blocks — so a remote
human's replica decals the same count. Bots have no account and publish zero.
The selection is republished immediately before every start request, so a mark
earned in the previous round reaches the next round's vehicle properties.
These checks establish the value supplied to the stock sticker constructor;
the exact Windows client must still verify that the gun decal actually draws.

The rules are the client's own text in `res/text/LC_MESSAGES/achievements.mo`.
`markOfMasteryContent` gives the mastery classes as more battle XP than 50, 80,
95 and 99 percent of the players who drove that vehicle in the previous seven
days. `marksOnGun0_descr` through `marksOnGun2_descr` and
`marksOnGun_condition` give the marks as an average above 65, 85 and 95 percent
over the previous fourteen days, computed from the last 100 battles, updated
every battle, never lost once earned, Tiers V-X, standard battles only.
Wargaming's support material supplies the one part the client text omits: the
average counts damage dealt plus the *largest* of the track, spotting and stun
assist values, not their sum.

"The last 100 battles" is not a mean of a hundred stored results. Retail keeps
one number and advances it as an exponential moving average with the standard
`2 / (N + 1)` smoothing for `N = 100`: the Marks of Excellence mods players use
to predict their next mark compute `k * (damage + largest assist) +
(1 - k) * movingAvgDamage` with `k = 2 / 101`, against the same
`movingAvgDamage` record the dossier carries. A vehicle with no history starts
at zero, so one battle moves the average by about two percent of the gap and a
first battle cannot reach a mark however good it was - which is exactly what
happened when this port briefly averaged only the battles it had: one strong
opening game on a Type 59 awarded three marks. Sustained combined damage of
3000 on that vehicle now reaches its first mark after 33 battles, its second
after 62 and its third after 109. Keeping the average instead of a window also
means the save file holds one integer per vehicle rather than a hundred.

What the client cannot supply is the population distribution, which Wargaming
recomputes daily per region and never shipped. No 0.9.22-era table survives:
XVM's dated expected-value archive now begins in 2024, the Internet Archive
holds none of the 2017-2018 files, and no per-vehicle mastery or mark table
from that period is archived on the community sites that published them.
`tools/bake_mastery_thresholds_0922.py` therefore captures the current retail
tables into `mastery_catalog.py`, joined to the pinned client by integer
compact descriptor: mastery base XP from `protanki.eu/en/stats/masters` and
combined damage per percentile from the `poliroid.me/gunmarks` service behind
the Marks of Excellence mods. The module records each source's version stamp
and the fetch date. Of the client's 544 playable vehicles, 537 have a mastery
row of their own and 386 of the 393 at Tier V or above have a marks row; the
seven Chinese-server exclusives and since-removed vehicles fall back to the
median of the retail rows for the same tier and class, which the baker computes
and emits, and the baker also bakes the client's own tier and class map so
neither the Tier V gate nor that fallback depends on loaded item definitions.

Because the reference population is retail players rather than this
installation's Bots, the bar is the real one, which makes this product's own
reward policy part of the same question: a retail threshold only means what it
means in retail if the currency behind it behaves like retail's.

### What the published economy actually fixes

Wargaming's battle payments are cell-app code. The pinned client proves it
cannot know the per-vehicle part: `scripts/common/items/vehicles.py` reads
`xpFactor`, `creditsFactor` and `freeXpFactor` only under
`if not IS_CLIENT and not IS_BOT`, and none of the 694 shipped vehicle
definitions carries any of them. What the client *does* ship, and what
`server/offline_rewards.py` may therefore use, is `repairCost` (with the exact
`maxHealth * type.repairCost` structure), `crewXpFactor` on 684 vehicles and
`premiumVehicleXPFactor` on 200.

The published structure is followed rather than invented. Credits are a base
`X * vehicle tier` that alone carries the 1.85 victory multiplier, `Y` per
point of enemy durability destroyed independent of tier, `Z` per enemy
detected first with `2 * Z` for an SPG, and one capture payment for a capture
that actually completed, split equally between its participants; the published
list carries no assisted-damage payment, so this build no longer pays one. XP
counts damage and kills with the tier difference taken into account, spotting,
capture and capture defence, adds 50 percent on a win, and yields five percent
of the Combat XP as Free XP. `X`, `Y`, `Z`, the capture payment and every
vehicle's own profitability coefficient stay this product's declared values,
because no source publishes them.

The offline tier curve is a balance approximation. Dividing each
vehicle's captured Ace base-XP threshold by its captured three-mark combined
damage and taking the median per tier gives 0.785 at Tier V falling smoothly
to 0.295 at Tier X - a factor of 2.66 that the previous flat policy did not
have at all. `XP_TIER_PERMILLE` is that curve normalised at Tier VIII, so the
shape follows this proxy and the magnitude is unchanged at the pivot; a test
recomputes it from the baked tables so a re-bake cannot move it silently. Two
caveats belong with it: the measurement pairs a single-battle XP percentile
with a 100-battle damage percentile, which is why it is used as a ratio rather
than an absolute level, and retail publishes no mark data below Tier V, so the
four lowest tiers hold the Tier V value instead of extrapolating.

The premium-vehicle bonus sits outside the badge. `premiumVehicleXPFactor`,
which 200 shipped vehicles carry, is applied to the banked XP and Free XP and
never to the number the mastery badge ranks: `originalXP` stays the bare battle
XP the badge reads, while `xp`, `factualXP` and `subtotalXP` carry the bonus.
Crew training stays on the bare battle XP with only `crewXpFactor` applied
after the save earnings multiplier. The garage settlement owns the final
vehicle XP and Free XP bonus once; a durable `awarded` receipt is never
multiplied again by the results cache. Mastery continues to use unscaled
battle XP.

Every row of the two detail tables is a `ValueReplay` record, keyed by the
name of the value its step applied. `ValueReplay.__iter__` yields
`(op, (param1, value), (recordName, runningTotal))` and
`gui.battle_results.reusable.records.ReplayRecords` stores each step under
`param1`, so the record names are the chain's first parameters and nothing
else. `MoneyDetailsBlock.__getBaseCredits` reads `originalCredits`,
`XPDetailsBlock.__getBaseXPs` reads `originalXP` and `originalFreeXP`, the
boosters rows read `boosterCredits`, `boosterXP` and `boosterFreeXP`, and a
name no step applied reads as zero. Three consequences are load-bearing for
this port. A chain must start at `original*`, or the results screen draws the
battle's own income as zero while the total row stays right.
`addMultipliedValue(startName, factor)` records its step under `startName`,
which *replaces* the base record with the bonus rather than adding a row -
only `__mul__` and `applyFactorToTag`, whose first parameter is the factor,
write a factor-named record, which is why the premium-vehicle row and
`_XPReplayRecords`' `xpToShow = xp - premiumVehicleXPFactor100` both read one.
And a factor step's packed field is therefore the *total* multiplier the chain
applies, not the descriptor's bonus: `premiumVehicleXPFactor` defaults to
`DEFAULT_PREMIUM_VEHICLE_XP_FACTOR = 0.0` and is a bonus fraction, so a 0.5
vehicle packs 150.

This port therefore presents its two account-side coefficients where retail
keeps them. A premium vehicle's credit income has no retail row - vehicle
profitability is inside the base credits the server pays - so
`PREMIUM_VEHICLE_CREDITS_PERCENT` is folded into `originalCredits`. Its
experience bonus has one, `details/calculations/premiumVehicleXP`, so it is a
`__mul__` step by `premiumVehicleXPFactor100`; one visible consequence is that
`xpToShow`, which the summary panel draws, then excludes it exactly as #1513
computes. Whatever the save's earnings multiplier adds above those is packed
as `boosterCredits`, `boosterXP` and `boosterFreeXP` and added with one `ADD`
step, the single #1513 row for an account-owned multiplier on a finished
battle. `__mul__` and `__add__` both write the running total back through the
connector, so the packed total, the breakdown and the wallet agree; a sweep
over 13,680 combinations of battle XP, save percentage and vehicle factor
confirms the chain lands exactly on the banked amount. An award below the
battle's own income has no #1513 row that honestly names the reduction, so
`original*` reports the reduced amount instead.

Kill XP uses victim durability as an offline balance proxy. This does not
implement an exact tier-difference rule: equal-tier vehicles can have different
durability, and these tables do not identify retail reward coefficients.
Before applying the offline tier curve, kill XP is `victim durability / 14`; the plain
frag count pays nothing by itself. The divisor is pinned by the same pivot rule:
the median stock durability of the client's Tier VIII vehicles is 1400, so a
Tier VIII kill still pays the 100 XP the previous flat rule paid, while a kill
is worth 148 damage-equivalent at Tier V and 704 at Tier X instead of a flat
500 everywhere. `_killed_durability` reads the kill ledger's own per-target
rows, so nothing new is persisted or put on the wire.

Tested against the captured mastery thresholds, a winning battle with two kills
and 300 assisted damage now reaches an Ace at 1380 damage on a Tier V, 2770 on
a Tier VIII and 3950 on a Tier X, against captured three-mark averages of 1347,
2659 and 3948. The old flat policy needed 1675, 2765 and 2060 for the same
badge, so the whole tree now sits within a few percent of the retail bar
instead of only the middle of it. That agreement is a consistency check on the
two anchors, not evidence that the retail reward formula or curve was recovered.
Only Windows play can say how the resulting pace feels.

## Stock map-selection lifecycle

Before the local Account creates the lobby, a chain-safe adapter intercepts the
exact `LobbyHeader.fightClick(self, mapID, actionName)` boundary. Exact `#1513`
Flash stores that Python callback when `LobbyHeaderMeta` first binds its script;
patching the class after `HANGAR_READY` can repaint the button but leaves Flash
calling the old bound function. The first click now joins the LAN waiting room
rather than calling the stock prebattle dispatcher. While LAN mode owns the
button it never falls through to retail matchmaking: that unsupported path
opens `Waiting('prebattle/join')` and cannot receive its server completion. The
server elects the first connected 0.9.22 player as room host and includes that
id in `welcome`, `roster` and `battle_start`; only the host opens
`TRAINING_SETTINGS_WINDOW_PY` through the exact
`ViewLoadParams(alias, alias)` contract. A scoped wrapper replaces only that
window instance's arena cache with server-offered standard maps, puts the
editable `LAN SERVER: host:port` endpoint in the native description field and
sends the chosen geometry. Guests remain in the hangar and wait for the
server-owned start. A guest request is rejected before map validation or map
mutation. Waiting-room host departure elects the lowest connected id and the
new host then receives the picker. Unmarked stock training windows continue
down their original methods.

There is one explicit pre-welcome settings path. The first **Battle!** click
starts the connection without opening a window. A failed connection opens the
same native form automatically while retry continues; another click while
connecting can also open it. Its provisional map choice does not confer host
authority: after `welcome`, a guest selection is discarded and only the
elected host may request the start. Manually closing a host picker leaves it
closed until that host clicks **Battle!** again, avoiding asynchronous cursor
recapture while Scaleform is retiring the view.

Before creating the first Account, bootstrap waits until the exact app loader
has entered `GUI_GLOBAL_SPACE_ID.LOGIN` for two consecutive engine ticks.
`personality.init()` loads mods before `personality.start()` starts the native
Start/IntroVideo-to-Login state machine; creating an Account in that interval
lets `LoginState.init()` destroy it with `clearEntitiesAndSpaces()`. The same
clear invalidates an in-flight hangar CompoundAssembler, which explains the
observed `R11_MS-1` resource-dictionary KeyError despite complete vehicle
resources. No vehicle-specific exception or resource replacement is needed.

The Battle adapter is installed immediately before Account promotion, while
the client is still in stable Login space, so the first Scaleform binding sees
the LAN callback. The wrapper then waits for the exact public
`LOBBY_VIEW_LOADED` event, Lobby GUI
space, initialized hangar space and (when present) a completed hangar vehicle
model before declaring the lobby ready. Merely finding an initialized
Scaleform application is insufficient because that object already exists in
the login/EULA space. The hangar timeout starts only after the lobby event, so
first-run EULA interaction is not treated as a startup failure. Raw class
members are preserved so Python 2 unbound-method identity is restored
correctly. A chain-safe `onWindowClose` adapter releases picker ownership when
the user presses Cancel, and programmatic close is idempotent even if Scaleform
has already retired the weak view. The stock window remains
responsible for mouse and cursor behavior; no transparent hotkey overlay or
F12/`0` handler is installed.

A first-chance Windows dump identified a stricter boundary in the picker
action. `updateTrainingRoom` was synchronously closing its own Scaleform view
and then returning `True`. The native dispatcher still attempted to convert
that non-`None` result through the view whose display-object pointer had just
been cleared, producing a `NULL + 0x0c` access violation before battle setup
began. The accepted action is now void, matching the stock/public observer
shape, and the owner closes the picker with `BigWorld.callback(0.0, ...)` only
after the current Scaleform event returns. If `battle_start` arrives first,
the network poll cancels that callback, closes the picker once, and only then
crosses the Account-to-Avatar boundary. There is no synchronous-close fallback.

## Self-drawn LAN waiting room

The LAN room is now presented with the port's own native components. The stock
map window described above remains the fallback for a client that cannot build
them. The room carries the waiting-room presentation design reviewed in the
retired predecessor source history: the live room status, a map choice limited
to the server map pool, one start button for the host and one close control.
It also presents the players who wait for
the host, which the stock window cannot do. The desktop launcher owns the
server address before the client starts, so the room never edits an endpoint.

The map choice itself is made in the stock window, because this native surface
cannot draw the client's map images. The room offers `RANDOM MAP`, which
selects the server's own random option, and `MAP`, which hands the browse to
that window. The battle time the window publishes travels with the next start
request and becomes the round length the server counts down.

Every native call is proved in exact build #1513:

| Interface | Exact evidence |
| --- | --- |
| `GUI.Simple(texture)`, `GUI.Window(texture)`, `GUI.Text(value)` and the component properties used here | `scripts/client/PostProcessing/ChainView.pyc`, `scripts/client/bwobsolete_tests/GUITest.pyc`, `scripts/client/bwobsolete_helpers/PyGUI/Utils.pyc` |
| Texture `system/maps/col_white.dds` on every drawn rectangle | `misc.pkg` member; see the two rendering facts below |
| Font `default_small.font` | `system/fonts/default_small.font` package member |
| `GUI.addRoot`, `GUI.delRoot`, `GUI.reSort` and an overlay at `position.z = 0.1` with `focus` and `moveFocus` | `scripts/client/new_year/fade_window.pyc` |
| `handleMouseClickEvent`, `handleMouseEnterEvent`, `handleMouseLeaveEvent`, `handleMouseButtonEvent` | `scripts/client/PostProcessing/ChainView.pyc` |
| The lobby already attaches `GUI.mcursor` through `BigWorld.setCursor` | `scripts/client/gui/Scaleform/managers/Cursor.pyc` `attachCursor` |

Two rendering facts govern how this room may look. Neither is derivable from
the client scripts; both were established on the real #1513 client and both
contradict what the source reads suggested:

1. An **untextured** `GUI.Simple` or `GUI.Window` draws nothing. `GUI.Window('')`
   does appear in `ChainView.pyc`, so an empty texture is a legal state, but it
   is not a visible one. A build that drew the panel, the buttons and the
   pointer as untextured flat colour rendered only its `GUI.Text`; the buttons
   still worked because hit testing does not depend on drawing.
2. Vertex `colour` is **never applied** to a textured component. A row of test
   quads varying `materialFX` (`SOLID`, `BLEND`, `ADD`), `colour` (white, dark
   blue, green) and texture name (`.dds`, `.bmp`) all drew the same white.

So every visible rectangle carries `col_white.dds` and is white, and all
readable contrast comes from `GUI.Text`, whose `colour` **is** honoured: the
room uses dark labels on the white buttons and light labels over the hangar.
Hover feedback recolours the label rather than the button. The panel itself
stays untextured and therefore invisible, which keeps the hangar visible behind
the floating text.

A child component's `position` in `CLIP` mode is relative to its **parent**
rect, not the screen. A pointer parented to the 680 px panel therefore tracked
at exactly half the mouse displacement in a 1360 px window. The drawn arrow is
a set of `GUI.addRoot` components at absolute clip coordinates, sized in
`PIXEL`, so it follows the cursor one-to-one at any resolution.

`shadow` and `dropShadow` appear in no #1513 client script, so the room does not
set them. `wg_inputKeyMode` is proved only for the Scaleform overlay component,
so the room sets it optionally and logs a skip.

Static inspection cannot prove that a native component receives mouse events
while the Scaleform lobby is displayed. The room logs the surface it built, and
a client that raises during construction keeps the stock map window.

### Handing the screen to the stock map window

The lobby movie draws at z 0.5 and this room at z 0.1, so the room covers every
Scaleform view inside that movie, and it owns the native cursor while it is
open. The room therefore never opens the map window itself: it asks its owner,
which closes the room first - releasing its roots and restoring exactly the
cursor state the lobby had - and only then calls `loadView`. The window's own
close hook runs before the Scaleform view finishes tearing itself down, so the
room is reopened from a `BigWorld.callback(0.0, ...)` after that, fenced by the
client generation and the waiting state. Cancelling that reopen is part of
every teardown: a battle start, a leave and a stop each retire the window and
drop the pending return to the room.

The window is the exact `TrainingSettingsWindow` already described above, with
`isCreateRequest` still true, so its stock `getInfo` never asks for a prebattle
entity this client does not have. The adapter then reports `canChangeComment`,
`canMakeOpenedClosed`, `privacy` and `create` as false, and opens the view on
the room's current arena and battle time. Whether that stock view hides or only
disables the three fixed controls is a property of `gui.pkg`, not of any client
script, and remains unproved until it is seen on the exact Windows client.

The packaged picker replaces only the exact #1513 `trainingWindow.swf` resource.
Its `maxPlayers` value is `DefineEditText` id 10 at sprite 16 depth 12, while
the adjacent `#menu:training/create/maxPlayers` label is the unnamed id 14 at
depth 16. The build keeps both objects and their layout but changes their text
color alpha from 255 to zero. Exact `lobby.swf` bytecode only assigns
`maxPlayers.text` when the map changes; it does not replace the text format or
alpha, so repeated map selection cannot restore either string.

`updateTrainingRoom` is the single Scaleform-to-Python call of that view
(`TrainingWindowMeta`). In this mode it records the map and the battle time and
returns to the room instead of starting the battle. The battle time arrives in
whole minutes inside the exact `getTrainingBattleRoundLimits` range: 300..1800
seconds for a plain account and 60..14400 seconds for one carrying
`ACCOUNT_ATTR.DAILY_BONUS_1`. The LAN server accepts that same range for one
round, denies anything else as `invalid_round_length`, and keeps 900 seconds
for a start request that carries no round length.

## Battle and entity lifecycle

The client delegates space, mapping, Avatar construction, camera setup and
teardown to the exact `OfflineMapCreator`. It temporarily selects the normal
battle branch while `PlayerAvatar.onBecomePlayer` runs, but preserves the one
native `AvatarFilter` established before world entry. A strict local mailbox
implements only the exact early Account/Avatar/Vehicle server calls needed by
this client.

The Lobby-to-Avatar transition also follows the exact `#1513` native ownership
order. It requires a fully initialized HangarSpace, calls
`PlayerAccount.onBecomeNonPlayer()` so chat, all Account helpers, current and
preview vehicles, HangarSpace, camera, input handlers, callbacks and geometry
are retired by their native owners, verifies both HangarSpace readiness flags
are false, and only then calls `BigWorld.clearEntitiesAndSpaces()`. The reverse
Avatar-to-Account transition runs `PlayerAvatar.onBecomeNonPlayer()` before
`OfflineMapCreator.destroy()` for the same reason. Calling the bulk clear first
leaves global managers holding an object whose instance dictionary has already
been erased. Every cleanup boundary remains best-effort if an earlier one
fails; if neither a clean Avatar teardown nor a replacement Account can be
proved, the fake WoT connection is retired instead of leaving a LOGGED_ON
client without a valid player. During synchronous map creation,
`game.abort()` is scoped to a recoverable Python failure so a rejected arena
cannot silently schedule process shutdown; the original function is restored
without overwriting a newer third-party wrapper.

`AvatarObserver.remoteCamera` is not a Python helper object in this build. Its
exact `REMOTE_CAMERA_DATA` alias is a fixed dictionary with `time` (`FLOAT64`),
`shotPoint` (`VECTOR3`), and `zoom` (`UINT8`); the producer now supplies that
mapping with a zero `Math.Vector3`. The inspector pins the hashes of
`alias.xml`, `Avatar.def`, and `AvatarObserver.def`, while the property test
rejects the previously accepted object/`None` shape.

`PlayerAvatar.leaveArena()` calls its base mailbox before the rest of its
native cleanup. The local bridge therefore schedules runtime teardown for the
next engine tick instead of destroying the Avatar reentrantly. LANSession then
retires that participant from only the active server round, restores the local
Account and keeps the waiting-room socket. The server transfers bot authority
to another participating client, or records a draw when no simulator remains;
the departed client cannot consume a duplicate start for the same round and is
re-enabled only by the next waiting roster. Local failure events are accepted
only for the synchronously starting or currently active round; duplicates from
the departed round and delayed failures from an older round cannot retire a
newer Avatar or send a second leave request. Explicit VOIP queries used by
vehicle markers are present and conservatively disabled. The postmortem switch
bridge reproduces the Python-visible outcome of the retail cell attachment
locally: it validates a living friendly target, updates
`ConsistentMatrices.attachedVehicleMatrix`, exposes only that selected
synthetic entity to native lookup and invokes the stock viewpoint callback. It
is deliberately limited to an active postmortem control after the delay;
enemy, dead, absent and not-ready vehicles fail closed.

Exact `#1513` destroys the battle GUI before its late
`BigWorld.target.clear()` in `PlayerAvatar.onBecomeNonPlayer()`. That clear
synchronously enters `PlayerAvatar.targetBlur()`, which removes the target
edge and unconditionally reads `TriggersManager.g_manager`. A hidden native
target may already be absent from the callable `PyTarget` result while its
pending blur still retains the entity. The shared presentation-quiesce boundary
therefore clears native target focus once per battle before postmortem, local
pose, outline or remote-entity owners are retired. ABI and lifecycle audits pin
the target-blur signature and this stock teardown order; only Windows `#1513`
acceptance can prove the native result-screen behavior.

Local Vehicle creation is gated by the complete pinned `Vehicle.def` SHA-256
`e585c59235ebb2cfbb7857645878ed095360a8efe5df666c055e59a74e6a55c5`,
uses all of its client properties, and publishes the exact
18-item compressed `VEHICLE_ADDED` tuple, native descriptors and native local
entity creation. Exact bytecode shows that `Vehicle.prerequisites()` builds appearance
resources asynchronously: the id returned from client-only `createEntity` can
exist before `BigWorld.entity(id)` is available. The bridge therefore separates
metadata from readiness. Immediately after Avatar creation it creates the local
Vehicle, publishes `VEHICLE_ADDED`, selects `playerVehicleID` while the entity
is not yet in-world, and invokes the native
`ArenaLoadController.invalidateArenaInfo()`. This establishes
`Lobby(4) -> BattleLoading(5)` before a completed space can request
`Battle(6)`. A scoped AppLoader guard makes both callback orders idempotent: a
premature battle-page request first establishes loading, while a late loading
request cannot regress an active battle. The Avatar name/team are seeded from
the same server roster, so `ArenaDataProvider` can resolve the local entry by id
or name. The compatibility wrapper does not repeat the player-id notifier from
inside `PlayerAvatar.vehicle_onEnterWorld`: in exact `#1513`, doing so can mark
`VEHICLE_ENTERED` and start visuals before the native handler initializes its
own-vehicle matrices. Stock `vehicle_onEnterWorld` and its `setClientReady`
mailbox therefore run in their original order; only a later BigWorld callback
accepts the entity after registry presence, `inWorld`, `isStarted`, and a
descriptor are all true. `onVehicleChanged`, client attributes,
`AVATAR_READY`, and `PERIOD` then publish exactly once.

The final `PERIOD` publication is itself a synchronous mailbox boundary in
exact `#1513`: `PlayerAvatar.__onArenaPeriodChange()` calls
`__setIsOnArena(True)`, which immediately calls `moveVehicle(..., False)` and
then `Avatar.base.vehicle_moveWith(flags)` before `updateArena()` returns. The
bridge opens `_client_ready` only after every materialization gate and the
preceding ready publications have passed, but before entering that period
callback. If period publication raises, the input gate is closed again and the
first failure remains latched. The lifecycle audit pins all three stock methods
and their synchronous call order.

Two full Windows dumps isolated the complete client-created Vehicle filter
boundary. The first access violation was in `WGVehicleFilter.syncGunAngles`
inside `Vehicle.__startWGPhysics`; the second run passed that address and
failed in `WGVehicleFilter.syncStabilisedYPR` inside
`PlayerAvatar.__onSetOwnVehicleAuxPhysicsData`. Both native methods reach the
same absent retail server-connection/filter chain. A complete exact-`#1513`
bytecode scan inventories every Python reference to those two methods and finds
four call sites: `Vehicle.__startWGPhysics`, `Vehicle.set_gunAnglesPacked`,
`CompoundAppearance.__onModelsRefresh`, and the Avatar auxiliary-physics
handler. The build audit rejects a missing or additional call site instead of
silently widening this compatibility seam. Reviewed public 0.9.22 observer
layers omit the initial and auxiliary calls; the packed-angle path is specific
to this LAN snapshot implementation, while damaged-model refresh is a stock
late path that must also be safe. During each exact handler only, the
compatibility layer presents a transparent filter proxy whose unsafe method is
a no-op. Physics creation, descriptor initialization, arena bounds, ownership,
`setVehiclePhysics`, visibility, speed providers, packed property values, model
refresh, auxiliary track/RPM updates and filter identity outside the scoped
stacks remain stock. Every scope is removed in `finally`, including when the
original handler raises; normal online execution delegates untouched.

Remote presentations have a separate readiness gate. Their newest health and
pose are coalesced while the #1513 compound assembler loads. A removal drops
the synthetic identity immediately; its late resource callback observes the
missing identity and cannot create an untracked visual. Map loading and local
Vehicle readiness have independent timeouts, and callback handles carry
generation tokens so an uncancellable callback from an earlier attempt cannot
clear a newer round's handle. Two false cross-version assumptions were removed
during review:

- build `#1513` calls `Vehicle.cell.trackRelativePointWithGun(point)`; the
  bridge now exposes that exact mailbox;
- `ARENA_UPDATE` has no `VEHICLE_REMOVED` value and `ClientArena` has no
  corresponding handler. Individual removal destroys the entity, while kill
  state uses the native `VEHICLE_KILLED` update and full cleanup uses the
  arena teardown.

Local input follows the exact stock path: `PlayerAvatar.moveVehicle` calls
`WGVehicleFilter.notifyInputKeysDown` before the explicit Avatar mailbox
relays the same flags. The mailbox must not notify the filter a second time or
bypass the stock movement guards. The client-created Vehicle has no retail
game-server transform stream, so its installed `WGVehiclePhysics` cannot be
the authoritative pose source. The longitudinal, traverse, terrain and
collision integrator derived from the retired predecessor owns the player pose
and publishes it through the exact #1513 `Vehicle.model.matrix`,
`ConsistentMatrices.__setTarget`,
`PlayerAvatar.getOwnVehicleSpeeds` and `PlayerAvatar.updateOwnVehiclePosition`
boundaries. The exact consumer audit proves that both `_SpeedStateHandler` and
stock shot-dispersion calculation read `getOwnVehicleSpeeds`; overriding only
`Vehicle.getSpeed` leaves the speedometer and movement bloom at zero. This is one pose owner,
not a second integrator layered over native server motion. The adapter now
leaves `PlayerAvatar.getOwnVehicleShotDispersionAngle` untouched: #1513 owns
the visible movement/traverse/turret/shot bloom, with all three motion
coefficients scaled to 25% so a fast light tank remains usable offline. The
trusted local shot samples the same read-only
`VehicleGunRotator.dispersionAngle` before firing, so the smaller HUD circle is
also the actual shot cone. The copied matrix is installed before the native
input handler starts and linked into both the attached and own
`ConsistentMatrices` sources; rebinding only
`_PlayerAvatar__ownVehicleStabMProv` leaves camera-direction and minimap
consumers at the spawn translation. During arcade/sniper changes the adapter
supplies the copied source before the new control's `enable()` and
`focusOnPos()` calculations run. The post-transition listener only verifies
that identity and raises on a stale provider. The exact fixed-turret gun path
receives the same pose through a caller-scoped filter proxy, without replacing
the native `WGVehicleFilter` object.
Remote humans and
bots are different:
retail `WGVehicleFilter` expects game-server pose samples after its input state,
and the offline connection has no such stream. The adapter therefore restores
the carrier boundary derived from the retired predecessor: a Python gameplay
vehicle owns authoritative pose/health/collision and a separate
`OfflineEntity` owns the rendered model.
The only version-specific substitution is #1513's verified
`prepareCompoundAssembler` resource path. This restores the map-base formation
and copied bot integrator without feeding a second physics owner.
`BigWorld.Entity.teleport` remains forbidden; #1513 rejects it for an in-world
client Vehicle as `Operation is not allowed`.

### Hull autorotation and the sniper hull lock

Every part of retail's hull lock except the cell itself is stock #1513 code the
port already runs. `AvatarInputHandler.start` seeds `__isAutorotation` from the
arcade control mode, which prefers nothing, so a round starts autorotating.
`onControlModeChanged` then asks the new control mode for
`getPreferredAutorotationMode()`; a mode that returns a boolean saves the
previous setting, forces its own, and publishes it through
`PlayerAvatar.enableOwnVehicleAutorotation`, which both invalidates
`VEHICLE_VIEW_STATE.AUTO_ROTATION` for the lower-left damage-panel indicator
and sends `VEHICLE_SETTING.AUTOROTATION_ENABLED` down the vehicle mailbox that
this port answers. Leaving that mode restores the saved setting.

`SniperControlMode.getPreferredAutorotationMode` returns
`isYawHullAimingAvailable or (chassis.rotationIsAroundCenter and gun
.turretYawLimits is None)`. Running that exact code object against a stub
`BigWorld` gives `False` for a limited-traverse gun on either chassis, `True`
once the vehicle has yaw hull aiming, `True` for a fully rotating turret on a
centre-pivot chassis, `False` for one on a track-pivot chassis, and `None`
when the player vehicle is not yet in `BigWorld.entities`. Entering sniper on
a limited-traverse vehicle therefore forces autorotation off, and
`enableSwitchAutorotationMode` — `preferred is not False` — makes both the
`CMD_CM_VEHICLE_SWITCH_AUTOROTATION` key and `PlayerAvatar.moveVehicle`'s
re-enable no-ops for every vehicle the mode prefers `False` for, which is both
the limited-traverse case and a fully rotating turret on a track-pivot
chassis. Only the first of those has an arc to notice it. Outside sniper the
key toggles the lock and any key-down movement command without
`_MOVEMENT_FLAGS.BLOCK_TRACKS` turns it back on.
`SiegeModeControl.handleKeyEvent` consumes that same key first on a siege
vehicle. The whole package writes `__isAutorotation` in five places, all in
`AvatarInputHandler`, so nothing else can release the lock while sniper is
active. The ABI audit pins the signatures, the code names and the control flow
of all five methods.

Modern retail behaves differently, and the difference is a version boundary,
not a defect here. Wargaming added both the in-battle `X` toggle for sniper
hull lock and the game setting for its default state in Update 1.12.1 of April
2021, describing the behaviour it replaced as "when you enter Sniper mode, the
hull is automatically locked and you cannot aim outside of the aiming angles",
which is exactly what this January 2018 build does. Reproducing the 1.12.1
convenience would be a deliberate product deviation from #1513, not a parity
fix.

Wargaming's own newcomer guide states the mode rule and no other condition:
a turretless vehicle's gun "can only move horizontally up to a limit, after
which the hull has to be turned to move it further", SPGs auto-turn the hull in
every aiming mode, and tank destroyers do not auto-turn it in Sniper mode. It
is silent on the throttle, so it neither supports nor refutes a drive-input
condition.

Only the cell behaviour is ours. The copied local physics reads the stock
`getAutorotation()` and, when the unclamped mouse target leaves the installed
`gun.turretYawLimits`, feeds one binary rotation direction into the single pose
integrator; the descriptor, native gun rotator and copied traverse physics keep
owning the arc, gun speed and dispersion. A live A/D command,
`CMD_BLOCK_TRACKS` and any live throttle — including the native R/F cruise
presets — all suppress it, so the mouse turns the hull only while the player
issues no movement command at all.

The pinned executable's own flags are what place the composition there.
`WGGunRotatorImpl` computes the direction in `0x00f5ad40` from elapsed time,
the desired yaw, the current turret yaw (`+0xcc`), the installed yaw limits
(`+0x28`/`+0x2c`, valid per `+0x30`) and the turret and vehicle rotation speeds
(`+0x60`/`+0x68`), clears `autorotationFlags` (`+0xd8`) whenever the clamped
rotation reaches the desired yaw, and otherwise publishes `5` or `9` —
`_MOVEMENT_FLAGS.FORWARD` beside one rotation bit, through
`lea eax, [eax*4 + 5]`, and never a bare rotation bit. Those flags are shaped
like a whole movement command rather than a rotation contribution: ORing `5`
into a player's `BACKWARD` yields `FORWARD | BACKWARD`, which the stock
`PlayerAvatar.moveVehicle` decode resolves as forward. That reading is
consistent with a cell that applies them while the player issues none, but it
does not exclude a cell that masks the rotation bits out of them under a live
drive command, and the `FORWARD` bit alone therefore proves neither rule. What
it does rule out is the inference this section previously drew: that the
direction routine reading no drive input means a driving hull follows the
mouse. It only says where the composition lives.

How the retail cell merges those flags is server Python that no client build
ships, so the composition remains an inference. Windows play is the evidence
that selected this one, and it is the rule this port shipped before the
throttle-independent reading replaced it: a limited-traverse hull that kept
following the mouse under throttle was reported as wrong, because it steered
the vehicle off the driver's heading whenever the camera moved. Two gaps stay
open against a retail cell. The port applies only the rotation half of the
command, never its `FORWARD` bit, so a parked retail hull may creep forward
while it aligns where this port pivots, and native track animation sees that
same bare rotation. A coasting hull under no drive command also autorotates
here, because this port gates on input intent rather than measured speed.
Neither difference has been measured on Windows.

LAN pose samples retain the fractional remainder of the nominal 30 Hz
publication interval. Clearing the entire accumulator quantised a 40 FPS
render loop to 20 Hz and 45/50/75 FPS to 22.5/25/25 Hz. At most one current
pose is sent per rendered frame, so recovery from a slow frame never bursts
stale samples.

The player-visible spotting path derives its 50-metre proximity, static LOS
and allied observer relay from the retired predecessor. Its
deterministic no-skill memory uses the historical 5--10 second rule's
guaranteed ten-second
disappearance bound. Enemy
compound models and their stock marker/minimap visuals cross one visibility
boundary, so an unspotted vehicle cannot remain visible in only one UI layer.

The exact #1513 `gui/shared/items_parameters/params.pyc` consumer
`VehicleParams.__getInvisibilityValues` (source lines 599--610) calls
`items.utils.getClientInvisibility` and then multiplies both returned values
by `gun.invisibilityFactorAtShot`. `getClientInvisibility` already includes
`computeBaseInvisibility`'s paint bonus and the resolved camouflage-net aspect.
The port keeps that complete-value shot factor and effective-parameters schema
v1. A published formula that exempts paint or the net is not substituted for
this directly observed client consumer. This proves the client parameter
composition, not the unavailable cell-app detection implementation.

The worker and visible client use the same existing worker LOS endpoints and
end tolerance. Both carry the exact-identity broken-skin filter, so an accepted
broken fence skin can yield while an unrelated wall or surviving replacement
surface still blocks. The prepared filter is reused for at most 0.25 seconds;
round teardown clears it. Target stationary clocks are sampled each visibility
frame even when an observer-target pair is deferred by the native-ray budget.

Cover within 15 metres of the observer is transparent to that observer,
following [WG's spotting guidance](https://wargaming.net/support/en/products/wot/article/10222/?redirect_lang=en).
The guidance is current and does not establish an exact #1513 server contract.
For static foliage, the distance and its early-rejection radius use the actual
baked horizontal parallelogram: projected axes can be non-orthogonal, and the
source box radius need not enclose that footprint. Fallen-tree proximity still
uses a conservative horizontal-radius approximation. Vegetation coefficients
remain the existing 0.15 per volume, 0.60 combined limit, 0.95 total concealment
limit and complete removal of nearby foliage after firing. These are retained
port settings, not claimed retail constants. [The official 7.5 update notes](https://worldoftanks.com/en/news/general-news/75-update-note/)
confirm that bush density matters; they do not justify assigning every volume
the same maximum coefficient. [WG's later Berlin map-development article](https://worldoftanks.eu/en/news/general-news/berlin-map-development/)
distinguishes dense vegetation at 50 percent from sparse vegetation at 25
percent; it is not evidence that every #1513 asset should receive 50 percent.
The exact tree cache also reads a per-resource `density` with values from 0
to 0.50, separately from falling-tree mass and other physics parameters.
Its use as the final spotting addend has not been established by the reviewed
Python consumers, so it is not substituted for that addend here.
Foliage catalogs remain schema v4. Single-ray
coverage, per-asset camouflage, native filtering and actual Windows spotting
behavior remain outside the local contract evidence.

That single boundary was not sufficient. Windows playtesting reported a green
penetration indicator, ground dust and a visible silhouette for an unspotted
enemy, and two further stock surfaces explain it. Exact #1513 bytecode confirms
that `ProjectileMover.getCollidableEntities` filters `arena.vehicles` only by
`BigWorld.entity` presence, `isStarted` and `segmentMayHitEntity`. It also
confirms that the trajectory and SPG hit-marker modules retain directly
imported copies of that query, while their copies still resolve the canonical
segment prefilter at call time. Retail relies on the server AOI to remove an
unspotted enemy from the facade; a client-created LAN remote never leaves it,
so the port gates both the canonical query and prefilter for an undrawn remote.
This is a visible-client presentation rule only: hidden-worker projectile
collision enumerates the runtime records and calls each target directly, so a
geometric blind hit still resolves and damages the target.

Exact #1513 bytecode also confirms that `Vehicle.show(False)` selects
`ShadowPassBit`, rather than fully hiding the compound. The initial enemy gate
therefore follows the stock `startVisual` call with
`CompoundAppearance.changeVisibility(False)`; that method writes
`compoundModel.visible`, `showStickers` and the crashed-track controller.
`ProjectileMover.add` independently sets `visible` and `visibleAttachments` on
its projectile model, while the fire extra attaches through
`appearance.boundEffects`. The port mirrors the attachment flag when the
native compound exposes it as writable, stops the fire extra on the hide edge,
settles native belt speed immediately, and stops feeding later belt/engine
presentation while hidden. Static package inspection does not prove that
`PyCompoundModel` inherits the plain model's `visibleAttachments` property, so
that one flag still requires exact Windows runtime acceptance; the runtime logs
once when the attachment gate is absent or read-only.

Windows playtesting in an SPG aiming camera then reported a ground shadow and
exhaust under an unspotted enemy, and exact #1513 bytecode names both owners.
`CompoundAppearance.__onPeriodicTimer` runs every `_PERIODIC_TIME` (0.25 s) for
a living vehicle and calls `__updateEffectsLOD`, which enables the
`CustomEffectManager` dust selector within `_LOD_DISTANCE_TRAIL_PARTICLES`
(100 m) and the exhaust selector within `_LOD_DISTANCE_EXHAUST` (200 m) of
`BigWorld.camera()`. Neither test reads a draw flag, and the distance is
measured from the camera rather than the player, so a strategic or arty camera
parked over its aim point enables both effects for every hidden enemy beneath
it. `CustomEffectManager.deactivate` is not a usable hide because it also
clears the manager's vehicle; its selector loop is, and
`MainSelectorBase.update` returns immediately once a selector is stopped. The
port therefore stops both selectors on the hide edge and wraps
`__updateEffectsLOD` in the existing compat install/uninstall discipline so the
periodic timer cannot restart them for an undrawn LAN remote. Only two selector
classes override `settingsFlags`, `MainCustomSelector` for `SETTING_DUST` and
`ExhaustMainSelector` for `SETTING_EXHAUST`, so stopping every selector is the
complete gate.

The second owner is the ground occlusion geometry. `CompoundAppearance.activate`
attaches its `VehicleDecal` to the compound root, hull and turret nodes, and
`__setupModels` attaches a `BigWorld.Splodge` built from `chassis.AODecals[0]`
to the hull node whenever `MAX_DISTANCE` (500) is positive. Both are node
attachments carrying `maps/spots/TankOcclusion/TankOcclusionMap.dds`, so they
are exactly what the unproven `visibleAttachments` flag would have covered.
`VehicleDecal.attach`/`detach` are the exact stock pair and both are idempotent
through the decal's own `__attached` flag; `__attach` resolves the hull node as
`compoundModel.node(TankPartNames.HULL)`, which is the same node
`__attachSplodge` used, so the runtime reads it from the decal before detaching
and re-attaches the splodge to it on the reveal edge. `VehicleDecal.__reattach`
restores every decal when `onSettingsChanged` sees a new `SHADOWS_QUALITY`,
which is outside any spotting edge, so the wrapped `__updateEffectsLOD` re-
asserts the decal gate on the same bounded cadence; both stock calls are
idempotent, so the steady-state cost is a flag read. Which of these layers
draws the artefact a tester photographs is still an exact-Windows question; all
of them are now closed together.

The muzzle effect is the same class of leak, and the entity definitions say
why. `scripts/entity_defs/Vehicle.def` declares `showShooting` under
`ClientMethods`, so it is a cell-to-client RPC on the Vehicle entity, and that
entity carries `IsManualAoI` together with the `receiveVisibilityUpdate`,
`onDetectedByEnemy` and `onConcealedFromEnemy` cell methods that drive its
membership. A retail client that has not spotted an enemy is not in that AoI
and never receives the call. `Vehicle.showShooting` itself guards only on
`isStarted` and the siege state - the `isPlayerVehicle` branches around it are
the local waiting-for-shot handshake - and the `shoot` extra it starts is
`ShowShooting`, whose `_start` plays `gunDescr.effects` through
`EffectsListPlayer` bound to the vehicle's own compound model: the muzzle
flash, its smoke and the gun sound. This runtime receives every LAN shot
instead, so the runtime skips that presentation for a remote whose draw pass is
closed, which reproduces the retail delivery rule.

The tracer is a different entity and must not follow it. `Avatar.def` declares
`showTracer` and `stopTracer` under its own `ClientMethods`, and the player's
Avatar is always inside its own AoI, so retail still draws the tracer of a shot
fired by a vehicle the client cannot see. The runtime's projectile keeps its own
owner, so a blind shot still draws its tracer, still resolves and still damages;
this also matches the impact-effect gate the runtime already applies to a
terminal event on an unspotted target.

The entity AOI that owns the world model follows the observed vehicle, not the
player's own hull. The local integrator stops the moment the player dies, so
`_local_position` freezes at the wreck; centring the 565 m AOI there hid the
ally the postmortem camera had just switched to, and every vehicle around it,
whenever the wreck was far away. The runtime resolves the AOI origin from the
currently spectated entity instead and re-evaluates spotting on the next frame
after a viewpoint switch.

Authority Bot snapshots also retain the retired predecessor's no-rewind rule:
the client that integrates a Bot never reapplies its older server echo pose,
while other clients continue to interpolate those canonical snapshots.

Reload presentation follows #1513's event contract rather than its simulation
tick. The runtime sends `updateVehicleGunReloadTime` once when a reload starts
and once when it completes; the stock HUD derives the continuous remaining
time from `BigWorld.timeExact()`. Re-sending a decreasing value every 100 ms
restarted the client interpolation on each tick and produced a stepped
countdown.

The runtime publishes the exact `PREBATTLE` period tuple before enabling the
round and changes to `BATTLE` only after the countdown. `battle_live` is queued
as the tick-zero wire barrier and the tick thread publishes it before advancing
or emitting a snapshot. The client rejects an older timing tick, records the
receive time in the network thread, and projects the deadline on a monotonic
clock with half the measured RTT; main-thread stalls and wall-clock corrections
therefore cannot rewind the period. The authority's first
canonical bot manifest creates local bots without a server round trip, while
all bot `createEntity` calls are staggered during that countdown. Pose-less
`battle_start.bots` reservations are never inserted into `SnapshotSync`; doing
so allowed an empty map-loading snapshot to tombstone the entire lineup before
the authority manifest arrived.

## Aiming, shooting, health and death

The exact relative-aim call treats the point as relative coordinates. Stopping
gun tracking reconstructs world aim from the current hull yaw. A local shot
freezes the public `gunRotator.getCurShotPosition()` ray in its fire intent;
the hidden worker performs map/vehicle collision and armour checks and reports
the proposed result to the server. The echoed shot event calls
`Vehicle.showShooting()` with the
descriptor's positive `gun.burst[0]` and the authoritative flag. Exact #1513
then cancels the local Avatar's shot-wait callback; zero is not a single-shot
sentinel and leaves the native firing extra unbounded. Remote events use the
same finite presentation without claiming prediction.

Canonical shell visuals use the stock #1513 `ProjectileMover` after the worker's
launch is admitted. `PlayerAvatar.__startWaitingForShot` still owns the stock
120--200 ms predicted-muzzle timeout; a tracer starts only from the canonical
launch or an active snapshot, with the admitted muzzle/velocity and the current
on-screen `HP_gunFire` as stock's separate, 20 m-guarded visual start. A late
first snapshot seeds the checked trajectory pose. Once started, the stock
`PyBallisticsSimulator` motor owns cosmetic flight: progress snapshots neither
clamp nor rewrite it, and no Python Servo competes for its pose. The worker
continues to own every collision, damage, ricochet and terminal verdict.

The presenter binds the mover to the loaded space before `add`, reserves its
logical shot identity before native creation can re-enter, and deduplicates that
identity even if the native motor expires before the worker result. Canonical
rows disable stock `fireMissedTrigger`; their `__notifyProjectileHit` path is
scoped out so only the worker terminal emits the existing input/flock/missed
feedback once. Terminal events call stock `hide` or `explode`, while a ricochet
retires the old native id and starts a new one with stock `hold`. `hide` owns its
negative-id row and particle tail; capacity counts both active and tail rows
without detaching a live native motor. A late world terminal can use stock's
unknown-id explosion without recreating a tracer. Round reset and teardown
destroy the mover before forgetting its ids. A failed native teardown retains
that owner and stops further cosmetic admission. The ABI/lifecycle audits pin
the relevant calls and private-row consumers. Exact Windows acceptance must
still establish native rendering, collision appearance, tail lifetime, late
terminal correction and frame pacing; local tests only establish the adapter's
ownership and worker-authority boundaries.

A hit vehicle also receives retail's hull shot impulse. Exact #1513
`Vehicle.showDamageFromShot` builds the first decoded hit point's world-space
axis from `compoundModel.node(componentName)` and calls
`appearance.receiveShotImpulse(dir, shotEffects[effectsIndex]['targetImpulse'])`
only inside the decoded direct-hit branch, so an HE near miss presents
`armorSplashHit` with no hull reaction; the impulse is scaled by neither damage
nor calibre. `CompoundAppearance.receiveShotImpulse` skips a damaged model,
forwards to `swingingAnimator.receiveShotImpulse` without a `None` guard, and
also forwards to `CrashedTracksController.receiveShotImpulse`, which is
`return None` in this build. `model_assembler.createSwingingAnimator` calls
`setupShotSwinging(hull.swinging.sensitivityToImpulse)`, and
`vehicle_assembler._assembleSwinging` installs the animator as the HULL node's
provider. That assembly runs from `__assembleNonDamagedOnly` for every vehicle
that starts a non-damaged visual, alongside `createWheelsAnimator`,
`assembleSuspensionIfNeed`/`assembleLeveredSuspensionIfNeed` and
`assembleSuspensionController`, so it is not limited to the player's tank and
the port checks both suspension variants. The animator's provider role keeps it
live while `CompoundAppearance.__linkCompound` keeps the compound root on
the entity matrix; this port's pose-provider swap therefore leaves the animator
in the transform chain, and its `worldMatrix` rebind supplies the same input
retail passes. Disassembly of the exact executable shows the native animator
method accumulating `dir * impulse` into three floats of the animator object
itself, reading no filter, physics body, node or model, so the only live
requirement is a stock animator. Every vehicle definition in the pinned
package carries `sensitivityToImpulse`, and `vehicles/common/shot_effects.xml`
carries `targetImpulse`, so both inputs come from shipped client data rather
than a substituted constant. The port keeps the engine-ownership and
proven-rebind gates, rejects an absent animator instead of raising inside stock
code, normalises its contact direction, and presents no impulse for a splash,
killing or dead-target hit. Retail's companion `inputHandler.onVehicleShaken`
camera shake is not ported. Whether the resulting rocking magnitude matches
retail still needs exact Windows acceptance.

Non-penetrating HE and nearby splash now require a real structural collision
inside the shell's blast sphere. The previous victim-origin radius check and
whole-hull minimum-armour fallback could respectively miss a large vehicle's
near surface and invent damage when no plate was hit. Loaded component
`hitTester.bbox` values now provide at most thirteen directions per structural
component; the existing four-field native collision adapter establishes the
first structural plate on each ray. Selection maximizes the existing HE damage
law over reachable candidates, sharing one victim damage roll and using the
actual burst-to-plate distance and nominal armour. External screens remain in
the collision prefix; their gap to the structural plate now contributes to
blast distance. This change retains the existing structural armour absorption
policy and does not add an unverified screen absorption formula.

Blast candidates also require a clear static scenery segment through the
existing mask-128 query and broken-destructible filter. A surface burst starts
that visibility query on the incoming side so a wall cannot be bypassed by
starting inside it. Direct HE uses the established collision-query burst;
nearby victims use the projectile cursor and the same per-target presentation
offset as direct collision. Hull/ground split and detached-turret histories
retain the direct-collision path's explicitly recorded live-pose boundary.
Missing geometry never supplies armour or an interior critical cone, and a
failed nearby victim cannot discard another victim's effect. Penetrating HE
keeps full direct damage and does not add an external splash explosion.

These changes follow the historical [Wargaming HE damage explanation](https://worldoftanks.com/en/news/general-news/high-explosive-damage-explanation/),
which describes damage through reachable armour in an explosion sphere. The
finite component directions are a local implementation, not recovered retail
server sampling. Dynamic vehicle/wreck occlusion and exhaustive weak-spot
coverage are not established by this static-scene check. AP/APCR normalization,
HEAT gap accounting and the stock penetration preview remain unchanged.
Pure-data and adapter tests establish the stated local geometry and terminal
contracts; exact Chinese HD #1513 Windows gameplay and frame pacing still need
runtime acceptance.

The same animator needs that rebind on the player's own tank.
`CompoundAppearance.activate` is the only stock writer of
`swingingAnimator.placingCompensationMatrix` and `swingingAnimator.worldMatrix`
in the pinned package: it copies the compensation off the native vehicle filter
and links the animator to the compound root's matrix provider object that
exists at that moment. This port replaces that root with the copied pose after
the native lifecycle completes, so both stock links go stale on the player
vehicle exactly as they do on a native remote. The port repeats the same two
writes against the live provider, with an identity compensation because the
copied pose already carries authoritative terrain pitch and roll, restores the
stock pair when it detaches, and re-asserts the pair only when the animator
object itself changed. `__prepareSystemsForDamagedVehicle` clears
`swingingAnimator`, so a missing animator is a normal damaged-model state and
is recorded rather than raised. No stock Python code in the package writes
`accelSwingingDirection`, and this build's `changeEngineMode` no longer arms
acceleration swing; `stopSwinging` is the only remaining Python writer of
`accelSwingingPeriod`. The exact executable nevertheless exposes both fields
as writable floats. Its native animator reads root translation across updates,
derives acceleration, gates its sign with `accelSwingingDirection`, and runs
the shipped pitch/roll response while a positive `accelSwingingPeriod` counts
down. This reversible experiment restores only the retired stock input-edge
law: two seconds for a forward, reverse, or stop transition, one second for a
stationary steering transition, and directions `-1`, `1`, and `0` for forward,
reverse, and neutral respectively. Sparse `SWING_ARM` and `SWING_FRAME` lines
record the live period/direction plus copied-root and stock-HULL orientation
across the window. Static inspection proves the property and owner contracts;
only exact Windows acceptance can prove that the native HULL output is visible
and that its magnitude feels correct.

Critical-hit calculation follows the same proposal/commit boundary. The
hidden worker runs a device law derived from the retired predecessor against an
explicit detached snapshot of the target descriptor, pose, collision
components and critical state. That calculation cannot change the live target
or invoke native kill
and damage-panel callbacks. The proposal carries the target's exact base/ack
token and its pre-critical hull damage separately. If the target was repaired,
extinguished or otherwise revised before the report arrives, the server keeps
the ordinary hull damage and shot feedback but rejects the stale module state
and any obsolete ammo-rack damage amplification explicitly. A monotonic server
event is delivered before the snapshot containing its new HP/critical state;
the client presents stock shot results and battle events, then installs the
accepted revision exactly once.
Repair reports remain pending until the server acknowledges their proposal
revision, so a successful socket write or an older snapshot cannot rewind the
HUD state.

The internal-module model now retains indexed Console collision surfaces in
component-local metres. It is not the recovered #1513 PC-server model.
`internal_layout_console.py` supplies the source triangles; the exact PC
9.22 `collision_client` bounds and installed `models.undamaged` part select the
registered frame. The #1513 bytecode chain is `shared_readers.readModels` ->
`_readHull`/`_readTurret` -> `ModelStatesPaths.undamaged`; the direct model
consumer is `tankStructure.getPartModelsFromDesc`. Destroyed/shared model
paths cannot select an installed variant. No new native API is introduced.
Native gun and track contacts retain their existing ownership. Vehicle,
turret and gun transforms remain the current collision pose's transforms.

HKX decoding uses big-endian words with numerical low-to-high x/y/z fields,
section-local offset/scale, shared vertices, data fixups and indexed quad
triangulation. The old bounds-only decoder's bit order could reproduce an
AABB while moving individual vertices by over one metre. As independent
resource checks, 310 shared surfaces on IS-7, Type 59, T1 Cunningham, Maus,
FV215b (183) and M103 match across HKX/BigWorld formats after ignoring
zero-area triangles. This supports the reviewed Console format, not a claim
that other Havok platforms or all later vehicle revisions are identical.
[Smithbox HKX2](https://github.com/vawser/Smithbox/tree/main/src/Havok/HKX2)
is a format lead; the Console resources supply the validation evidence.

Mesh bounds accelerate queries but never replace occupied geometry. Exact
edge-connected pieces and their gaps survive baking, ray/starts-inside,
distance and HE-cone queries. Open/nonmanifold pieces provide surface contacts
only; no hole repair or invented solid is applied. Source meshes bypass
physical caps, template shapes, relocation and saved calibration overrides.
Invalid payloads and unmatched component variants are reported per target;
an incomplete crew does not replace the remaining decoded interior with an
archetype. A small per-piece BVH is built lazily with the cached layout.

`BattleRuntime._vehicle_trace` still limits solid-shell travel to ten calibres
from the first vehicle material. HE uses its separate finite interior cone.
For non-penetrating HE and nearby explosions, that cone starts at the proved
structural contact selected by the blast search, not at the outside explosion
position; visuals and other victims still use the original world burst. If no
structural surface is reachable, only native device contacts up to the shell's
stopping point survive. The historical official
[HE explanation](https://worldoftanks.com/en/news/general-news/high-explosive-damage-explanation/)
describes internal damage for penetrations and near misses, so both retain the
explosion path. It does not establish the precise module-damage attenuation
formula or whether its stated 45-degree cone uses a full or half angle. The
existing angle, depth, and device roll remain reconstruction boundaries; hull
HP loss is not evidence for a new proportional module-damage multiplier.
The critical loop scores each reached device once using `damage[1]`; this
change does not alter saving throws, ammunition bookkeeping or damage rolls.
The current device roll is uniform within +/-25%; available client contracts
do not establish that server-side distribution. The common ammo-bay material
specifies 0.27 for projectile and explosion hit chances. Deadeye adds three
percentage points for AP/APCR/HEAT. A successful hit reducing the rack to zero
destroys the vehicle without a second detonation roll.

The launcher editor writes `damage/devices`, and the mounted-shell snapshot
and projectile launch preserve a value of 2000. Tests cover AP, APCR, HEAT,
APHE and HE, player and Bot victims, the 27% saving-throw boundary and duplicate
contacts with one rack. Even the low 1500 damage roll destroys a reached
ordinary rack after its saving throw. This proves the numerical path once a
module contact exists; it does not prove that a retail aiming point intersects
the selected Console mesh. A missing/invalid profile supplies no internal contact,
so raising damage cannot fix missing geometry. Run the read-only inventory:

```bash
PYTHONDONTWRITEBYTECODE=1 python3 tools/audit_internal_layouts.py \
  "$WOT_0922_CLIENT/res/packages/scripts.pkg"
```

The reproducible source bake contains 650 decoded vehicles out of 680 listed
definitions. The other 30 comprise 20 with no Console source and 10 with no
registered usable hull/interior. Eight retain explicitly identified authored
reconstructions; 22 have no profile. Within decoded entries, missing targets
remain explicit (including two incomplete crew rosters). The audit covers
870 available turret configurations; it does not claim completeness for an
unavailable variant. Aliases retain reviewed archive identity, component or
content evidence and crew mapping, rather than suffix/name guesses.

Reproduce the bake into temporary output, then compare before replacing the
tracked catalog. The password file is private and must not enter output:

```bash
PYTHONDONTWRITEBYTECODE=1 python3 tools/bake_internal_layout_console_0922.py \
  "$WOT_0922_CLIENT" --cache "$MESH_CACHE" --password-file "$PRIVATE_PASSWORD_FILE" \
  --output "$MESH_OUTPUT/internal_layout_console.py" --report "$MESH_OUTPUT/bake.json"
PYTHONDONTWRITEBYTECODE=1 python3 tools/audit_internal_layouts.py \
  "$WOT_0922_CLIENT/res/packages/scripts.pkg" --verify-meshes --cache "$MESH_CACHE" \
  --bake-report "$MESH_OUTPUT/bake.json" > "$MESH_OUTPUT/audit.json"
python3 tools/internal_geometry_evidence.py \
  --scripts-package "$WOT_0922_CLIENT/res/packages/scripts.pkg" --cache "$MESH_CACHE" \
  --baseline-root "$BASELINE_CHECKOUT" --output "$MESH_OUTPUT/evidence"
```

Review the checked-in [four-view X-ray](tools/evidence/internal_mesh_0922/is7-runtime-xray.png),
[roster audit](tools/evidence/internal_mesh_0922/roster-audit.json) and
[query evidence](tools/evidence/internal_mesh_0922/query-evidence.json).
The audit's `--compact` option reproduces the review inventory.
`tools/audit_internal_mesh_formats.py` reproduces the cross-format probes
with `--cache`, `--password-file` and `--output` arguments.

The evidence renderer requires NumPy/Matplotlib; the bake requires pyzipper.
Its baseline checkout should be the pre-correction `f436f298` source. It
exports both revisions through `build_layout`, uses the same PC frames and
renders top/side/front/oblique views with a source legend. Its front-shoulder
ray grid records coordinates, angles and 100/130/152 mm finite hull-only
budgets; tracks/spaced plates may shorten that budget. The old screenshot's
exact ray was unavailable, so this is a defined geometric experiment, not
reproduction of that aiming point or a damage probability.

The OCI run used an extracted `scripts.pkg` with pinned entity-definition
and PYC contracts (`--scripts-package` bake mode). A full #1513 installation
was unavailable: `inspect_client.py` could not verify it. Resource contracts,
870 layout snapshots, analytic regression tests and 35,277 BVH-versus-flat
queries establish source/logic evidence only. The workload uses 7,035 unique
meshes and 11,759 pieces; standalone Linux timings do not establish Windows
frame pacing. Native physics, rendering, lifecycle and gameplay feel still
require acceptance on Chinese HD 0.9.22.0.1 #1513.

Ammo-rack death also has a separate presentation contract. LAN health remains
zero, but the stock Vehicle, marker feedback and local
`PlayerAvatar.updateVehicleHealth` receive
`SPECIAL_VEHICLE_HEALTH.AMMO_BAY_DESTROYED` (-5). The marker consumer preserves
that special negative value, while it normalizes ordinary negative health to
zero. The Avatar writes its raw argument back into the Vehicle at local death,
so passing zero there would erase an earlier correction. A late critical cause
corrects the marker without repeating the death/kill/postmortem callbacks.
The ABI audit pins the negative constants and marker consumer; regression
tests fail against the old zero-only presentation for local, remote and late
ammo-rack deaths.

Turret detachment uses one worker-authored flight accepted by the LAN server. Every
half of the presentation is stock. `SPECIAL_VEHICLE_HEALTH.TURRET_DETACHED`
(-13) is `AMMO_BAY_DESTROYED` (-5) with one further bit cleared, so a
detached wreck is also ammo-bay destroyed; `vehicle_damage_state` maps -13 to
the `ammoBayExplosion` state and the `exploded` model chain, and
`CompoundAppearance.__requestModelsRefresh` drops the turret from the
assembler once `Vehicle.isTurretDetached` is true. The flying half is the
stock `DetachedTurret` client entity, whose `__prepareModelAssembler` builds
`turret.models.exploded` plus `gun.models.exploded`, whose
`_TurretDetachmentEffects` plays the shipped `turret_flying_*`,
`turret_touchdown_*` and `flamingOnGround` chains from the turret's
`turretDetachmentEffects` descriptor, and whose `VehicleStickers` reattach the
vehicle's own marks. `Vehicle.showAmmoBayEffect` is unchanged: it still only
forwards mode and fireball volume, and its projected-speed argument is still
unused.

Three deliberate divergences, each because the retail owner does not exist
here:

- **The arc is invented.** `DetachedTurret`'s `velocity`,
  `angularVelocity` and `applyForceToCOM` are cell-side, and the client's
  `WGTurretFilter` takes network input only -- the pinned executable's
  `PyWGEntityFilter` table exposes `transferInput` and
  `transferInputAsVehicle` and no script input at all. `turret_detachment`
  therefore freezes one ballistic arc per detachment, walked against
  `wg_collideSegment` to its landing, and the compound is driven from it the
  same way every LAN remote compound is driven. The impulse is a **product
  number**. Two shipped values bound it and the chosen speed lands inside
  them: `_TurretDetachmentEffects._MAX_COLLISION_ENERGY` is 98.1 in
  `0.5 * v ** 2` units, exactly a 10 m free fall, and `_MIN_COLLISION_SPEED`
  is 3.5 m/s below which stock plays no impact at all. The reported landing
  energy itself is exact: `__normalizeEnergy` requires `0.5 * speed ** 2`.
  Real calibration needs a replay measurement. `wg_collideSegment` reports a
  point and no surface normal, so a contact reached while the turret is still
  rising is classified as a wall rather than the ground: the fall continues
  and the sideways motion stops, which keeps a turret from resting inside a
  building facade and from reporting a ground material for a vertical
  surface. That is containment for a missing normal, not an invented
  restitution coefficient, and it is bounded to three deflections.
- **The worker freezes the whole flight.** `critical.ammo_rack_death`
  rides the combat event and `F_AMMO_RACK_DEATH` rides the positional Bot
  row. The worker derives the impulse from round and actor identity, resolves
  the launch ring from `chassis.hullPosition + hull.turretPositions[0]` and
  the admitted terminal pose, then proposes the frozen flight, attitude and
  spin. The server accepts a record only for a confirmed ammo-rack wreck
  from the current worker and authority epoch, stamps its creation time and
  keeps the first record immutable. Snapshots and late joins replay that
  cumulative ledger; malformed rows do not reject a valid motion checkpoint.
  Final deaths can still publish their records after the battle result.
- **Landed turrets are static obstacles.** After the accepted landing time,
  shells query the separate descriptor turret and gun hit testers in the
  accepted rest frame. The nearest turret caps scenery queries before they
  can destroy props beyond it, and also occludes HE blast rays. Historic
  projectile chords test the landing time at the actual hit fraction.
  Vehicle translation, rotation, suspension and contact displacement sweep
  the actual chassis and hull boxes against the separate turret/gun boxes.
  Navigation receives those two component footprints and invalidates old
  routes when they land. Initial overlap can retreat through its shallowest
  contact face instead of trapping a tank that the turret landed on. Final
  rest height supports every rotated turret/gun corner. There is no substitute
  geometry when a descriptor or hit tester is missing, and a flight with no
  ground contact creates no obstacle. This implements static blocking only;
  the retail cell body can additionally be pushed, roll and damage tanks.
  The stock visual remains outside local dynamic collision so it cannot
  compete with these shared queries. `isCollidingWithWorld` remains false
  to avoid reading the never-fed filter's native velocity for drag effects.

The server admits at most twelve detached turrets per round, matching the
32-bit client's resident model budget. Every accepted record can be displayed
when the camera enters range, even if that client never saw the original
explosion. Preparation waits for the source Vehicle's normal started and
detached lifecycle, and creation uses the accepted elapsed flight/rest pose
without local collision queries. A failed asynchronous attempt retains its
identity until safe native retirement; retries have a bounded cadence and
never allocate a second unresolved entity for the same actor.

The handshake order is load-bearing. `SynchronousDetachment._onDirectTick`
runs synchronously inside `createEntity` and, while
`isTurretDetachmentConfirmationNeeded` is true, calls `transferInputs` ->
`turret.filter.transferInputAsVehicle(vehicle.filter, ...)` on the vehicle's
own never-fed `WGVehicleFilter`. The runtime therefore writes -13 and
pre-sets `_Vehicle__turretDetachmentConfirmed` -- whose only writer in #1513
is `confirmTurretDetachment`, which is that flag plus a models refresh --
before calling `onHealthChanged`; the accepted turret is created afterward.
That collapses retail's two refreshes into the one `onHealthChanged` already performs, so a
turretless assembler cannot
lose a background-load race against a turreted one for the same `exploded`
model state, and it keeps that native call from happening at all. Only
`Vehicle.__init__` and `confirmTurretDetachment` write that flag in #1513, so
nothing later in a wreck's life can put its turret back on.

The detachment itself is not presentation and is not optional. `health` is
ALL_CLIENTS in retail, so every peer -- the hidden worker included -- sees a
turretless hull, and `Vehicle.getComponents` publishes exactly that as a
collision fact: it returns `(compDescr, compMatrix, isAttached)` triples with
`isAttached = not self.isTurretDetached` for the turret and the gun, and
`Vehicle.__collideSegment` begins its loop with `if not isAttached: continue`.
This port's own component enumeration is now the same triple, and every
consumer of it -- armour collision, HE blast probes, damage-sticker encoding
and the interior-module geometry -- skips an unattached part. Without that,
an ammo-bay wreck kept a full-armour turret and gun hanging in the air above
a hull that no longer had either. A missing exploded model or a full accepted
record budget prevents a new flight proposal, while transient visual creation
failures remain retryable. None of these conditions restores armour to the
source wreck.

Live interior probes use the same LAN body and chassis matrices as exterior
armour queries. Stock `getComponents` includes transforms through the native
model/filter frame, which the LAN adapter does not drive. Reusing that frame
after accepting its attachment triples displaced AP rays and HE cones on
hydraulic vehicles. The live proxy now retains the separate chassis frame;
historical proxies keep their frozen frame, and missing geometry produces no
interior hit. Directed local/remote AP and HE tests reproduce the old mismatch.

The synchronous constructor handshake is separate from asynchronous world
entry. Exact `DetachedTurret.prerequisites` returns a `CompoundAssembler` and
the vehicle descriptor's resources; `onEnterWorld(prereqs)` installs the
assembled model. As with client-created Vehicles, a returned id can therefore
precede `BigWorld.entity(id)`. Presentation retains this pending id until it
appears, then binds the model at the elapsed point on the frozen arc. Only an
already observed entity disappearing retires its animation; a reused id never
authorizes writes to or destruction of a different entity. Closing presentation
retains pending retirement records, retries them during the existing teardown
poll, and leaves remaining prerequisite loads to battle-space retirement. It
never calls `destroyEntity` for an id the engine does not yet own. One `TURRET`
creation line and one binding line record the vehicle, entity and load delay.
Regressions reproduce the old first-frame loss with an id that becomes visible
only after loading. The reported FV4005 match's installed bytecode matched the
reviewed source, but its logs lacked these lifecycle transitions; this confirms
a reproducible adapter defect, not native Windows flight acceptance.

A late ammo-bay cause can arrive after the ordinary death edge. It now admits
one detachment from the wreck's admitted terminal pose, even though the health
signature is already terminal. The immutable actor record and native
detached-health flag suppress duplicate throws and repeated wreck refreshes. Detachment
updates `appearance.damageState` with the special health, crew state and water
state even if the flying entity cannot be created, then calls
`Vehicle.confirmTurretDetachment` for its single
model refresh. Exact #1513 `CompoundAppearance.onVehicleHealthChanged` also
calls the input-handler death hook and `processVehicleDeath`; the late path
must not call it or replay `Vehicle.onHealthChanged`, kill credit or death
feedback. A failed visual creation leaves the wreck detached and retries
through the presentation owner. The original reported match did not log
terminal-cause ordering, so this repairs a reproduced ordering gap without
claiming that match's root cause is established.

The worker's arc uses the same per-column broken-skin filter as motion
probes, so a turret does not rest on an already destroyed fence skin. The
worker keeps descriptor collision geometry without loading a visual compound.
Regressions cover attachment exclusion, canonical replay, final-death delivery,
late visibility, asynchronous retirement, separate component hit tests,
continuous motion blocking and human/Bot projectile parity.

The ABI audit pins all of it against `scripts.pkg`: the 22 `DetachedTurret`
signatures, `Vehicle.confirmTurretDetachment`, both special health constants,
the three `AMMOBAY_DESTRUCTION_MODE` values and the effect's energy window.
None of that proves the arc looks right, that the two compounds swap without
a visible seam, or that the turret rests convincingly -- that is Windows
acceptance.

WG's [Update 9.0 notes](https://worldoftanks.com/en/content/docs/release_notes/90-update-notes/)
establish the intended turret-detachment feature. Its later
[Object 277 explanation](https://worldoftanks.com/en/news/general-news/3-soviet-tanks-get-adjustments/)
also confirms that changing internal module geometry changes ammo-rack
exposure; those later vehicle values are not imported into #1513.

The resource inventory and CPython 2.7 bytecode audit can run on an isolated
`scripts.pkg`. That is only resource/contract evidence. The investigation did
not have a complete Chinese HD installation passing `inspect_client.py`, all
vehicle collision assets, a retail server model, or Windows gameplay evidence.
The repaired marker still needs exact #1513 rendering acceptance; the missing
layouts remain an explicit product gap, and the detached turret's launch
impulse remains an uncalibrated product number.

Track damage follows the detailed model Update 6.4 introduced. A track
material's live `damageKind` selects the shell damage channel:
`common/vehicle.xml` ships both tracks as `damageKind=auto`, and
`vehicles.py::_readArmor()` resolves `auto` to armour damage whenever the
material armour is nonzero. A
direct solid hit on the leading or rearmost configured driving wheel takes the
full roll; the ordinary middle run divides it by the target chassis'
`bulkHealthFactor`. The zone is classified from the chassis-local contact of
the exact collision the shot resolved against, carried privately beside the
retail four-field collision value so the stock gun-marker and `ProjectileMover`
consumers keep their exact ABI. Because the client exposes only driving-wheel
NAMES and radii and never their node positions, the two configured wheel sizes
from `chassis.drivingWheelsSizes` are anchored to the two ends of
`chassis.topRightCarryingPoint`; that is this product's documented 0.9.x
endpoint convention, not a recovered native equation. `_readChassis()` reads
`bulkHealthFactor` only when `not IS_CLIENT and not IS_BOT`, so the value is
resolved once per vehicle/chassis identity from the client's own raw
`scripts/item_defs/vehicles/<nation>/<name>.xml` section through `ResMgr` and
cached. That raw read is unproved on #1513: if it fails, the one middle track
hit keeps the previous device-damage result and writes one bounded diagnostic
instead of guessing a divisor. HE direct hits and splash stay on the previous
device-damage law, because no reviewed evidence covers the wheel zones for a
blast. Both shipped `usa:A107_T1_HMC` chassis are shorter than their combined
configured endpoint zones. Those two widths are reduced by the same factor to
fill the carrying span, preserving their front/rear ratio and leaving no
ordinary middle run instead of returning that valid geometry to the previous
device-damage law. This proportional split remains part of the documented
product convention, not a recovered native server equation.

The stock debug controller reads `BigWorld.statPing()` and
`statLagDetected()`, which report the unavailable retail transport in this
client-only battle. A scoped, identity-safe `DebugPanel.updateDebugInfo`
wrapper substitutes only the attached LAN client's measured RTT and connection
state while the offline battle is active, and restores the stock method during
shutdown. The hello frame is sent atomically before `connected` becomes visible
to the poller, so a ping can never precede the required first protocol frame.

Server health is applied through the entity's health callback and the native
Avatar vehicle-health path. Crossing zero publishes `VEHICLE_KILLED`; a dead
local vehicle cannot move or fire, and a dead bot stops movement, targeting and
late fire events. The elimination result freezes all inputs until the server
returns the room to waiting.

Exact #1513 creates one `ArenaDataProvider`, exposes it through
`BattleSessionProvider.getArenaDP()`, and stores a `weakref.proxy` to that same
provider inside `BattleFeedbackAdaptor`. A proxy and its referent cannot pass
an object-identity comparison. The compatibility check therefore verifies the
public shared feedback adaptor, active marker provider and real
`FROM_PLAYER` classifier without inspecting feedback's private proxy identity.
The ABI audit pins both the weak-proxy construction and the setup property's
public forwarding chain.

Ordered player input separates three concepts so one recoverable rejected
frame cannot poison the rest of the round. The processed frontier is the
contiguous sequence that reached an idempotent terminal decision, applied or
not. The last applied input is the frame whose controls, pose, shell
selection and gun checkpoint were committed, and it remains what a fire
intent, pose sample, contact receipt and landing observation bind to. A
per-sequence record keeps a bounded fingerprint plus the typed outcome, so an
exact retry folds, a changed payload at the same sequence conflicts, a future
gap consumes nothing, and an evicted sequence can never become new state. A
recoverable validation failure records a rejected decision and advances only
the processed frontier: no field is applied and no gun checkpoint is
installed, so a fire intent bound to that sequence receives one typed
terminal rejection rather than firing from stale muzzle state. A message that
does not identify the current player, round or an exact sequence consumes no
frontier at all. Both frontiers retire together on a round transition, and
the snapshot publishes them so a reconnecting client resumes at the next
eligible sequence. The shipping client canonicalizes the same envelope before
queueing a frame, normalizing periodic yaw instead of clipping it, so normal
#1513 values never produce an avoidable rejection.

A human trigger is a space-time claim, so the fire intent carries both halves
of it. `player_fire_intent_v6` carries a bounded presentation ledger in the
intent: one `(bot_id, bot_state_revision, presentation_time_us)` entry per
timed Bot record the shooter was displaying, taken from the same
`SnapshotSync` confirmed-only cursor that positioned the rendered hull. The
ledger carries no pose and no verdict. Spotting is not its filter:
`SnapshotSync` positions every timed Bot whether or not it is rendered, so an
unspotted Bot sits at the same delayed pose as a visible one and is listed,
which is what keeps first-hit ordering along the trajectory coherent.
"Unpresented" therefore means a record with no timed cursor at all - a first
sample, a late join, a teleport reset, or a Bot whose retained wire samples no
longer bracket its cursor. The server validates every entry
against the canonical Bot lineup, the same 255-revision window the RAM
receipt path uses, its own `bot_state_time_us`, and the shooter's trigger
time; a record whose cursor is further behind than the wire bound is omitted
by the client so the condition stays local to that vehicle. The hidden worker
then rebuilds each named record's timeline from its own retained collision
history and shifts that candidate - and only that candidate - by its own
`pose_time_us - presentation_time_us` lag for the whole flight. An
unpresented Bot, a remote human, which does not use the timed Bot buffer at
all, and every Bot-fired shot keep the authoritative timeline. When the
retained history cannot cover a compensated sample the projectile takes an
explicit local terminal failure recording
`historic_pose_unavailable`; it never substitutes a current pose. A trigger
inside the first frames of a round can ask for a sample older than the worker
has ever recorded; that rewind is clamped to the retained history and marked
`presentation_history_clamped` rather than failing an otherwise legal shot,
which can never move a candidate forward of its authoritative pose.

The launch instant is frozen directly in the round-local server tick domain.
At the trigger edge the visible client estimates that tick from its latest
server-clock anchor and sends `trigger_server_time_ms` beside the frozen
muzzle and presentation ledger. The server accepts an exact integer no more
than 500 ms behind receipt and no more than 250 ms ahead. An older claim gets
the typed terminal `trigger_clock_stale`, a claim beyond the future tolerance
gets `trigger_clock_future`, and a missing or malformed claim gets
`trigger_clock_invalid`. The positive tolerance covers clock and RTT
quantization only: the canonical launch instant is `min(trigger, receipt)`,
so an admitted projectile never starts in the server's future. That same
server-validated instant is frozen in both the worker relay and the pending
intent. The worker can therefore start the admitted trajectory before its
canonical echo without letting transport delay, worker mailbox delay,
scheduling delay, motion-clock catch-up or an exact retry reinterpret it; the
authority catches up from it the way a Bot launch already catches up from
`bot_launch_clock_offset_us`. Bot launch timing is unchanged.

The worker resolves admitted human fire at the tail of the current LAN poll,
after every snapshot and event in that receive batch is coherent, and retains
the ordinary frame path for native-entity readiness retries. After publishing
the launch it installs the same deterministic projectile identity and
six-decimal wire fields locally. The six-decimal operation is an explicit
integer-rational half-even rule because Python 2.7 and Python 3 builtin
`round` disagree at exact half values. A matching canonical echo is therefore
idempotent; a changed echo atomically replaces the provisional manager state,
and a rejection rolls it back without weakening the ordinary duplicate fence.
An older snapshot cannot retire a provisional launch or its terminal proposal
before either outcome arrives. Bot launches remain canonical-echo gated:
their server launch instant depends on the private admission-time
`bot_launch_clock_offset_us`, so guessing it in the worker would break exact
echo identity. This preserves the existing Bot timing path while testing it
alongside the new human path.

The fire-intent envelope remains exact and closed. Once the current player,
round, `fire_intent` type and exact next `intent_seq` can be identified safely,
a malformed payload is consumed as one recorded terminal result:
`fire_intent_wire_shape` for missing base fields or any unexpected field and
`fire_intent_field_invalid` for invalid core field values. Missing or malformed
ledger and trigger-clock fields keep their feature-specific typed results.
Exact retries fold to that result, changed same-sequence payloads conflict, and
the next intent can proceed. Messages that cannot establish the current
identity, round, type or exact sequence still consume nothing. Extra fields
remain rejected rather than extending the protocol.

`PlayerAvatar.showOwnVehicleHitDirection(hitDirYaw, attackerID, damage, crits,
isBlocked, isShellHE, damagedID)` is the only producer of the damage
indicator, and `gui/battle_control/hit_data.pyc` keeps `damage`, `IS_BLOCKED`
and `IS_HIGH_EXPLOSIVE` as independent fields. In
`gui/Scaleform/daapi/view/battle/shared/indicators.pyc`,
`_MarkerData.__getMarkerType` reads `HitData.isBlocked()` before anything
else. Its blocked branch is numeric: `_ExtendedMarkerVOBuilder` prints
`str(HitData.getDamage())` as the label and selects
`DAMAGEINDICATOR.BLOCKED_SMALL`/`BLOCKED_MEDIUM`/`BLOCKED_BIG` from
`damage / playerVehMaxHP`. Every other zero-damage hit falls through to
`CRITICAL_DAMAGE`, whose three sizes all map to the single `CRIT` frame and
whose `_getDamageLabel` is the empty string below two criticals. The exact
client therefore draws either a blocked marker carrying a real value or an
unlabelled critical marker; a blocked marker worth `0` is unreachable, so
`isBlocked` must mean a shell this vehicle's armour stopped rather than
merely a hit that removed no hit points. `HitData.__buildFlags` sets
`HP_DAMAGE` from `damage > 0` alone, so once a blocked marker carries a value
`HitDirectionController.__findHit` matches an earlier marker from the same
attacker and `HitData.extend` sums the two -- retail's own aggregation, and
also what makes a blocked hit visible under the `WITHOUT_CRITS` preset that
`_isValidHit` uses to drop zero-damage criticals. `isShellHE` reaches
`HitData` but no #1513 view reads it.

The damage log panel's blocked rows and its running total come from one
number, the `TANKING` battle event, whose totals
`PersonalEfficiencyController._onPlayerFeedbackReceived` accumulates
client-side from `Avatar.onBattleEvents`; `_BET.ARMOR` maps the same event to
the `BATTLE_EVENTS.BLOCKED_DAMAGE` ribbon.

`res/text/LC_MESSAGES/battle_results.mo` states the ledger rule the client
itself shows. `EfficiencyTooltipData` binds `BATTLE_EFFICIENCY_TYPES.ARMOR` to
`ArmorItemPacker` (`gui/shared/tooltips/efficiency.pyc`), whose header is
`common/tooltip/armor/header` (装甲抵挡) and whose description is
`common/tooltip/armor/description`: "计数: / • 跳弹 / • 未击穿 / HE与HESH炮弹不
包含在内。" -- the counter takes ricochets and non-penetrations, and HE and
HESH shells are not included. #1513 has a single `HIGH_EXPLOSIVE` kind for
both, and `combat_rules.is_he` already reads exactly that kind, so `HEAT`
(`HOLLOW_CHARGE`) and `APHE` (`ARMOR_PIERCING_HE`) keep their blocked credit
even though `ingame_gui.mo` abbreviates `ARMOR_PIERCING_HE` and
`HIGH_EXPLOSIVE` to the same `damageLog/shellType` label, `HE`. The battle
server owns the ledger but holds no descriptors, so the worker publishes the
shell fact beside `structural_armor_hit` and the server applies the rule.
`IS_HIGH_EXPLOSIVE` does reach `HitData`, but no #1513 view reads it, so
`isBlocked` is the only place the same rule can be expressed on the indicator.

The remaining choice is the blocked value itself, which no reviewed file
fixes: the cell app that packs retail's `damage` argument and blocked ledger
is not in the package. This port reports the shell's published
`shell.damage[0]`, because a shell that never pierced never drew a damage
roll; a penetration keeps the roll it actually spent. Splash is excluded from
both surfaces -- its damage falls off with distance before armour absorbs the
rest -- so an absorbed near miss stays an unlabelled critical marker and
credits nothing. The separate `potentialDamageReceived` column carries no such
exclusion in any reviewed text, so it still accumulates every direct hit; that
asymmetry is the client's rule, not a derived identity.

## AI, room and round boundaries

Humans take real team slots first. The first waiting 0.9.22 player owns map
selection and start; guests cannot race a second map choice into the room. Bots
fill the unoccupied slots so each team has exactly 15 vehicles. Battle-time late joins are rejected to prevent a
16th slot or an incomplete local manifest. A waiting-room membership is not
published to other handlers until its own `welcome` has been sent under the
same state lock, so another player cannot start a battle whose first message to
the new client would arrive before its identity and round assignment.

The elected authority client runs tactical bots using standard-map annotations,
vehicle roles, persistent randomized personalities, bounded line-of-sight
caching and local avoidance of terrain, water, steep slopes, obstacles and
nearby vehicles. The Python server remains canonical for room phase, HP, shot
events, elimination, capture, timeout and the copied five-second result
interval. The next waiting roster
is a synchronization barrier: the previous battle runtime is destroyed before
either the map picker or a queued next battle can cross the native Lobby/Hangar
readiness gate. Per-round phase is monotonic, so a delayed same-round waiting
roster or start denial cannot cancel an accepted battle, and snapshots cannot
be reordered across that barrier.

The pure-data server planner emits revisioned global `bot_orders`, which the
0.9.22 authority now uses for macro targets after reporting bounded visibility
observations. BigWorld terrain, collision, water and slope probes remain local,
and the client planner is a fallback when no server order is available. The
server derives its standard-mode capture law from the retired predecessor: a
50-metre radius, one update per second, at most three capture points per
update, defender stop, empty-base reset and victory at 100 points. Standard
battles end by
elimination, capture or the server-owned 15-minute timeout.

The same canonical update drives a narrow defense context for the server
planner. One, two or three invaders request at most one, two or three eligible
responders respectively, selected by distance and vehicle profile speed and
sent only to a base that is currently invaded. The selection is stable across
updates and retains a short clear grace; dead, ungrounded, engine-destroyed or
double-tracked Bots are replaced. Travel overrides route movement but preserves
ordinary visible-target aim and fire admission. No unspotted invader position
is included in a Bot order.

This source wiring is not the same as final bot-behavior acceptance. The
spawn-congestion/OBB, reverse-steering and baked-route changes proven in the
retired predecessor are retained only as algorithm-derived changes;
real-client acceptance still has to check them against #1513 terrain and
presentation timing.

## Hidden-worker authority

Every 0.9.22 LAN room has one mandatory, room-owned hidden native worker. The
only simulation path is visible client -> LAN server -> hidden worker -> LAN
server -> replicas. Visible clients submit player input and fire intent, and
render server-admitted snapshots; they never become bot or projectile authority.

The launcher starts the server first, then the hidden worker, and advertises the
room only after both are ready. A missing worker refuses battle start. A worker
loss ends the active round as a technical failure without battle receipts and
leaves the room unavailable until the owner stops and starts a new room. The
server retains shared roster, timing, hit, receipt and result-ledger admission.

Native BigWorld worker code owns bot movement, map collision, projectile
progress, water sensing and native critical-state proposals. The server keeps the
ten-second drowning timer, then validates and commits the worker proposal; it
does not reconstruct vehicle descriptors, map collision, destructible identities
or a BigWorld-equivalent simulation.

The former pure-Python server authority, baked world, descriptor-projection
donation and destructible-map donation paths have been removed. The remaining
vehicle catalog is waiting-room metadata for vehicle tiers and does not provide
combat descriptors.

## Offline progression and account settlement

The garage ledger owns spendable vehicle XP, free XP, credits, gold, research,
crew descriptors and item stock. Battle receipt application persists these
changes with an idempotence marker before publishing the Account update.

The native transaction validators also consume account availability fields.
`vehicleSellsLeft` reflects the number of owned vehicles that may be sold while
retaining the final garage vehicle, and changes with purchases and sales.
`freeTMenLeft` and `freeVehiclesLeft` permit the existing free recruitment and
zero-price vehicle purchases; neither has a daily quota offline. Native
capacity and money validators still apply. Zero in these fields means an
operation is forbidden, not unlimited.

- Ordinary battle XP goes both to the vehicle and independently to every
  seated crew member. Accelerated training is opt-in and requires the current
  vehicle research tree to be elite; only then does the vehicle award become
  extra XP for the least experienced crew member. Empty seats earn nothing
  and cannot prevent the remaining earnings from settling. Lifetime dossier
  XP counts the battle award even when accelerated training spends it.
- Crew advancement uses `TankmanDescr.addXP`. Mentor uses the pinned
  `tankmen.commanderTutorXpBonusFactorForCrew(crew, ammo)` factor, evaluated
  before XP advances skills or service consumes equipment, and applies only
  to other crew members. Qualification percentages are integer levels: the
  shipped level-cost function requires 500 XP for 50% to become 51%.
  `VEH_FULL_RESULTS.xpByTmen` carries the actual award per current crew ID
  for `VehicleProgressHelper` to detect a newly available skill. These IDs
  stay in session memory because garage inventory IDs are rebuilt on restart.
- Lifetime vehicle records persist battles, wins, losses, draws, survival,
  damage, assistance, spotting, shots, hits, penetration, capture, XP and
  single-battle maxima independently of vehicle ownership. Account statistics
  sum those records. The native `a15x15Cut` maps each vehicle type to
  `(battlesCount, wins, xp)`; `a15x15`, `a15x15_2` and `max15x15` supply the
  stock averages and best-vehicle labels. Dossier cache schema changes request
  a full refresh even when the old cache's battle watermark is unchanged.
  Previously discarded results cannot reconstruct an unknown historical
  maximum.
- `DossierCache` persists those vehicle rows between sessions. It names its
  `.dat` file `b32encode('%s;%s;%s' % (BigWorld.server(), accountName,
  accountClassName))` and uses `accountName` for nothing else; `__readCache`
  restores `__maxChangeTime` as the highest `changeTime` in that file, and
  `__sendSyncRequest` then asks `CMD_SYNC_DOSSIERS` only for rows newer than
  it. Nothing else ever lowers that watermark: a version mismatch in
  `__onSyncComplete` clears the cached rows but leaves it standing. All three
  key parts are constant offline, so every save slot and both processes would
  share one file, and a career whose battle ordinal sits below another's
  watermark would receive no vehicle row at all while its battles kept
  settling. `compat.pin_dossier_cache` therefore scopes `accountName` by a
  fixed-width digest of the save slot, process role and complete post-battle
  account key before any `PlayerAccount` exists. Hashing the complete identity
  preserves separate career namespaces without letting a valid 64-character
  slot push the stock base32 cache path beyond Windows `MAX_PATH` under the
  normal preferences directory. The account dossier is unaffected:
  `account_rpc/server.py` pushes it in the post-battle diff rather than through
  this cache. The current receipt does not measure mileage, each vehicle's time
  alive or stunning-vehicle eligibility; these values are not inferred.
- Selling and rebuying a vehicle preserves its XP, including across restart.
  Elite vehicles with stored XP remain conversion candidates after sale.
  Conversion counts each selected vehicle once. Researching a vehicle also
  unlocks its `autounlockedItems` without requiring a purchase.
- Selling follows `Shop.getSellPrice`: the published sell-for-gold set is
  empty, so gold-priced vehicles and items refund credits. Each unit rounds
  up before the stack count is applied. `Vehicle._calcSellPrice` replaces the
  stock-module values with the installed-module values; those installed
  copies leave with the hull. Keeping a complex device charges its published
  dismantling price. The whole sale rolls back if any component fails.
- Buy-and-install preserves `Shop.buyAndEquipItem`'s `isPaidRemoval` field.
  A failed native install restores the old fitting, item stock and currencies.
  Automatic repair and resupply use the saved layout currency and publish
  their actual credit/gold debits in the native battle-results cost fields.
  Those costs share the durable receipt marker so a retry neither charges
  twice nor loses the original cost display.
- The durable item ledger counts all owned copies; the native inventory
  snapshot and changes expose only unmounted copies. The exact
  `VehicleLayoutProcessor` subtracts both warehouse stock and the current
  vehicle load when calculating a purchase, so publishing the owned total
  would underprice resupply and advertise an installed item as a spare.
- Incremental Account updates publish current balances, changed inventory,
  crew and XP before command completion; growing unlock/elite sets carry only
  additions, matching `Stats.synchronize` and avoiding repeated notifications.
- Crew placement checks nation and primary role, while preserving the original
  training specialization across vehicle transfers and save restoration.
  Moving a seated crew member records the source seat in `lastCrew` so the
  stock return-crew action can find them again.
- In #1513, `ItemsCache.__invalidateData.cbWrapper` invokes `onSyncCompleted`
  before the adisp completion callback. An exception in that event can strand
  a waiting generator. Account publication exceptions now return command
  failure; the cache-refresh fallback also has a ten-second failure deadline.
  Late callbacks and callbacks from a replaced account cannot report success
  or refresh the new account's views. Accepted inventory mutations remain
  saved when presentation fails; the failure does not claim a successful
  refresh or roll back a potentially published change.

This is a functional offline progression loop, not the proprietary retail
server economy. Reward coefficients and premium-vehicle credit bonuses remain
explicit offline policy. Premium-account time, first-win/calendar bonuses,
personal reserves, missions, rentals and the retail restore-vehicle service
are not implemented. Customization ownership and outfits persist, but their
catalogue remains free; it is not a reconstruction of the retail cosmetic
store. Crew-school and skill-reset costs/losses are the published offline
policy, not evidence of the historical server tables. The fixes above have
logic, persistence and exact-bytecode contract tests; native Windows UI and
battle acceptance must still exercise the resulting package.

## Known deterministic parity gaps

The source audit deliberately keeps the following differences visible:

- the offline garage now publishes the complete optional-device and equipment
  catalogue (`items/__init__` item types 9 and 11) with shop prices, unlocks and
  owned stock, and the battle law consumes the same attribute factors the
  garage panel consumes, as recorded in the section above. What is
  the account command surface that MOUNTS them is now implemented in
  `account_rpc/garage.py`, which keeps one mutable copy of the bootstrap
  snapshot so the fitting writers share a single live record. The handled
  commands, all verified against this build's `AccountCommands.pyc`, are
  `CMD_EQUIP` 101 (module and gun swap), `CMD_EQUIP_OPTDEV` 102,
  `CMD_EQUIP_SHELLS` 103, `CMD_EQUIP_EQS` 104,
  `CMD_SET_AND_FILL_LAYOUTS` 108, `CMD_TMAN_ADD_SKILL` 151 and
  `CMD_TMAN_DROP_SKILLS` 152. Optional devices and modules are rebuilt through
  `VehicleDescr.installOptionalDevice`/`removeOptionalDevice`/`installComponent`
  and `makeCompactDescr`, crew skills through `TankmanDescr.addSkill`, and each
  accepted mutation is pushed with `PlayerAccount.update`, which unpickles its
  argument into the normal `_update` event path. A gun swap carries the new gun's default
  layout with an empty rack; the player buys the rounds through resupply;
- purchases are implemented: `CMD_BUY_ITEM` 302 carries
  `(cacheRev, intCompactDescr, count, goldForCredits)` and
  `CMD_BUY_AND_EQUIP_ITEM` 308 carries
  `[cacheRev, compDescr, vehInvID, slotIdx, isPaidRemoval, gunCompDescr]`;
  `CMD_VEH_SETTINGS` 107 is the per-vehicle settings mask, not a purchase.
  Purchases debit the saved account ledger and publish changed balances with
  the inventory before acknowledging the command. For maintenance command 108,
  the exact `account_shared.LayoutIterator` returns
  `(abs(compDescr), count, compDescr < 0)`. `VehicleLayoutProcessor` selects
  `buyPrices.itemAltPrice` for a negative descriptor and `itemPrice` otherwise.
  The adapter preserves that sign in saved layouts and automatic resupply,
  while loaded item IDs remain positive. A combined ammunition/consumable
  purchase commits both parts or rolls back both parts;
- the garage now persists to `mods/configs/offline_lan_0922/garage_state.json`,
  a sibling of `account_state.json` so each file keeps one owner. It stores
  mounted devices and modules through the vehicle's compact descriptor, plus
  consumables, shells, layouts, settings, learned crew skills and owned stock.
  Records are keyed on `vehicleTypeCompactDescr` and on the crew slot index,
  never on inventory ids, because those are renumbered whenever the vehicle in
  `config.json` changes. The file is never shipped in the overlay, is written
  atomically after each accepted change, and any unreadable or wrong-schema
  content logs one line and falls back to the stock garage;
- the sandbox owns and unlocks its module catalogue. Career saves instead
  research and purchase modules through the live vehicle tree; installed
  copies and depot spares are counted separately;
- the battle uses the garage loadout: the player's shells come from the mounted
  layout mapped onto the gun's shot order, and the consumables come from the
  mounted slots, so an empty slot carries nothing. Bots keep a synthetic
  loadout by design;
- `PlayerAvatar.__startVehicleVisual` calls `EquipmentsController.clear(False)`
  for the own vehicle. Loading snapshots must retain their equipment state
  without publishing or caching HUD echoes until native client readiness,
  after that clear. The normal item-transition deduplication then remains
  necessary to preserve the expanded repair/medical selector. Garage inventory
  updates publish the room loadout after the asynchronous stock cache refresh;
  starting a round checks that refresh has finished and queues the current
  loadout before the start request;
- the spotting law now applies the situational devices and the vision and
  concealment crew skills for the player and for authority bots. Coated optics
  stay implicit through `miscAttrs['circularVisionRadiusFactor']`, which
  `StaticFactorDevice.updateVehicleDescrAttrs` folds into the descriptor;
  binoculars and the camouflage net are applied explicitly because #1513 gives
  them only `updateVehicleAttrFactors`, which writes a caller-owned dict this
  port does not build. Binoculars replace the optics factor rather than stacking
  with it, exactly as `Stereoscope.updateVehicleAttrFactors` does, and the
  camouflage net adds `type.invisibilityDeltas['camouflageNetBonus']` to the
  stationary branch only. Both wait the descriptor's own
  `activateWhenStillSec`. Commander qualification, Recon
  (`commander_eagleEye`, best single crewman), Situational Awareness
  (`radioman_finder`, best single crewman) and crew Camouflage (averaged over
  the whole crew) are read from the garage crew;
- what remains unwired on that path: the stationary predicate itself is server
  law in retail, published through
  `Avatar.updateVehicleOptionalDeviceStatus`, and this client ships no cell
  script, so the port uses its own speed threshold with the client's 3.0 second
  delay; the camouflage paint bonus
  (`invisibilityDeltas['camouflageBonus']`) is included in the client's own
  `computeBaseInvisibility` pair and keeps the exact GUI consumer's shot
  factor, while `invisibilityDeltas` `firePenalty` and radio-range gating of
  the team's shared intelligence are still not applied;
- the server publishes terminal winner/reason/base team plus live frags and the
  human team-killer flag, but not the retired predecessor's complete
  `personal`/`players`/`vehicles` battle-result record;
- the complete stun penalty/medical-kit loop remains open. Bot movement and
  both Bot and human projectile trajectories run in the mandatory hidden
  native worker, while the LAN server admits their ordered results and shared
  ledgers. Each human client still originates its own input, pose and gun-state
  checkpoint. This is a trusted-LAN architecture, not an anti-cheat design or
  a claim that every calculation runs inside the Python server.

The local player path does include server-relayed critical state, fire,
drowning, exact fall/landing attribution, small repair/medkit/extinguisher
activation, native frag/team-killer updates, durable killer/reason metadata,
and server-deduplicated destructible results for collision and shots.
Each module states its own origin in its docstring.

## Reference implementations reviewed

The migration compared the local build with several public offline layers,
including the Tuxedo 0.9.22 observer, WOTClassicReborn's later observer fork,
the full `webiumsk/WOT-0.9.20.0` client source and
`Fedar459/WoTOfflineHangar0.9.22`. Tuxedo's useful pattern is the separation of
the training-window selection action from the later observer start; its direct
entity clear starts from Login rather than a fully initialized Hangar and is
therefore not copied into this Lobby path. The 0.9.20 source was useful for
checking Account, HangarSpace and Avatar ownership order, then every adopted
name and ordering was verified against local `#1513` bytecode. Broad
login-view replacements, blanket exception handling, forced process exit,
global entity-clear bypasses and development hotkeys were not carried into
this runtime.

## Automated and package verification

The test suites cover configuration, protocol ordering, fake Account RPC data,
stock picker installation/restoration, exact battle mailboxes, Vehicle property
packing, local movement, aiming, shooting, health/death, snapshot barriers,
active-round leave and authority transfer, same-poll lobby/start interleaving,
bot authority, tactical maps, 15-per-team allocation, elimination and
multi-round reset.

The release build additionally:

1. inspects the exact client version, build, executable architecture, required
   resource archives and pinned Avatar entity-definition hashes;
2. reads exact code objects from `scripts.pkg` and compares every stock method
   signature, direct-consumer literal, lifecycle name and `AccountCommands`
   constant used by the port, including variadic flags on the stock view
   loader, and inventories the complete exact-client call-site set for the two
   unsafe retail filter sync methods;
3. checks the ordered lifecycle contracts and inventories every exact
   Account-helper `setAccount` implementation, including the native
   Account-to-Hangar-to-Avatar retirement order, chat-proxy detachment and
   callback-registry initialization;
4. compiles every packaged source with CPython 2.7;
5. removes source and stale Python 3 bytecode;
6. requires the packaged PYC manifest to match every current source module and
   checks every PYC magic value;
7. rejects duplicate or corrupt archive members, `.pyo` and `__pycache__`;
8. requires Store compression and explicit directory entries for all wotmod
   members; and
9. produces a checksum and hash-named copy-ready client overlay.

The ABI gate is intentionally paired with consumer-contract tests. Python code
object signatures cannot describe Entity `.def` flags, mailbox wire arities,
dictionary keys or tuple lengths, so those are checked separately against the
actual producer data. LAN tests likewise reject malformed messages and stale
round identifiers before they cross a battle lifecycle barrier.

## Remaining empirical boundary

Static exact-bytecode review and simulated lifecycle tests cannot execute the
Windows BigWorld engine. The first real-client run still has to verify:

- the local engine accepts the complete native Vehicle property set and all
  30 entity presentations on the selected graphics/content configuration;
- the stock picker owns and releases the visible mouse correctly;
- map-specific collision/water queries produce sensible local steering on the
  real spaces;
- low- and high-speed contact on multiple maps destroys the intended fragile,
  falling and structure-module objects; low-speed cap admission holds its
  submission tick without publishing synthetic momentum, pending skins clear
  only through their exact registered OBB exit and a backing-ray recast, falling
  objects track and retain their native final collision pose, a five-item soft
  chain fails closed, and surviving backing collision remains solid;
- the kinematic layer, bot update budget and HUD remain usable at the target
  frame rate; this source validation does not claim that all visible movement
  hitches are resolved; and
- a full result -> lobby -> picker -> second battle cycle completes without a
  new traceback.

SPG/strategic camera movement, battle-settings capture-device enumeration and
combat-equipment placement remain outside the current standard vehicle-control
slice. Their exact mailboxes are not generalized into silent no-ops.

No additional Python mismatch is known in the consumer matrix above. Optional
lobby features outside that matrix and all BigWorld-side behavior still remain
empirical. If a real-client check fails, preserve `python.log`; the package
intentionally avoids noisy per-frame tracing so the first actionable traceback
remains visible.

## Mod display language

The launcher passes its resolved `en`/`zh` selection as
`WOT_OFFLINE_UI_LANGUAGE` to the visible game starter, whose child inherits the
process environment. It is presentation state only: map geometry keys, team
requests, endpoint syntax, persisted choices and LAN messages do not change.
Mod-owned waiting-room labels and lobby notifications use a Python 2 Unicode
catalog; UTF-8 client map names and player names are decoded before formatting.
In particular, the waiting-room refresh no longer calls Python 2 `str()` on
Unicode roster text. Stock Scaleform UI retains the client's language.

The waiting room uses the packaged `system/fonts/offline_lan_cjk.font` in both
languages so Chinese player names also work with English labels. It requests
Windows Microsoft YaHei at size 16 without a pre-generated Latin-only atlas.
The [BigWorld Client Programming Guide, Fonts](https://howarduong.github.io/github.io/doc/html/client_programming_guide/ch18.html)
documents dynamic glyph caching, installed TrueType fonts and CJK font support.
This is engine documentation, not proof of #1513 native rendering. No font
binary is redistributed. The font is assigned before text; load errors reach
the existing session fallback to the stock training window.

Local regression coverage checks launcher environment propagation, translated
host/guest labels, Unicode names, map wire identity, denial notifications and
catalog formatting. The available loose client files did not pass
`tools/inspect_client.py` (missing version.xml, paths.xml and the client package
layout); they are not a newly verified complete #1513 resource set. Exact
Windows #1513 acceptance must still check font availability, Chinese glyphs,
notification rendering and panel clipping at supported resolutions, in both
launcher languages. A Chinese stock garage alone does not validate GUI.Text.
