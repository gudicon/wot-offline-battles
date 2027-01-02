//! #1513 Vehicle mode application 0xf84370: core body mass and inertia.
use crate::{
    engine_settings::{scalar, triple},
    orientation::{Mat3, scaling_inverse},
    solver::Error,
};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoreMass {
    /// Core body +0: the hull share of `fullMass`, in tonnes.
    pub mass: f32,
    /// Core body +4: an ordinary float32 division.
    pub inverse_mass: f32,
    /// Core body +0x48, from D3DXMatrixScaling and D3DXMatrixInverse.
    pub local_inverse_inertia: Mat3,
}

impl CoreMass {
    /// Read the same fields from one configured mode dictionary: top-level
    /// `fullMass`, `hullInertiaFactors`, `hullSize` (reader 0xf846c0) and
    /// `chassis.chassisMassFraction` (reader 0xf822a0).
    pub fn from_mode(mode: &Value) -> Result<Self, Error> {
        let chassis = mode.get("chassis").ok_or(Error::MissingMaterial)?;
        Self::read(
            scalar(mode, "fullMass")?,
            scalar(chassis, "chassisMassFraction")?,
            triple(mode, "hullInertiaFactors")?,
            triple(mode, "hullSize")?,
        )
    }

    /// Inputs are already narrowed native fields: vehicle mode +4 `fullMass`,
    /// +8 `hullInertiaFactors`, +0x14 `hullSize`, and selected chassis mode
    /// +0x68 `chassisMassFraction`. Each axis scales the sum of the other two
    /// squared extents by its factor, the hull mass and image word 0x3daaaaab
    /// at 0x150ea34, in that float32 order.
    pub fn read(
        full_mass: f32,
        chassis_mass_fraction: f32,
        inertia_factors: [f32; 3],
        hull_size: [f32; 3],
    ) -> Result<Self, Error> {
        let inputs = [full_mass, chassis_mass_fraction]
            .into_iter()
            .chain(inertia_factors)
            .chain(hull_size);
        if !inputs.into_iter().all(f32::is_finite) {
            return Err(Error::NonFiniteInput);
        }
        let mass = (1. - chassis_mass_fraction) * full_mass;
        let inverse_mass = 1. / mass;
        let [xx, yy, zz] = hull_size.map(|extent| extent * extent);
        let twelfth = f32::from_bits(0x3daaaaab);
        let axis = |sum: f32, factor: f32| ((sum * factor) * mass) * twelfth;
        let inertia = [
            axis(yy + zz, inertia_factors[0]),
            axis(xx + zz, inertia_factors[1]),
            axis(xx + yy, inertia_factors[2]),
        ];
        if !mass.is_finite() || !inverse_mass.is_finite() || !inertia.iter().all(|v| v.is_finite())
        {
            return Err(Error::UndefinedResult);
        }
        Ok(Self {
            mass,
            inverse_mass,
            local_inverse_inertia: scaling_inverse(inertia)?,
        })
    }
}
