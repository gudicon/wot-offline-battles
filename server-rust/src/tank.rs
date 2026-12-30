//! Explicit resource-backed single-tank development session. No native worker.
use crate::{
    assets::MapIdentity,
    chassis::NormalPolicy,
    collision::CollisionScene,
    machine::{Budgets, WHEEL_COUNT, WheelMemory},
    material_settings::{GroundOwner, SceneGroundQueries},
    physics_runtime::RuntimeParameters,
    selected_machine::{Input, SelectedMachine, WorldSettings},
    selected_mode::{ConstructionInput, DynamicsInput, SelectedConstruction, WheelPhaseSettings},
    vehicle::Selection,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{self, Read};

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
    pub initial: Initial,
    pub step_us: u64,
    pub max_steps_per_tick: u32,
    pub budgets: Budgets,
}

#[derive(Clone)]
pub struct Template {
    pub map_identity: MapIdentity,
    pub selection: Selection,
    model_origin_from_core: [f32; 3],
    presentation_stabilized: bool,
    machine: SelectedMachine<SceneGroundQueries>,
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
        let construction = SelectedConstruction::read(
            &mode,
            runtime,
            GroundOwner::native_initial(),
            initial.category_factors,
            SceneGroundQueries,
            initial.construction.clone(),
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
            map_identity: self.map_identity.clone(),
            selection: self.selection.clone(),
            model_origin_from_core: crate::model_origin::from_configured_modes(&normal, &mode)
                .map_err(|e| format!("model origin: {e:?}"))?,
            presentation_stabilized: mode["enableSabilization"]
                .as_bool()
                .ok_or("missing configured enableSabilization")?,
            machine,
            step_us: self.step_us,
            max_steps_per_tick: self.max_steps_per_tick,
            budgets: self.budgets,
        })
    }
}

impl Template {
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
        }
    }
}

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

    pub fn gun_setting(
        &mut self,
        player: u64,
        generation: u64,
        setting: crate::gun::Setting,
    ) -> Result<(), &'static str> {
        self.check_owner(player, generation)?;
        self.gun
            .as_mut()
            .ok_or("gun_not_configured")?
            .apply(setting)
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
    ) -> Result<(crate::projectile::Flight, u32), &'static str> {
        self.check_owner(player, generation)?;
        let range_origin = self.model_position();
        self.gun.as_mut().ok_or("gun_not_configured")?.fire(
            projectiles,
            player,
            generation,
            request_id,
            selected,
            trigger,
            sample,
            range_origin,
        )
    }

    /// The presented Vehicle position: the model origin of the current core.
    fn model_position(&self) -> crate::geometry::Vec3 {
        let frame = &self.template.machine.state.bodies[0].frame;
        let origin = self.template.model_origin_from_core;
        crate::geometry::Vec3(std::array::from_fn(|axis| {
            f64::from(frame.center[axis])
                + (0..3)
                    .map(|row| f64::from(origin[row]) * f64::from(frame.basis[row][axis]))
                    .sum::<f64>()
        }))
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
        if signals & !0xf != 0 {
            return Err("unsupported_tank_controls");
        }
        if self.fault.is_some() {
            return Err("tank_faulted");
        }
        self.template
            .machine
            .set_engine_enabled(engine_enabled)
            .map_err(|_| "engine_command_failed")?;
        self.template.machine.dynamics.input.requested = signals;
        self.input_sequence = sequence;
        Ok(())
    }

    /// Preserve all accumulated time and held input. A failed frame stays local
    /// to this tank and publishes a terminal fault; room time and peers continue.
    pub fn advance(&mut self, scene: &CollisionScene, elapsed_us: u64) -> Option<String> {
        if self.fault.is_some() {
            return None;
        }
        if let Some(gun) = &mut self.gun {
            gun.advance(elapsed_us);
        }
        self.debt_us = self.debt_us.saturating_add(elapsed_us);
        for _ in 0..self.template.max_steps_per_tick {
            if self.debt_us < self.template.step_us {
                break;
            }
            if let Err(error) = self.template.machine.advance(
                scene,
                self.template.step_us as f32 / 1_000_000.,
                self.template.budgets,
            ) {
                let reason = format!("{error:?}");
                self.fault = Some(reason.clone());
                return Some(reason);
            }
            self.debt_us -= self.template.step_us;
            self.time_us += self.template.step_us;
            self.applied_sequence = self.input_sequence;
        }
        None
    }

    pub fn snapshot(&self) -> Value {
        let machine = &self.template.machine;
        let body = &machine.state.bodies[0];
        // #1513 f56c42..f56c70 selects helper +0x880 or core +0x308
        // under the current mode's enableSabilization flag. Translation and
        // speed getters retain the physical core; this is output orientation.
        let presentation_body = if self.template.presentation_stabilized {
            &machine.state.bodies[machine.dynamics.parent.additional.helper_index()]
        } else {
            body
        };
        let track_scroll = crate::track_scroll::speeds(
            body.frame.basis[0],
            std::array::from_fn(|wheel| machine.state.bodies[wheel + 1].angular_velocity),
            machine.settings.wheels[0].spring.radius,
        );
        json!({"id":1,"generation":self.generation,"owner_id":self.owner,
            "selection":self.template.selection,"map_identity":self.template.map_identity,
            "physics_time_us":self.time_us,"pending_time_us":self.debt_us,
            "input_sequence":self.applied_sequence,"engine_enabled":machine.dynamics.drive.motor.motor.enabled,
            "aim_sequence":self.aim_sequence,"gun_angles":self.gun_angles,
            "gun_state":self.gun,
            "center":body.frame.center,"basis":body.frame.basis,
            "presentation_basis":presentation_body.frame.basis,
            "model_origin_from_core":self.template.model_origin_from_core,
            "linear_velocity":body.linear_velocity,"angular_velocity":body.angular_velocity,
            "track_scroll":track_scroll,
            "status":if self.fault.is_some() {"faulted"} else {"active"}})
    }
}

#[cfg(test)]
#[path = "tank_handling_tests.rs"]
mod handling_tests;

#[cfg(test)]
#[path = "tank_presentation_tests.rs"]
mod presentation_tests;
