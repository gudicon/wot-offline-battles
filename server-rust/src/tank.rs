//! Explicit resource-backed development tank sessions. No native worker.
use crate::{
    assets::MapIdentity,
    chassis::NormalPolicy,
    collision::{CollisionScene, Trace},
    copied_suspension, critical, destructibles,
    geometry::Vec3,
    hull_contact::{self, Shape},
    machine::{Budgets, WHEEL_COUNT, WheelMemory},
    material_settings::{GroundOwner, SceneGroundQueries},
    mobility::{Mobility, Speed, Traverse},
    physics::CompressionLaw,
    physics_runtime::RuntimeParameters,
    ram::Touch,
    scenery_contact::{self, Extents},
    selected_machine::{Input, SelectedMachine, WorldSettings},
    selected_mode::{ConstructionInput, DynamicsInput, SelectedConstruction, WheelPhaseSettings},
    shot_geometry::Pose,
    siege,
    vehicle::Selection,
    vehicle_modes::DescriptorGeometry,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read},
    sync::Arc,
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Initial {
    pub construction: ConstructionInput,
    pub dynamics: DynamicsInput,
    pub category_factors: [f32; 3],
    pub contact_report_groups: [usize; WHEEL_COUNT],
    pub joint_report_groups: [usize; WHEEL_COUNT],
    pub report_group_count: usize,
    pub wheel_memory: [WheelMemory; WHEEL_COUNT],
    pub slope_cache: f32,
    pub accepted_frames: u64,
    pub static_normal_policy: NormalPolicy,
    pub substeps: u32,
    pub first_iterations: u32,
    pub total_iterations: u32,
    pub engine_enabled: bool,
}

/// A configured mode and explicit controlled lifecycle state. This file is not
/// a capture of a complete retail vehicle and never fills missing coefficients.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub format: String,
    pub client_build: String,
    pub state_scope: String,
    pub map_identity: MapIdentity,
    pub selection: Selection,
    pub mode: Value,
    pub normal_mode: Value,
    pub runtime: Value,
    pub reduce_uniform_grounds: bool,
    /// Loader boxes of the selected chassis and hull, for scenery contact.
    pub geometry: DescriptorGeometry,
    /// Authored speed limits. Without them a tank breaks only what its present
    /// speed can, never what it leans on from rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<Limits>,
    /// How far springs compress at a given mass. A profile without it carries
    /// its bare vehicle only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compression: Option<CompressionLaw>,
    pub initial: Initial,
    pub step_us: u64,
    pub max_steps_per_tick: u32,
    pub budgets: Budgets,
}

/// Descriptor limits: speeds in m/s and chassis traverse in rad/s.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub forward: f64,
    pub backward: f64,
    pub traverse: f64,
}

/// What the devices of one tank change in its body, joined when it is taken.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Build {
    /// Complete mass with every mounted device.
    pub mass_kg: f64,
    /// Health factors of reinforced modules.
    #[serde(default)]
    pub health: BTreeMap<critical::Extra, f64>,
}

#[derive(Clone)]
pub struct Template {
    /// Source of a heavier body.
    definition: Arc<Definition>,
    pub map_identity: MapIdentity,
    pub selection: Selection,
    model_origin_from_core: [f32; 3],
    presentation_stabilized: bool,
    machine: SelectedMachine<SceneGroundQueries>,
    traverse: Traverse,
    speed: Speed,
    extents: Extents,
    /// Lowest chassis and highest hull point above the model origin.
    heights: [f64; 2],
    limits: Option<Limits>,
    mass_kg: f64,
    step_us: u64,
    max_steps_per_tick: u32,
    budgets: Budgets,
}

impl Definition {
    pub fn read(mut source: impl Read) -> io::Result<Self> {
        let mut bytes = Vec::new();
        source.by_ref().take(1_048_577).read_to_end(&mut bytes)?;
        if bytes.len() > 1_048_576 {
            return Err(io::Error::other("tank profile exceeds resource limit"));
        }
        serde_json::from_slice(&bytes).map_err(io::Error::other)
    }

