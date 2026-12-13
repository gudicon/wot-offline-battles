//! Reviewed prepared-row buckets of native 0x00f73c20.
//! Prepared rows/seeded accumulators are supplied; this does not generate
//! contacts or implement complete native world ownership.
use super::callbacks::{ReportGroup, TrackChassis, report_sums};
use super::friction::{PairFrictionRow, SurfaceFrictionRow};
use super::gimlet::Gimlet;
use super::helpers::Anchor;
use super::rail::Rail;
use super::split::{SplitRow, SplitSurfaceRow};
use super::surface::SurfaceRow;
use super::{BodyAccumulator, Error, Limits, Row};
use crate::body::lifecycle::ForceBuffers;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PassSettings {
    dt: f32,
    inverse_dt: f32,
    first: u32,
    second: u32,
}

/// Original constraint-list order is retained independently of solver buckets.
/// Friction links index this list's published main caches, including split rows.
#[derive(Clone, Debug)]
pub enum ConstraintRow {
    Surface(SurfaceRow),
    Pair(Row),
    SplitSurface(SplitSurfaceRow),
    SplitPair(SplitRow),
    FrictionSurface(SurfaceFrictionRow),
    FrictionPair(PairFrictionRow),
}

impl ConstraintRow {
    fn set_limits(&mut self, lower: f32, upper: f32) -> Result<(), Error> {
        if !lower.is_finite() || !upper.is_finite() || lower > upper {
            return Err(Error::InvalidLimits);
        }
        match self {
            Self::Surface(r) => {
                r.lower = lower;
                r.upper = upper;
            }
            Self::Pair(r) if matches!(r.limits, Limits::Bounded { .. }) => {
                r.limits = Limits::Bounded { lower, upper };
            }
            Self::SplitSurface(r) => {
                r.main.lower = lower;
                r.main.upper = upper;
            }
            Self::SplitPair(r) => {
                r.main.limits = Limits::Bounded { lower, upper };
            }
            Self::FrictionSurface(r) => {
                r.row.lower = lower;
                r.row.upper = upper;
            }
            Self::FrictionPair(r) => {
                r.row.limits = Limits::Bounded { lower, upper };
            }
            _ => return Err(Error::InvalidConstraint),
        }
        Ok(())
    }
    fn bucket(&self) -> usize {
        match self {
            Self::Surface(_) => 0,
            Self::Pair(r) if matches!(r.limits, Limits::Bounded { .. }) => 1,
            Self::Pair(_) => 2,
            Self::SplitSurface(_) => 3,
            Self::SplitPair(_) => 4,
            Self::FrictionSurface(_) => 5,
            Self::FrictionPair(_) => 6,
        }
    }
    pub fn impulse(&self) -> f32 {
        match self {
            Self::Surface(r) => r.impulse,
            Self::Pair(r) => r.impulse,
            Self::SplitSurface(r) => r.main.impulse,
            Self::SplitPair(r) => r.main.impulse,
            Self::FrictionSurface(r) => r.row.impulse,
            Self::FrictionPair(r) => r.row.impulse,
        }
    }
    fn solve(
        &mut self,
        main: &mut [BodyAccumulator],
        split: &mut [BodyAccumulator],
    ) -> Result<(), Error> {
        match self {
            Self::Surface(r) => {
                r.solve(main)?;
            }
            Self::Pair(r) => {
                r.solve(main)?;
            }
            Self::SplitSurface(r) => {
                r.solve(main, split)?;
            }
            Self::SplitPair(r) => {
                r.solve(main, split)?;
            }
            Self::FrictionSurface(r) => {
                r.solve(main)?;
            }
            Self::FrictionPair(r) => {
                r.solve(main)?;
            }
        }
        Ok(())
    }
    fn freeze_limits(&mut self, caches: &[f32]) -> Result<(), Error> {
        match self {
            Self::FrictionSurface(r) => r.freeze_limits(caches),
            Self::FrictionPair(r) => r.freeze_limits(caches),
            _ => Ok(()),
        }
    }
}

