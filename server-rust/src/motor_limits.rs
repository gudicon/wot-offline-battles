//! Tank motor-limit selection at 0xf9159d..0xf9182c.
//! Effective selected-mode fields are required; this does not supply defaults.
use crate::solver::Error;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Settings {
    /// Selected Engine mode +0xc/+0x10/+0x14.
    pub engine_targets: [f32; 3],
    /// Selected Vehicle mode +0x50/+0x54/+0x58.
    pub speed_limits: [f32; 3],
    /// Selected Vehicle mode +0x5c/+0x60 and +0/+4.
    pub hard_multiplier: f32,
    pub overspeed_gain: f32,
    pub vehicle_factors: [f32; 2],
    /// Selected Chassis mode +0x60/+0x68/+0xa4.
    pub chassis_factors: [f32; 3],
    pub engine_field_28: f32,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Input {
    pub additional: bool,
    pub gear: u32,
    /// Vehicle +0x10 `cruiseSignals`: 1 for half speed, 2 for a quarter.
    /// 0xf52bcc copies it from the property beside `movementSignals`.
    pub cruise_signals: u32,
    /// Requested-forward/backward booleans at +0x1b/+0x1c.
    pub requested_forward: bool,
    pub requested_backward: bool,
    pub linear_velocity: [f32; 3],
    pub forward: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Request {
    pub target: f32,
    pub hard: bool,
    pub extra_torque: f32,
}

impl Settings {
    /// Join the reviewed Vehicle, Engine and Chassis readers without
    /// reconstructing separately narrowed fields.
    pub fn read(
        mode: &serde_json::Value,
        engine: &crate::engine_settings::EngineScalars,
    ) -> Result<Self, Error> {
        use crate::engine_settings::scalar;
        let chassis = mode.get("chassis").ok_or(Error::MissingMaterial)?;
        Ok(Self {
            engine_targets: engine.targets,
            speed_limits: [
                scalar(mode, "smplFwMaxSpeed")?,
                scalar(mode, "smplBkMaxSpeed")?,
                scalar(mode, "smplRotSpeed")?,
            ],
            hard_multiplier: scalar(mode, "allowedRPMExcess")?,
            overspeed_gain: scalar(mode, "overspeedResistFactor")?,
            vehicle_factors: [scalar(mode, "gravity")?, scalar(mode, "fullMass")?],
            chassis_factors: [
                scalar(chassis, "wheelRadius")?,
                scalar(chassis, "chassisMassFraction")?,
                scalar(chassis, "wheelInertiaFactor")?,
            ],
            engine_field_28: engine.join_ratio,
        })
    }

    /// Returns native call order: soft then hard, or hard only in gear 3.
    /// The caller appends the separately audited minimum-speed row afterward.
    pub fn requests(self, input: Input) -> Result<Vec<Request>, Error> {
        if input.additional {
            return Ok(vec![]);
        }
        if !self
            .engine_targets
            .into_iter()
            .chain(self.speed_limits)
            .chain([
                self.hard_multiplier,
                self.overspeed_gain,
                self.engine_field_28,
            ])
            .chain(self.vehicle_factors)
            .chain(self.chassis_factors)
            .chain(input.linear_velocity)
            .chain(input.forward)
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        let selected = match input.gear {
            1 => 0,
            2 => 1,
            _ => 2,
        };
        let mut target = self.engine_targets[selected];
        if input.cruise_signals & 3 != 0 && input.gear != 0 {
            // 0xf857b0 uses MAX for a gear other than 1/2/3.
            let reference = if input.gear <= 3 {
                self.speed_limits[selected]
            } else {
                f32::MAX
            };
            let mut adjusted = reference;
            if input.requested_forward && input.gear == 1 {
                adjusted = if input.cruise_signals & 1 != 0 {
                    self.speed_limits[0] * 0.5
                } else {
                    (self.speed_limits[0] * 0.25).min(1.39_f32)
                };
            } else if input.requested_backward && input.gear == 2 && input.cruise_signals & 1 != 0 {
                adjusted = self.speed_limits[1] * 0.5;
            }
            if reference >= adjusted {
                // Original x87 PC53 divide and multiply, then one f32 store.
                target = ((f64::from(target) / f64::from(reference)) * f64::from(adjusted)) as f32;
            }
        }
        let speed = (((input.linear_velocity[1] * input.forward[1])
            + (input.linear_velocity[0] * input.forward[0]))
            + (input.linear_velocity[2] * input.forward[2]))
            .abs();
        let threshold = self.speed_limits[1].max(self.speed_limits[0]);
        let mut extra = 0.;
        if speed > threshold {
            let excess = (speed - threshold) * self.overspeed_gain;
            extra = ((self.chassis_factors[2] * self.chassis_factors[1]) * 0.5) + 1.;
            extra *= self.vehicle_factors[1];
            extra *= excess;
            extra *= self.engine_field_28 * self.chassis_factors[0];
            extra *= self.vehicle_factors[0];
        }
        if ![target, speed, extra].into_iter().all(f32::is_finite) {
            return Err(Error::UndefinedResult);
        }
        let mut requests = Vec::with_capacity(2);
        if input.gear != 3 {
            requests.push(Request {
                target,
                hard: false,
                extra_torque: extra,
            });
            target *= self.hard_multiplier;
        }
        if !target.is_finite() {
            return Err(Error::UndefinedResult);
        }
        requests.push(Request {
            target,
            hard: true,
            extra_torque: extra,
        });
        Ok(requests)
    }
}
