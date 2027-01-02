//! Selected TrackChassis callback fields and original-mass gravity owners.
use crate::{
    engine_settings::scalar,
    machine::WHEEL_COUNT,
    solver::{
        Error,
        callbacks::{BrakeFactors, Track, TrackChassis},
    },
};
use serde_json::Value;

/// Unconditional reader store f823b1, consumed through virtual slot +0x20.
/// It counts five axles, not the ten individual track bodies.
pub const LOAD_DIVISOR: u32 = 5;

/// Constructor-owned fields of NEW #1513 chassis/Vehicle modes. The reviewed
/// dictionary readers leave these lanes untouched. This is not a capture of
/// an existing world's effective state or a mode-reconfiguration fallback.
#[derive(Clone, Copy, Debug)]
pub struct ModeConstruction {
    pub joint_offsets: [f32; 5],
    pub load_weights: [f32; 5],
    pub additional: crate::additional_rows::Settings,
}

impl ModeConstruction {
    /// Chassis f8150f..f81545; Tank-mode f9079c..f907de. Similar-looking
    /// swingCompensator Python keys are not read into these native fields.
    pub const fn native_initial() -> Self {
        Self {
            joint_offsets: [10.; 5],
            load_weights: [1.; 5],
            additional: crate::additional_rows::Settings {
                collision_extend: f32::from_bits(0x3e4ccccd),
                stiffness0: 1.,
                stiffness1: 1.,
                damping: 1.,
                max_pitch: f32::from_bits(0x3dcccccd),
                max_roll: 0.,
                restitution: f32::from_bits(0x3f4ccccd),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub gravity: f32,
    pub full_mass: f32,
    pub impulse_gain: f32,
    pub load_gain: f32,
}

/// Effective runtime fields with independent native owners; no image defaults.
#[derive(Clone, Copy, Debug)]
pub struct Runtime {
    /// 0x1a5ba30, consumed at f890f7.
    pub impulse_cap_scale: f32,
    /// Four effective roller globals; Chassis +0x48/4c are derived each phase.
    pub roller_friction: crate::roller_friction::Settings,
    pub brake_factors: BrakeFactors,
}

impl Settings {
    /// Vehicle f84720/53 and Chassis f82681/b8. Required keys narrow separately
    /// to float32 exactly at their reader stores; no coefficient is inferred.
    pub fn read(mode: &Value) -> Result<Self, Error> {
        let chassis = mode.get("chassis").ok_or(Error::MissingMaterial)?;
        Ok(Self {
            gravity: scalar(mode, "gravity")?,
            full_mass: scalar(mode, "fullMass")?,
            impulse_gain: scalar(chassis, "wheelDryFrictionFactor")?,
            load_gain: scalar(chassis, "wheelSinkageResistFactor")?,
        })
    }

    /// Phase-owned current flags and row handles are reset/rebound by machine;
    /// tracks carry explicit report identities and prior publication snapshots.
    pub fn bind(self, runtime: Runtime, tracks: Vec<Track>) -> Result<TrackChassis, Error> {
        if tracks.len() != WHEEL_COUNT {
            return Err(Error::InvalidBody);
        }
        if ![
            runtime.impulse_cap_scale,
            runtime.brake_factors.braked,
            runtime.brake_factors.released,
        ]
        .into_iter()
        .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        runtime.roller_friction.validate()?;
        Ok(TrackChassis {
            owner_mode_0: self.gravity,
            owner_mode_4: self.full_mass,
            load_divisor: LOAD_DIVISOR,
            impulse_cap_scale: runtime.impulse_cap_scale,
            impulse_gain: self.impulse_gain,
            load_gain: self.load_gain,
            // Registration lane only; machine replaces it before grip/rows.
            bound_scale: 1.,
            any_brake: false,
            paired_mode: false,
            brake_factors: runtime.brake_factors.select([false; 2]),
            tracks,
        })
    }

    /// f859ab..de and f8974b..6c follow native force clear. Keep subtraction
    /// from +0 (including its signed-zero behavior), and original body masses.
    /// Motor has no translational gravity; helper is excluded from primary work.
    pub fn gravity_forces(
        self,
        core_mass: f32,
        wheel_masses: [f32; WHEEL_COUNT],
    ) -> Result<Vec<[f32; 3]>, Error> {
        if ![self.gravity, core_mass]
            .into_iter()
            .chain(wheel_masses)
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        let mut forces = Vec::with_capacity(WHEEL_COUNT + 3);
        for mass in [core_mass].into_iter().chain(wheel_masses) {
            let y = 0.0_f32 - (mass * self.gravity);
            if !y.is_finite() {
                return Err(Error::UndefinedResult);
            }
            forces.push([0., y, 0.]);
        }
        forces.extend([[0.; 3]; 2]);
        Ok(forces)
    }
}
