//! One stationary damageable vehicle placed by an explicit development file.
//! This owner holds its armour, health, module and crew state and collision
//! pose. A physical tank session moves it.
//! A wreck keeps its collision model and still stops shells.
use crate::armor::{self, Blast, Contact, Face, Hit, Material, Power, Shell, Verdict};
use crate::assets::MapIdentity;
use crate::collision::{CollisionScene, Trace};
use crate::critical::{self, Change, Condition, Extra, Factors, Internals, Reach};
use crate::dispersion::Random;
use crate::equipment::Equipment;
use crate::geometry::{Bounds, Vec3};
use crate::hull_contact::{self, Shape};
use crate::opponent::Orders;
use crate::perils::Breath;
use crate::shot_geometry::{Mounts, Pose, rotate_x, rotate_y};
use crate::stun;
use crate::talent::Talents;
use crate::turret::{self, Part, Throw};
use crate::vehicle::Selection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{self, Read};
use std::sync::Arc;

/// The own tank is actor 1 of the development room.
pub const TARGET_ID: u32 = 2;
pub const OWN_ID: u32 = 1;
/// Component order of #1513 Vehicle.getComponents.
pub const COMPONENTS: [&str; 4] = [
    "vehicleChassis",
    "vehicleHull",
    "vehicleTurret",
    "vehicleGun",
];
/// Occlusion tolerance of the working adapter's vehicle/scenery ordering.
pub const OCCLUSION_EPSILON: f64 = 1e-3;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Triangle {
    vertices: [Vec3; 3],
    kind: u32,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ComponentResource {
    triangles: Vec<Triangle>,
    bounds: [Vec3; 2],
    materials: BTreeMap<u32, Material>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Components {
    chassis: ComponentResource,
    hull: ComponentResource,
    turret: ComponentResource,
    gun: ComponentResource,
}

#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct ArmorSelection {
    vehicle: String,
    chassis: String,
    turret: String,
    gun: String,
    engine: String,
    fuel_tank: String,
    radio: String,
}

/// Output of tools/bake_vehicle_armor_0922.py.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Armor {
    format: String,
    client_build: String,
    selection: ArmorSelection,
    max_health: u32,
    mounts: Mounts,
    components: Components,
    internals: Internals,
}

/// Controlled development placement, not a retail spawn.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub format: String,
    pub state_scope: String,
    pub map_identity: MapIdentity,
    pub selection: Selection,
    pub pose: Pose,
    pub armor: Armor,
    /// Absent orders leave the target parked and silent.
    #[serde(default)]
    pub orders: Option<Orders>,
}

struct Component {
    faces: Vec<Face>,
    bounds: Bounds,
    corners: [Vec3; 2],
    materials: BTreeMap<u32, Material>,
}

#[derive(Clone)]
struct Model {
    /// The components which hang together at this pose: all four, or what an
    /// exploded rack left of them.
    parts: std::ops::Range<usize>,
    map_identity: MapIdentity,
    selection: Selection,
    max_health: u32,
    pose: Pose,
    mounts: Mounts,
    components: Arc<[Component; 4]>,
    internals: Arc<Internals>,
}

#[derive(Clone)]
pub struct Target {
    pub id: u32,
    /// Player who shoots from this vehicle; its shells pass through it.
    pub owner: u64,
    pub orders: Option<Orders>,
    model: Model,
    shape: Shape,
    /// Scenario turret yaw and gun pitch of a fresh vehicle.
    rest: [f64; 2],
    health: u32,
    critical: critical::State,
    equipment: Equipment,
    /// Crew levels which ventilation, brotherhood and food add.
    level_increase: f64,
    repair: critical::Repair,
    stun: stun::State,
    /// What devices take off the duration and the strength of a stun.
    stun_resistance: [f64; 2],
    talents: Talents,
    breath: Breath,
    /// The turret which an exploded rack threw, once it lies on the ground.
    fallen: Option<Fallen>,
    /// Changes with each accepted hit; snapshots can be older than an event.
    revision: u64,
}

/// Turret and gun lying on their own, in the way of shells and hulls.
#[derive(Clone)]
struct Fallen {
    /// Time of the flight which is left; it is no obstacle in the air.
    lands_us: u64,
    /// This vehicle's components at a pose which puts its turret there.
    model: Model,
    bodies: Vec<hull_contact::Body>,
}

/// One resolved shell effect on this vehicle.
#[derive(Clone, Debug, Serialize)]
pub struct Impact {
    pub vehicle_id: u32,
    pub verdict: Verdict,
    /// Component index in #1513 order and its item type name.
    pub component: usize,
    pub component_name: &'static str,
    pub material_kind: u32,
    /// Nominal thickness; null for a material without an armour record.
    pub armor: Option<f64>,
    pub effective_armor: Option<f64>,
    pub piercing: Option<f64>,
    pub angle_cos: f64,
    pub position: Vec3,
    pub direction: Vec3,
    /// Caught by a burst elsewhere rather than struck by the shell.
    pub splash: bool,
    pub damage: u32,
    /// Visible module, crew and fire transitions of this one effect.
    pub critical: Vec<Change>,
    /// How long this effect alone would stun the crew.
    pub stun_us: Option<u64>,
    pub health: u32,
    pub revision: u64,
    /// The struck vehicle was already destroyed: a stop without a verdict.
    pub wreck: bool,
    /// Hull or turret armour decided, not a track or a screen.
    #[serde(skip)]
    pub structural: bool,
}