    /// The same controlled vehicle with its model origin at another pose.
    pub fn placed(mut self, pose: Pose) -> Result<Self, String> {
        let origin = crate::model_origin::from_configured_modes(&self.normal_mode, &self.mode)
            .map_err(|e| format!("model origin: {e:?}"))?;
        let basis = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]].map(|axis| pose.vector(Vec3(axis)));
        let offset = (0..3).fold(Vec3::default(), |sum, row| {
            sum + basis[row] * f64::from(origin[row])
        });
        let construction = &mut self.initial.construction;
        let center = (pose.position - offset).0.map(|value| value as f32);
        construction.core_motion.basis = basis.map(|row| row.0.map(|value| value as f32));
        construction.core_motion.center = center;
        construction.motor_motion.center = center;
        Ok(self)
    }

    /// The same vehicle at another mass: core and wheel bodies with their
    /// inertia, and the springs which the profile derived from its mass.
    fn loaded(&self, mass_kg: f64) -> Result<Self, String> {
        let law = self.compression.ok_or("profile has no compression law")?;
        let mut result = self.clone();
        for mode in [&mut result.mode, &mut result.normal_mode] {
            let number = |value: &Value| value.as_f64().ok_or("missing chassis setting");
            let mass = mass_kg * 0.001;
            let clearance = number(&mode["chassis"]["clearance"])?;
            let share = number(&mode["chassis"]["chassisMassFraction"])?;
            let [stiffness, damping] =
                copied_suspension::springs(mass_kg, clearance, law.ratio(mass_kg));
            mode["fullMass"] = json!(mass);
            mode["chassis"]["chassisMass"] = json!(mass * share);
            mode["chassis"]["stiffness0"] = json!(stiffness);
            mode["chassis"]["damping"] = json!(damping);
        }
        Ok(result)
    }

    pub fn build(&self) -> Result<Template, String> {
        if self.format != "wot-selected-tank-profile-v1"
            || self.client_build != crate::CLIENT_BUILD
            || self.state_scope != "controlled_development_scenario"
            || self.step_us == 0
            || self.step_us > 1_000_000
            || self.max_steps_per_tick == 0
            || self.max_steps_per_tick > 1024
        {
            return Err("invalid development tank profile".into());
        }
        self.map_identity.validate().map_err(str::to_owned)?;
        if self.selection.vehicle.is_empty() {
            return Err("missing selected tank identity".into());
        }
        let (runtime, globals) = RuntimeParameters::read_live_dynamics(
            serde_json::to_vec(&self.runtime)
                .map_err(|e| e.to_string())?
                .as_slice(),
        )
        .map_err(|e| e.to_string())?;
        let mut mode = self.mode.clone();
        let mut normal = self.normal_mode.clone();
        if self.reduce_uniform_grounds {
            if runtime.group_count() != 1 {
                return Err("uniform reduction requires one captured group".into());
            }
            for cfg in [&mut mode, &mut normal] {
                cfg["chassis"]["grounds"] =
                    crate::development_grounds::uniform_single_group(&cfg["chassis"]["grounds"])
                        .map_err(|e| format!("uniform ground reduction: {e:?}"))?;
            }
        }
        let initial = &self.initial;
        // Every link turns the shaft about the world's X axis. A shaft which
        // starts at another heading picks up a growing sideways spin.
        let mut bodies = initial.construction.clone();
        bodies.motor_motion.basis = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        let construction = SelectedConstruction::read(
            &mode,
            runtime,
            GroundOwner::native_initial(),
            initial.category_factors,
            SceneGroundQueries,
            bodies,
        )
        .map_err(|e| format!("selected construction: {e:?}"))?;
        let world = WorldSettings::new(
            initial.substeps,
            initial.first_iterations,
            initial.total_iterations,
        )
        .map_err(|e| format!("world header: {e:?}"))?;
        let mut machine = SelectedMachine::build(
            &construction,
            &normal,
            Input {
                wheel_phase: WheelPhaseSettings {
                    joint_report_groups: initial.joint_report_groups,
                    joint_limit_deadzone: globals.joint_limit_deadzone,
                },
                dynamics: initial.dynamics.clone(),
                chassis_runtime: globals.chassis,
                contact_report_groups: initial.contact_report_groups,
                report_group_count: initial.report_group_count,
                wheel_memory: initial.wheel_memory,
                slope_cache: initial.slope_cache,
                accepted_frames: initial.accepted_frames,
                squared_alignment_threshold: globals.squared_alignment_threshold,
                static_normal_policy: initial.static_normal_policy,
                force_wheel_lock: globals.force_wheel_lock,
                world,
            },
        )
        .map_err(|e| format!("selected machine: {e:?}"))?;
        machine
            .set_engine_enabled(initial.engine_enabled)
            .map_err(|e| format!("engine command: {e:?}"))?;
        world
            .time_steps(self.step_us as f32 / 1_000_000.)
            .map_err(|e| format!("tank timestep: {e:?}"))?;
        Ok(Template {
            definition: Arc::new(self.clone()),
            map_identity: self.map_identity.clone(),
            selection: self.selection.clone(),
            model_origin_from_core: crate::model_origin::from_configured_modes(&normal, &mode)
                .map_err(|e| format!("model origin: {e:?}"))?,
            presentation_stabilized: mode["enableSabilization"]
                .as_bool()
                .ok_or("missing configured enableSabilization")?,
            speed: Speed::read(&machine),
            traverse: Traverse::read(&mut machine),
            machine,
            extents: Extents::from_geometry(&self.geometry)?,
            heights: [
                f64::from(self.geometry.chassis_bounds[0][1]),
                f64::from(self.geometry.hull_position[1])
                    + f64::from(self.geometry.hull_bounds[1][1]),
            ],
            limits: self.limits,
            mass_kg: mode["fullMass"].as_f64().ok_or("missing fullMass")? * 1000.,
            step_us: self.step_us,
            max_steps_per_tick: self.max_steps_per_tick,
            budgets: self.budgets,
        })
    }
}

