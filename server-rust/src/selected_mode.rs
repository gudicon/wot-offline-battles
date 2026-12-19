//! Settings for one configured mode, before body and Dynamics construction.
//! Runtime overrides and retained ground are explicit lifecycle inputs.
use crate::{
    core_mass::CoreMass,
    drive_control,
    engine_settings::EngineSettings,
    material_settings::{AssemblyError, GroundOwner, SelectedMaterials},
    physics_runtime::RuntimeParameters,
    solver,
};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    Engine(solver::Error),
    Drive(solver::Error),
    Core(solver::Error),
    Materials(AssemblyError),
}

#[derive(Clone, Debug)]
pub struct SelectedMode<Q> {
    pub engine: EngineSettings,
    pub drive: drive_control::Mode,
    pub core: CoreMass,
    pub materials: SelectedMaterials<Q>,
}

impl<Q> SelectedMode<Q> {
    /// All readers consume the same configured dictionary. No defaults or
    /// material identity conversion are introduced at this boundary.
    pub fn read(
        mode: &Value,
        runtime: RuntimeParameters,
        ground: GroundOwner,
        category_factors: [f32; 3],
        queries: Q,
    ) -> Result<Self, Error> {
        let engine = EngineSettings::read(&mode["engine"]).map_err(Error::Engine)?;
        let drive = drive_control::Mode::read(mode, &engine.scalars).map_err(Error::Drive)?;
        let core = CoreMass::from_mode(mode).map_err(Error::Core)?;
        let materials = SelectedMaterials::from_configured_mode(
            mode,
            runtime,
            ground,
            category_factors,
            queries,
        )
        .map_err(Error::Materials)?;
        Ok(Self {
            engine,
            drive,
            core,
            materials,
        })
    }
}

impl<Q: Clone> SelectedMode<Q> {
    /// Publish the complete settings together, retaining shared ground and
    /// query state across mode changes. Body/motor application remains a
    /// separate lifecycle operation and must be staged by its future owner.
    pub fn reconfigure(
        &mut self,
        mode: &Value,
        runtime: RuntimeParameters,
        category_factors: [f32; 3],
    ) -> Result<(), Error> {
        let candidate = Self::read(
            mode,
            runtime,
            self.materials.ground,
            category_factors,
            self.materials.queries.clone(),
        )?;
        *self = candidate;
        Ok(())
    }
}
