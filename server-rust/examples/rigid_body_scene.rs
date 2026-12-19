//! Executable composition check with explicit test loads and supplied contacts.
//! This demonstrates generic body motion, not a playable tank or terrain queries.
use wot_offline_server::{
    body::lifecycle::RigidBody,
    orientation::FrameState,
    simulation::{self, Constraint},
    solver::{passes::PassSettings, prepare::Correction, surface::SurfaceConstraint},
};

fn main() {
    let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let mut bodies = [RigidBody::new(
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
    .expect("valid explicit scene body")];
    let settings = PassSettings::from_owner(1. / 32., 1, 3).unwrap();
    let mut cache = 0.;
    for tick in 0..160 {
        let (label, drive) = match tick {
            0..32 => ("drive", 2.),
            32..64 => ("coast", 0.),
            64..96 => ("brake", -2.),
            96..128 => ("hold", 0.),
            _ => ("contact_removed", 0.),
        };
        bodies[0].buffers.clear_forces_and_main();
        bodies[0].buffers.force = [drive, -8., 0.];
        let contacts = if tick < 128 {
            vec![Constraint::Surface(SurfaceConstraint {
                body: 0,
                axis: [0., -1., 0.],
                anchor: bodies[0].frame.center,
                inverse_dt: settings.inverse_dt(),
                softness: 0.,
                cached_impulse: cache,
                correction: Correction::None,
                lower: 0.,
                upper: f32::MAX,
            })]
        } else {
            vec![]
        };
        let report =
            simulation::advance(&mut bodies, &[settings.dt()], &contacts, settings, None, 3)
                .expect("scene step must be accepted");
        cache = report.rows.first().map_or(0., |row| row.impulse());
        println!(
            "{}",
            serde_json::json!({
                "tick": tick + 1,
                "time": (tick + 1) as f32 * settings.dt(),
                "phase": label,
                "center": bodies[0].frame.center,
                "velocity": bodies[0].linear_velocity,
                "contact_impulse": cache,
                "gameplay_ready": false,
            })
        );
    }
}