/// One chord of a flight against the frozen vehicle pose.
#[derive(Clone, Copy)]
pub struct Chord {
    pub start: Vec3,
    pub direction: Vec3,
    pub length: f64,
}

/// Used consumables, fire damage or repairs, without a shell behind them.
#[derive(Clone, Debug, Serialize)]
pub struct Aftermath {
    pub vehicle_id: u32,
    pub cause: &'static str,
    pub damage: u32,
    pub critical: Vec<Change>,
    pub health: u32,
    pub revision: u64,
}

/// A reachable blast with everything its ray passed on the way.
struct Burst {
    blast: Blast,
    direction: Vec3,
    through: Vec<Hit>,
}

/// Geometry left by one direct hit for its owner's continuation decision.
pub struct Strike {
    pub impact: Impact,
    pub contact: Option<Contact>,
}

impl Definition {
    pub fn read(source: impl Read) -> io::Result<Self> {
        let mut bytes = Vec::new();
        source.take(16_777_217).read_to_end(&mut bytes)?;
        if bytes.len() > 16_777_216 {
            return Err(io::Error::other("target file exceeds resource limit"));
        }
        serde_json::from_slice(&bytes).map_err(io::Error::other)
    }

    pub fn build(self) -> Result<Target, String> {
        let armor = self.armor;
        if self.format != "wot-development-target-v1"
            || self.state_scope != "controlled_development_scenario"
            || armor.format != "wot-vehicle-armor-v2"
            || armor.client_build != crate::CLIENT_BUILD
        {
            return Err("invalid development target".into());
        }
        self.map_identity.validate().map_err(str::to_owned)?;
        let [mount] = self.selection.turrets.as_slice() else {
            return Err("target requires one turret".into());
        };
        let expected = ArmorSelection {
            vehicle: self.selection.vehicle.clone(),
            chassis: self.selection.chassis.clone(),
            turret: mount.turret.clone(),
            gun: mount.gun.clone(),
            engine: self.selection.engine.clone(),
            fuel_tank: self.selection.fuel_tank.clone(),
            radio: self.selection.radio.clone(),
        };
        if armor.selection != expected {
            return Err("target armour belongs to another selection".into());
        }
        if armor.max_health == 0 || armor.mounts.turret_positions.len() != 1 {
            return Err("invalid target health or mounts".into());
        }
        armor.internals.validate()?;
        // Reject non-finite mounts and poses once, before any flight uses them.
        armor.mounts.shot(self.pose)?;
        let component = |resource: ComponentResource, fixed: bool| -> Result<Component, String> {
            let mut bounds = Bounds::empty();
            for triangle in &resource.triangles {
                for vertex in triangle.vertices {
                    if !vertex.finite() {
                        return Err("non-finite target armour vertex".into());
                    }
                    bounds.include(vertex);
                }
            }
            // A fixed turret can have no collision of its own; nothing hits it.
            if (resource.triangles.is_empty() && !fixed)
                || !resource.bounds.iter().all(|v| v.finite())
            {
                return Err("empty target armour component".into());
            }
            if resource.materials.values().any(|m| {
                !m.armor.is_finite()
                    || m.armor < 0.
                    || !m.vehicle_damage_factor.is_finite()
                    || m.vehicle_damage_factor < 0.
                    || m.critical.is_some_and(|c| {
                        c.channel > 1 || !c.chances.iter().all(|v| (0. ..=1.).contains(v))
                    })
            }) {
                return Err("invalid target armour material".into());
            }
            Ok(Component {
                faces: resource
                    .triangles
                    .into_iter()
                    .map(|t| Face {
                        vertices: t.vertices,
                        kind: t.kind,
                    })
                    .collect(),
                bounds,
                corners: resource.bounds,
                materials: resource.materials,
            })
        };
        if let Some(orders) = &self.orders {
            orders.validate()?;
        }
        let parts = armor.components;
        let shape = Shape::from_boxes(
            parts.chassis.bounds.map(|corner| corner.0),
            parts.hull.bounds[1].0[1],
            armor.mounts.hull_position.0[1],
        );
        Ok(Target {
            id: TARGET_ID,
            owner: crate::opponent::owner(TARGET_ID),
            orders: self.orders,
            health: armor.max_health,
            critical: Default::default(),
            equipment: Default::default(),
            level_increase: 0.,
            repair: Default::default(),
            stun: Default::default(),
            stun_resistance: [0.; 2],
            talents: Talents::default(),
            breath: Default::default(),
            revision: 1,
            shape,
            rest: [self.pose.turret_yaw, self.pose.gun_pitch],
            fallen: None,
            model: Model {
                parts: 0..COMPONENTS.len(),
                map_identity: self.map_identity,
                selection: self.selection,
                max_health: armor.max_health,
                pose: self.pose,
                mounts: armor.mounts,
                components: Arc::new([
                    component(parts.chassis, false)?,
                    component(parts.hull, false)?,
                    component(parts.turret, true)?,
                    component(parts.gun, false)?,
                ]),
                internals: Arc::new(armor.internals),
            },
        })
    }
}

