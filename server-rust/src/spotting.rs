//! Who sees whom: the working adapter's spotting.py and foliage.py laws, with
//! the #1513 tree fall which decides where a felled crown ends up.
//!
//! Standing trees conceal nothing and stop no shell. Bushes hide a vehicle, and
//! so does a crown once its tree lies on the ground, exactly as in that source.
use crate::{
    collision::{CollisionScene, Trace},
    critical::Extra,
    destructibles::OrientedBox,
    geometry::Vec3,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    f64::consts::{FRAC_PI_2, PI, TAU},
    io::{self, Read},
};

const PROXIMITY_METRES: f64 = 50.;
const MAX_METRES: f64 = 445.;
const MEMORY_SECONDS: f64 = 10.;
/// SPOTTING_PROBE_SECONDS.
pub const SAMPLE_SECONDS: f64 = 0.5;
const MOVING_SPEED: f64 = 0.5;
const SHOT_SECONDS: f64 = 0.75;
const CAMOUFLAGE_LIMIT: f64 = 0.95;
const FOLIAGE_LIMIT: f64 = 0.6;
const FOLIAGE_PER_VOLUME: f64 = 0.15;
const TRANSPARENCY_METRES: f64 = 15.;
const EYE_HEIGHT: f64 = 2.;
const CHECK_HEIGHT: f64 = 1.5;
const END_TOLERANCE: f64 = 1.5;
const MAX_BYTES: u64 = 64 << 20;

/// A device which works only after its vehicle stood still for a while.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct StillDevice {
    /// View range through a stereoscope, or what a net adds to camouflage.
    pub value: f64,
    pub delay_seconds: f64,
}

/// One mounted vehicle, projected by its own client with a conscious crew.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub view_range: f64,
    /// Moving and stationary camouflage.
    pub camouflage: [f64; 2],
    /// What paint adds to both; no crewman takes it along.
    #[serde(default)]
    pub paint: f64,
    pub shot_factor: f64,
    #[serde(default)]
    pub stereoscope: Option<StillDevice>,
    #[serde(default)]
    pub net: Option<StillDevice>,
    /// View-range factor of every carrier of each skill; the best one counts.
    #[serde(default)]
    pub view_skills: Vec<BTreeMap<Extra, f64>>,
    /// Share of `camouflage` which each carrier of that skill contributes.
    #[serde(default)]
    pub camouflage_skill: BTreeMap<Extra, f64>,
}

/// What one vehicle sees and shows at this moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    pub view_range: f64,
    pub camouflage: [f64; 2],
    pub shot_factor: f64,
}

impl Definition {
    pub fn validate(&self) -> Result<(), &'static str> {
        let [moving, still] = self.camouflage;
        let sound = self.view_range.is_finite()
            && self.view_range > 0.
            && [moving, still, self.paint, self.shot_factor]
                .iter()
                .all(|value| (0. ..=1.).contains(value))
            && [&self.stereoscope, &self.net]
                .into_iter()
                .flatten()
                .flat_map(|device| [device.value, device.delay_seconds])
                .all(|value| value.is_finite() && value >= 0.)
            && self
                .view_skills
                .iter()
                .flatten()
                .all(|(name, factor)| name.is_crew() && factor.is_finite() && *factor >= 1.)
            && self
                .camouflage_skill
                .iter()
                .all(|(name, share)| name.is_crew() && (0. ..=1.).contains(share))
            && self.camouflage_skill.values().sum::<f64>() <= 1.;
        sound.then_some(()).ok_or("invalid_vehicle_spotting")
    }

    /// `vision` holds the losses of modules and crew roles; a crewman who is out
    /// also takes his skills along.
    pub fn sight(&self, still_seconds: f64, vision: f64, out: impl Fn(Extra) -> bool) -> Sight {
        let works = |device: &Option<StillDevice>| {
            device.and_then(|d| (still_seconds >= d.delay_seconds).then_some(d.value))
        };
        let skills: f64 = self
            .view_skills
            .iter()
            .map(|carriers| {
                let best = |awake: bool| {
                    carriers
                        .iter()
                        .filter(|&(&name, _)| !(awake && out(name)))
                        .fold(1., |best: f64, (_, &factor)| best.max(factor))
                };
                best(true) / best(false)
            })
            .product();
        let lost: f64 = self
            .camouflage_skill
            .iter()
            .filter(|&(&name, _)| out(name))
            .map(|(_, share)| share)
            .sum();
        let [moving, still] = self
            .camouflage
            .map(|value| value * (1. - lost) + self.paint);
        Sight {
            view_range: works(&self.stereoscope).unwrap_or(self.view_range) * vision * skills,
            camouflage: [moving, still + works(&self.net).unwrap_or(0.)],
            shot_factor: self.shot_factor,
        }
    }

    /// Whether each mounted still-only device works, for the client's panel.
    pub fn still_devices(&self, still_seconds: f64) -> [Option<bool>; 2] {
        [self.stereoscope, self.net].map(|d| d.map(|d| still_seconds >= d.delay_seconds))
    }
}

