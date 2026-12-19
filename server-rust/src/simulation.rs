//! A registered rigid-body step: preparation -> solver -> motion acceptance.
//! Contacts, forces, body timesteps and cache persistence belong to the caller.
//! Track integration reads its core body's newly accepted orientation. Contact
//! acquisition and additional-helper eligibility remain separate contracts.
use crate::body::{StepBodies, lifecycle::RigidBody};
use crate::solver::{
    BodyAccumulator, Error,
    friction::{PairFrictionConstraint, SurfaceFrictionConstraint},
    mixed::{MixedPairConstraint, MixedSurfaceConstraint},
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
    MixedPair(MixedPairConstraint),
    MixedSurface(MixedSurfaceConstraint),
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
            Self::MixedPair(c) => {
                let mut c = c.clone();
                c.inverse_dt = inverse_dt;
                ConstraintRow::Pair(c.prepare(properties, main)?)
            }
            Self::MixedSurface(c) => {
                let mut c = c.clone();
                c.inverse_dt = inverse_dt;
                ConstraintRow::Surface(c.prepare(properties, main)?)
            }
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

/// Explicit body dispatch. Track alignment uses a current core basis, never a
/// copied pre-step axis. Unchanged bodies may participate in constraints, but
/// consume neither a timestep nor a history slot in this phase.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Integration {
    Rigid {
        dt: f32,
    },
    Track {
        dt: f32,
        core: usize,
        squared_threshold: f32,
    },
    Unchanged,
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
    let integrations: Vec<_> = body_dts
        .iter()
        .map(|&dt| Integration::Rigid { dt })
        .collect();
    advance_with_integrations(
        bodies,
        &integrations,
        constraints,
        settings,
        phase,
        work_budget,
    )
}

/// Typed version of `advance`, including the reviewed track-body dispatch.
/// Cores integrate before their tracks even when storage indices differ. A
/// track cannot name another track as its core, or depend on its own result.
pub fn advance_with_integrations(
    bodies: &mut [RigidBody],
    integrations: &[Integration],
    constraints: &[Constraint],
    settings: PassSettings,
    phase: Option<&mut TrackPhaseState>,
    work_budget: u64,
) -> Result<StepReport, Error> {
    if bodies.len() != integrations.len() {
        return Err(Error::InvalidBody);
    }
    for (index, integration) in integrations.iter().enumerate() {
        match *integration {
            Integration::Rigid { dt } => {
                StepBodies::new(dt)?;
            }
            Integration::Track {
                dt,
                core,
                squared_threshold,
            } => {
                StepBodies::new(dt)?;
                if core == index
                    || !matches!(
                        integrations.get(core),
                        Some(Integration::Rigid { .. } | Integration::Unchanged)
                    )
                {
                    return Err(Error::InvalidBody);
                }
                if !squared_threshold.is_finite() {
                    return Err(Error::NonFiniteInput);
                }
                if squared_threshold < 0. {
                    return Err(Error::InvalidLimits);
                }
            }
            Integration::Unchanged => {}
        }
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
    for (body, buffer) in candidate.iter_mut().zip(buffers) {
        body.buffers = buffer;
    }
    for (body, integration) in candidate.iter_mut().zip(integrations) {
        if let Integration::Rigid { dt } = *integration {
            body.advance(dt)?;
        }
    }
    for (index, integration) in integrations.iter().enumerate() {
        if let Integration::Track {
            dt,
            core,
            squared_threshold,
        } = *integration
        {
            let core_axis = candidate[core].frame.basis[0];
            crate::track::advance(&mut candidate[index], dt, core_axis, squared_threshold)?;
        }
    }
    bodies.clone_from_slice(&candidate);
    if let (Some(destination), Some(candidate)) = (phase, candidate_phase) {
        *destination = candidate;
    }
    Ok(StepReport { rows, solver })
}