impl Model {
    /// World vector to one component's space; the inverse of `outward`.
    fn inward(&self, component: usize, world: Vec3) -> Vec3 {
        let mut local = self.pose.inverse_vector(world);
        if component >= 2 {
            local = rotate_y(local, -self.pose.turret_yaw);
        }
        if component == 3 {
            local = rotate_x(local, -self.pose.gun_pitch);
        }
        local
    }

    fn outward(&self, component: usize, local: Vec3) -> Vec3 {
        let mut v = local;
        if component == 3 {
            v = rotate_x(v, self.pose.gun_pitch);
        }
        if component >= 2 {
            v = rotate_y(v, self.pose.turret_yaw);
        }
        self.pose.vector(v)
    }

    fn origin(&self, component: usize) -> Vec3 {
        let mut offset = Vec3::default();
        if component >= 1 {
            offset = offset + self.mounts.hull_position;
        }
        if component >= 2 {
            offset = offset + self.mounts.turret_positions[0];
        }
        if component == 3 {
            offset = offset + rotate_y(self.mounts.gun_position, self.pose.turret_yaw);
        }
        self.pose.position + self.pose.vector(offset)
    }

    /// Ordered native-style armour intersections along one chord.
    fn hits(&self, chord: Chord) -> Vec<Hit> {
        let mut hits = Vec::new();
        for index in self.parts.clone() {
            let component = &self.components[index];
            let start = self.inward(index, chord.start - self.origin(index));
            let direction = self.inward(index, chord.direction);
            if component
                .bounds
                .entry(start, direction, chord.length)
                .is_none()
            {
                continue;
            }
            for (distance, angle_cos, normal, kind) in
                armor::faces_hit(&component.faces, start, direction, chord.length)
            {
                hits.push(Hit {
                    distance,
                    angle_cos,
                    normal: self.outward(index, normal),
                    component: index,
                    kind,
                    material: component.materials.get(&kind).copied(),
                });
            }
        }
        hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        hits
    }

    /// Candidate blast directions from each structural component's box. They
    /// only aim rays: every damage candidate still needs a real plate hit.
    fn blast_points(&self, burst: Vec3, radius: f64) -> Vec<Vec3> {
        let mut points: Vec<Vec3> = Vec::new();
        for (index, component) in self.components.iter().enumerate() {
            if !component.materials.values().any(Material::structural) {
                continue;
            }
            let local = self.inward(index, burst - self.origin(index));
            let [low, high] = component.corners;
            let closest = Vec3(std::array::from_fn(|i| {
                local.0[i].min(high.0[i]).max(low.0[i])
            }));
            if (local - closest).length() > radius {
                continue;
            }
            let middle = (low + high) * 0.5;
            let mut candidates = vec![closest];
            for axis in 0..3 {
                for bound in [low.0[axis], high.0[axis]] {
                    for mut point in [middle, closest] {
                        point.0[axis] = bound;
                        candidates.push(point);
                    }
                }
            }
            for point in candidates {
                let world = self.origin(index) + self.outward(index, point);
                if !points.contains(&world) {
                    points.push(world);
                }
            }
        }
        points
    }

    /// Largest reachable blast damage among real structural plates.
    fn blast(
        &self,
        shell: &Shell,
        burst: Vec3,
        incoming: Vec3,
        rolled: f64,
        scene: &CollisionScene,
        seed: Option<(Chord, &[Hit])>,
    ) -> Option<Burst> {
        let radius = shell.explosion?.radius;
        let mut points = self.blast_points(burst, radius);
        let mut found = Vec::new();
        if let Some((chord, hits)) = seed {
            let end = chord.start + chord.direction * chord.length;
            let blast = armor::blast(shell, burst, chord.start, end, hits, rolled);
            found.extend(blast.map(|blast| burst_through(chord, burst, blast, hits, radius)));
            points.insert(0, burst + chord.direction * radius);
        }
        for point in points {
            let delta = point - burst;
            if delta.length() <= 1e-9 {
                continue;
            }
            let direction = delta * (1. / delta.length());
            let chord = Chord {
                start: burst - direction * OCCLUSION_EPSILON,
                direction,
                length: radius + OCCLUSION_EPSILON,
            };
            let end = burst + direction * radius;
            let hits = self.hits(chord);
            let blast = armor::blast(shell, burst, chord.start, end, &hits, rolled);
            found.extend(blast.map(|blast| burst_through(chord, burst, blast, &hits, radius)));
        }
        found.sort_by(|a, b| {
            (b.blast.damage.cmp(&a.blast.damage))
                .then(a.blast.distance.total_cmp(&b.blast.distance))
        });
        // Keep the visibility ray on the incoming side of a surface burst.
        let eye = burst - incoming * (2. * OCCLUSION_EPSILON);
        found.into_iter().find(
            |Burst {
                 blast: candidate, ..
             }| {
                if (candidate.point - burst).length() <= OCCLUSION_EPSILON {
                    return true;
                }
                let distance = (candidate.point - eye).length();
                match scene.shell_raycast(eye, candidate.point) {
                    Ok(Trace::Clear) => true,
                    Ok(Trace::Hit { hit }) => {
                        hit.fraction() * distance + OCCLUSION_EPSILON >= distance
                    }
                    // Missing coverage cannot prove an unobstructed blast path.
                    Ok(Trace::UnknownTerrain { .. }) | Err(_) => false,
                }
            },
        )
    }
}