/// How long one vehicle has not moved; turning in place does not count.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stillness(Option<f64>);

impl Stillness {
    pub fn observe(&mut self, now: f64, speed: f64) {
        if speed > MOVING_SPEED {
            self.0 = None;
        } else {
            self.0.get_or_insert(now);
        }
    }

    pub fn seconds(&self, now: f64) -> f64 {
        self.0.map_or(0., |since| (now - since).max(0.))
    }
}

impl Sight {
    fn detection_distance(&self, target: &Sight, state: &Seen, foliage: f64) -> f64 {
        let mut camouflage = target.camouflage[usize::from(!state.moving())];
        if state.fired {
            camouflage *= target.shot_factor;
        }
        let camouflage = (camouflage + foliage.clamp(0., FOLIAGE_LIMIT)).min(CAMOUFLAGE_LIMIT);
        let view = self.view_range.max(PROXIMITY_METRES);
        (view - (view - PROXIMITY_METRES) * camouflage).clamp(PROXIMITY_METRES, MAX_METRES)
    }
}

/// The observed vehicle at one sample.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub position: Vec3,
    pub speed: f64,
    pub fired: bool,
}

impl Seen {
    fn moving(&self) -> bool {
        self.speed > MOVING_SPEED
    }
}

/// Whether one observer detects one target at this moment.
pub fn detects(scene: &CollisionScene, observer: (&Sight, Vec3), target: (&Sight, Seen)) -> bool {
    let (view, eye) = observer;
    let (hidden, seen) = target;
    let offset = seen.position - eye;
    let distance = offset.0[0].hypot(offset.0[2]);
    if distance <= PROXIMITY_METRES {
        return true;
    }
    if distance > MAX_METRES {
        return false;
    }
    let start = eye + Vec3([0., EYE_HEIGHT, 0.]);
    let end = seen.position + Vec3([0., CHECK_HEIGHT, 0.]);
    let clear = match scene.shell_raycast(start, end) {
        Ok(Trace::Clear) => true,
        Ok(Trace::Hit { hit }) => {
            (hit.position() - start).length() + END_TOLERANCE >= (end - start).length()
        }
        Ok(Trace::UnknownTerrain { .. }) | Err(_) => false,
    };
    clear && {
        let foliage = scene
            .foliage
            .as_ref()
            .map_or(0., |map| map.bonus(eye, seen.position, seen.fired));
        distance <= view.detection_distance(hidden, &seen, foliage)
    }
}

/// One side's knowledge of the other vehicle.
#[derive(Clone, Copy, Debug, Default)]
pub struct Contact {
    next_sample: f64,
    known_until: f64,
    fired_until: f64,
}

impl Contact {
    /// The first look comes at this time, so that not all happen together.
    pub fn from(next_sample: f64) -> Self {
        Self {
            next_sample,
            ..Self::default()
        }
    }

    /// The target of this contact fired.
    pub fn fired(&mut self, now: f64) {
        self.fired_until = now + SHOT_SECONDS;
    }

    pub fn known(&self, now: f64) -> bool {
        now < self.known_until
    }

    /// A designated target of the look just taken stays known longer.
    pub fn lengthen(&mut self, now: f64, seconds: f64) {
        self.known_until = self.known_until.max(now + MEMORY_SECONDS + seconds);
    }

    /// Somebody who was there still tells where this vehicle is.
    pub fn report(&mut self, now: f64) {
        self.known_until = self.known_until.max(now + MEMORY_SECONDS);
    }

