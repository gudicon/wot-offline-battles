//! Reviewed callback-free, two-body subset of native 0x00f73c20.
//! Prepared rows/seeded accumulators are supplied; this does not generate contacts,
//! implement one-body/friction/split rows, or run the stock vehicle callbacks.
use super::{BodyAccumulator, Error, Limits, Row};
use crate::body::lifecycle::ForceBuffers;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PassSettings {
    dt: f32,
    inverse_dt: f32,
    first: u32,
    second: u32,
}

impl PassSettings {
    /// Owner prefix 0x00f57dc0: solver dt=max(requested, 0x38d1b717),
    /// first=owner+0x10c, second=max(total-first, 2). No resource defaults.
    /// A count underflow is an explicit Rust failure, not native u32 wrapping.
    /// This solver dt does not substitute the owner's original body timestep.
    pub fn from_owner(requested_dt: f32, first: u32, total: u32) -> Result<Self, Error> {
        if !requested_dt.is_finite() {
            return Err(Error::NonFiniteInput);
        }
        let second = total
            .checked_sub(first)
            .ok_or(Error::InvalidIterations)?
            .max(2);
        let dt = requested_dt.max(f32::from_bits(0x38d1b717));
        Ok(Self {
            dt,
            inverse_dt: 1. / dt,
            first,
            second,
        })
    }

    pub fn dt(&self) -> f32 {
        self.dt
    }
    pub fn inverse_dt(&self) -> f32 {
        self.inverse_dt
    }
    pub fn iterations(&self) -> (u32, u32) {
        (self.first, self.second)
    }

