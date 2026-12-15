use wot_offline_server::{
    body::lifecycle::RigidBody,
    orientation::FrameState,
    simulation::{self, Integration, StepReport},
    solver::{
        Error,
        owner::{BodyRole, OwnerPhase, OwnerTimeSteps, PhaseInput, PhaseProducer},
        passes::PassSettings,
    },
};

fn body() -> RigidBody {
    let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    RigidBody::new(
        FrameState {
            basis: identity,
            center: [0.; 3],
            local_inverse_inertia: identity,
            normalization_count: 100,
        },
        1.,
        [0.; 3],
        [0.; 3],
        true,
    )
    .unwrap()
}

#[test]
fn track_storage_order_does_not_select_a_stale_core_axis() {
    // The track precedes its core in storage, but must align after core motion.
    let mut bodies = [body(), body()];
    bodies[1].angular_velocity = [0., 0., 1.];
    let settings = PassSettings::from_owner(0.1, 0, 2).unwrap();
    let report = simulation::advance_with_integrations(
        &mut bodies,
        &[
            Integration::Track {
                dt: 0.1,
                core: 1,
                squared_threshold: 0.,
            },
            Integration::Rigid { dt: 0.1 },
        ],
        &[],
        settings,
        None,
        0,
    )
    .unwrap();
    assert!(report.rows.is_empty());
    assert!(bodies[0].frame.basis[0][1] > 0.09);
    assert!(bodies[0].frame.basis[0][1] < bodies[1].frame.basis[0][1]);
    assert_eq!(bodies[0].history().unwrap().next_slot(), 1);
    assert_eq!(bodies[1].history().unwrap().next_slot(), 1);
}

#[derive(Clone, Debug, PartialEq)]
struct Producer {
    phases: Vec<OwnerPhase>,
    primary_positions: Vec<f32>,
    additional_start: Option<f32>,
    fail_additional: bool,
    helper_eligible: bool,
}

impl PhaseProducer for Producer {
    type Error = Error;
    fn produce(
        &mut self,
        phase: OwnerPhase,
        bodies: &mut [RigidBody],
        _: PassSettings,
    ) -> Result<Option<PhaseInput>, Error> {
        if phase == OwnerPhase::Additional {
            self.additional_start = Some(bodies[0].frame.center[0]);
            if self.fail_additional {
                return Err(Error::InvalidConstraint);
            }
            if !self.helper_eligible {
                return Ok(None);
            }
        } else {
            self.primary_positions.push(bodies[0].frame.center[0]);
        }
        for body in bodies {
            body.buffers.clear_forces_and_main();
            body.buffers.force[0] = 1.;
        }
        Ok(Some(PhaseInput {
            constraints: vec![],
            roles: vec![
                BodyRole::Object,
                BodyRole::Vehicle,
                BodyRole::AdditionalHelper,
            ],
            callbacks: None,
        }))
    }

    fn accept(
        &mut self,
        phase: OwnerPhase,
        _: &mut [RigidBody],
        _: &PhaseInput,
        report: &StepReport,
    ) -> Result<(), Error> {
        assert!(report.rows.is_empty());
        self.phases.push(phase);
        Ok(())
    }
}

fn producer() -> Producer {
    Producer {
        phases: vec![],
        primary_positions: vec![],
        additional_start: None,
        fail_additional: false,
        helper_eligible: true,
    }
}

#[test]
fn substeps_and_fresh_helper_phase_use_distinct_dt_and_do_not_reintegrate_core() {
    let mut bodies = [body(), body(), body()];
    let mut producer = producer();
    let timing = OwnerTimeSteps::from_owner(0.00001, 2, 0, 2).unwrap();
    let report = timing
        .advance_frame(&mut bodies, &mut producer, 3, 0)
        .unwrap();
    assert_eq!(report.primary.len(), 2);
    assert!(report.additional.is_some());
    assert_eq!(
        producer.phases,
        [
            OwnerPhase::Primary { substep: 0 },
            OwnerPhase::Primary { substep: 1 },
            OwnerPhase::Additional
        ]
    );
    assert_eq!(bodies[0].last_dt(), Some(timing.object_body_dt()));
    assert_eq!(bodies[1].last_dt(), Some(timing.vehicle_body_dt()));
    assert_eq!(bodies[2].last_dt(), Some(timing.additional_body_dt()));
    assert_eq!(bodies[0].history().unwrap().next_slot(), 2);
    assert_eq!(bodies[1].history().unwrap().next_slot(), 2);
    assert_eq!(bodies[2].history().unwrap().next_slot(), 1);
    assert_eq!(bodies[0].linear_velocity[0], timing.object_body_dt() * 2.);
    assert_eq!(bodies[1].linear_velocity[0], timing.vehicle_body_dt() * 2.);
    assert_eq!(bodies[2].linear_velocity[0], timing.additional_body_dt());
    assert_eq!(producer.additional_start, Some(bodies[0].frame.center[0]));
    assert!(producer.primary_positions[1] > producer.primary_positions[0]);
}

#[test]
fn later_phase_failure_does_not_publish_earlier_substeps_or_producer_cache_changes() {
    let mut bodies = [body(), body(), body()];
    let before = bodies.clone();
    let mut producer = producer();
    producer.fail_additional = true;
    let before_producer = producer.clone();
    let timing = OwnerTimeSteps::from_owner(0.02, 2, 0, 2).unwrap();
    assert_eq!(
        timing
            .advance_frame(&mut bodies, &mut producer, 3, 0)
            .unwrap_err(),
        Error::InvalidConstraint
    );
    assert_eq!(bodies, before);
    assert_eq!(producer, before_producer);
}

#[test]
fn empty_constraints_do_not_bypass_the_frame_phase_budget() {
    let mut bodies = [body(), body(), body()];
    let before = bodies.clone();
    let mut producer = producer();
    let before_producer = producer.clone();
    let timing = OwnerTimeSteps::from_owner(0.02, u32::MAX, 0, 2).unwrap();
    assert_eq!(
        timing
            .advance_frame(&mut bodies, &mut producer, 3, 0)
            .unwrap_err(),
        Error::WorkBudgetExceeded
    );
    assert_eq!(bodies, before);
    assert_eq!(producer, before_producer);
}