    pub fn observe(&mut self, now: f64, detects: impl FnOnce(bool) -> bool) {
        if now < self.next_sample {
            return;
        }
        self.next_sample = now + SAMPLE_SECONDS;
        if detects(now < self.fired_until) {
            self.report(now);
        }
    }
}

/// `physicParams` of destructibles.xml in their stock order.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(from = "[f64; 7]")]
pub struct FallParameters {
    mass: f64,
    height: f64,
    spring_angle: f64,
    spring_stiffness: f64,
    spring_resistance: f64,
    air_resistance: f64,
    bury_depth: f64,
}

impl From<[f64; 7]> for FallParameters {
    fn from(value: [f64; 7]) -> Self {
        let [
            mass,
            height,
            spring_angle,
            spring_stiffness,
            spring_resistance,
            air_resistance,
            bury_depth,
        ] = value;
        Self {
            mass,
            height,
            spring_angle,
            spring_stiffness,
            spring_resistance,
            air_resistance,
            bury_depth,
        }
    }
}

impl FallParameters {
    pub fn sound(&self) -> bool {
        [
            self.spring_angle,
            self.spring_stiffness,
            self.spring_resistance,
            self.air_resistance,
            self.bury_depth,
        ]
        .iter()
        .all(|value| value.is_finite() && *value >= 0.)
            && [self.mass, self.height]
                .iter()
                .all(|value| value.is_finite() && *value > 0.)
    }
}

/// A standing tree: world position and the images of its three local axes.
#[derive(Clone, Copy, Debug)]
pub struct Trunk {
    pub position: Vec3,
    pub axes: [Vec3; 3],
    pub fall: FallParameters,
}

/// Stock `_DestructiblesAnimator` body: one angle about the trunk's foot.
#[derive(Clone, Debug)]
struct Fall {
    trunk: Trunk,
    yaw: f64,
    limit: f64,
    pitch: f64,
    speed: f64,
    seconds: f64,
}

/// `AreaDestructibles.encodeFallenTree` then `decodeFallenTree` for one angle.
fn quantized(angle: f64, steps: f64) -> f64 {
    let index = (steps * (angle + PI) / TAU).trunc().rem_euclid(steps);
    index / steps * TAU - PI
}

/// Native `wg_getDestructibleFallPitchConstr` (0x6b4ad0): how far a tree of
/// this unscaled height can lean toward `yaw` before the scenery holds it.
fn fall_limit(scene: &CollisionScene, foot: Vec3, height: f64, yaw: f64) -> f64 {
    const LEAN: f64 = PI / 36.;
    const STEEPEST: f64 = 1.48353;
    let height = height.max(0.2) * 0.95;
    let toward = |elevation: f64| {
        Vec3([
            yaw.sin() * elevation.cos(),
            elevation.sin(),
            yaw.cos() * elevation.cos(),
        ]) * height
    };
    // Of the reviewed face filters this one matches the client best (96.7%).
    // Native returns -1 for a clear ray; unknown terrain is no obstacle either.
    let distance = |start: Vec3, end: Vec3| match scene.raycast_without_destructibles(start, end) {
        Ok(Trace::Hit { hit }) => Some((hit.position() - start).length()),
        _ => None,
    };
    let leaning = foot + toward(FRAC_PI_2 - LEAN);
    if distance(foot + Vec3([0., height, 0.]), leaning).is_some() {
        return FRAC_PI_2 - STEEPEST;
    }
    let Some(drop) = distance(leaning, leaning - Vec3([0., 2. * height, 0.])) else {
        return FRAC_PI_2 + STEEPEST;
    };
    let ground = leaning - Vec3([0., drop, 0.]) - foot;
    let mut farthest = ground.length();
    let lowest = (ground.0[1] / (height * LEAN.sin())).atan() + 0.0628319;
    let mut best = lowest;
    let lift = distance(foot, foot + Vec3([0., height, 0.])).unwrap_or(0.) + 0.01;
    let base = foot + Vec3([0., lift, 0.]);
    let mut step = (STEEPEST - lowest) * 0.5;
    let mut elevation = lowest + step;
    step *= 0.5;
    while step >= 0.0122718 {
        match distance(base, base + toward(elevation)) {
            Some(reach) if reach > 0. && reach < height => {
                if reach > farthest {
                    farthest = reach;
                    best = elevation;
                }
                elevation += step;
            }
            _ => elevation -= step,
        }
        step *= 0.5;
    }
    FRAC_PI_2 - best
}

