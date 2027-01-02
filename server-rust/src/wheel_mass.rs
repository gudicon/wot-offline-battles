//! #1513 wheel body mass/tensor block, 0xf7f6e9..0xf7f7a4.
//! This does not select wheel poses, mounts, contacts or spring loads.
use crate::{
    engine_settings::scalar,
    orientation::{Mat3, scaling_inverse},
    solver::Error,
    spring,
};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelMass {
    /// Original mass for each wheel, retained independently of inverse mass.
    pub mass: f32,
    pub inverse_mass: f32,
    pub local_inverse_inertia: Mat3,
}

impl WheelMass {
    /// Selected chassis +0x64/+0x60/+0xa4/+0xa8 are narrowed separately.
    /// chassisMass is already composed by Python; never reconstruct it from
    /// narrowed fullMass and chassisMassFraction.
    pub fn from_mode(mode: &Value) -> Result<Self, Error> {
        let chassis = mode.get("chassis").ok_or(Error::MissingMaterial)?;
        Self::read(
            scalar(chassis, "chassisMass")?,
            scalar(chassis, "wheelRadius")?,
            scalar(chassis, "wheelInertiaFactor")?,
            scalar(chassis, "wheelFwdInertiaFactor")?,
        )
    }

    pub fn read(
        chassis_mass: f32,
        radius: f32,
        inertia_factor: f32,
        forward_inertia_factor: f32,
    ) -> Result<Self, Error> {
        if ![chassis_mass, radius, inertia_factor, forward_inertia_factor]
            .into_iter()
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        let mass = spring::wheel_mass(chassis_mass).map_err(|error| match error {
            spring::Error::NonFiniteInput => Error::NonFiniteInput,
            spring::Error::UndefinedResult => Error::UndefinedResult,
        })?;
        let inverse_mass = 1. / mass;
        // The native SSE products multiply by radius twice, after each
        // independent mass*factor product. Axis X uses the forward factor.
        let transverse = (((mass * inertia_factor) * radius) * radius) * 0.25;
        let axle = (((mass * forward_inertia_factor) * radius) * radius) * 0.5;
        if ![inverse_mass, transverse, axle]
            .into_iter()
            .all(f32::is_finite)
        {
            return Err(Error::UndefinedResult);
        }
        Ok(Self {
            mass,
            inverse_mass,
            local_inverse_inertia: scaling_inverse([axle, transverse, transverse])?,
        })
    }
}
