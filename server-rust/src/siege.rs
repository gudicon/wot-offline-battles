//! Siege mode of the Swedish hydropneumatic vehicles.
//!
//! Ports `siege_mechanics.py` and `hull_aiming.py`. The client's descriptor brings
//! every number. `hull_aiming.rs` moves the wheels; this module names the lean which
//! the gun needs, the closest to none.
use serde::{Deserialize, Serialize};

/// What the siege descriptor of one vehicle changes against its travel descriptor.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub switch_on_us: u64,
    pub switch_off_us: u64,
    /// Longer switching with a damaged engine.
    pub engine_damaged: f64,
    /// Shares of the travel speed limits, forward and backward.
    pub speed: [f64; 2],
    /// Share of the travel reload.
    pub reload: f64,
    /// Relative gun pitch in siege mode; negative raises the gun.
    pub gun_pitch: [f64; 2],
    /// Lean which the suspension adds; positive lowers the nose.
    pub lean: [f64; 2],
}

impl Definition {
    pub fn validate(&self) -> Result<(), &'static str> {
        let switch = 1..=10_000_000;
        let share = |value: f64| value > 0. && value <= 2.;
        let span = |[low, high]: [f64; 2]| low.is_finite() && high.is_finite() && low <= high;
        let valid = switch.contains(&self.switch_on_us)
            && switch.contains(&self.switch_off_us)
            && (1. ..=10.).contains(&self.engine_damaged)
            && self.speed.into_iter().all(share)
            && share(self.reload)
            && span(self.gun_pitch)
            && span(self.lean);
        if valid {
            Ok(())
        } else {
            Err("invalid_siege_definition")
        }
    }

    /// `minimal_correction`: the lean for this gun pitch on a level hull.
    pub fn lean_for(&self, pitch: f64) -> f64 {
        let [low, high] = self.gun_pitch;
        let required = if pitch < low {
            pitch - low
        } else if pitch > high {
            pitch - high
        } else {
            0.
        };
        required.max(self.lean[0]).min(self.lean[1])
    }

    /// Everything which gun and suspension reach together.
    pub fn reaches(&self, pitch: f64) -> bool {
        (self.gun_pitch[0] + self.lean[0]..=self.gun_pitch[1] + self.lean[1]).contains(&pitch)
    }
}

/// The client's `VEHICLE_SIEGE_STATE`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Disabled,
    SwitchingOn,
    Enabled,
    SwitchingOff,
}

#[derive(Clone, Copy, Debug)]
pub struct State {
    definition: Definition,
    stage: Stage,
    left_us: u64,
}

impl State {
    pub fn new(definition: Definition) -> Self {
        Self {
            definition,
            stage: Stage::Disabled,
            left_us: 0,
        }
    }

    pub fn definition(&self) -> &Definition {
        &self.definition
    }

    pub fn enabled(&self) -> bool {
        self.stage == Stage::Enabled
    }

    pub fn switching(&self) -> bool {
        matches!(self.stage, Stage::SwitchingOn | Stage::SwitchingOff)
    }

    /// `_request_siege_state`: a running change cannot be turned back, as the
    /// client's `switchCancelEnabled` says, and a dead engine moves nothing.
    pub fn request(
        &mut self,
        enabled: bool,
        engine_damaged: bool,
        engine_destroyed: bool,
    ) -> Result<(), &'static str> {
        if engine_destroyed {
            return Err("siege_engine_destroyed");
        }
        if self.switching() {
            return Err("siege_mode_is_switching");
        }
        if enabled == self.enabled() {
            return Ok(());
        }
        let (stage, duration) = if enabled {
            (Stage::SwitchingOn, self.definition.switch_on_us)
        } else {
            (Stage::SwitchingOff, self.definition.switch_off_us)
        };
        let factor = if engine_damaged {
            self.definition.engine_damaged
        } else {
            1.
        };
        self.stage = stage;
        self.left_us = (duration as f64 * factor).round() as u64;
        Ok(())
    }

    /// Report whether the mode changed in this time.
    pub fn advance(&mut self, elapsed_us: u64) -> bool {
        if !self.switching() {
            return false;
        }
        self.left_us = self.left_us.saturating_sub(elapsed_us);
        if self.left_us > 0 {
            return false;
        }
        self.stage = if self.stage == Stage::SwitchingOn {
            Stage::Enabled
        } else {
            Stage::Disabled
        };
        true
    }

    /// Present shares of the speed limits and of the reload.
    pub fn factors(&self) -> ([f64; 2], f64) {
        if self.enabled() {
            (self.definition.speed, self.definition.reload)
        } else {
            ([1.; 2], 1.)
        }
    }

    /// The client's state code and the time which is left.
    pub fn wire(&self) -> [u64; 2] {
        [self.stage as u64, self.left_us]
    }
}

/// Where the player or the crew wants to shoot, whatever the gun reaches.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Laying {
    /// World direction of the wanted shot.
    pub direction: crate::geometry::Vec3,
    /// The hull may turn by itself toward what a narrow gun cannot reach.
    pub turns: bool,
}

impl Laying {
    pub fn validate(&self) -> Result<(), &'static str> {
        let length = self.direction.length();
        if self.direction.finite() && (0.5..2.).contains(&length) {
            Ok(())
        } else {
            Err("invalid_tank_laying")
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// UDES 03 as the exact client describes it.
    pub(crate) fn udes() -> Definition {
        Definition {
            switch_on_us: 2_000_000,
            switch_off_us: 2_000_000,
            engine_damaged: 2.,
            speed: [1.3889 / 19.4446, 1.3889 / 13.889],
            reload: 6.4 / 7.1,
            gun_pitch: [-0.349_065_85, 0.],
            lean: [0., 0.244_346_1],
        }
    }

    #[test]
    fn the_suspension_leans_only_as_far_as_the_gun_needs() {
        let udes = udes();
        assert_eq!(udes.lean_for(-0.2), 0.);
        assert_eq!(udes.lean_for(0.1), 0.1);
        assert_eq!(udes.lean_for(1.), udes.lean[1]);
        assert_eq!(udes.lean_for(-1.), 0.);
        assert!(udes.reaches(0.2) && !udes.reaches(0.25) && !udes.reaches(-0.36));
    }

    #[test]
    fn the_mode_changes_after_its_time_and_never_turns_back() {
        let mut state = State::new(udes());
        state.request(true, false, false).unwrap();
        assert_eq!(state.wire(), [1, 2_000_000]);
        assert!(state.request(false, false, false).is_err());
        assert!(!state.advance(1_999_999) && state.switching());
        assert_eq!(state.factors(), ([1.; 2], 1.));
        assert!(state.advance(1) && state.enabled());
        assert_eq!(state.factors(), (udes().speed, udes().reload));
        state.request(true, false, false).unwrap();
        assert_eq!(state.wire(), [2, 0]);
        assert!(state.request(false, false, true).is_err());
        state.request(false, true, false).unwrap();
        assert_eq!(state.wire(), [3, 4_000_000]);
        assert!(state.advance(4_000_000) && !state.enabled());
    }
}