impl Fall {
    fn new(trunk: Trunk, yaw: f64, limit: f64, hull_speed: f64) -> Self {
        let discrete = hull_speed.abs().trunc().clamp(1., 3.);
        Self {
            trunk,
            yaw: quantized(yaw, 64.),
            limit: quantized(limit, 65536.),
            pitch: 0.,
            speed: (discrete + 1.) * 0.45,
            seconds: 0.,
        }
    }

    /// `__moveBody`; false once the tree has settled.
    fn step(&mut self, seconds: f64) -> bool {
        let scale = self.trunk.axes[1].length();
        let fall = self.trunk.fall;
        let height = fall.height * scale;
        let mass = fall.mass * scale.powi(3);
        if self.pitch < 0. || self.pitch > self.limit {
            self.speed = 0.;
            self.pitch = self.pitch.clamp(0., self.limit.max(0.));
        }
        let arm = height * height * 0.25;
        let mut torque = 0.5 * height * 9.81 * mass * self.pitch.sin()
            - self.speed * fall.air_resistance * scale * scale * arm;
        let depth = self.pitch + fall.spring_angle - self.limit;
        if depth > 0. {
            torque -= depth * fall.spring_stiffness * scale * scale * arm;
            torque -= self.speed * fall.spring_resistance * scale * scale * arm;
        }
        self.speed += seconds * torque / (mass * height * height / 3.);
        self.seconds += seconds;
        if self.speed.abs() + torque.abs() < PI / 500. || self.seconds > 8. {
            return false;
        }
        self.pitch += seconds * self.speed;
        true
    }

    /// `__positionBodyModel` applied to the crown's local bounds.
    fn volume(&self, [low, high]: [Vec3; 2]) -> OrientedBox {
        let (sin, cos) = self.yaw.sin_cos();
        let (tilt, upright) = self.pitch.sin_cos();
        let turned = |v: Vec3| {
            let [x, y, z] = v.0;
            let (side, ahead) = (x * cos - z * sin, x * sin + z * cos);
            let (y, ahead) = (y * upright - ahead * tilt, y * tilt + ahead * upright);
            Vec3([side * cos + ahead * sin, y, ahead * cos - side * sin])
        };
        let local = |point: Vec3| {
            (0..3).fold(Vec3::default(), |sum, axis| {
                sum + self.trunk.axes[axis] * point.0[axis]
            })
        };
        let half = (high - low) * 0.5;
        let buried = self.trunk.fall.bury_depth * self.trunk.axes[1].length() * tilt;
        OrientedBox {
            center: self.trunk.position - Vec3([0., buried, 0.])
                + turned(local((low + high) * 0.5)),
            half_axes: std::array::from_fn(|axis| turned(self.trunk.axes[axis] * half.0[axis])),
        }
    }
}

/// `_slab_interval` over `[-1, 1]`.
fn slab(start: f64, end: f64, [low, high]: [f64; 2], range: [f64; 2]) -> Option<[f64; 2]> {
    let delta = end - start;
    if delta.abs() <= 1e-9 {
        return (low..=high).contains(&start).then_some(range);
    }
    let (a, b) = ((low - start) / delta, (high - start) / delta);
    let range = [range[0].max(a.min(b)), range[1].min(a.max(b))];
    (range[0] <= range[1]).then_some(range)
}

/// Centre X/Z, vertical extent, inverse horizontal basis, strength, radius.
type Bush = [f64; 10];

fn bush_hides(bush: &Bush, start: Vec3, end: Vec3) -> bool {
    let [cx, bottom, cz, top, a, b, c, d, ..] = *bush;
    let local = |point: Vec3| {
        let (x, z) = (point.0[0] - cx, point.0[2] - cz);
        [a * x + b * z, c * x + d * z]
    };
    let (from, to) = (local(start), local(end));
    let mut range = Some([0., 1.]);
    for axis in 0..2 {
        range = range.and_then(|range| slab(from[axis], to[axis], [-1., 1.], range));
    }
    range
        .and_then(|range| slab(start.0[1], end.0[1], [bottom, top], range))
        .is_some()
}

