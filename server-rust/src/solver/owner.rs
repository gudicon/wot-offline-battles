//! Reviewed owner timing at 0x00f57c89/0x00f57dc0/0x00f583f5.
//! This selects arithmetic/dispatch timesteps only. It does not generate contacts,
//! execute owner object phases, register bodies or implement a complete world.
use super::{Error, passes::PassSettings};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OwnerTimeSteps {
    frame_dt: f32,
    substeps: u32,
    requested_substep_dt: f32,
    primary: PassSettings,
    additional: PassSettings,
}

impl OwnerTimeSteps {
    /// Explicit owner fields: +0xdc substeps, +0x10c first iterations and
    /// +0xe0 total iterations. No resource defaults are supplied.
    ///
    /// The outer owner divides the requested frame dt by float32(substeps).
    /// Each primary solver clamps that substep dt. Objects receive its original
    /// value; WGPhysics Vehicle/Tank and internal track bodies read the solver's
    /// clamped value instead. The final substep builds a fresh additional pass
    /// from float32(substeps)*requested_substep_dt, not the original frame dt.
    /// Zero substeps/count underflow are explicit failures rather than native
    /// unsigned wraparound. Negative/zero finite dt retains native selection
    /// behavior; this does not make it a valid body-integration timestep.
    pub fn from_owner(frame_dt: f32, substeps: u32, first: u32, total: u32) -> Result<Self, Error> {
        if !frame_dt.is_finite() {
            return Err(Error::NonFiniteInput);
        }
        if substeps == 0 {
            return Err(Error::InvalidIterations);
        }
        let requested_substep_dt = frame_dt / (substeps as f32);
        let additional_request = (substeps as f32) * requested_substep_dt;
        if !additional_request.is_finite() {
            return Err(Error::UndefinedResult);
        }
        let primary = PassSettings::from_owner(requested_substep_dt, first, total)?;
        let additional = PassSettings::from_owner(additional_request, 0, total)?;
        Ok(Self {
            frame_dt,
            substeps,
            requested_substep_dt,
            primary,
            additional,
        })
    }

    pub fn frame_dt(&self) -> f32 {
        self.frame_dt
    }
    pub fn substeps(&self) -> u32 {
        self.substeps
    }
    pub fn primary(&self) -> PassSettings {
        self.primary
    }
    pub fn additional(&self) -> PassSettings {
        self.additional
    }
    pub fn object_body_dt(&self) -> f32 {
        self.requested_substep_dt
    }
    pub fn vehicle_body_dt(&self) -> f32 {
        self.primary.dt()
    }
    pub fn track_body_dt(&self) -> f32 {
        self.primary.dt()
    }
    pub fn additional_body_dt(&self) -> f32 {
        self.additional.dt()
    }

    /// The outer owner passes a true additional-pass request only on its last
    /// substep. This represents that call argument, not helper-body eligibility
    /// or proof that the caller executed the pass. Inside 0x00f57dc0 the byte
    /// argument at +0x18 gates the additional phase at 0x00f583eb.
    /// Its helper bodies and constraints must be freshly prepared after reset;
    /// the primary arrays and callback list must not be solved a second time.
    pub fn requests_additional_pass(&self, substep: u32) -> Result<bool, Error> {
        if substep >= self.substeps {
            return Err(Error::InvalidIterations);
        }
        Ok(substep == self.substeps - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn objects_and_vehicle_bodies_follow_their_distinct_native_dt_producers() {
        let timing = OwnerTimeSteps::from_owner(0.00001, 2, 1, 5).unwrap();
        assert_eq!(timing.object_body_dt(), 0.000005);
        assert_eq!(timing.vehicle_body_dt().to_bits(), 0x38d1b717);
        assert_eq!(timing.track_body_dt(), timing.vehicle_body_dt());
        assert_eq!(timing.primary().iterations(), (1, 4));
        assert_eq!(timing.additional().iterations(), (0, 5));
        assert_eq!(timing.additional_body_dt().to_bits(), 0x38d1b717);
        assert_eq!(timing.requests_additional_pass(0), Ok(false));
        assert_eq!(timing.requests_additional_pass(1), Ok(true));
        assert_eq!(
            timing.requests_additional_pass(2),
            Err(Error::InvalidIterations)
        );
    }

    #[test]
    fn additional_pass_reconstructs_dt_instead_of_substituting_the_frame_request() {
        let frame_dt = f32::from_bits(0x3d643557);
        let timing = OwnerTimeSteps::from_owner(frame_dt, 5, 0, 0).unwrap();
        assert_eq!(timing.frame_dt(), frame_dt);
        assert_eq!(timing.substeps(), 5);
        assert_eq!(timing.object_body_dt().to_bits(), 0x3c369112);
        assert_eq!(timing.additional().dt().to_bits(), 0x3d643556);
        assert_eq!(timing.primary().iterations(), (0, 2));
        assert_eq!(timing.additional().iterations(), (0, 2));
    }

    #[test]
    fn invalid_owner_settings_do_not_create_a_plan_with_wrapped_counts() {
        assert_eq!(
            OwnerTimeSteps::from_owner(0.02, 0, 0, 0),
            Err(Error::InvalidIterations)
        );
        assert_eq!(
            OwnerTimeSteps::from_owner(0.02, 1, 3, 2),
            Err(Error::InvalidIterations)
        );
        assert_eq!(
            OwnerTimeSteps::from_owner(f32::NAN, 1, 0, 0),
            Err(Error::NonFiniteInput)
        );
    }
}