impl Template {
    /// This vehicle with the body of its mounted devices.
    pub fn with_build(&self, build: &Build) -> Result<Self, &'static str> {
        let mass_kg = build.mass_kg;
        let sound = mass_kg > 0.
            && mass_kg <= 1_000_000.
            && build
                .health
                .iter()
                .all(|(name, factor)| !name.is_crew() && (1. ..=10.).contains(factor));
        sound.then_some(()).ok_or("invalid_tank_build")?;
        if (mass_kg - self.mass_kg).abs() < 1e-6 {
            return Ok(self.clone());
        }
        self.definition
            .loaded(mass_kg)
            .and_then(|definition| definition.build())
            .map_err(|_| "tank_profile_cannot_carry_devices")
    }

    pub fn has_limits(&self) -> bool {
        self.limits.is_some()
    }

    pub fn start(&self, owner: u64, generation: u64) -> Session {
        let mut template = self.clone();
        // Admission starts with an explicit neutral command; a resource's
        // prior scripted request is never a new owner's keyboard input.
        template.machine.dynamics.input.requested = 0;
        Session {
            template,
            owner,
            generation,
            input_sequence: 0,
            applied_sequence: 0,
            aim_sequence: 0,
            gun_angles: None,
            gun: None,
            time_us: 0,
            debt_us: 0,
            fault: None,
            destroyed: false,
            signals: 0,
            held: false,
            engine_requested: self.machine.dynamics.drive.motor.motor.enabled,
            thrown: [false; 2],
            met_scenery: false,
            landing: 0.,
            submerged: false,
            mobility: Mobility::default(),
            speed: [1.; 2],
            siege: None,
            arc: None,
            laying: None,
            rotation: 1.,
        }
    }
}

/// How long a turning hull needs to stop after its tracks are released.
const TURN_BRAKING_SECONDS: f64 = 0.15;

/// Cosine of the steepest lean of a hull, 50 degrees.
const TIPPING_COSINE: f64 = 0.642_787_609_686_539_3;
/// The ground under a landing hull lies within this distance of its core.
const LANDING_REACH: f64 = 5.;

pub struct Session {
    template: Template,
    pub owner: u64,
    pub generation: u64,
    input_sequence: u64,
    applied_sequence: u64,
    aim_sequence: u64,
    gun_angles: Option<[f64; 2]>,
    gun: Option<crate::gun::State>,
    time_us: u64,
    debt_us: u64,
    fault: Option<String>,
    destroyed: bool,
    /// Movement keys of the player, and whether the countdown keeps them back.
    signals: u32,
    held: bool,
    /// Engine command which returns once the drive works again.
    engine_requested: bool,
    /// Broken left and right track.
    thrown: [bool; 2],
    /// Scenery stopped a closing hull during the last tick.
    met_scenery: bool,
    /// Hardest landing since the battle asked last.
    landing: f64,
    /// Nobody fires a gun under water.
    submerged: bool,
    mobility: Mobility,
    /// Present multipliers of the speed limits; a stun and siege mode change them.
    speed: [f64; 2],
    siege: Option<siege::State>,
    /// Yaw limits of a gun whose hull turns by itself behind the sight.
    arc: Option<[f64; 2]>,
    laying: Option<siege::Laying>,
    /// Present crew multiplier of the chassis traverse.
    rotation: f64,
}

