//! A registered rigid-body step: preparation -> solver -> motion acceptance.
//! Contacts, forces, body timesteps and cache persistence belong to the caller.
//! This is not the Vehicle/TrackChassis world driver: track alignment and the
//! additional helper-body pass must not be replaced by generic integration.
use crate::body::{StepBodies, lifecycle::RigidBody};
use crate::solver::{
    BodyAccumulator, Error,
    friction::{PairFrictionConstraint, SurfaceFrictionConstraint},
    passes::{ConstraintPassReport, ConstraintRow, PassSettings, TrackPhaseState},
    prepare::Constraint as PairConstraint,
    split::{SplitRow, SplitSurfaceRow},
    surface::SurfaceConstraint,
};

/// Constraints retain producer order, independently of their solver buckets.
/// Body references index the supplied body slice. The step supplies inverse dt
/// from its selected solver settings, including for friction and split rows.
#[derive(Clone, Debug)]
pub enum Constraint {
    Surface(SurfaceConstraint),
    Pair(PairConstraint),
    SplitSurface(SurfaceConstraint),
    SplitPair(PairConstraint),
    SurfaceFriction(SurfaceFrictionConstraint),
    PairFriction(PairFrictionConstraint),
}

impl Constraint {
    fn prepare(
        &self,
        settings: PassSettings,
        registered: &mut StepBodies,
    ) -> Result<ConstraintRow, Error> {
        let (properties, main) = registered.buffers_mut();
        let inverse_dt = settings.inverse_dt();
        Ok(match self {
            Self::Surface(c) => {
                let mut c = c.clone();
                c.inverse_dt = inverse_dt;
                ConstraintRow::Surface(c.prepare(properties, main)?)
            }
            Self::Pair(c) => {
                let mut c = c.clone();
                c.inverse_dt = inverse_dt;
                ConstraintRow::Pair(c.prepare(properties, main)?)
            }
            Self::SplitSurface(c) => {
                let mut c = c.clone();
                c.inverse_dt = inverse_dt;
                ConstraintRow::SplitSurface(SplitSurfaceRow::prepare(&c, properties, main)?)
            }
            Self::SplitPair(c) => {
                let mut c = c.clone();
                c.inverse_dt = inverse_dt;
                ConstraintRow::SplitPair(SplitRow::prepare(&c, properties, main)?)
            }
            Self::SurfaceFriction(c) => {
                let mut c = c.clone();
                c.inverse_dt = inverse_dt;
                ConstraintRow::FrictionSurface(c.prepare(properties, main)?)
            }
            Self::PairFriction(c) => {
                let mut c = c.clone();
                c.inverse_dt = inverse_dt;
                ConstraintRow::FrictionPair(c.prepare(properties, main)?)
            }
        })
    }
}

#[derive(Clone, Debug)]
pub struct StepReport {
    /// Includes final main caches in original producer order. A contact owner
    /// may retain them only while that contact's identity remains valid.
    pub rows: Vec<ConstraintRow>,
    pub solver: ConstraintPassReport,
}

/// Register current poses/forces afresh, prepare and warm-start each supplied
/// constraint once, solve, then integrate every body. A late integration or
/// callback failure preserves ALL bodies, histories and callback state.
///
/// Solver dt and body dt remain distinct explicit inputs. Existing body force,
/// main and split buffers are preserved until their reviewed consumers run;
/// this function does not guess when a Vehicle owner would clear forces.
/// Rows and registration storage never survive into the next call. An
/// additional pass requires a separate call with freshly produced constraints.
pub fn advance(
    bodies: &mut [RigidBody],
    body_dts: &[f32],
    constraints: &[Constraint],
    settings: PassSettings,
    phase: Option<&mut TrackPhaseState>,
    work_budget: u64,
) -> Result<StepReport, Error> {
    if bodies.len() != body_dts.len() {
        return Err(Error::InvalidBody);
    }
    for &dt in body_dts {
        StepBodies::new(dt)?;
    }
    let mut candidate = bodies.to_vec();
    let mut candidate_phase = phase.as_deref().cloned();
    let mut registered = StepBodies::new(settings.dt())?;
    for (index, body) in candidate.iter().enumerate() {
        let input = body.frame.body_input(
            body.inverse_mass,
            body.linear_velocity,
            body.angular_velocity,
            body.buffers.force,
            body.buffers.torque,
        )?;
        registered.register(index as u64, &input)?;
    }
    let mut rows = constraints
        .iter()
        .map(|c| c.prepare(settings, &mut registered))
        .collect::<Result<Vec<_>, _>>()?;
    let (_, main) = registered.buffers_mut();
    let mut split = vec![
        BodyAccumulator {
            linear: [0.; 3],
            angular: [0.; 3]
        };
        bodies.len()
    ];
    let mut buffers: Vec<_> = candidate.iter().map(|b| b.buffers.clone()).collect();
    let solver = if let Some(phase) = &mut candidate_phase {
        settings.solve_with_track_callbacks(
            &mut rows,
            main,
            &mut split,
            &mut buffers,
            phase,
            work_budget,
        )?
    } else {
        settings.solve_constraints_without_callbacks(
            &mut rows,
            main,
            &mut split,
            &mut buffers,
            work_budget,
        )?
    };
    for ((body, buffer), &dt) in candidate.iter_mut().zip(buffers).zip(body_dts) {
        body.buffers = buffer;
        body.advance(dt)?;
    }
    bodies.clone_from_slice(&candidate);
    if let (Some(destination), Some(candidate)) = (phase, candidate_phase) {
        *destination = candidate;
    }
    Ok(StepReport { rows, solver })
}