/// Reviewed report-group/TrackChassis subset of the intermediate callback list.
/// Other Vehicle components and owner phases are not silently replaced with no-ops.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackPhaseState {
    pub groups: Vec<ReportGroup>,
    pub chassis: Vec<TrackChassis>,
    pub report_sums: Vec<f32>,
    pub track_loads: Vec<Vec<f32>>,
    /// Per-Vehicle Anchor helper list, after that Vehicle's TrackChassis callback.
    pub anchors: Vec<Vec<Anchor>>,
    /// Per-Vehicle Gimlet helpers, after the Anchor helpers in native order.
    pub gimlets: Vec<Option<Gimlet>>,
    /// Per-Vehicle Rail helper, after Gimlet in the native helper list.
    pub rails: Vec<Option<Rail>>,
}

impl TrackPhaseState {
    fn intermediate(&mut self, caches: &[f32], rows: &mut [ConstraintRow]) -> Result<(), Error> {
        if self.anchors.len() != self.chassis.len()
            || self.gimlets.len() != self.chassis.len()
            || self.rails.len() != self.chassis.len()
        {
            return Err(Error::InvalidBody);
        }
        self.report_sums = report_sums(&self.groups, caches)?;
        let mut loads = Vec::with_capacity(self.chassis.len());
        for (index, chassis) in self.chassis.iter_mut().enumerate() {
            let result = chassis.evaluate(&self.groups, caches)?;
            for (track, friction) in chassis.tracks.iter_mut().zip(&result.track_friction) {
                track.friction = *friction;
            }
            for update in result.limits {
                rows.get_mut(update.constraint)
                    .ok_or(Error::InvalidConstraint)?
                    .set_limits(update.lower, update.upper)?;
            }
            for anchor in self.anchors.get(index).into_iter().flatten() {
                if let Some(update) = anchor.evaluate(&result.track_loads)? {
                    rows.get_mut(update.constraint)
                        .ok_or(Error::InvalidConstraint)?
                        .set_limits(update.lower, update.upper)?;
                }
            }
            if let Some(gimlet) = &self.gimlets[index] {
                if let Some(update) = gimlet.evaluate(&result.track_loads)? {
                    rows.get_mut(update.constraint)
                        .ok_or(Error::InvalidConstraint)?
                        .set_limits(update.lower, update.upper)?;
                }
            }
            if let Some(rail) = &mut self.rails[index] {
                if rail.track_values.len() != result.track_loads.len() {
                    return Err(Error::InvalidBody);
                }
                rail.track_values = result.track_friction.iter().map(|v| v[1]).collect();
                let update = rail.evaluate()?;
                rows.get_mut(update.constraint)
                    .ok_or(Error::InvalidConstraint)?
                    .set_limits(update.lower, update.upper)?;
            }
            loads.push(result.track_loads);
        }
        self.track_loads = loads;
        Ok(())
    }
}

impl PassSettings {
    /// Execute all reviewed prepared buckets without vehicle callbacks.
    /// Split rows cost two channel updates per visit; friction runs only in the
    /// second phase, using bounds frozen once from published constraint caches.
    /// Every row/cache, both accumulator channels and body buffers commit together.
    pub fn solve_constraints_without_callbacks(
        &self,
        rows: &mut [ConstraintRow],
        main: &mut [BodyAccumulator],
        split: &mut [BodyAccumulator],
        buffers: &mut [ForceBuffers],
        work_budget: u64,
    ) -> Result<ConstraintPassReport, Error> {
        self.solve_constraints(rows, main, split, buffers, None, work_budget)
    }

    /// Execute the reviewed TrackChassis callback between first publication and
    /// main-buffer clearing. Report sums, copied track loads and bound writes
    /// are included in the same transaction as solver state. A skipped first
    /// phase leaves previous track loads untouched; final report sums still update.
    pub fn solve_with_track_callbacks(
        &self,
        rows: &mut [ConstraintRow],
        main: &mut [BodyAccumulator],
        split: &mut [BodyAccumulator],
        buffers: &mut [ForceBuffers],
        phase: &mut TrackPhaseState,
        work_budget: u64,
    ) -> Result<ConstraintPassReport, Error> {
        self.solve_constraints(rows, main, split, buffers, Some(phase), work_budget)
    }