impl Session {
    fn check_owner(&self, player: u64, generation: u64) -> Result<(), &'static str> {
        if player != self.owner {
            return Err("tank_not_owned");
        }
        if generation != self.generation {
            return Err("stale_tank_generation");
        }
        if self.fault.is_some() {
            return Err("tank_faulted");
        }
        if self.destroyed {
            return Err("tank_destroyed");
        }
        Ok(())
    }

    pub fn configure_gun(
        &mut self,
        player: u64,
        generation: u64,
        selection: &Selection,
        definition: &crate::gun::Definition,
    ) -> Result<(), &'static str> {
        self.check_owner(player, generation)?;
        if selection != &self.template.selection {
            return Err("gun_selection_mismatch");
        }
        if self.gun.is_some() {
            return Err("gun_already_configured");
        }
        self.gun = Some(definition.build()?);
        Ok(())
    }

    /// Join the crew's driving factors, once with the crew's gun.
    pub fn crew_mobility(&mut self, mobility: &Mobility) {
        self.mobility = mobility.clone();
        self.template.machine.materials.rolling_factor = mobility.resistance as f32;
        self.turn_with(mobility.rotation(|_| false));
    }

    fn turn_with(&mut self, rotation: f64) {
        self.rotation = rotation;
        self.template
            .traverse
            .apply(&mut self.template.machine, rotation);
    }

    /// Chassis traverse of the descriptor with the present crew.
    fn traverse_limit(&self, limits: Limits) -> f64 {
        limits.traverse * self.rotation
    }

    pub fn gun_setting(
        &mut self,
        player: u64,
        generation: u64,
        setting: crate::gun::Setting,
        intuition: bool,
    ) -> Result<bool, &'static str> {
        self.check_owner(player, generation)?;
        self.gun
            .as_mut()
            .ok_or("gun_not_configured")?
            .apply(setting, intuition)
    }

    pub fn gun_state(&self) -> Option<&crate::gun::State> {
        self.gun.as_ref()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fire(
        &mut self,
        player: u64,
        generation: u64,
        request_id: u64,
        selected: usize,
        trigger: crate::gun::Trigger,
        sample: crate::dispersion::Sample,
        projectiles: &mut crate::projectile::Projectiles,
    ) -> Result<crate::gun::Shot, &'static str> {
        self.check_owner(player, generation)?;
        if self.submerged {
            return Err("tank_submerged");
        }
        let range_origin = self.model_position();
        let issuer = crate::gun::Issuer {
            owner: player,
            generation,
            request_id,
        };
        self.gun.as_mut().ok_or("gun_not_configured")?.fire(
            projectiles,
            issuer,
            selected,
            trigger,
            sample,
            range_origin,
        )
    }

    /// Lay the rest of a running burst along the present gun ray.
    pub fn follow_burst(&mut self, trigger: crate::gun::Trigger) {
        if let Some(gun) = &mut self.gun {
            gun.follow(trigger);
        }
    }

    /// Launch the next due round of a running burst from the present pose.
    pub fn continue_burst(
        &mut self,
        random: &mut crate::dispersion::Random,
        projectiles: &mut crate::projectile::Projectiles,
    ) -> Option<crate::gun::Shot> {
        let range_origin = self.model_position();
        let gun = self.gun.as_mut().filter(|gun| gun.burst_due())?;
        gun.fire_due(projectiles, random.sample(), range_origin)
    }

    /// The presented Vehicle position: the model origin of the current core.
    fn model_position(&self) -> Vec3 {
        self.model_origin(self.template.machine.state.bodies[0].frame.basis)
    }

    /// Trusted LAN input from the exact client's speed/limit-owned rotator.
    /// This records measured relative angles, not an independently simulated
    /// gun or admission of a fire intent.
    pub fn aim(
        &mut self,
        player: u64,
        generation: u64,
        sequence: u64,
        angles: [f64; 2],
    ) -> Result<(), &'static str> {
        if player != self.owner {
            return Err("tank_not_owned");
        }
        if generation != self.generation {
            return Err("stale_tank_generation");
        }
        if sequence == 0 || sequence <= self.aim_sequence {
            return Err("stale_tank_aim");
        }
        if !angles.iter().all(|angle| angle.is_finite()) {
            return Err("invalid_tank_aim");
        }
        if self.fault.is_some() {
            return Err("tank_faulted");
        }
        self.gun_angles = Some(angles);
        self.aim_sequence = sequence;
        Ok(())
    }

    pub fn input(
        &mut self,
        player: u64,
        generation: u64,
        sequence: u64,
        signals: u32,
        engine_enabled: bool,
    ) -> Result<(), &'static str> {
        if player != self.owner {
            return Err("tank_not_owned");
        }
        if generation != self.generation {
            return Err("stale_tank_generation");
        }
        if sequence == 0 || sequence <= self.input_sequence {
            return Err("stale_tank_input");
        }
        if self.destroyed {
            return Err("tank_destroyed");
        }
        // PlayerAvatar.moveVehicle flags: four directions, then cruise control.
        if signals & !0x3f != 0 {
            return Err("unsupported_tank_controls");
        }
        if self.fault.is_some() {
            return Err("tank_faulted");
        }
        let drivable = self.drivable();
        self.template
            .machine
            .set_engine_enabled(engine_enabled && drivable)
            .map_err(|_| "engine_command_failed")?;
        self.engine_requested = engine_enabled;
        self.signals = signals;
        self.steer();
        self.input_sequence = sequence;
        Ok(())
    }

    fn steer(&mut self) {
        let switching = self.siege.is_some_and(|siege| siege.switching());
        let signals = match self.signals {
            _ if self.held || switching => 0,
            0 => self.autorotation(),
            signals => signals,
        };
        let input = &mut self.template.machine.dynamics.input;
        input.requested = signals & 0xf;
        input.cruise = signals >> 4;
    }

    /// `_local_autorotation_turn`: an idle hull turns until its gun bears. It ends
    /// the turn early by what it still turns while it brakes.
    fn autorotation(&self) -> u32 {
        let laying = self.laying.filter(|laying| laying.turns);
        let (Some([low, high]), Some(laying)) = (self.arc, laying) else {
            return 0;
        };
        let Ok([yaw, _]) = self.pose().local_angles(laying.direction) else {
            return 0;
        };
        let rate = self.template.machine.state.bodies[0].angular_velocity[1];
        let ahead = yaw - f64::from(rate) * TURN_BRAKING_SECONDS;
        if yaw < low && ahead < low {
            4
        } else if yaw > high && ahead > high {
            8
        } else {
            0
        }
    }

    /// Join what the mounted gun asks of its hull.
    pub fn mount_hull(&mut self, arc: Option<[f64; 2]>, siege: Option<siege::Definition>) {
        self.arc = arc;
        self.siege = siege.map(siege::State::new);
    }

    /// Where the gun should point; None leaves the hull alone.
    pub fn lay(&mut self, laying: Option<siege::Laying>) {
        self.laying = laying;
    }

    pub fn siege(&self) -> Option<&siege::State> {
        self.siege.as_ref()
    }

    pub fn request_siege(
        &mut self,
        enabled: bool,
        critical: &critical::State,
    ) -> Result<(), &'static str> {
        let engine = critical::Extra::Engine;
        let siege = self.siege.as_mut().ok_or("vehicle_without_siege_mode")?;
        siege.request(
            enabled,
            critical.is_damaged(engine),
            critical.is_destroyed(engine),
        )
    }

    /// Steer what follows the sight by itself, before every physical step.
    fn follow_sight(&mut self) {
        if self.siege.is_none() && self.arc.is_none() {
            return;
        }
        if let Some(siege) = &mut self.siege {
            siege.advance(self.template.step_us);
        }
        self.steer();
        let locked = self.siege.is_some_and(|siege| siege.switching());
        let planner = &mut self.template.machine.dynamics.drive.controller.planner;
        for (side, thrown) in self.thrown.into_iter().enumerate() {
            planner.sides[side].brake_flag = thrown || locked;
            planner.brake_latched[side] &= thrown || locked;
        }
        self.lean();
    }

    /// The lean which the suspension adds now; positive lowers the nose.
    pub fn present_lean(&self) -> f64 {
        // The native correction has the opposite sign of the client's pitch.
        -f64::from(self.template.machine.dynamics.parent.aiming.correction)
    }

    /// Give the audited wheel correction the hull which the gun needs.
    fn lean(&mut self) {
        let Some(siege) = self.siege else { return };
        let wanted = self
            .laying
            .filter(|_| siege.enabled())
            .and_then(|laying| self.pose().local_angles(laying.direction).ok());
        let present = self.present_lean();
        let input = &mut self.template.machine.dynamics.parent.input.aiming;
        input.pitch_active = wanted.is_some();
        input.correction_enabled = wanted.is_some();
        let Some([_, pitch]) = wanted else { return };
        let turn = siege.definition().lean_for(pitch + present) - present;
        let (sine, cosine) = turn.sin_cos();
        let [right, up, forward] = self.template.machine.state.bodies[0]
            .frame
            .basis
            .map(|row| Vec3(row.map(f64::from)));
        input.target = [
            right,
            up * cosine + forward * sine,
            forward * cosine - up * sine,
        ]
        .map(|row| row.0.map(|value| value as f32));
    }

    /// Stand still, and move by the keys held then once this ends.
    pub fn hold(&mut self, held: bool) {
        if self.held != held && !self.destroyed {
            self.held = held;
            self.steer();
        }
    }

    /// Preserve all accumulated time and held input. A failed frame stays local
    /// to this tank and publishes a terminal fault; room time and peers continue.
    pub fn advance(&mut self, scene: &mut CollisionScene, elapsed_us: u64) -> Option<String> {
        self.owe(elapsed_us);
        for _ in 0..self.template.max_steps_per_tick {
            if !self.due() {
                break;
            }
            if let Some(reason) = self.step(scene) {
                return Some(reason);
            }
        }
        None
    }

    fn owe(&mut self, elapsed_us: u64) {
        self.met_scenery = false;
        if self.fault.is_none() {
            if let Some(gun) = &mut self.gun {
                gun.advance(elapsed_us);
            }
            self.debt_us = self.debt_us.saturating_add(elapsed_us);
        }
    }

    fn due(&self) -> bool {
        self.fault.is_none() && self.debt_us >= self.template.step_us
    }

    /// The hull and its drive as the crush gate sees them.
    fn crushing_hull(&self) -> destructibles::Hull {
        let body = self.scenery_body();
        let Extents {
            half_width,
            back,
            front,
        } = body.extents;
        let [low, high] = self.template.heights;
        let [right, up, forward] = body.basis;
        let signals = self.template.machine.dynamics.input.requested;
        let turning = signals & 12 != 0;
        let drive = self
            .template
            .limits
            .filter(|_| signals != 0 && self.drivable())
            .map(|limits| {
                let along = match signals & 3 {
                    0 => 0.,
                    bits if bits & 2 != 0 => limits.backward,
                    _ => limits.forward,
                };
                let corner = if turning {
                    self.traverse_limit(limits) * half_width.hypot(back.max(front))
                } else {
                    0.
                };
                let side = if signals & 2 != 0 { -1. } else { 1. };
                destructibles::Drive {
                    speed: along.max(corner),
                    direction: (!turning).then(|| forward * side),
                }
            });
        destructibles::Hull {
            shape: destructibles::OrientedBox {
                center: body.origin + up * ((low + high) * 0.5) + forward * ((front - back) * 0.5),
                half_axes: [
                    right * half_width,
                    up * ((high - low) * 0.5),
                    forward * ((front + back) * 0.5),
                ],
            },
            travel: self.velocity() * (self.template.step_us as f64 / 1e6),
            mass_kg: self.template.mass_kg,
            speed: body.velocity[0].hypot(body.velocity[1]),
            drive,
        }
    }

    fn step(&mut self, scene: &mut CollisionScene) -> Option<String> {
        self.follow_sight();
        let airborne = !self.grounded();
        let velocity = self.velocity();
        scene.crush(&self.crushing_hull());
        if let Err(error) = self.template.machine.advance(
            scene,
            self.template.step_us as f32 / 1_000_000.,
            self.template.budgets,
        ) {
            let reason = format!("{error:?}");
            self.fault = Some(reason.clone());
            return Some(reason);
        }
        if airborne && self.grounded() {
            self.landing = self.landing.max(self.impact_speed(scene, velocity));
        }
        let seconds = self.template.step_us as f64 / 1e6;
        if let Some(response) = scenery_contact::resolve(scene, &self.scenery_body(), seconds) {
            self.met_scenery |= response.delta_velocity != [0.; 2];
            self.respond(response);
        }
        self.keep_upright();
        self.debt_us -= self.template.step_us;
        self.time_us += self.template.step_us;
        self.applied_sequence = self.input_sequence;
        None
    }

    /// Stop at wreckage which nobody can push. A hull which it fell on gets out
    /// at the pace of `scenery_contact`, not in one leap.
    fn meet_debris(&mut self, shape: Shape, debris: &hull_contact::Body) {
        let hull = self.hull(shape);
        if !near(&hull, debris) {
            return;
        }
        let Some([mut response, _]) = hull_contact::resolve(&hull, debris) else {
            return;
        };
        let seconds = self.template.step_us as f64 / 1e6;
        let reach = hull.velocity[0].hypot(hull.velocity[1]) * seconds + scenery_contact::RECOVERY;
        let way = response.correction[0].hypot(response.correction[1]);
        if way > reach {
            response.correction = response.correction.map(|axis| axis * reach / way);
        }
        self.met_scenery |= response.delta_velocity != [0.; 2];
        self.respond(response);
    }

    fn grounded(&self) -> bool {
        let wheels = &self.template.machine.state.wheels;
        wheels.iter().any(|wheel| wheel.contact.is_some())
    }

    /// `landing_impact_speed`: how fast the hull met the ground under it. The
    /// source falls back to the vertical speed where it knows no normal.
    fn impact_speed(&self, scene: &CollisionScene, velocity: Vec3) -> f64 {
        let center = Vec3(
            self.template.machine.state.bodies[0]
                .frame
                .center
                .map(f64::from),
        );
        let normal = match scene.vehicle_raycast(center, center - Vec3([0., LANDING_REACH, 0.])) {
            Ok(Trace::Hit { hit }) => hit.normal(),
            _ => Vec3([0., 1., 0.]),
        };
        (-velocity.dot(normal)).max(0.)
    }

    pub fn take_landing(&mut self) -> f64 {
        std::mem::take(&mut self.landing)
    }

    pub fn submerge(&mut self, submerged: bool) {
        self.submerged = submerged;
    }

    fn scenery_body(&self) -> scenery_contact::Body {
        let basis = self.presentation_basis();
        let core = &self.template.machine.state.bodies[0];
        scenery_contact::Body {
            origin: self.model_origin(basis),
            basis: basis.map(|row| Vec3(row.map(f64::from))),
            velocity: [0, 2].map(|axis| f64::from(core.linear_velocity[axis])),
            yaw_rate: f64::from(core.angular_velocity[1]),
            extents: self.template.extents,
        }
    }

    fn hull(&self, shape: Shape) -> hull_contact::Body {
        let pose = self.pose();
        let immovable = self.fault.is_some();
        let [x, _, z] = self.template.machine.state.bodies[0]
            .linear_velocity
            .map(f64::from);
        hull_contact::Body {
            position: pose.position.0,
            yaw: pose.yaw,
            velocity: if immovable { [0.; 2] } else { [x, z] },
            mass: if immovable {
                f64::INFINITY
            } else {
                self.template.mass_kg
            },
            shape,
        }
    }

    /// Translate the complete vehicle: core, wheels and additional helper. The
    /// motor body carries only drivetrain rotation.
    fn respond(&mut self, response: hull_contact::Response) {
        let machine = &mut self.template.machine;
        let helper = machine.dynamics.parent.additional.helper_index();
        for index in (0..=WHEEL_COUNT).chain([helper]) {
            let body = &mut machine.state.bodies[index];
            for (slot, axis) in [0, 2].into_iter().enumerate() {
                body.frame.center[axis] += response.correction[slot] as f32;
                body.linear_velocity[axis] += response.delta_velocity[slot] as f32;
            }
        }
    }

    /// A rule of our own. Only the wheels of this port stand on the ground, so a
    /// hull on its side would sink through it. A vehicle stops tipping at the
    /// limit and falls back on its tracks.
    fn keep_upright(&mut self) {
        let machine = &mut self.template.machine;
        let helper = machine.dynamics.parent.additional.helper_index();
        let core = &machine.state.bodies[0];
        let up = Vec3(core.frame.basis[1].map(f64::from));
        if up.0[1] >= TIPPING_COSINE {
            return;
        }
        let pivot = Vec3(core.frame.center.map(f64::from));
        // A hull lying exactly on its roof still gets an axis: its own length.
        let level = (up.0[0].powi(2) + up.0[2].powi(2)).sqrt();
        let axis = if level > 1e-6 {
            Vec3([-up.0[2] / level, 0., up.0[0] / level])
        } else {
            Vec3(core.frame.basis[2].map(f64::from))
        };
        let tipping = axis.dot(Vec3(core.angular_velocity.map(f64::from))).min(0.);
        let angle = up.0[1].clamp(-1., 1.).acos() - TIPPING_COSINE.acos();
        let (sine, cosine) = angle.sin_cos();
        let turned =
            |v: Vec3| v * cosine + axis.cross(v) * sine + axis * (axis.dot(v) * (1. - cosine));
        for index in (0..=WHEEL_COUNT).chain([helper]) {
            let body = &mut machine.state.bodies[index];
            let arm = Vec3(body.frame.center.map(f64::from)) - pivot;
            let slowed = axis.cross(arm) * tipping;
            body.frame.center = (pivot + turned(arm)).0.map(|value| value as f32);
            body.frame.basis = body
                .frame
                .basis
                .map(|row| turned(Vec3(row.map(f64::from))).0.map(|value| value as f32));
            for slot in 0..3 {
                body.linear_velocity[slot] -= slowed.0[slot] as f32;
                body.angular_velocity[slot] -= (axis.0[slot] * tipping) as f32;
            }
        }
    }

    pub fn met_scenery(&self) -> bool {
        self.met_scenery
    }

    /// Radius of the tightest turn at the present speed, by its descriptor.
    pub fn turning_radius(&self) -> f64 {
        let traverse = self.traverse();
        if traverse > 0. {
            self.motion_rates()[0].abs() / traverse
        } else {
            0.
        }
    }

    /// Present limit of the hull's yaw rate; zero in an old profile.
    pub fn traverse(&self) -> f64 {
        let limits = self.template.limits;
        limits.map_or(0., |limits| self.traverse_limit(limits))
    }

    /// Half length and half width of the driven footprint.
    pub fn half_extents(&self) -> [f64; 2] {
        let extents = self.template.extents;
        [(extents.front + extents.back) / 2., extents.half_width]
    }

    /// Forward speed limit of the selected vehicle; zero in an old profile.
    pub fn full_speed(&self) -> f64 {
        self.template.limits.map_or(0., |limits| limits.forward)
    }

    /// Whether this hull could drive `reach` metres along another heading.
    pub fn path_clear(&self, scene: &CollisionScene, yaw: f64, reach: f64) -> bool {
        scenery_contact::path_clear(scene, &self.scenery_body(), yaw - self.pose().yaw, reach)
    }

    /// Horizontal speed and yaw rate of the physical core.
    pub fn motion_rates(&self) -> [f64; 2] {
        let body = &self.template.machine.state.bodies[0];
        let [x, _, z] = body.linear_velocity.map(f64::from);
        [x.hypot(z), f64::from(body.angular_velocity[1]).abs()]
    }

    pub fn velocity(&self) -> Vec3 {
        Vec3(
            self.template.machine.state.bodies[0]
                .linear_velocity
                .map(f64::from),
        )
    }

    pub fn gun_angles(&self) -> Option<[f64; 2]> {
        self.gun_angles
    }

    /// Below this engine power the native planner treats the motor as dead.
    fn drivable(&self) -> bool {
        self.thrown == [false; 2]
            && self
                .template
                .machine
                .dynamics
                .drive
                .motor
                .motor
                .power_factor
                >= 0.001
    }

    /// What the gunner adds to the chance of the next rounds to hit modules.
    pub fn sharpen(&mut self, device_chance: f64) {
        if let Some(gun) = &mut self.gun {
            gun.sharpen(device_chance);
        }
    }

    /// Follow module and crew state. A broken track sets the native side brake
    /// flag and the engine takes the native power factor; the native planner
    /// then stops the motor itself, so its return is commanded here.
    pub fn impair(&mut self, state: &critical::State, factors: &critical::Factors) {
        if self.fault.is_some() || self.destroyed {
            return;
        }
        let (shares, reload) = self.siege.map_or(([1.; 2], 1.), |siege| siege.factors());
        if let Some(gun) = &mut self.gun {
            gun.impair(
                factors.reload * reload,
                state.is_destroyed(critical::Extra::Gun),
            );
        }
        let was_drivable = self.drivable();
        let drive = &mut self.template.machine.dynamics.drive;
        self.thrown = [critical::Extra::LeftTrack, critical::Extra::RightTrack]
            .map(|track| state.is_destroyed(track));
        let planner = &mut drive.controller.planner;
        for (side, thrown) in self.thrown.into_iter().enumerate() {
            planner.sides[side].brake_flag = thrown;
            planner.brake_latched[side] &= thrown;
        }
        drive.motor.motor.power_factor = factors.mobility as f32;
        let rotation = self.mobility.rotation(|name| state.is_out(name)) * factors.traverse;
        if rotation != self.rotation {
            self.turn_with(rotation);
        }
        let speed = shares.map(|share| share * factors.speed);
        if speed != self.speed {
            self.speed = speed;
            self.template
                .speed
                .apply(&mut self.template.machine, self.speed);
        }
        if !was_drivable && self.drivable() && self.engine_requested {
            if let Err(error) = self.template.machine.set_engine_enabled(true) {
                self.fault = Some(format!("{error:?}"));
            }
        }
    }

    /// Stop driving after destruction. The wreck remains a physical body.
    pub fn disable(&mut self) {
        self.destroyed = true;
        if let Some(gun) = &mut self.gun {
            gun.cancel_burst();
        }
        self.template.machine.dynamics.input.requested = 0;
        if self.fault.is_none() {
            if let Err(error) = self.template.machine.set_engine_enabled(false) {
                self.fault = Some(format!("{error:?}"));
            }
        }
    }

    fn presentation_basis(&self) -> [[f32; 3]; 3] {
        // #1513 f56c42..f56c70 selects helper +0x880 or core +0x308
        // under the current mode's enableSabilization flag. Translation and
        // speed getters retain the physical core; this is output orientation.
        let machine = &self.template.machine;
        let index = if self.template.presentation_stabilized {
            machine.dynamics.parent.additional.helper_index()
        } else {
            0
        };
        machine.state.bodies[index].frame.basis
    }

    /// The presented Vehicle pose, exactly as the client derives it.
    pub fn pose(&self) -> Pose {
        let basis = self.presentation_basis();
        Pose::from_basis(self.model_origin(basis), basis)
    }

    fn model_origin(&self, basis: [[f32; 3]; 3]) -> Vec3 {
        let center = self.template.machine.state.bodies[0].frame.center;
        let origin = self.template.model_origin_from_core;
        Vec3(std::array::from_fn(|axis| {
            f64::from(center[axis])
                + (0..3)
                    .map(|row| f64::from(origin[row]) * f64::from(basis[row][axis]))
                    .sum::<f64>()
        }))
    }

    fn track_scroll(&self) -> [f32; 2] {
        let machine = &self.template.machine;
        crate::track_scroll::speeds(
            machine.state.bodies[0].frame.basis[0],
            std::array::from_fn(|wheel| machine.state.bodies[wheel + 1].angular_velocity),
            machine.settings.wheels[0].spring.radius,
        )
    }

    /// Presentation-only motion of a vehicle which no client controls.
    pub fn motion(&self) -> Value {
        json!({"physics_time_us":self.time_us,"track_scroll":self.track_scroll(),
            "engine_enabled":self.template.machine.dynamics.drive.motor.motor.enabled,
            "siege":self.siege.map(|siege| siege.wire()),
            "status":self.status()})
    }

    fn status(&self) -> &'static str {
        if self.fault.is_some() {
            "faulted"
        } else {
            "active"
        }
    }

    pub fn snapshot(&self) -> Value {
        let machine = &self.template.machine;
        let body = &machine.state.bodies[0];
        json!({"id":1,"generation":self.generation,"owner_id":self.owner,
            "selection":self.template.selection,"map_identity":self.template.map_identity,
            "physics_time_us":self.time_us,"pending_time_us":self.debt_us,
            "input_sequence":self.applied_sequence,"engine_enabled":machine.dynamics.drive.motor.motor.enabled,
            "aim_sequence":self.aim_sequence,"gun_angles":self.gun_angles,
            "gun_state":self.gun,
            "siege":self.siege.map(|siege| siege.wire()),
            "center":body.frame.center,"basis":body.frame.basis,
            "presentation_basis":self.presentation_basis(),
            "model_origin_from_core":self.template.model_origin_from_core,
            "linear_velocity":body.linear_velocity,"angular_velocity":body.angular_velocity,
            "track_scroll":self.track_scroll(),
            "status":self.status()})
    }
}