/// `_horizontal_distance`: the nearest part of the baked parallelogram.
fn bush_distance(bush: &Bush, point: Vec3) -> f64 {
    let [cx, _, cz, _, a, b, c, d, _, radius] = *bush;
    let (dx, dz) = (point.0[0] - cx, point.0[2] - cz);
    if (a * dx + b * dz).abs() <= 1. && (c * dx + d * dz).abs() <= 1. {
        return 0.;
    }
    let determinant = a * d - b * c;
    if determinant.abs() <= 1e-12 {
        return (dx.hypot(dz) - radius).max(0.);
    }
    let corners = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]]
        .map(|[u, v]: [f64; 2]| [(d * u - b * v) / determinant, (a * v - c * u) / determinant]);
    (0..4)
        .map(|index| {
            let (start, end) = (corners[index], corners[(index + 1) % 4]);
            let (ex, ez) = (end[0] - start[0], end[1] - start[1]);
            let along =
                (((dx - start[0]) * ex + (dz - start[1]) * ez) / (ex * ex + ez * ez)).clamp(0., 1.);
            (dx - start[0] - along * ex).hypot(dz - start[1] - along * ez)
        })
        .fold(f64::INFINITY, f64::min)
}

fn crown_hides(crown: &OrientedBox, start: Vec3, end: Vec3) -> bool {
    let axes = crown.half_axes;
    let mut range = Some([0., 1.]);
    for (index, half) in axes.iter().enumerate() {
        let face = axes[(index + 1) % 3].cross(axes[(index + 2) % 3]);
        let size = face.dot(*half);
        if size.abs() <= 1e-12 {
            return false;
        }
        let local = |point: Vec3| (point - crown.center).dot(face) / size;
        range = range.and_then(|range| slab(local(start), local(end), [-1., 1.], range));
    }
    range.is_some()
}

/// The source bounds a tilted crown by its horizontal circumradius.
fn crown_distance(crown: &OrientedBox, point: Vec3) -> f64 {
    let mut radius: f64 = 0.;
    for signs in 0..4 {
        let sign = |bit: u32| if (signs >> bit) & 1 == 0 { 1. } else { -1. };
        let corner =
            crown.half_axes[0] + crown.half_axes[1] * sign(0) + crown.half_axes[2] * sign(1);
        radius = radius.max(corner.0[0].hypot(corner.0[2]));
    }
    let offset = point - crown.center;
    (offset.0[0].hypot(offset.0[2]) - radius).max(0.)
}

#[derive(Deserialize)]
struct Asset {
    format: String,
    version: u32,
    game_version: String,
    map: String,
    instances: Vec<Bush>,
    #[allow(clippy::type_complexity)]
    fallen_trees: Vec<(u32, u32, f64, f64, f64, f64, f64, f64, Option<usize>)>,
}

/// Soft cover of one map: the tracked `foliage/<map>.json` of the working mod.
pub struct Foliage {
    client_build: String,
    map: String,
    bushes: Vec<Bush>,
    /// Local crown bounds and the volume the tree had while it stood.
    crowns: BTreeMap<(u32, u32), ([Vec3; 2], Option<usize>)>,
    removed: BTreeSet<usize>,
    falling: Vec<(usize, Fall)>,
    fallen: Vec<([Vec3; 2], OrientedBox)>,
}

impl Foliage {
    pub fn read(source: impl Read) -> io::Result<Self> {
        let asset: Asset = serde_json::from_reader(source.take(MAX_BYTES))?;
        Self::build(asset).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }

    fn build(asset: Asset) -> Result<Self, String> {
        if asset.format != "offline-lan-0922-foliage" || asset.version != 4 {
            return Err("unsupported foliage format".into());
        }
        if !asset.instances.iter().flatten().all(|v| v.is_finite())
            || asset.instances.iter().any(|bush| bush[8] < 0.)
        {
            return Err("invalid foliage volume".into());
        }
        let mut crowns = BTreeMap::new();
        for (chunk, item, x0, y0, z0, x1, y1, z1, standing) in asset.fallen_trees {
            let bounds = [Vec3([x0, y0, z0]), Vec3([x1, y1, z1])];
            let sound = (0..3).all(|axis| bounds[0].0[axis] < bounds[1].0[axis])
                && bounds.iter().all(|corner| corner.finite())
                && standing.is_none_or(|index| index < asset.instances.len());
            if !sound || crowns.insert((chunk, item), (bounds, standing)).is_some() {
                return Err(format!("invalid fallen tree {chunk}/{item}"));
            }
        }
        Ok(Self {
            client_build: format!("wot-{}", asset.game_version),
            map: asset.map,
            bushes: asset.instances,
            crowns,
            removed: BTreeSet::new(),
            falling: Vec::new(),
            fallen: Vec::new(),
        })
    }