    fn solve_constraints(
        &self,
        rows: &mut [ConstraintRow],
        main: &mut [BodyAccumulator],
        split: &mut [BodyAccumulator],
        buffers: &mut [ForceBuffers],
        phase: Option<&mut TrackPhaseState>,
        work_budget: u64,
    ) -> Result<ConstraintPassReport, Error> {
        if main.len() != buffers.len() || split.len() != buffers.len() {
            return Err(Error::InvalidBody);
        }
        if rows.is_empty() {
            return Ok(ConstraintPassReport {
                first_boundary: None,
                channel_updates: 0,
            });
        }
        let mut updates = 0_u64;
        for row in rows.iter() {
            let visits = if row.bucket() >= 5 {
                u64::from(self.second)
            } else {
                u64::from(self.first) + u64::from(self.second)
            };
            let channels = if matches!(
                row,
                ConstraintRow::SplitSurface(_) | ConstraintRow::SplitPair(_)
            ) {
                2
            } else {
                1
            };
            updates = updates
                .checked_add(
                    visits
                        .checked_mul(channels)
                        .ok_or(Error::WorkBudgetExceeded)?,
                )
                .ok_or(Error::WorkBudgetExceeded)?;
        }
        if updates > work_budget {
            return Err(Error::WorkBudgetExceeded);
        }
        let mut candidate_rows = rows.to_vec();
        let mut candidate_main = main.to_vec();
        let mut candidate_split = split.to_vec();
        let mut candidate_buffers = buffers.to_vec();
        let mut candidate_phase = phase.as_deref().cloned();
        let mut published: Vec<_> = candidate_rows.iter().map(ConstraintRow::impulse).collect();
        for _ in 0..self.first {
            bucket_sweep(
                &mut candidate_rows,
                &mut candidate_main,
                &mut candidate_split,
                false,
                None,
            )?;
        }
        let first_boundary = if self.first != 0 {
            // Friction caches are unchanged here; split caches publish main only.
            published = candidate_rows.iter().map(ConstraintRow::impulse).collect();
            for (buffer, correction) in candidate_buffers.iter_mut().zip(&candidate_main) {
                buffer.main = add(buffer.main, *correction)?;
            }
            let boundary = ConstraintBoundary {
                main: candidate_buffers.iter().map(|b| b.main).collect(),
                impulses: published.clone(),
            };
            if let Some(state) = &mut candidate_phase {
                state.intermediate(&published, &mut candidate_rows)?;
            }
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
        for iteration in 0..self.second {
            bucket_sweep(
                &mut candidate_rows,
                &mut candidate_main,
                &mut candidate_split,
                true,
                if iteration == 0 {
                    Some(&published)
                } else {
                    None
                },
            )?;
        }
        for ((buffer, correction), position) in candidate_buffers
            .iter_mut()
            .zip(&candidate_main)
            .zip(&candidate_split)
        {
            buffer.main = add(buffer.main, *correction)?;
            buffer.split = add(buffer.split, *position)?;
        }
        if let Some(state) = &mut candidate_phase {
            let final_caches: Vec<_> = candidate_rows.iter().map(ConstraintRow::impulse).collect();
            state.report_sums = report_sums(&state.groups, &final_caches)?;
        }
        rows.clone_from_slice(&candidate_rows);
        main.copy_from_slice(&candidate_main);
        split.copy_from_slice(&candidate_split);
        buffers.clone_from_slice(&candidate_buffers);
        if let (Some(destination), Some(candidate)) = (phase, candidate_phase) {
            *destination = candidate;
        }
        Ok(ConstraintPassReport {
            first_boundary,
            channel_updates: updates,
        })
    }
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
        self.solve_with_surfaces_without_callbacks(
            &mut [],
            rows,
            accumulators,
            split_accumulators,
            buffers,
            row_budget,
        )
    }

