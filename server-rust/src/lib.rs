//! Standalone server foundations. No Python runtime or BigWorld dependency.
pub mod assets;
pub mod body;
pub mod chassis;
pub mod collision;
pub mod environment;
pub mod geometry;
pub mod machine;
pub mod modes;
pub mod motor;
pub mod orientation;
pub mod physics;
pub mod physics_runtime;
pub mod projectile;
pub mod room;
pub mod simulation;
pub mod solver;
pub mod spring;
pub mod support;
pub mod suspension;
pub mod track;
pub mod transport;
pub mod vehicle;
pub mod vehicle_geometry;
pub mod vehicle_modes;

pub const PROTOCOL_VERSION: u32 = 6;
pub const CLIENT_BUILD: &str = "wot-0.9.22.0.1-cn-1513";
pub const TICK_HZ: u32 = 30;
