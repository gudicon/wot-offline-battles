//! Reviewed TrackChassis first-boundary callback, native 0x00f89250/0x00f89090.
//! Inputs are explicit native mode/contact state. Vehicle helper callbacks
//! (Anchor/Gimlet/Rail), contact production and complete world ownership remain external.
use super::Error;

/// Effective globals 0x1a5ba00/04. These are raw braked/released values,
/// distinct from the two CURRENT per-side choices stored in TrackChassis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrakeFactors {
    pub braked: f32,
    pub released: f32,
}

impl BrakeFactors {
    /// f89256..f89297. Selection itself does not validate unused values;
    /// the reviewed grip consumer checks a factor only when it uses it.
    pub fn select(self, brakes: [bool; 2]) -> [f32; 2] {
        brakes.map(|braked| if braked { self.braked } else { self.released })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReportGroup {
    /// Published constraint-cache indices in native group order, including repeats.
    pub constraints: Vec<usize>,
}

/// 0x00f78b30: a live constraint cache or the handle's stored scalar when unset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImpulseSource {
    Constant(f32),
    Constraint(usize),
}

impl ImpulseSource {
    fn read(self, caches: &[f32]) -> Result<f32, Error> {
        let value = match self {
            Self::Constant(value) => value,
            Self::Constraint(index) => *caches.get(index).ok_or(Error::InvalidConstraint)?,
        };
        if value.is_finite() {
            Ok(value)
        } else {
            Err(Error::NonFiniteInput)
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// Persisted native +0x38c/+0x390 values. Active tracks replace both;
    /// inactive tracks retain them for later consumers such as Rail.
    pub friction: [f32; 2],
    /// Track +0x3b4, resolved against the world's report-group array.
    pub report_group: usize,
    pub active: bool,
    /// Track +0x430 handle, not the sum stored at +0x3a0.
    pub impulse: ImpulseSource,
    pub factor_index: usize,
    pub longitudinal_scale: f32,
    pub lateral_scale: f32,
    pub longitudinal_constraint: usize,
    pub lateral_constraint: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackChassis {
    /// Owner-selected mode +0 and +4. Their exact resource composition is external.
    pub owner_mode_0: f32,
    pub owner_mode_4: f32,
    /// Chassis-selected mode +0x19c, native unsigned-to-float conversion.
    pub load_divisor: u32,
    /// Global 0x01a5ba30, supplied explicitly rather than taking a default.
    pub impulse_cap_scale: f32,
    /// Chassis-selected mode +0x9c and +0xa0.
    pub impulse_gain: f32,
    pub load_gain: f32,
    /// Chassis +0x48.
    pub bound_scale: f32,
    /// Fold of byte +0xc in the control records at chassis +0xb4..+0xb8.
    pub any_brake: bool,
    /// Chassis +0x134.
    pub paired_mode: bool,
    /// Selected from globals 0x01a5ba00/0x01a5ba04 by the two brake flags.
    pub brake_factors: [f32; 2],
    /// Native order; the opposite track used by the paired branch is index xor 1.
    pub tracks: Vec<Track>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LimitUpdate {
    pub constraint: usize,
    pub lower: f32,
    pub upper: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackCallbackResult {
    pub track_friction: Vec<[f32; 2]>,
    /// Values copied from report groups to track +0x3a0, including inactive tracks.
    pub track_loads: Vec<f32>,
    /// Longitudinal then lateral for each active track in native order.
    pub limits: Vec<LimitUpdate>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GripResult {
    pub track_friction: Vec<[f32; 2]>,
    pub limits: Vec<LimitUpdate>,
}

/// Native report groups sum absolute PUBLISHED constraint caches sequentially.
/// Solver row impulses must first be published at the first boundary.
pub fn report_sums(groups: &[ReportGroup], caches: &[f32]) -> Result<Vec<f32>, Error> {
    groups
        .iter()
        .map(|group| {
            let mut sum = 0.;
            for &index in &group.constraints {
                let value = *caches.get(index).ok_or(Error::InvalidConstraint)?;
                if !value.is_finite() {
                    return Err(Error::NonFiniteInput);
                }
                sum += value.abs();
            }
            if sum.is_finite() {
                Ok(sum)
            } else {
                Err(Error::UndefinedResult)
            }
        })
        .collect()
}

fn minss(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

impl TrackChassis {
    /// Compute the reviewed TrackChassis callback's stored factors and row limits.
    /// The phase owner applies these actions transactionally before clearing body
    /// main buffers and entering the second phase. All indices refer to published
    /// constraint identity, not a bucket's transient position.
    pub fn evaluate(
        &self,
        groups: &[ReportGroup],
        caches: &[f32],
    ) -> Result<TrackCallbackResult, Error> {
        let sums = report_sums(groups, caches)?;
        let track_loads = self
            .tracks
            .iter()
            .map(|track| {
                sums.get(track.report_group)
                    .copied()
                    .ok_or(Error::InvalidBody)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let grip = self.grip(caches)?;
        Ok(TrackCallbackResult {
            track_friction: grip.track_friction,
            track_loads,
            limits: grip.limits,
        })
    }

    /// 0xf89090 also runs before the first sweep, using warm contact handles.
    /// Grip depends on the selected mass/load policy and contact caches, not
    /// report-group sums. This entry point does not fabricate report loads.
    pub fn grip(&self, caches: &[f32]) -> Result<GripResult, Error> {
        let mut result = GripResult {
            track_friction: self.tracks.iter().map(|t| t.friction).collect(),
            limits: Vec::new(),
        };
        for (i, track) in self.tracks.iter().enumerate() {
            if !track.active {
                continue;
            }
            if ![
                self.owner_mode_0,
                self.owner_mode_4,
                self.impulse_cap_scale,
                self.impulse_gain,
                self.load_gain,
                self.bound_scale,
                track.longitudinal_scale,
                track.lateral_scale,
            ]
            .into_iter()
            .all(f32::is_finite)
            {
                return Err(Error::NonFiniteInput);
            }
            let load = ((self.owner_mode_4 * 0.5) * self.owner_mode_0) / self.load_divisor as f32;
            let cap = self.impulse_cap_scale * load;
            let impulse = track.impulse.read(caches)?.abs();
            let lateral = (minss(impulse, cap) * self.impulse_gain) + (self.load_gain * load);
            let mut longitudinal = lateral;
            if self.any_brake {
                let factor = *self
                    .brake_factors
                    .get(track.factor_index)
                    .ok_or(Error::InvalidBody)?;
                if !factor.is_finite() {
                    return Err(Error::NonFiniteInput);
                }
                longitudinal *= factor;
            } else if self.paired_mode {
                let peer = self.tracks.get(i ^ 1).ok_or(Error::InvalidBody)?;
                if peer.active {
                    let average = (impulse + peer.impulse.read(caches)?.abs()) * 0.5;
                    longitudinal =
                        (minss(cap, average) * self.impulse_gain) + (self.load_gain * load);
                }
            }
            let long_bound = (track.longitudinal_scale * longitudinal) * self.bound_scale;
            let side_bound = (track.lateral_scale * lateral) * self.bound_scale;
            if ![load, cap, lateral, longitudinal, long_bound, side_bound]
                .into_iter()
                .all(f32::is_finite)
            {
                return Err(Error::UndefinedResult);
            }
            if long_bound < 0. || side_bound < 0. {
                return Err(Error::InvalidLimits);
            }
            result.track_friction[i] = [longitudinal, lateral];
            result.limits.push(LimitUpdate {
                constraint: track.longitudinal_constraint,
                lower: -long_bound,
                upper: long_bound,
            });
            result.limits.push(LimitUpdate {
                constraint: track.lateral_constraint,
                lower: -side_bound,
                upper: side_bound,
            });
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn active_tracks_publish_factors_and_inactive_tracks_retain_previous_values() {
        let mut c = chassis();
        c.tracks[0].active = false;
        c.tracks[0].friction = [7., 11.];
        let result = c.evaluate(&groups(), &[1., 2.]).unwrap();
        assert_eq!(result.track_friction[0], [7., 11.]);
        assert_ne!(result.track_friction[1], [0.; 2]);
        assert_eq!(result.track_loads, [1., 2.]);
    }
    fn chassis() -> TrackChassis {
        TrackChassis {
            owner_mode_0: 20.,
            owner_mode_4: 1.,
            load_divisor: 2,
            impulse_cap_scale: 3.,
            impulse_gain: 2.,
            load_gain: 1.,
            bound_scale: 3.,
            any_brake: false,
            paired_mode: true,
            brake_factors: [0.5, 2.],
            tracks: (0..2)
                .map(|i| Track {
                    friction: [0.; 2],
                    report_group: i,
                    active: true,
                    impulse: ImpulseSource::Constraint(i),
                    factor_index: i,
                    longitudinal_scale: 1.,
                    lateral_scale: 2.,
                    longitudinal_constraint: i * 2,
                    lateral_constraint: i * 2 + 1,
                })
                .collect(),
        }
    }
    fn groups() -> [ReportGroup; 2] {
        [
            ReportGroup {
                constraints: vec![0],
            },
            ReportGroup {
                constraints: vec![1],
            },
        ]
    }
    #[test]
    fn report_sums_preserve_order_duplicates_and_empty_groups() {
        let groups = [
            ReportGroup {
                constraints: vec![0, 1, 1, 2],
            },
            ReportGroup {
                constraints: vec![],
            },
        ];
        assert_eq!(report_sums(&groups, &[-2., 3., -4.]).unwrap(), [12., 0.]);
        assert_eq!(
            report_sums(&groups, &[f32::MAX; 3]),
            Err(Error::UndefinedResult)
        );
        assert_eq!(report_sums(&groups, &[0.]), Err(Error::InvalidConstraint));
    }
    #[test]
    fn braking_selects_its_factor_before_paired_mode_and_preserves_lateral_grip() {
        let mut c = chassis();
        let paired = c.evaluate(&groups(), &[-2., 6.]).unwrap();
        assert_eq!(paired.track_loads, [2., 6.]);
        assert_eq!(paired.limits[0].upper, 39.);
        assert_eq!(paired.limits[1].upper, 54.);
        c.any_brake = true;
        let braking = c.evaluate(&groups(), &[-2., 6.]).unwrap();
        assert_eq!(braking.limits[0].upper, 13.5);
        assert_eq!(braking.limits[1], paired.limits[1]);
        assert_eq!(braking.limits[2].upper, 102.);
    }
    #[test]
    fn inactive_tracks_keep_report_loads_without_touching_missing_impulse_handles() {
        let mut c = chassis();
        c.tracks[1].active = false;
        c.tracks[1].impulse = ImpulseSource::Constraint(100);
        let result = c.evaluate(&groups(), &[-2., 6.]).unwrap();
        assert_eq!(result.track_loads, [2., 6.]);
        assert_eq!(result.limits.len(), 2);
        assert_eq!(result.limits[0].upper, 27.);
    }
    #[test]
    fn malformed_callbacks_fail_without_a_partial_result_or_input_mutation() {
        for variant in 0..6 {
            let mut c = chassis();
            let expected = match variant {
                0 => {
                    c.load_divisor = 0;
                    Error::UndefinedResult
                }
                1 => {
                    c.tracks[0].impulse = ImpulseSource::Constraint(100);
                    Error::InvalidConstraint
                }
                2 => {
                    c.any_brake = true;
                    c.tracks[0].factor_index = 2;
                    Error::InvalidBody
                }
                3 => {
                    c.tracks.pop();
                    Error::InvalidBody
                }
                4 => {
                    c.bound_scale = -1.;
                    Error::InvalidLimits
                }
                _ => {
                    c.tracks[1].longitudinal_scale = f32::MAX;
                    Error::UndefinedResult
                }
            };
            let before = c.clone();
            assert_eq!(c.evaluate(&groups(), &[-2., 6.]), Err(expected));
            assert_eq!(c, before);
        }
    }
}
