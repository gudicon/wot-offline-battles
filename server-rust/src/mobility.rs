//! Crew effects on driving, applied to an already configured machine.
//!
//! #1513's crew chain scales rolling resistance (`chassis/terrainResistance`)
//! and chassis traverse (`vehicle/rotationSpeed`). The traverse factor enters
//! where `applyRotationAndPowerFactors` puts a mode's own `rotationFactor`.
use crate::{critical::Extra, selected_machine::SelectedMachine};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A finished traverse skill; only a conscious carrier uses it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Turning {
    pub carriers: BTreeSet<Extra>,
    pub factor: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Mobility {
    /// Rolling resistance on firm ground, the only one this map backend reports.
    pub resistance: f64,
    #[serde(default)]
    pub turning: Option<Turning>,
}

impl Default for Mobility {
    fn default() -> Self {
        Self {
            resistance: 1.,
            turning: None,
        }
    }
}

impl Mobility {
    pub fn validate(&self) -> Result<(), &'static str> {
        let factor = |value: f64| value > 0. && value <= 10.;
        if !factor(self.resistance)
            || self.turning.as_ref().is_some_and(|skill| {
                !factor(skill.factor) || !skill.carriers.iter().all(|name| name.is_crew())
            })
        {
            return Err("invalid_mobility");
        }
        Ok(())
    }

    pub fn rotation(&self, out: impl Fn(Extra) -> bool) -> f64 {
        match &self.turning {
            Some(skill) if skill.carriers.iter().any(|&name| !out(name)) => skill.factor,
            _ => 1.,
        }
    }
}

/// Both speed limits with the engine targets that hold them, as configured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Speed([[f32; 2]; 2]);

impl Speed {
    pub(crate) fn read<Q>(machine: &SelectedMachine<Q>) -> Self {
        let limits = &machine.dynamics.settings.limits;
        Self([limits.engine_targets, limits.speed_limits].map(|[forward, back, _]| [forward, back]))
    }

    /// Always scale the configured values, never the present ones.
    pub(crate) fn apply<Q>(self, machine: &mut SelectedMachine<Q>, factors: [f64; 2]) {
        let limits = &mut machine.dynamics.settings.limits;
        for (fields, configured) in [&mut limits.engine_targets, &mut limits.speed_limits]
            .into_iter()
            .zip(self.0)
        {
            for ((field, configured), factor) in fields.iter_mut().zip(configured).zip(factors) {
                *field = (f64::from(configured) * factor) as f32;
            }
        }
    }
}

/// Every machine setting which a mode's `rotationFactor` reaches, as configured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Traverse([f32; 6]);

impl Traverse {
    fn fields<Q>(machine: &mut SelectedMachine<Q>) -> [&mut f32; 6] {
        let drive = &mut machine.dynamics.settings;
        let parent = &mut machine.dynamics.parent.settings;
        [
            &mut drive.drive.turning_radius_factor,
            &mut drive.limits.speed_limits[2],
            &mut drive.limits.engine_targets[2],
            &mut parent.aiming.yaw_push,
            &mut parent.helpers.push_when_moving,
            &mut parent.helpers.push_on_spot,
        ]
    }

    pub(crate) fn read<Q>(machine: &mut SelectedMachine<Q>) -> Self {
        Self(Self::fields(machine).map(|field| *field))
    }

    #[cfg(test)]
    pub(crate) fn close_to(self, other: Self) -> bool {
        self.0
            .into_iter()
            .zip(other.0)
            .all(|(a, b)| (a - b).abs() <= 3e-7 * b.abs())
    }

    /// Always scale the configured values, never the present ones.
    pub(crate) fn apply<Q>(self, machine: &mut SelectedMachine<Q>, factor: f64) {
        for (field, configured) in Self::fields(machine).into_iter().zip(self.0) {
            *field = (f64::from(configured) * factor) as f32;
        }
    }
}
