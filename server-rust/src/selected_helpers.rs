//! Selected Anchor/Gimlet/Rail registration, initial limits and cache lifecycle.
use crate::{
    body::lifecycle::RigidBody,
    engine_settings::scalar,
    helper_rows::{
        self, AnchorControl, GimletControl, GimletSettings, RailGeometry, RotationMaterial,
        YawSettings,
    },
    machine::{Helpers, WHEEL_COUNT},
    material_settings::GroundRecord,
    simulation::{Constraint, StepReport},
    solver::{
        self,
        gimlet::Gimlet,
        helpers::Anchor,
        passes::PassSettings,
        rail::{Rail, RailMaterial},
    },
};

#[derive(Clone, Debug)]
pub struct Settings {
    pub anchor_gain: f32,
    pub anchor_offset: f32,
    pub anchor_cap: f32,
    pub push_when_moving: f32,
    pub push_on_spot: f32,
    pub coefficients: [f32; 13],
    pub rail_factor: f32,
    pub rail_geometry: RailGeometry,
    pub yaw: YawSettings,
    pub yaw_force: f32,
    pub full_mass: f32,
    pub owner_mode_3c: f32,
    pub owner_mode_44: f32,
}

impl Settings {
    /// Vehicle f85c70, Gimlet f97d30 and TrackChassis f88972..f88ae7.
    pub fn read(
        mode: &serde_json::Value,
        normal_mode: &serde_json::Value,
    ) -> Result<Self, solver::Error> {
        // f85c9f..f85cc9 explicitly selects configuration.modes.normal.
        // Row geometry, mass and yaw settings still use the selected mode.
        let anchor = &normal_mode["anchor"];
        let gimlet = &normal_mode["gimlet"];
        let yaw = &mode["chassis"]["hullAiming"]["yaw"];
        let mut coefficients = [0.; 13];
        for (output, key) in coefficients.iter_mut().zip([
            "pushInContact",
            "pushHB",
            "pushStop",
            "pushRotOnSpotFixedPeriod",
            "pushRotOnSpotGrowPeriod",
            "pushRotOnMoveFixedPeriod",
            "pushRotOnMoveGrowPeriod",
            "gimletPushOnSpotInit",
            "gimletPushOnSpotFinal",
            "gimletPushOnMoveInit",
            "gimletPushOnMoveFinal",
            "gimletVelScaleMin",
            "gimletVelScaleMax",
        ]) {
            *output = scalar(gimlet, key)?;
        }
        // The native reader requires this field even though these row/callback
        // paths do not consume helper +0x14.
        scalar(gimlet, "wPushedHB")?;
        Ok(Self {
            anchor_gain: scalar(anchor, "anchorVelFactor")?,
            anchor_offset: scalar(anchor, "anchorConstFraction")?,
            anchor_cap: scalar(anchor, "anchorMaxReactionFactor")?,
            push_when_moving: scalar(gimlet, "wPushedDiag")?,
            push_on_spot: scalar(gimlet, "wPushedRot")?,
            coefficients,
            rail_factor: scalar(&normal_mode["rail"], "railFactorInContact")?,
            rail_geometry: RailGeometry::read(mode)?,
            yaw: YawSettings {
                stiffness: scalar(yaw, "stiffness")?,
                damping: scalar(yaw, "damping")?,
                restitution: scalar(yaw, "preciseRestitution")?,
                engagement_threshold: scalar(yaw, "dampingYawDist")?,
                direct_threshold: scalar(yaw, "preciseYawDist")?,
            },
            yaw_force: scalar(yaw, "gimletForce")?,
            full_mass: scalar(mode, "fullMass")?,
            owner_mode_3c: scalar(mode, "centerRotationFwdSpeed")?,
            owner_mode_44: scalar(mode, "comSideFriction")?,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Control {
    pub requested: u32,
    pub core_mode: u32,
    pub motor_enabled: bool,
    pub motor_power_factor: f32,
    pub any_brake: bool,
    pub idle_predicate: bool,
    pub flag_610: bool,
    pub flag_730: bool,
    pub yaw_active: bool,
    pub yaw: f32,
    pub turn_time: f32,
}

pub struct Preparation<'a> {
    pub core: &'a RigidBody,
    pub center_of_mass: [f32; 3],
    /// Previous first-boundary values, before current Chassis acquisition.
    pub report_loads: [f32; WHEEL_COUNT],
    pub track_factors: [f32; WHEEL_COUNT],
    pub track_friction: [[f32; 2]; WHEEL_COUNT],
    pub contact_bits: [bool; 2],
    /// f96860 selects CURRENT mode data under the retained ground identity.
    pub ground: GroundRecord,
    pub category_factor: f32,
    pub rail_blend: [f32; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    /// Anchor +0x20, Gimlet +0x4c and Rail +0x14 are independent cache owners.
    pub caches: [f32; 3],
    pub anchor_factor: f32,
    pending: Option<Helpers>,
}

impl State {
    /// Explicit lifecycle state; native creation and reconfiguration are distinct.
    pub fn new(caches: [f32; 3], anchor_factor: f32) -> Self {
        Self {
            caches,
            anchor_factor,
            pending: None,
        }
    }

    /// Native helper order is Anchor, Gimlet, Rail. Each producer immediately
    /// invokes its initial callback, BEFORE any solver sweep or new report load.
    pub fn prepare(
        &mut self,
        selected: &Settings,
        control: Control,
        input: Preparation<'_>,
        pass: PassSettings,
        rows: &mut Vec<Constraint>,
    ) -> Result<(), solver::Error> {
        if self.pending.is_some() {
            return Err(solver::Error::InvalidConstraint);
        }
        let mut next = self.clone();
        let mut added = Vec::new();
        let anchor_row = helper_rows::anchor(
            0,
            input.core,
            input.center_of_mass,
            AnchorControl {
                motor_enabled: control.motor_enabled,
                motor_power_factor: control.motor_power_factor,
                core_mode: control.core_mode,
                requested: control.requested,
                idle_predicate: control.idle_predicate,
            },
            self.caches[0],
            pass,
        )?;
        let anchor_index = anchor_row.as_ref().map(|_| rows.len());
        if let Some((mut row, factor)) = anchor_row {
            next.anchor_factor = factor;
            let callback = Anchor {
                active: true,
                constraint: anchor_index,
                factor,
                gain: selected.anchor_gain,
                offset: selected.anchor_offset,
                cap: selected.anchor_cap,
            };
            let limits = callback
                .evaluate(&input.report_loads)?
                .ok_or(solver::Error::InvalidConstraint)?;
            row.lower = limits.lower;
            row.upper = limits.upper;
            added.push(Constraint::Surface(row));
        }
        let anchor = Anchor {
            active: helper_rows::anchor_active(AnchorControl {
                motor_enabled: control.motor_enabled,
                motor_power_factor: control.motor_power_factor,
                core_mode: control.core_mode,
                requested: control.requested,
                idle_predicate: control.idle_predicate,
            })?,
            constraint: anchor_index,
            factor: next.anchor_factor,
            gain: selected.anchor_gain,
            offset: selected.anchor_offset,
            cap: selected.anchor_cap,
        };
        let gimlet_row = helper_rows::gimlet(
            0,
            input.core,
            GimletControl {
                motor_enabled: control.motor_enabled,
                any_brake: control.any_brake,
                idle_predicate: control.idle_predicate,
                core_mode: control.core_mode,
                requested: control.requested,
                chassis_flag_111: control.yaw_active,
                chassis_yaw: control.yaw,
                vehicle_flag_730: control.flag_730,
            },
            GimletSettings {
                push_when_moving: selected.push_when_moving,
                push_on_spot: selected.push_on_spot,
                yaw: selected.yaw,
                full_mass: selected.full_mass,
                material: Some(RotationMaterial {
                    rotation_factor: input.ground.fields[9],
                    category_factor: input.category_factor,
                }),
            },
            self.caches[1],
            pass,
        )?;
        let gimlet_index = gimlet_row.as_ref().map(|_| rows.len() + added.len());
        let gimlet = Gimlet {
            constraint: gimlet_index,
            coefficients: selected.coefficients,
            vehicle_flags: [
                control.requested & 2 != 0,
                control.requested & 8 != 0,
                control.requested & 0xc != 0,
                control.flag_610,
                control.flag_730,
            ],
            vehicle_word_04: control.core_mode,
            vehicle_scalar_08: control.turn_time,
            projection_vector: input.core.linear_velocity,
            projection_axis: input.core.frame.basis[2],
            owner_mode_3c: selected.owner_mode_3c,
            chassis_flag_111: control.yaw_active,
            chassis_scalar_118: control.yaw,
            chassis_mode_1cc: selected.yaw.engagement_threshold,
            chassis_mode_1bc: selected.yaw_force,
            track_factors: input.track_factors.to_vec(),
            control_bits: input.contact_bits.to_vec(),
        };
        if let Some(mut row) = gimlet_row {
            let limits = gimlet
                .evaluate(&input.report_loads)?
                .ok_or(solver::Error::InvalidConstraint)?;
            row.lower = limits.lower;
            row.upper = limits.upper;
            added.push(Constraint::MixedSurface(row));
        }
        let rail_index = rows.len() + added.len();
        let f = input.ground.fields;
        let rail = Rail {
            constraint: rail_index,
            blend_start: input.rail_blend[0],
            blend_end: input.rail_blend[1],
            vehicle_scalar_31c: input.core.frame.basis[1][1],
            vehicle_word_04: control.core_mode,
            vehicle_flag_20: control.core_mode == 0
                && control.requested & 3 != 0
                && control.requested & 0xc == 0,
            vehicle_flag_610: control.flag_610,
            projection_vector: input.core.linear_velocity,
            projection_axis: input.core.frame.basis[2],
            owner_mode_44: selected.owner_mode_44,
            helper_factor_10: selected.rail_factor,
            material: Some(RailMaterial {
                start: f[0],
                first: f[1],
                end: f[2],
                last: f[3],
                fixed: f[4],
            }),
            control_bits: input.contact_bits.to_vec(),
            track_values: input.track_friction.iter().map(|v| v[1]).collect(),
        };
        let mut row = helper_rows::rail(
            0,
            input.core,
            input.center_of_mass,
            control.flag_610,
            selected.rail_geometry,
            self.caches[2],
            pass,
        )?;
        let limits = rail.evaluate()?;
        row.lower = limits.lower;
        row.upper = limits.upper;
        added.push(Constraint::Surface(row));
        next.pending = Some(Helpers {
            anchors: vec![anchor],
            gimlet: Some(gimlet),
            rail: Some(rail),
        });
        rows.extend(added);
        *self = next;
        Ok(())
    }

    /// Acquisition replaces profile factors/control +0xd before the solver's
    /// intermediate callback. Initial row bounds remain the earlier publication.
    pub fn callbacks(
        &self,
        track_factors: [f32; WHEEL_COUNT],
        contact_bits: [bool; 2],
        ground: GroundRecord,
    ) -> Result<Helpers, solver::Error> {
        let mut helpers = self
            .pending
            .clone()
            .ok_or(solver::Error::InvalidConstraint)?;
        let gimlet = helpers
            .gimlet
            .as_mut()
            .ok_or(solver::Error::InvalidConstraint)?;
        gimlet.track_factors = track_factors.to_vec();
        gimlet.control_bits = contact_bits.to_vec();
        let rail = helpers
            .rail
            .as_mut()
            .ok_or(solver::Error::InvalidConstraint)?;
        rail.control_bits = contact_bits.to_vec();
        let f = ground.fields;
        rail.material = Some(RailMaterial {
            start: f[0],
            first: f[1],
            end: f[2],
            last: f[3],
            fixed: f[4],
        });
        Ok(helpers)
    }

    pub fn accept(&mut self, report: &StepReport) -> Result<(), solver::Error> {
        let pending = self
            .pending
            .as_ref()
            .ok_or(solver::Error::InvalidConstraint)?;
        let handles = [
            pending.anchors.first().and_then(|a| a.constraint),
            pending.gimlet.as_ref().and_then(|g| g.constraint),
            pending.rail.as_ref().map(|r| r.constraint),
        ];
        let mut caches = [0.; 3];
        for (cache, handle) in caches.iter_mut().zip(handles) {
            *cache = solver::cache::publish(&report.rows, handle)?;
        }
        self.caches = caches;
        self.pending = None;
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{orientation::FrameState, simulation};

    pub(crate) fn settings() -> Settings {
        let modes: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/vehicle-modes-golden.json"))
                .unwrap();
        let mut selected =
            Settings::read(&modes["modes"][0]["result"], &modes["modes"][0]["result"]).unwrap();
        // Explicit synthetic forces for the lifecycle fixture, not retail tuning.
        selected.anchor_gain = 1.;
        selected.anchor_offset = 0.;
        selected.anchor_cap = 10.;
        selected.coefficients = [1.; 13];
        selected.push_when_moving = 0.;
        selected.push_on_spot = 0.;
        selected.owner_mode_44 = 2.;
        selected.yaw_force = 2.;
        selected
    }

    fn core() -> RigidBody {
        RigidBody::new(
            FrameState {
                basis: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                center: [0.; 3],
                local_inverse_inertia: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                normalization_count: 0,
            },
            1.,
            [0., 0., 2.],
            [0.; 3],
            false,
        )
        .unwrap()
    }

    fn control(enabled: bool) -> Control {
        Control {
            requested: 0,
            core_mode: 0,
            motor_enabled: enabled,
            motor_power_factor: 1.,
            any_brake: false,
            idle_predicate: false,
            flag_610: false,
            flag_730: false,
            yaw_active: false,
            yaw: 0.,
            turn_time: 0.,
        }
    }

    fn input(body: &RigidBody) -> Preparation<'_> {
        Preparation {
            core: body,
            center_of_mass: [0.; 3],
            report_loads: [1.; 10],
            track_factors: [1.; 10],
            track_friction: [[1., 1.]; 10],
            contact_bits: [true; 2],
            ground: GroundRecord {
                fields: [0., 1., 4., 3., 0.5, 1., 1., 0.1, 0., 1.],
            },
            category_factor: 1.,
            rail_blend: [2., 0.],
        }
    }

    #[test]
    fn initial_bounds_precede_solver_and_cache_publication_is_transactional() {
        let selected = settings();
        let body = core();
        let pass = PassSettings::from_owner(0.02, 2, 8).unwrap();
        let mut state = State::new([0., 7., 0.], 5.);
        let mut rows = vec![];
        state
            .prepare(&selected, control(false), input(&body), pass, &mut rows)
            .unwrap();
        assert_eq!(rows.len(), 2);
        let Constraint::Surface(anchor) = &rows[0] else {
            panic!("anchor")
        };
        assert_eq!([anchor.lower, anchor.upper], [-20., 20.]);
        let Constraint::Surface(rail) = &rows[1] else {
            panic!("rail")
        };
        assert_eq!([rail.lower, rail.upper], [-20., 20.]);
        let saved = state.clone();
        let before = format!("{rows:?}");
        assert!(
            state
                .prepare(&selected, control(false), input(&body), pass, &mut rows)
                .is_err()
        );
        assert_eq!(state, saved);
        assert_eq!(format!("{rows:?}"), before);
        let callbacks = state
            .callbacks([0.25; 10], [false, true], input(&body).ground)
            .unwrap();
        assert_eq!(callbacks.gimlet.as_ref().unwrap().track_factors, [0.25; 10]);
        assert_eq!(callbacks.rail.as_ref().unwrap().control_bits, [false, true]);
        // Updating callback inputs must not redo initial publication from later data.
        assert_eq!(format!("{rows:?}"), before);
        let mut bodies = [body];
        let report =
            simulation::advance(&mut bodies, &[pass.dt()], &rows, pass, None, 100000).unwrap();
        let mut bad = report.clone();
        bad.rows.clear();
        assert!(state.accept(&bad).is_err());
        assert_eq!(state, saved);
        state.accept(&report).unwrap();
        assert_eq!(
            state.caches,
            [report.rows[0].impulse(), 0., report.rows[1].impulse()]
        );
        assert!(state.accept(&report).is_err());
    }

    #[test]
    fn gimlet_initial_limits_use_previous_contacts_and_late_failure_keeps_prefix() {
        let selected = settings();
        let body = core();
        let pass = PassSettings::from_owner(0.02, 2, 8).unwrap();
        let mut state = State::new([0.; 3], 5.);
        let mut rows = vec![];
        let mut preparation = input(&body);
        preparation.contact_bits = [false; 2];
        state
            .prepare(&selected, control(true), preparation, pass, &mut rows)
            .unwrap();
        let Constraint::MixedSurface(row) = &rows[1] else {
            panic!("gimlet")
        };
        assert_eq!([row.lower, row.upper], [-0., 0.]);
        let live = state
            .callbacks([0.5; 10], [true; 2], input(&body).ground)
            .unwrap();
        let limit = live.gimlet.unwrap().evaluate(&[1.; 10]).unwrap().unwrap();
        assert_eq!([limit.lower, limit.upper], [-5., 5.]);
        let mut other = State::new([0., 0., f32::NAN], 5.);
        let saved = other.clone();
        let before = format!("{rows:?}");
        assert!(
            other
                .prepare(&selected, control(true), input(&body), pass, &mut rows)
                .is_err()
        );
        assert_eq!(other.anchor_factor, saved.anchor_factor);
        assert!(other.pending.is_none());
        assert_eq!(format!("{rows:?}"), before);
    }

    #[test]
    fn selected_reader_requires_every_helper_and_yaw_field() {
        let modes: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/vehicle-modes-golden.json"))
                .unwrap();
        let mode = &modes["modes"][0]["result"];
        let selected = Settings::read(mode, mode).unwrap();
        assert_eq!(
            selected.push_when_moving,
            mode["gimlet"]["wPushedDiag"].as_f64().unwrap() as f32
        );
        assert_eq!(
            selected.coefficients[5],
            mode["gimlet"]["pushRotOnMoveFixedPeriod"].as_f64().unwrap() as f32
        );
        for path in [
            vec!["anchor", "anchorVelFactor"],
            vec!["gimlet", "wPushedHB"],
            vec!["rail", "railFactorInContact"],
            vec!["chassis", "hullAiming", "yaw", "dampingYawDist"],
        ] {
            let mut missing = mode.clone();
            let mut target = &mut missing;
            for key in &path[..path.len() - 1] {
                target = &mut target[*key];
            }
            target.as_object_mut().unwrap().remove(path[path.len() - 1]);
            assert!(Settings::read(&missing, &missing).is_err(), "{path:?}");
        }
    }

    #[test]
    fn helper_constants_keep_normal_owner_while_geometry_follows_selected_mode() {
        let modes: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/vehicle-modes-golden.json"))
                .unwrap();
        let normal = &modes["modes"][0]["result"];
        let expected = Settings::read(normal, normal).unwrap();
        let mut selected = normal.clone();
        selected["anchor"] = serde_json::Value::Null;
        selected["gimlet"] = serde_json::Value::Null;
        selected["rail"] = serde_json::Value::Null;
        selected["chassis"]["clearance"] = serde_json::json!(7.);
        selected["fullMass"] = serde_json::json!(42.);
        let actual = Settings::read(&selected, normal).unwrap();
        assert_eq!(actual.coefficients, expected.coefficients);
        assert_eq!(actual.anchor_gain, expected.anchor_gain);
        assert_eq!(actual.rail_factor, expected.rail_factor);
        assert_eq!(actual.rail_geometry.clearance, 7.);
        assert_eq!(actual.full_mass, 42.);
        assert!(Settings::read(normal, &selected).is_err());
    }
}