/// The source hands its module law only what this ray met inside the radius,
/// up to the plate which took the blast.
fn burst_through(chord: Chord, burst: Vec3, blast: Blast, hits: &[Hit], radius: f64) -> Burst {
    let along = (burst - chord.start).dot(chord.direction);
    let through = hits
        .iter()
        .filter(|hit| {
            let point = chord.start + chord.direction * hit.distance;
            hit.distance >= along - 1e-3
                && hit.distance <= blast.hit.distance
                && (point - burst).length() <= radius
        })
        .copied()
        .collect();
    Burst {
        blast,
        direction: chord.direction,
        through,
    }
}

/// What one shell effect can reach inside the vehicle.
enum Inside {
    Nothing,
    /// The rest of a solid shell's trace.
    Ray(Chord),
    /// A 45 degree cone of ten calibres from the burst or breached plate.
    Cone {
        apex: Vec3,
        axis: Vec3,
        depth: f64,
    },
}

impl Model {
    fn contacts(&self, chord: Chord, hits: &[Hit], inside: Inside) -> Vec<critical::Contact> {
        let mut contacts: Vec<_> = hits
            .iter()
            .map(|hit| critical::Contact {
                distance: hit.distance,
                plate: hit.material.is_some_and(|m| m.structural() && m.armor > 0.),
                exposed: hit.material.and_then(|m| m.critical),
                along: (hit.component == 0).then(|| {
                    let point = chord.start + chord.direction * hit.distance;
                    self.inward(0, point - self.origin(0)).0[2]
                }),
            })
            .collect();
        for zone in &self.internals.zones {
            // The collision model already offered this device to the shell.
            if contacts
                .iter()
                .take(hits.len())
                .any(|c| c.exposed.is_some_and(|e| e.extra == zone.extra))
            {
                continue;
            }
            let part = zone.component as usize;
            let local = |point| self.inward(part, point - self.origin(part));
            let distance = match inside {
                Inside::Nothing => None,
                Inside::Ray(ray) => zone
                    .entry(
                        local(ray.start),
                        self.inward(part, ray.direction * ray.length),
                    )
                    .map(|fraction| fraction * ray.length),
                Inside::Cone { apex, axis, depth } => {
                    zone.cone_entry(local(apex), self.inward(part, axis), depth)
                }
            };
            contacts.extend(distance.map(|distance| critical::Contact {
                distance,
                plate: false,
                exposed: Some(critical::Exposed {
                    extra: zone.extra,
                    channel: 1,
                    chances: zone.chances,
                }),
                along: None,
            }));
        }
        contacts
    }
}

impl Target {
    pub fn map_identity(&self) -> &MapIdentity {
        &self.model.map_identity
    }

    pub fn selection(&self) -> &Selection {
        &self.model.selection
    }

    pub fn pose(&self) -> Pose {
        self.model.pose
    }

    pub fn shape(&self) -> Shape {
        self.shape
    }

    /// Follow the hull of the physical session which carries this vehicle.
    /// Turret and gun angles are not physical and stay with this owner.
    pub fn place(&mut self, hull: Pose) {
        self.model.pose = Pose {
            turret_yaw: self.model.pose.turret_yaw,
            gun_pitch: self.model.pose.gun_pitch,
            ..hull
        };
    }

    /// The controlled tank mounts the same selected vehicle, so the target's
    /// authored armour and health describe it too.
    pub fn twin(&self, id: u32, owner: u64) -> Self {
        let mut twin = self.clone();
        (twin.id, twin.owner, twin.orders) = (id, owner, None);
        twin.health = twin.model.max_health;
        twin.critical = Default::default();
        twin.equipment = Default::default();
        twin.level_increase = 0.;
        twin.repair = Default::default();
        twin.stun = Default::default();
        twin.stun_resistance = [0.; 2];
        twin.talents = Talents::default();
        twin.breath = Default::default();
        twin.mount_turret();
        twin
    }

    /// Mount devices which strengthen modules, on a fresh vehicle only.
    pub fn reinforce(&mut self, factors: &BTreeMap<critical::Extra, f64>) {
        Arc::make_mut(&mut self.model.internals).reinforce(factors);
    }

    /// Set the relative turret yaw and gun pitch.
    pub fn lay(&mut self, [turret_yaw, gun_pitch]: [f64; 2]) {
        self.model.pose.turret_yaw = turret_yaw;
        self.model.pose.gun_pitch = gun_pitch;
    }