    /// Native bucket order: one-body bounded, two-body bounded, then two-body
    /// unbounded. Each bucket retains caller order. Surface caches and bodies
    /// participate in the same publication boundaries and transaction.
    pub fn solve_with_surfaces_without_callbacks(
        &self,
        surfaces: &mut [SurfaceRow],
        rows: &mut [Row],
        accumulators: &mut [BodyAccumulator],
        split_accumulators: &[BodyAccumulator],
        buffers: &mut [ForceBuffers],
        row_budget: u64,
    ) -> Result<PassReport, Error> {
        let surface_count = surfaces.len();
        let mut prepared: Vec<_> = surfaces
            .iter()
            .cloned()
            .map(ConstraintRow::Surface)
            .chain(rows.iter().cloned().map(ConstraintRow::Pair))
            .collect();
        let mut split = split_accumulators.to_vec();
        let report = self.solve_constraints_without_callbacks(
            &mut prepared,
            accumulators,
            &mut split,
            buffers,
            row_budget,
        )?;
        for (destination, candidate) in surfaces.iter_mut().zip(&prepared[..surface_count]) {
            if let ConstraintRow::Surface(row) = candidate {
                *destination = row.clone();
            }
        }
        for (destination, candidate) in rows.iter_mut().zip(&prepared[surface_count..]) {
            if let ConstraintRow::Pair(row) = candidate {
                *destination = row.clone();
            }
        }
        Ok(PassReport {
            first_boundary: report.first_boundary.map(|boundary| FirstBoundary {
                main: boundary.main,
                surface_impulses: boundary.impulses[..surface_count].to_vec(),
                impulses: boundary.impulses[surface_count..].to_vec(),
            }),
            row_updates: report.channel_updates,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConstraintBoundary {
    pub main: Vec<BodyAccumulator>,
    pub impulses: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConstraintPassReport {
    pub first_boundary: Option<ConstraintBoundary>,
    pub channel_updates: u64,
}

fn bucket_sweep(
    rows: &mut [ConstraintRow],
    main: &mut [BodyAccumulator],
    split: &mut [BodyAccumulator],
    friction: bool,
    freeze: Option<&[f32]>,
) -> Result<(), Error> {
    for bucket in 0..if friction { 7 } else { 5 } {
        for row in rows.iter_mut().filter(|r| r.bucket() == bucket) {
            if let Some(caches) = freeze {
                row.freeze_limits(caches)?;
            }
            row.solve(main, split)?;
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct FirstBoundary {
    /// Main corrections visible to the native callback list, before clearing.
    pub main: Vec<BodyAccumulator>,
    pub impulses: Vec<f32>,
    pub surface_impulses: Vec<f32>,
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

#[cfg(test)]
mod tests {
    use super::super::friction::FrictionLink;
    use super::*;
    fn surface(rhs: f32, impulse: f32) -> SurfaceRow {
        SurfaceRow {
            body: 0,
            velocity_coefficients: [0.; 6],
            impulse_response: [0.; 6],
            feedback: 0.,
            rhs,
            impulse,
            lower: -100.,
            upper: 100.,
        }
    }
    fn track_phase() -> TrackPhaseState {
        use super::super::callbacks::{ImpulseSource, Track};
        TrackPhaseState {
            groups: vec![ReportGroup {
                constraints: vec![0],
            }],
            chassis: vec![TrackChassis {
                owner_mode_0: 2.,
                owner_mode_4: 4.,
                load_divisor: 2,
                impulse_cap_scale: 3.,
                impulse_gain: 1.,
                load_gain: 0.,
                bound_scale: 1.,
                any_brake: false,
                paired_mode: false,
                brake_factors: [1.; 2],
                tracks: vec![Track {
                    friction: [0.; 2],
                    report_group: 0,
                    active: true,
                    impulse: ImpulseSource::Constant(1.),
                    factor_index: 0,
                    longitudinal_scale: 0.5,
                    lateral_scale: 0.25,
                    longitudinal_constraint: 0,
                    lateral_constraint: 1,
                }],
            }],
            anchors: vec![vec![]],
            gimlets: vec![None],
            rails: vec![None],
            report_sums: vec![99.],
            track_loads: vec![vec![99.]],
        }
    }
    #[test]
    fn track_callback_uses_first_phase_reports_and_changes_second_phase_limits() {
        let mut rows = [
            ConstraintRow::Surface(surface(10., 0.)),
            ConstraintRow::Surface(surface(10., 0.)),
        ];
        let mut phase = track_phase();
        let mut main = [correction(0.)];
        let mut split = [correction(3.)];
        let mut buffers = [ForceBuffers {
            main: correction(4.),
            ..ForceBuffers::default()
        }];
        let report = PassSettings::from_owner(0.02, 1, 3)
            .unwrap()
            .solve_with_track_callbacks(
                &mut rows,
                &mut main,
                &mut split,
                &mut buffers,
                &mut phase,
                6,
            )
            .unwrap();
        assert_eq!(report.first_boundary.unwrap().impulses, [10., 10.]);
        assert_eq!(
            rows.iter().map(ConstraintRow::impulse).collect::<Vec<_>>(),
            [0.5, 0.25]
        );
        assert_eq!(phase.track_loads, [vec![10.]]);
        assert_eq!(phase.report_sums, [0.5]);
        assert_eq!(split, [correction(3.)]);
        assert_eq!(buffers[0].main, correction(0.));
        assert_eq!(buffers[0].split, correction(3.));
    }
    #[test]
    fn rail_consumes_newly_published_track_friction_and_failure_preserves_it() {
        use super::super::rail::RailMaterial;
        let mut rows = [
            ConstraintRow::Surface(surface(10., 0.)),
            ConstraintRow::Surface(surface(10., 0.)),
        ];
        let mut phase = track_phase();
        phase.chassis[0].tracks[0].friction = [7., 10.];
        phase.rails[0] = Some(Rail {
            constraint: 1,
            blend_start: 0.,
            blend_end: 1.,
            vehicle_scalar_31c: 0.,
            vehicle_word_04: 1,
            vehicle_flag_20: false,
            vehicle_flag_610: false,
            projection_vector: [0.; 3],
            projection_axis: [0.; 3],
            owner_mode_44: 1.,
            helper_factor_10: 1.,
            material: Some(RailMaterial {
                start: 0.,
                first: 0.,
                end: 1.,
                last: 0.,
                fixed: 2.,
            }),
            control_bits: vec![true],
            track_values: vec![10.],
        });
        let original_phase = phase.clone();
        let mut main = [correction(0.)];
        let mut split = [correction(3.)];
        let mut buffers = [ForceBuffers::default()];
        PassSettings::from_owner(0.02, 1, 3)
            .unwrap()
            .solve_with_track_callbacks(
                &mut rows,
                &mut main,
                &mut split,
                &mut buffers,
                &mut phase,
                6,
            )
            .unwrap();
        assert_eq!(phase.chassis[0].tracks[0].friction, [1., 1.]);
        assert_eq!(phase.rails[0].as_ref().unwrap().track_values, [1.]);
        assert_eq!(rows[1].impulse(), 2.);
        let mut failed = original_phase;
        failed.rails[0].as_mut().unwrap().material = None;
        let expected = failed.clone();
        let original_rows = format!("{rows:?}");
        let original_main = main;
        let original_split = split;
        let original_buffers = buffers.clone();
        assert_eq!(
            PassSettings::from_owner(0.02, 1, 3)
                .unwrap()
                .solve_with_track_callbacks(
                    &mut rows,
                    &mut main,
                    &mut split,
                    &mut buffers,
                    &mut failed,
                    6
                ),
            Err(Error::MissingMaterial)
        );
        assert_eq!(failed, expected);
        assert_eq!(format!("{rows:?}"), original_rows);
        assert_eq!(main, original_main);
        assert_eq!(split, original_split);
        assert_eq!(buffers, original_buffers);
    }
    #[test]
    fn skipped_callback_preserves_track_loads_and_failure_rolls_back_phase_state() {
        let mut rows = [
            ConstraintRow::Surface(surface(10., 0.)),
            ConstraintRow::Surface(surface(10., 0.)),
        ];
        let mut phase = track_phase();
        let mut main = [correction(0.)];
        let mut split = [correction(3.)];
        let mut buffers = [ForceBuffers::default()];
        PassSettings::from_owner(0.02, 0, 2)
            .unwrap()
            .solve_with_track_callbacks(
                &mut rows,
                &mut main,
                &mut split,
                &mut buffers,
                &mut phase,
                4,
            )
            .unwrap();
        assert_eq!(phase.track_loads, [vec![99.]]);
        assert_eq!(phase.report_sums, [10.]);
        phase.chassis[0].tracks[0].lateral_constraint = 2;
        let original_phase = phase.clone();
        let original_rows = format!("{rows:?}");
        let original_main = main;
        let original_split = split;
        let original_buffers = buffers.clone();
        assert_eq!(
            PassSettings::from_owner(0.02, 1, 3)
                .unwrap()
                .solve_with_track_callbacks(
                    &mut rows,
                    &mut main,
                    &mut split,
                    &mut buffers,
                    &mut phase,
                    6
                ),
            Err(Error::InvalidConstraint)
        );
        assert_eq!(phase, original_phase);
        assert_eq!(format!("{rows:?}"), original_rows);
        assert_eq!(main, original_main);
        assert_eq!(split, original_split);
        assert_eq!(buffers, original_buffers);
    }
    #[test]
    fn a_gimlet_failure_rolls_back_earlier_chassis_and_anchor_bound_changes() {
        let mut rows = [
            ConstraintRow::Surface(surface(10., 0.)),
            ConstraintRow::Surface(surface(10., 0.)),
        ];
        let mut phase = track_phase();
        phase.anchors[0].push(Anchor {
            active: true,
            constraint: Some(0),
            factor: 1.,
            gain: 1.,
            offset: 0.,
            cap: 1.,
        });
        phase.gimlets[0] = Some(Gimlet {
            constraint: Some(1),
            coefficients: [1.; 13],
            vehicle_flags: [false; 5],
            vehicle_word_04: 0,
            vehicle_scalar_08: 0.,
            projection_vector: [0.; 3],
            projection_axis: [0.; 3],
            owner_mode_3c: 1.,
            chassis_flag_111: false,
            chassis_scalar_118: 0.,
            chassis_mode_1cc: 1.,
            chassis_mode_1bc: 1.,
            track_factors: vec![],
            control_bits: vec![],
        });
        let initial_rows = format!("{rows:?}");
        let initial_phase = phase.clone();
        let mut main = [correction(0.)];
        let mut split = [correction(3.)];
        let mut buffers = [ForceBuffers::default()];
        assert_eq!(
            PassSettings::from_owner(0.02, 1, 3)
                .unwrap()
                .solve_with_track_callbacks(
                    &mut rows,
                    &mut main,
                    &mut split,
                    &mut buffers,
                    &mut phase,
                    6
                ),
            Err(Error::InvalidBody)
        );
        assert_eq!(format!("{rows:?}"), initial_rows);
        assert_eq!(phase, initial_phase);
        assert_eq!(main, [correction(0.)]);
        assert_eq!(split, [correction(3.)]);
        assert_eq!(buffers, [ForceBuffers::default()]);
    }
    #[test]
    fn friction_uses_published_caches_and_freezes_them_for_the_second_phase() {
        for first in [0, 1] {
            let mut friction = surface(100., 0.);
            friction.impulse_response[0] = 1.;
            let mut rows = [
                ConstraintRow::FrictionSurface(SurfaceFrictionRow {
                    row: friction,
                    link: FrictionLink {
                        normal_constraint: 1,
                        negative_coefficient: 0.5,
                        positive_coefficient: 0.5,
                    },
                }),
                ConstraintRow::Surface(surface(10., 2.)),
            ];
            let mut main = [correction(0.)];
            let mut split = [correction(3.)];
            let mut buffers = [ForceBuffers::default()];
            let report = PassSettings::from_owner(0.02, first, first + 4)
                .unwrap()
                .solve_constraints_without_callbacks(
                    &mut rows,
                    &mut main,
                    &mut split,
                    &mut buffers,
                    20,
                )
                .unwrap();
            let expected = if first == 0 { 1. } else { 5. };
            assert_eq!(rows[0].impulse(), expected);
            assert_eq!(rows[1].impulse(), 10.);
            assert_eq!(main[0], correction(expected));
            assert_eq!(split[0], correction(3.));
            if let Some(boundary) = report.first_boundary {
                assert_eq!(boundary.impulses, [0., 10.]);
            }
            if let ConstraintRow::FrictionSurface(r) = &rows[0] {
                assert_eq!([r.row.lower, r.row.upper], [-expected, expected]);
            }
        }
    }
    #[test]
    fn a_late_friction_link_failure_rolls_back_all_channels_and_publication() {
        let mut rows = [
            ConstraintRow::Surface(surface(10., 2.)),
            ConstraintRow::FrictionSurface(SurfaceFrictionRow {
                row: surface(100., 0.),
                link: FrictionLink {
                    normal_constraint: 2,
                    negative_coefficient: 1.,
                    positive_coefficient: 1.,
                },
            }),
        ];
        let original = format!("{rows:?}");
        let mut main = [correction(2.)];
        let mut split = [correction(3.)];
        let mut buffers = [ForceBuffers {
            main: correction(4.),
            split: correction(5.),
            ..ForceBuffers::default()
        }];
        let initial_buffers = buffers.clone();
        assert_eq!(
            PassSettings::from_owner(0.02, 1, 3)
                .unwrap()
                .solve_constraints_without_callbacks(
                    &mut rows,
                    &mut main,
                    &mut split,
                    &mut buffers,
                    10
                ),
            Err(Error::InvalidConstraint)
        );
        assert_eq!(format!("{rows:?}"), original);
        assert_eq!(main, [correction(2.)]);
        assert_eq!(split, [correction(3.)]);
        assert_eq!(buffers, initial_buffers);
    }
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