/// Advance all vehicles in lockstep and resolve their hull contacts after every
/// physical step, so a contact never depends on room tick cadence. A faulted
/// vehicle keeps its last pose and becomes an immovable obstacle. Returns each
/// vehicle's new terminal fault. `contact` sees every step's touching hulls
/// before their response, by their places in `sessions`; a pair which it saw
/// once is reported again with None when it came apart. `debris` lies still;
/// each piece names the place of the wreck which it came from and passes.
pub fn advance_together(
    sessions: &mut [(&mut Session, Shape)],
    debris: &[(usize, hull_contact::Body)],
    touching: &mut BTreeSet<[usize; 2]>,
    scene: &mut CollisionScene,
    elapsed_us: u64,
    mut contact: impl FnMut([usize; 2], Option<Touch>),
) -> Vec<Option<String>> {
    let mut faults = vec![None; sessions.len()];
    let mut steps = 0;
    for (session, _) in sessions.iter_mut() {
        session.owe(elapsed_us);
        steps = steps.max(session.template.max_steps_per_tick);
    }
    for _ in 0..steps {
        let mut moved = false;
        for ((session, _), fault) in sessions.iter_mut().zip(&mut faults) {
            if session.due() {
                moved = true;
                if let Some(reason) = session.step(scene) {
                    *fault = Some(reason);
                }
            }
        }
        if !moved {
            break;
        }
        for (place, piece) in debris {
            for (index, (session, shape)) in sessions.iter_mut().enumerate() {
                if index != *place {
                    session.meet_debris(*shape, piece);
                }
            }
        }
        let mut bodies: Vec<_> = sessions
            .iter()
            .map(|(session, shape)| session.hull(*shape))
            .collect();
        for second in 1..sessions.len() {
            for first in 0..second {
                let pair = [first, second];
                let response = near(&bodies[first], &bodies[second])
                    .then(|| hull_contact::resolve(&bodies[first], &bodies[second]))
                    .flatten();
                let Some([a, b]) = response else {
                    if touching.remove(&pair) {
                        contact(pair, None);
                    }
                    continue;
                };
                touching.insert(pair);
                let touch = Touch {
                    bodies: pair.map(|index| bodies[index]),
                    poses: pair.map(|index| sessions[index].0.pose()),
                };
                contact(pair, Some(touch));
                for (index, response) in [(first, a), (second, b)] {
                    let (session, shape) = &mut sessions[index];
                    session.respond(response);
                    bodies[index] = session.hull(*shape);
                }
            }
        }
    }
    faults
}

/// Whether two hulls are close enough for the exact overlap test.
fn near(a: &hull_contact::Body, b: &hull_contact::Body) -> bool {
    let radius = |body: &hull_contact::Body| body.shape.half_width.hypot(body.shape.half_length);
    let offset = [0, 2].map(|axis| a.position[axis] - b.position[axis]);
    offset[0].hypot(offset[1]) <= radius(a) + radius(b)
}

#[cfg(test)]
#[path = "tank_handling_tests.rs"]
pub(crate) mod handling_tests;

#[cfg(test)]
#[path = "tank_presentation_tests.rs"]
mod presentation_tests;

#[cfg(test)]
#[path = "tank_contact_tests.rs"]
mod contact_tests;

#[cfg(test)]
#[path = "tank_scenery_tests.rs"]
mod scenery_tests;