    /// Stable bounded-then-unbounded order in every pass. The first boundary
    /// publishes main corrections and clears the body's main buffer afterward;
    /// solver accumulators and row impulses continue into the second phase.
    /// Final publication adds main and supplied split accumulators. The caller
    /// owns cross-frame warm starts and the instruction-independent work budget.
    /// Any error rolls back every row, accumulator and body buffer in this batch.
    pub fn solve_without_callbacks(
        &self,
        rows: &mut [Row],
        accumulators: &mut [BodyAccumulator],
        split_accumulators: &[BodyAccumulator],
        buffers: &mut [ForceBuffers],
        row_budget: u64,
    ) -> Result<PassReport, Error> {
        if accumulators.len() != buffers.len() || split_accumulators.len() != buffers.len() {
            return Err(Error::InvalidBody);
        }
        // Native +0xbc==0 returns before publication or any phase callbacks.
        if rows.is_empty() {
            return Ok(PassReport {
                first_boundary: None,
                row_updates: 0,
            });
        }
        let updates = (u64::from(self.first) + u64::from(self.second))
            .checked_mul(rows.len() as u64)
            .ok_or(Error::WorkBudgetExceeded)?;
        if updates > row_budget {
            return Err(Error::WorkBudgetExceeded);
        }
        let mut candidate_rows = rows.to_vec();
        let mut candidate_accumulators = accumulators.to_vec();
        let mut candidate_buffers = buffers.to_vec();
        for _ in 0..self.first {
            sweep(&mut candidate_rows, &mut candidate_accumulators)?;
        }
        let first_boundary = if self.first != 0 {
            for (buffer, correction) in candidate_buffers.iter_mut().zip(&candidate_accumulators) {
                buffer.main = add(buffer.main, *correction)?;
            }
            let boundary = FirstBoundary {
                main: candidate_buffers.iter().map(|b| b.main).collect(),
                impulses: candidate_rows.iter().map(|r| r.impulse).collect(),
            };
            for buffer in &mut candidate_buffers {
                buffer.main = BodyAccumulator {
                    linear: [0.; 3],
                    angular: [0.; 3],
                };
            }
            Some(boundary)
        } else {
            None
        };
        for _ in 0..self.second {
            sweep(&mut candidate_rows, &mut candidate_accumulators)?;
        }
        for ((buffer, correction), split) in candidate_buffers
            .iter_mut()
            .zip(&candidate_accumulators)
            .zip(split_accumulators)
        {
            buffer.main = add(buffer.main, *correction)?;
            buffer.split = add(buffer.split, *split)?;
        }
        rows.clone_from_slice(&candidate_rows);
        accumulators.copy_from_slice(&candidate_accumulators);
        buffers.clone_from_slice(&candidate_buffers);
        Ok(PassReport {
            first_boundary,
            row_updates: updates,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FirstBoundary {
    /// Main corrections visible to the native callback list, before clearing.
    pub main: Vec<BodyAccumulator>,
    pub impulses: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PassReport {
    pub first_boundary: Option<FirstBoundary>,
    pub row_updates: u64,
}

fn add(a: BodyAccumulator, b: BodyAccumulator) -> Result<BodyAccumulator, Error> {
    if !a
        .linear
        .into_iter()
        .chain(a.angular)
        .chain(b.linear)
        .chain(b.angular)
        .all(f32::is_finite)
    {
        return Err(Error::NonFiniteInput);
    }
    let result = BodyAccumulator {
        linear: std::array::from_fn(|i| a.linear[i] + b.linear[i]),
        angular: std::array::from_fn(|i| a.angular[i] + b.angular[i]),
    };
    if result
        .linear
        .into_iter()
        .chain(result.angular)
        .all(f32::is_finite)
    {
        Ok(result)
    } else {
        Err(Error::UndefinedResult)
    }
}

fn sweep(rows: &mut [Row], accumulators: &mut [BodyAccumulator]) -> Result<(), Error> {
    for bounded in [true, false] {
        for row in rows.iter_mut() {
            if matches!(row.limits, Limits::Bounded { .. }) == bounded {
                row.solve(accumulators)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn correction(x: f32) -> BodyAccumulator {
        BodyAccumulator {
            linear: [x, 0., 0.],
            angular: [0.; 3],
        }
    }
    fn row(a: usize, b: usize, bounded: bool) -> Row {
        let mut velocity_coefficients = [0.; 12];
        velocity_coefficients[0] = 0.5;
        velocity_coefficients[6] = -0.5;
        let mut impulse_response = [0.; 12];
        impulse_response[0] = -1.;
        impulse_response[6] = 1.;
        Row {
            body_a: a,
            body_b: b,
            velocity_coefficients,
            impulse_response,
            rhs: 0.,
            feedback: 1.,
            impulse: 0.,
            limits: if bounded {
                Limits::Bounded {
                    lower: -100.,
                    upper: 100.,
                }
            } else {
                Limits::Unbounded
            },
        }
    }

    #[test]
    fn solver_header_preserves_native_threshold_and_supplied_count_policy() {
        for dt in [-1., -0., 0., 1e-8] {
            let settings = PassSettings::from_owner(dt, 0, 0).unwrap();
            assert_eq!(settings.dt().to_bits(), 0x38d1b717);
            assert_eq!(settings.inverse_dt(), 10_000.);
            assert_eq!(settings.iterations(), (0, 2));
        }
        let settings = PassSettings::from_owner(0.02, 4, 10).unwrap();
        assert_eq!(settings.dt(), 0.02);
        assert_eq!(settings.iterations(), (4, 6));
        assert_eq!(
            PassSettings::from_owner(0.01, 3, 2),
            Err(Error::InvalidIterations)
        );
        assert_eq!(
            PassSettings::from_owner(f32::NAN, 0, 2),
            Err(Error::NonFiniteInput)
        );
    }

    #[test]
    fn passes_partition_bounded_before_unbounded_and_keep_native_phase_state() {
        let settings = PassSettings::from_owner(0.02, 1, 3).unwrap();
        let mut rows = [row(1, 2, false), row(0, 1, true)];
        let mut accumulators = [correction(2.), correction(0.), correction(0.)];
        let mut buffers = std::array::from_fn::<_, 3, _>(|_| ForceBuffers {
            force: [7.; 3],
            torque: [9.; 3],
            main: correction(10.),
            split: correction(3.),
        });
        let report = settings
            .solve_without_callbacks(
                &mut rows,
                &mut accumulators,
                &[correction(2.); 3],
                &mut buffers,
                6,
            )
            .unwrap();
        assert_eq!(report.row_updates, 6);
        let boundary = report.first_boundary.unwrap();
        assert_eq!(
            boundary.main,
            [correction(11.), correction(10.5), correction(10.5)]
        );
        assert_eq!(boundary.impulses, [0.5, 1.]);
        assert_eq!(
            accumulators,
            [correction(0.6875), correction(0.65625), correction(0.65625)]
        );
        for (buffer, correction) in buffers.iter().zip(accumulators) {
            assert_eq!(buffer.main, correction);
            assert_eq!(buffer.split.linear[0], 5.);
            assert_eq!(buffer.force, [7.; 3]);
            assert_eq!(buffer.torque, [9.; 3]);
        }
    }

    #[test]
    fn skipped_first_phase_retains_existing_body_main_correction() {
        let mut rows = [row(0, 1, true)];
        let mut accumulators = [correction(2.), correction(0.)];
        let mut buffers = [
            ForceBuffers {
                main: correction(10.),
                ..ForceBuffers::default()
            },
            ForceBuffers::default(),
        ];
        let report = PassSettings::from_owner(0.02, 0, 2)
            .unwrap()
            .solve_without_callbacks(
                &mut rows,
                &mut accumulators,
                &[correction(0.); 2],
                &mut buffers,
                2,
            )
            .unwrap();
        assert!(report.first_boundary.is_none());
        assert_eq!(buffers[0].main, correction(11.));
        assert_eq!(buffers[1].main, correction(1.));
    }

    #[test]
    fn batch_failure_rolls_back_prior_rows_and_intermediate_publication() {
        let mut rows = [row(0, 1, true), row(0, 9, false)];
        let mut accumulators = [correction(2.), correction(0.)];
        let original_accumulators = accumulators;
        let mut buffers = [ForceBuffers::default(), ForceBuffers::default()];
        let original_buffers = buffers.clone();
        let settings = PassSettings::from_owner(0.02, 1, 3).unwrap();
        assert_eq!(
            settings.solve_without_callbacks(
                &mut rows,
                &mut accumulators,
                &[correction(0.); 2],
                &mut buffers,
                6
            ),
            Err(Error::InvalidBody)
        );
        assert_eq!(rows.iter().map(|r| r.impulse).collect::<Vec<_>>(), [0., 0.]);
        assert_eq!(accumulators, original_accumulators);
        assert_eq!(buffers, original_buffers);
        rows[1].body_b = 1;
        let split = [correction(f32::INFINITY); 2];
        assert_eq!(
            settings.solve_without_callbacks(&mut rows, &mut accumulators, &split, &mut buffers, 6),
            Err(Error::NonFiniteInput)
        );
        assert_eq!(rows.iter().map(|r| r.impulse).collect::<Vec<_>>(), [0., 0.]);
        assert_eq!(accumulators, original_accumulators);
        assert_eq!(buffers, original_buffers);
    }

    #[test]
    fn work_budget_and_empty_batches_do_not_partially_apply_a_pass() {
        let settings = PassSettings::from_owner(0.02, u32::MAX, u32::MAX).unwrap();
        let mut rows = [row(0, 1, true)];
        let mut accumulators = [correction(2.), correction(0.)];
        let mut buffers = [ForceBuffers::default(), ForceBuffers::default()];
        assert_eq!(
            settings.solve_without_callbacks(
                &mut rows,
                &mut accumulators,
                &[correction(0.); 2],
                &mut buffers,
                1
            ),
            Err(Error::WorkBudgetExceeded)
        );
        assert_eq!(rows[0].impulse, 0.);
        assert_eq!(accumulators, [correction(2.), correction(0.)]);
        assert_eq!(
            settings
                .solve_without_callbacks(
                    &mut [],
                    &mut accumulators,
                    &[correction(0.); 2],
                    &mut buffers,
                    0
                )
                .unwrap()
                .row_updates,
            0
        );
        assert_eq!(accumulators, [correction(2.), correction(0.)]);
    }

    #[test]
    fn published_corrections_drive_body_motion_with_the_original_body_timestep() {
        use crate::{body::lifecycle::RigidBody, orientation::FrameState};
        let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        let mut bodies = std::array::from_fn::<_, 2, _>(|_| {
            RigidBody::new(
                FrameState {
                    basis: identity,
                    center: [0.; 3],
                    local_inverse_inertia: identity,
                    normalization_count: 5,
                },
                1.,
                [0.; 3],
                [0.; 3],
                true,
            )
            .unwrap()
        });
        let mut rows = [row(0, 1, true)];
        let mut accumulators = [correction(2.), correction(0.)];
        let mut buffers = [ForceBuffers::default(), ForceBuffers::default()];
        let original_dt = 0.00001;
        let settings = PassSettings::from_owner(original_dt, 0, 2).unwrap();
        assert!(settings.dt() > original_dt);
        settings
            .solve_without_callbacks(
                &mut rows,
                &mut accumulators,
                &[correction(0.); 2],
                &mut buffers,
                2,
            )
            .unwrap();
        for (body, buffer) in bodies.iter_mut().zip(buffers) {
            body.buffers = buffer;
            body.advance(original_dt).unwrap();
            assert_eq!(body.linear_velocity[0], original_dt);
            assert_eq!(body.frame.center[0], original_dt * original_dt);
            assert_eq!(body.last_dt(), Some(original_dt));
        }
    }
}