    /// Additive camouflage of one observer/target pair.
    pub fn bonus(&self, observer: Vec3, target: Vec3, fired: bool) -> f64 {
        let start = observer + Vec3([0., EYE_HEIGHT, 0.]);
        let end = target + Vec3([0., CHECK_HEIGHT, 0.]);
        // Cover beside the observer is transparent to it; cover beside a
        // vehicle which has just fired no longer hides that vehicle.
        let counts = |distance: &dyn Fn(Vec3) -> f64| {
            distance(observer) > TRANSPARENCY_METRES
                && !(fired && distance(target) <= TRANSPARENCY_METRES)
        };
        let bushes: f64 = self
            .bushes
            .iter()
            .enumerate()
            .filter(|(index, bush)| {
                !self.removed.contains(index)
                    && bush_hides(bush, start, end)
                    && counts(&|point| bush_distance(bush, point))
            })
            .map(|(_, bush)| bush[8])
            .sum();
        let crowns = self
            .fallen
            .iter()
            .filter(|(_, crown)| {
                crown_hides(crown, start, end) && counts(&|point| crown_distance(crown, point))
            })
            .count();
        (bushes + crowns as f64 * FOLIAGE_PER_VOLUME).min(FOLIAGE_LIMIT)
    }

    /// Current crown boxes of felled trees.
    pub fn fallen(&self) -> impl Iterator<Item = &OrientedBox> {
        self.fallen.iter().map(|(_, crown)| crown)
    }

    fn advance(&mut self, seconds: f64) {
        // `__update`: at most MAX_PHYS_UPDATE_DELAY in one step.
        let steps = (seconds / 0.02).ceil();
        let fallen = &mut self.fallen;
        self.falling.retain_mut(|(index, fall)| {
            let moving = (0..steps as usize).all(|_| fall.step(seconds / steps));
            // Stock drops a settled body before drawing its last step.
            if moving {
                let (bounds, crown) = &mut fallen[*index];
                *crown = fall.volume(*bounds);
            }
            moving
        });
    }

    pub(crate) fn restore(&mut self) {
        self.removed.clear();
        self.falling.clear();
        self.fallen.clear();
    }
}

impl CollisionScene {
    pub fn with_foliage(mut self, value: Foliage) -> Result<Self, &'static str> {
        if self.world().identity().is_none_or(|identity| {
            identity.map != value.map || identity.client_build != value.client_build
        }) {
            return Err("collision/foliage map identities disagree");
        }
        self.foliage = Some(value);
        Ok(self)
    }

    pub fn foliage(&self) -> Option<&Foliage> {
        self.foliage.as_ref()
    }

    /// Start dropping one tree's crown, if that tree has one.
    pub(crate) fn drop_crown(&mut self, wire: (u32, u32), trunk: Trunk, yaw: f64, hull_speed: f64) {
        let Some(&(bounds, standing)) = self.foliage.as_ref().and_then(|map| map.crowns.get(&wire))
        else {
            return;
        };
        let height = bounds[1].0[1] - bounds[0].0[1];
        let limit = fall_limit(self, trunk.position, height, yaw);
        let fall = Fall::new(trunk, yaw, limit, hull_speed);
        let map = self.foliage.as_mut().unwrap();
        map.removed.extend(standing);
        map.falling.push((map.fallen.len(), fall.clone()));
        map.fallen.push((bounds, fall.volume(bounds)));
    }

    pub fn advance_foliage(&mut self, seconds: f64) {
        if let Some(map) = &mut self.foliage {
            map.advance(seconds);
        }
    }
}

#[cfg(test)]
#[path = "spotting_tests.rs"]
mod tests;