    pub fn muzzle_ray(&self) -> Result<(Vec3, Vec3), &'static str> {
        self.model.mounts.shot(self.model.pose)
    }

    /// Centre of the mounted hull box.
    pub fn center(&self) -> Vec3 {
        let [low, high] = self.model.components[1].corners;
        self.model.origin(1) + self.model.outward(1, (low + high) * 0.5)
    }

    /// `body_samples`: the middles of hull and turret and both sides of the hull.
    pub fn body_points(&self) -> [Vec3; 4] {
        let point = |part: usize, aside: f64| {
            let [low, high] = self.model.components[part].corners;
            let mut local = (low + high) * 0.5;
            local.0[0] += (high.0[0] - low.0[0]) * 0.25 * aside;
            self.model.origin(part) + self.model.outward(part, local)
        };
        [point(1, 0.), point(2, 0.), point(1, -1.), point(1, 1.)]
    }

    pub fn condition(&self) -> Value {
        json!({"id":self.id,"health":self.health,"max_health":self.model.max_health,
            "revision":self.revision,"critical":self.critical_snapshot(),
            "equipment":self.equipment.status(),"stun":self.stun.status(),
            "drowning_us":self.breath.held_us().filter(|_| self.alive())})
    }

    fn critical_snapshot(&self) -> Value {
        let speed = self.repair_speed();
        let mut value = self
            .critical
            .snapshot(&self.model.internals, speed, self.level_increase);
        value["factors"] = json!(self.factors());
        // A rack which explodes always takes the vehicle and its turret along.
        value["ammo_rack"] = json!(self.critical.ammo_rack());
        value
    }

    fn repair_speed(&self) -> f64 {
        self.repair.speed(&self.critical) * self.equipment.passives().repair
    }

    /// Mount the toolbox and repair skills for the rest of this generation.
    pub fn repair_with(&mut self, repair: critical::Repair) {
        self.repair = repair;
    }

    /// Raise the crew for the rest of this generation. An unconscious crewman
    /// loses this too, so his loss weighs more than in the default crew.
    pub fn raise_crew(&mut self, level_increase: f64) {
        self.level_increase = level_increase;
    }

    /// Crew skills and a spall liner for the rest of this generation.
    pub fn trust(&mut self, talents: Talents) {
        self.talents = talents;
    }

    pub fn device_chance(&self) -> f64 {
        self.talents
            .device_chance(|name| self.critical.is_out(name))
    }

    /// Share of ram damage which the driver takes off and adds.
    pub(crate) fn ram_bonus(&self) -> f64 {
        self.talents.ram_bonus(|name| self.critical.is_out(name))
    }

    /// The shell as the armour behind a spall liner meets it.
    fn lined(&self, shell: &Shell) -> Shell {
        let mut shell = *shell;
        if let Some(explosion) = &mut shell.explosion {
            explosion.absorption_factor *= self.talents.spall;
        }
        shell
    }

    /// Armour factor against a ram.
    pub(crate) fn spall(&self) -> f64 {
        self.talents.spall
    }

    pub(crate) fn extra_memory(&self, aside: f64) -> f64 {
        self.talents
            .extra_memory(aside, |name| self.critical.is_out(name))
    }

    pub(crate) fn last_report(&self) -> f64 {
        self.talents.last_report(|name| self.critical.is_out(name))
    }

    /// Devices which shorten and weaken a stun, for the rest of this generation.
    pub fn resist_stun(&mut self, resistance: [f64; 2]) {
        self.stun_resistance = resistance;
    }

    /// Mount consumables for the rest of this generation.
    pub fn equip(&mut self, equipment: Equipment) {
        self.equipment = equipment;
    }

    /// Use one consumable on command of its owner.
    pub fn use_equipment(
        &mut self,
        id: u32,
        selected: Option<critical::Extra>,
        active: Option<bool>,
    ) -> Result<Aftermath, &'static str> {
        if !self.alive() {
            return Err("tank_destroyed");
        }
        let before = self.critical.clone();
        match active {
            Some(active) => self.equipment.switch(id, active)?,
            None => self.equipment.activate(
                id,
                selected,
                &mut self.critical,
                &mut self.stun,
                &self.model.internals,
            )?,
        }
        let changes = self.critical.changes_since(&before);
        Ok(self.aftermath("equipment", 0, changes))
    }

    fn aftermath(&mut self, cause: &'static str, amount: u32, critical: Vec<Change>) -> Aftermath {
        let damage = self.damage(amount);
        Aftermath {
            vehicle_id: self.id,
            cause,
            damage,
            critical,
            health: self.health,
            revision: self.revision,
        }
    }

    pub fn critical(&self) -> &critical::State {
        &self.critical
    }

    /// Engine power factor of fuel and an active limiter.
    pub fn engine_power(&self) -> f64 {
        self.equipment.passives().power
    }

    pub fn factors(&self) -> Factors {
        let mut lost = self
            .critical
            .factors(&self.model.internals, self.level_increase);
        let out = |name| self.critical.is_out(name);
        if self.critical.condition(Extra::Gun) == Condition::Critical {
            lost.dispersion *= self.talents.damaged_gun(out);
        }
        if self.critical.is_destroyed(Extra::SurveyingDevice) {
            lost.vision *= self.talents.broken_optics(out);
        }
        match self.stun.present() {
            Some(stun) => stun.effects.worsen(lost),
            None => lost,
        }
    }

    /// Consumables, fire and repairs of one tick, as far as they are visible.
    pub fn recover(&mut self, elapsed_us: u64) -> Vec<Aftermath> {
        let mut results = Vec::new();
        if let Some(fallen) = &mut self.fallen {
            fallen.lands_us = fallen.lands_us.saturating_sub(elapsed_us);
        }
        self.equipment.advance(elapsed_us);
        self.stun.advance(elapsed_us);
        for cause in ["equipment", "fire", "repair"] {
            if !self.alive() {
                break;
            }
            let before = self.critical.clone();
            let internals = self.model.internals.clone();
            let mut amount = 0;
            match cause {
                "equipment" => {
                    let crew = self.orders.is_some();
                    self.equipment
                        .poll(&mut self.critical, &mut self.stun, &internals, crew);
                    let wear = self.equipment.engine_wear(elapsed_us);
                    self.critical
                        .wear(&internals, critical::Extra::Engine, wear);
                }
                "fire" => {
                    let health = self.model.max_health;
                    amount = self.critical.burn(&internals, elapsed_us, health);
                }
                _ => {
                    let speed = self.repair_speed();
                    self.critical.repair(&internals, elapsed_us, speed);
                }
            }
            let critical = self.critical.changes_since(&before);
            if amount == 0 && critical.is_empty() {
                continue;
            }
            results.push(self.aftermath(cause, amount, critical));
        }
        results
    }

    /// The turret ring in the world, which water must not cover.
    pub fn turret_ring(&self) -> Vec3 {
        self.model.origin(2)
    }

    /// Spend one interval above or under water. The crew drowns only once.
    pub fn breathe(&mut self, submerged: bool, elapsed_us: u64) -> Option<Aftermath> {
        let drowned = self.alive() && self.breath.advance(submerged, elapsed_us);
        drowned.then(|| self.aftermath("drowning", self.health, Vec::new()))
    }

    /// Take the landing at one closing speed, if it was hard enough to hurt.
    pub fn fall(&mut self, impact_speed: f64) -> Option<Aftermath> {
        let amount = crate::perils::fall_damage(self.max_health(), impact_speed);
        (self.alive() && amount > 0).then(|| self.aftermath("fall", amount, Vec::new()))
    }

    pub fn health(&self) -> u32 {
        self.health
    }

    pub fn max_health(&self) -> u32 {
        self.model.max_health
    }

    /// Remaining part of the full health.
    pub fn health_share(&self) -> f64 {
        f64::from(self.health) / f64::from(self.max_health())
    }

    pub fn stunned(&self) -> bool {
        self.stun.present().is_some()
    }

    pub fn alive(&self) -> bool {
        self.health > 0
    }

    /// Restore a fresh vehicle for the next tank generation.
    pub fn reset(&mut self) {
        self.health = self.model.max_health;
        self.critical = Default::default();
        self.equipment = Default::default();
        self.repair = Default::default();
        self.stun = Default::default();
        self.stun_resistance = [0.; 2];
        self.talents = Talents::default();
        self.breath = Default::default();
        self.mount_turret();
        self.revision += 1;
        self.lay(self.rest);
    }

    /// Distance to the first armour face on one chord.
    pub fn first_contact(&self, chord: Chord) -> Option<f64> {
        self.hits(chord).first().map(|hit| hit.distance)
    }

    /// Armour of the vehicle and of its turret on the ground beside it.
    fn hits(&self, chord: Chord) -> Vec<Hit> {
        let mut hits = self.model.hits(chord);
        if let Some(fallen) = self.fallen.as_ref().filter(|v| v.lands_us == 0) {
            hits.extend(fallen.model.hits(chord));
            hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        }
        hits
    }

    fn mount_turret(&mut self) {
        self.model.parts = 0..COMPONENTS.len();
        self.fallen = None;
    }

    #[cfg(test)]
    pub(crate) fn detonate(&mut self) {
        self.critical.detonate();
        self.damage(self.health);
    }

    /// Whether an exploded rack has just torn the turret off.
    pub fn loses_turret(&self) -> bool {
        !self.alive() && self.critical.ammo_rack() && self.model.parts.end > 2
    }

    pub fn threw_turret(&self) -> bool {
        self.fallen.is_some()
    }

    /// Take turret and gun off the hull and, if they `may_fly`, freeze their
    /// flight against the present scenery.
    pub fn throw_turret(
        &mut self,
        may_fly: bool,
        scene: &CollisionScene,
        random: &mut Random,
    ) -> Option<Throw> {
        self.model.parts = 0..2;
        let gun = self.model.mounts.gun_position;
        let corners = |part: usize| self.model.components[part].corners;
        let parts = [
            Part::new(corners(2), Vec3::default())?,
            Part::new(corners(3), gun)?,
        ];
        if !may_fly {
            return None;
        }
        let hull = self.model.pose;
        let (velocity, spin) = turret::impulse(random);
        let clearance = (-corners(2)[0].0[1]).max(0.);
        let collide = |start, end| match scene.vehicle_raycast(start, end) {
            Ok(Trace::Hit { hit }) => Some(hit.position()),
            _ => None,
        };
        let mut flight = turret::resolve(self.turret_ring(), velocity, clearance, collide);
        let attitude = [hull.yaw + hull.turret_yaw, hull.pitch, hull.roll];
        let [yaw, pitch, roll] = turret::rest_attitude(attitude, spin, flight.duration);
        let mut pose = Pose {
            position: Vec3::default(),
            yaw,
            pitch,
            roll,
            turret_yaw: 0.,
            gun_pitch: 0.,
        };
        if let Some(contact) = flight.contact {
            // The rotated turret or its gun stands on the accepted contact.
            let lowest = |part: &Part| pose.vector(part.center).0[1] - part.half.0[1];
            flight.rest.0[1] = contact.0[1] - parts.iter().map(lowest).fold(f64::MAX, f64::min);
            let bodies = parts
                .iter()
                .map(|part| turret::obstacle(part, flight.rest + pose.vector(part.center), yaw));
            let bodies = bodies.collect();
            let mut model = self.model.clone();
            model.parts = 2..COMPONENTS.len();
            model.pose = pose;
            pose.position = flight.rest - model.origin(2);
            model.pose = pose;
            self.fallen = Some(Fallen {
                lands_us: (flight.duration * 1e6) as u64,
                model,
                bodies,
            });
        }
        Some(Throw {
            vehicle_id: self.id,
            flight,
            attitude,
            spin,
        })
    }

    /// The landed turret and gun as bodies which hulls cannot move.
    pub fn debris(&self) -> &[hull_contact::Body] {
        match &self.fallen {
            Some(fallen) if fallen.lands_us == 0 => &fallen.bodies,
            _ => &[],
        }
    }

    /// Nominal structural armour behind `point` along the horizontal `inward`
    /// normal, from outside the hull to its centre plane. Tracks and screens do
    /// not absorb a ram.
    pub fn contact_armor(&self, hull: Pose, point: Vec3, inward: [f64; 2]) -> Option<f64> {
        let mut placed = self.model.clone();
        placed.pose = Pose {
            turret_yaw: placed.pose.turret_yaw,
            gun_pitch: placed.pose.gun_pitch,
            ..hull
        };
        let direction = Vec3([inward[0], 0., inward[1]]);
        let depth = (hull.position - point).dot(direction);
        if depth < -1e-6 {
            return None;
        }
        let reach = self.shape.half_width.hypot(self.shape.half_length) + 1.;
        let hits = placed.hits(Chord {
            start: point - direction * reach,
            direction,
            length: reach + depth.max(0.),
        });
        for hit in hits {
            let material = hit.material?;
            if material.armor > 0. && material.vehicle_damage_factor > 0. {
                return Some(material.armor);
            }
        }
        None
    }

    pub(crate) fn rammed(&mut self, amount: u32, armor: f64) -> crate::ram::Loss {
        let damage = if amount > 0 { self.damage(amount) } else { 0 };
        crate::ram::Loss {
            vehicle_id: self.id,
            armor,
            damage,
            health: self.health,
            revision: self.revision,
        }
    }

    fn damage(&mut self, amount: u32) -> u32 {
        let dealt = amount.min(self.health);
        self.health -= dealt;
        self.revision += 1;
        if self.health == 0 {
            self.critical.die(&self.model.internals);
            self.stun.clear();
        }
        dealt
    }

    /// Roll modules and crew, then take the vehicle damage of one effect. A
    /// detonated ammunition rack destroys the vehicle outright.
    fn suffer(
        &mut self,
        shell: &Shell,
        reach: Reach,
        contacts: Vec<critical::Contact>,
        amount: u32,
        random: &mut Random,
    ) -> (u32, Vec<Change>) {
        let before = self.critical.clone();
        let internals = self.model.internals.clone();
        let mut passives = self.equipment.passives();
        passives.fire_chance *= self.talents.fire_chance(|name| before.is_out(name));
        passives.crew_hit *= self.talents.crew_hit;
        self.critical
            .strike(&internals, shell, reach, contacts, passives, random);
        let changes = self.critical.changes_since(&before);
        let amount = if self.critical.ammo_rack() {
            self.health
        } else {
            amount
        };
        (self.damage(amount), changes)
    }

    /// Stun the crew which outlived a burst `distance` metres from its armour.
    fn daze(&mut self, shell: &Shell, damage: u32, distance: Option<f64>) -> Option<u64> {
        if !self.alive() {
            return None;
        }
        let passive = self.equipment.passives().stun_resistance;
        let resistance = [0, 1].map(|index| self.stun_resistance[index] + passive[index]);
        let stun = shell
            .stun?
            .hit(f64::from(damage), shell.damage, distance?, resistance)?;
        self.stun.add(stun);
        Some(stun.remaining_us)
    }

    /// Resolve the shell which reached `first` metres along this chord.
    /// `rolled` is the shell's one frozen damage roll.
    #[allow(clippy::too_many_arguments)]
    pub fn strike(
        &mut self,
        shell: &Shell,
        chord: Chord,
        first: f64,
        power: Power,
        rolled: f64,
        scene: &CollisionScene,
        random: &mut Random,
    ) -> Option<Strike> {
        let model = self.model.clone();
        // Ten calibres from the first material, tracks and screens included.
        let depth = first + shell.caliber / 100.;
        let mut trace = chord;
        if shell.kind != armor::Kind::HighExplosive {
            trace.length = trace.length.max(depth);
        }
        let all = self.hits(trace);
        let limit = all.partition_point(|hit| hit.distance <= depth + 1e-6);
        let hits = &all[..limit];
        let entry = *hits.first()?;
        let contact = armor::resolve(shell, power, hits);
        let stop = contact.map_or(entry, |contact| contact.hit);
        let verdict = contact.map_or(Verdict::Resisted, |contact| contact.verdict);
        let position = chord.start + chord.direction * stop.distance;
        let wreck = !self.alive();
        let explosive = shell.kind == armor::Kind::HighExplosive;
        let cone = |apex, axis| Inside::Cone {
            apex,
            axis,
            depth: shell.caliber / 100.,
        };
        let mut reached = contact.map(|_| 0.);
        let (damage, critical) = if wreck {
            (0, Vec::new())
        } else {
            match verdict {
                // A deflected shell touches nothing behind or beside its plate.
                Verdict::Ricochet => (self.damage(0), Vec::new()),
                Verdict::Pierced => {
                    let (reach, inside) = if explosive {
                        (Reach::Blast, cone(position, chord.direction))
                    } else {
                        let ray = Chord {
                            length: depth,
                            ..chord
                        };
                        (Reach::Through, Inside::Ray(ray))
                    };
                    let contacts = model.contacts(chord, hits, inside);
                    self.suffer(shell, reach, contacts, rolled as u32, random)
                }
                Verdict::Resisted if !explosive => {
                    let contacts = model.contacts(chord, hits, Inside::Nothing);
                    self.suffer(shell, Reach::Stopped, contacts, 0, random)
                }
                Verdict::Resisted => {
                    let rolled = rolled.trunc();
                    let seed = Some((chord, all.as_slice()));
                    let lined = self.lined(shell);
                    let (contacts, damage) =
                        match model.blast(&lined, position, chord.direction, rolled, scene, seed) {
                            // The cone starts where the blast reached the hull; its
                            // depth is not spent on the gap outside.
                            Some(burst) => {
                                reached = Some(burst.blast.distance);
                                (
                                    model.contacts(
                                        chord,
                                        &burst.through,
                                        cone(burst.blast.point, burst.direction),
                                    ),
                                    burst.blast.damage,
                                )
                            }
                            None => {
                                let met = hits
                                    .partition_point(|hit| hit.distance <= stop.distance + 1e-6);
                                (model.contacts(chord, &hits[..met], Inside::Nothing), 0)
                            }
                        };
                    self.suffer(shell, Reach::Blast, contacts, damage, random)
                }
            }
        };
        let stun_us = self.daze(shell, damage, reached);
        Some(Strike {
            impact: Impact {
                vehicle_id: self.id,
                verdict,
                component: stop.component,
                component_name: COMPONENTS[stop.component],
                material_kind: stop.kind,
                armor: stop.material.map(|material| material.armor),
                effective_armor: contact.map(|contact| contact.effective_armor),
                piercing: contact.map(|contact| contact.piercing),
                angle_cos: stop.angle_cos,
                position,
                direction: chord.direction,
                splash: false,
                damage,
                critical,
                stun_us,
                health: self.health,
                revision: self.revision,
                wreck,
                structural: contact.is_some_and(|contact| {
                    contact.hit.material.is_some_and(|plate| plate.structural())
                }),
            },
            contact,
        })
    }

    /// Burst of a high-explosive shell which stopped on the scenery. One which
    /// takes no health can still stun, but reaches no module.
    pub fn splash(
        &mut self,
        shell: &Shell,
        burst: Vec3,
        incoming: Vec3,
        rolled: f64,
        scene: &CollisionScene,
        random: &mut Random,
    ) -> Option<Impact> {
        if !self.alive() {
            return None;
        }
        let model = self.model.clone();
        let Burst {
            blast,
            direction,
            through,
        } = model
            .blast(
                &self.lined(shell),
                burst,
                incoming,
                rolled.trunc(),
                scene,
                None,
            )
            .filter(|burst| burst.blast.damage > 0 || shell.stun.is_some())?;
        let ray = Chord {
            start: burst - direction * OCCLUSION_EPSILON,
            direction,
            length: 0.,
        };
        let cone = Inside::Cone {
            apex: blast.point,
            axis: direction,
            depth: shell.caliber / 100.,
        };
        let contacts = model.contacts(ray, &through, cone);
        let (damage, critical) = if blast.damage > 0 {
            self.suffer(shell, Reach::Blast, contacts, blast.damage, random)
        } else {
            (0, Vec::new())
        };
        let stun_us = self.daze(shell, damage, Some(blast.distance));
        if blast.damage == 0 {
            stun_us?;
            self.damage(0);
        }
        let delta = blast.point - burst;
        let length = delta.length();
        Some(Impact {
            vehicle_id: self.id,
            // The working adapter reports an effective blast as a damaging hit.
            verdict: if blast.damage > 0 {
                Verdict::Pierced
            } else {
                Verdict::Resisted
            },
            component: blast.hit.component,
            component_name: COMPONENTS[blast.hit.component],
            material_kind: blast.hit.kind,
            armor: blast.hit.material.map(|material| material.armor),
            effective_armor: None,
            piercing: None,
            angle_cos: blast.hit.angle_cos,
            position: blast.point,
            direction: if length > 1e-9 {
                delta * (1. / length)
            } else {
                incoming
            },
            splash: true,
            damage,
            critical,
            stun_us,
            health: self.health,
            revision: self.revision,
            wreck: false,
            structural: true,
        })
    }

    pub fn snapshot(&self) -> Value {
        json!({"id":self.id,"selection":self.model.selection,"pose":self.model.pose,
            "max_health":self.model.max_health,"health":self.health,
            "alive":self.alive(),"revision":self.revision,
            "critical":self.critical_snapshot(),"stun":self.stun.status()})
    }
}
