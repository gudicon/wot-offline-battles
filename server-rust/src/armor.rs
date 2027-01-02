//! Shell-versus-armour laws ported from the working adapter's combat_rules.py,
//! plus the reviewed #1513 collision-model segment test. These are its reviewed
//! development laws, not a recovered retail server. Spall liners belong to
//! target.rs, module and crew effects to critical.rs.
use crate::geometry::Vec3;
use serde::{Deserialize, Serialize};

const NEAR: f64 = 100.;
const SPAN: f64 = 400.;
const MIN_COS: f64 = 1e-5;
/// Native duplicate merge distance for one doubled collision face.
const DUPLICATE_DISTANCE: f64 = 0.0004;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Kind {
    ArmorPiercing,
    ArmorPiercingCr,
    ArmorPiercingHe,
    HollowCharge,
    HighExplosive,
}

/// Damage data of one mounted shot, resolved by the exact client descriptor.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Shell {
    pub kind: Kind,
    /// Millimetres.
    pub caliber: f64,
    /// Mean vehicle damage.
    pub damage: f64,
    /// Mean module damage.
    pub devices: f64,
    /// Mean penetration at 100 m and 500 m.
    pub piercing: [f64; 2],
    /// HIGH_EXPLOSIVE only.
    #[serde(default)]
    pub explosion: Option<Explosion>,
    /// Artillery HIGH_EXPLOSIVE only.
    #[serde(default)]
    pub stun: Option<crate::stun::Shell>,
    /// What the gunner adds to the chance to hit modules; frozen at launch.
    #[serde(skip)]
    pub device_chance: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Explosion {
    pub radius: f64,
    pub damage_factor: f64,
    pub absorption_factor: f64,
    pub edge_damage_factor: f64,
}

impl Shell {
    pub fn valid(&self) -> bool {
        let positive = |value: f64| value.is_finite() && value > 0.;
        positive(self.caliber)
            && positive(self.damage)
            && positive(self.devices)
            && self.piercing.iter().all(|&value| positive(value))
            && (self.kind == Kind::HighExplosive) == self.explosion.is_some()
            && self.explosion.is_none_or(|e| {
                positive(e.radius)
                    && positive(e.damage_factor)
                    && positive(e.absorption_factor)
                    && positive(e.edge_damage_factor)
                    && e.edge_damage_factor <= 1.
            })
            && self
                .stun
                .is_none_or(|stun| self.kind == Kind::HighExplosive && stun.valid())
    }

    fn normalizes(&self) -> bool {
        matches!(self.kind, Kind::ArmorPiercing | Kind::ArmorPiercingCr)
    }

    /// Stock `Shell.isAmmoPercingType`: the kinds which pass weak objects.
    pub fn is_kinetic(&self) -> bool {
        matches!(
            self.kind,
            Kind::ArmorPiercing | Kind::ArmorPiercingCr | Kind::ArmorPiercingHe
        )
    }

    /// Penetration retained by a first ricochet; None never ricochets.
    pub fn ricochet_multiplier(&self) -> Option<f64> {
        match self.kind {
            Kind::ArmorPiercing | Kind::ArmorPiercingCr => Some(0.75),
            Kind::HollowCharge => Some(1.),
            Kind::ArmorPiercingHe | Kind::HighExplosive => None,
        }
    }

    /// P100/P500 are fixed slope points; the shell range is a hard cutoff.
    pub fn piercing_at(&self, distance: f64, max_distance: f64) -> f64 {
        let [near, far] = self.piercing;
        if distance <= NEAR {
            near
        } else if distance >= max_distance {
            0.
        } else {
            (near + (far - near) * ((distance - NEAR) / SPAN)).max(0.)
        }
    }

    /// Damage of a burst that did not get through, at a fraction of its radius.
    fn blast_damage(&self, rolled: f64, armor: f64, fraction: f64) -> u32 {
        let Some(e) = self.explosion else { return 0 };
        let factor =
            e.damage_factor + (e.edge_damage_factor - e.damage_factor) * fraction.clamp(0., 1.);
        (rolled * factor - e.absorption_factor * armor).max(0.) as u32
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub armor: f64,
    pub vehicle_damage_factor: f64,
    pub use_hit_angle: bool,
    pub may_ricochet: bool,
    pub collide_once_only: bool,
    pub check_caliber_for_ricochet: bool,
    pub check_caliber_for_hit_angle_norm: bool,
    /// Module or crewman which this material belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub critical: Option<crate::critical::Exposed>,
}

impl Material {
    pub fn structural(&self) -> bool {
        self.vehicle_damage_factor > 0.
    }
}

/// One two-sided collision-model intersection along a query segment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub distance: f64,
    pub angle_cos: f64,
    /// Unit normal facing the incoming ray, in the query's space.
    pub normal: Vec3,
    pub component: usize,
    pub kind: u32,
    pub material: Option<Material>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Ricochet,
    Resisted,
    Pierced,
}

/// The plate which stopped the shell or the first structural plate it reached.
#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub verdict: Verdict,
    pub hit: Hit,
    pub accumulated_loss: f64,
    pub effective_armor: f64,
    pub piercing: f64,
}

/// Frozen penetration state of one flying shell.
#[derive(Clone, Copy, Debug)]
pub struct Power {
    /// Rolled mean penetration at the impact range, including ricochet loss.
    pub base: f64,
    /// Penetration already spent before this contact.
    pub loss: f64,
}

fn plate(
    shell: &Shell,
    material: &Material,
    angle_cos: f64,
    power: f64,
    allow_ricochet: bool,
) -> (Verdict, f64) {
    let armor = material.armor.max(0.);
    let cosine = if material.use_hit_angle {
        angle_cos
    } else {
        1.
    };
    let ricochet_cos = match shell.kind {
        Kind::ArmorPiercing | Kind::ArmorPiercingCr => {
            let overmatched = material.check_caliber_for_ricochet && shell.caliber > armor * 3.;
            (!overmatched).then(|| 70f64.to_radians().cos())
        }
        Kind::HollowCharge => Some(85f64.to_radians().cos()),
        Kind::ArmorPiercingHe | Kind::HighExplosive => None,
    };
    if allow_ricochet
        && material.use_hit_angle
        && material.may_ricochet
        && ricochet_cos.is_some_and(|limit| cosine <= limit)
    {
        return (Verdict::Ricochet, armor / cosine.max(MIN_COS));
    }
    let mut normalization = match shell.kind {
        Kind::ArmorPiercing => 5f64.to_radians(),
        Kind::ArmorPiercingCr => 2f64.to_radians(),
        _ => 0.,
    };
    if shell.normalizes()
        && material.check_caliber_for_hit_angle_norm
        && armor > 0.
        && shell.caliber > armor * 2.
    {
        normalization *= 1.4 * shell.caliber / (armor * 2.);
    }
    let mut effective = cosine;
    if material.use_hit_angle && normalization > 0. && cosine < 1. {
        let angle = cosine.acos() - normalization;
        effective = if angle < 0. {
            1.
        } else {
            angle.min(std::f64::consts::FRAC_PI_2 - MIN_COS).cos()
        };
    }
    let effective = armor / effective.max(MIN_COS);
    if power > 0. && power >= effective {
        (Verdict::Pierced, effective)
    } else {
        (Verdict::Resisted, effective)
    }
}

/// Cross ordered plates until one stops the shell or structure is reached.
/// None means that only penetrated or unmapped materials were found.
pub fn resolve(shell: &Shell, power: Power, hits: &[Hit]) -> Option<Contact> {
    let mut loss = power.loss;
    let mut jet_from: Option<f64> = None;
    let mut crossed: Vec<(usize, u32)> = Vec::new();
    for &hit in hits {
        if let (Kind::HollowCharge, Some(from)) = (shell.kind, jet_from) {
            // The jet loses five percent of its remaining power per 10 cm,
            // before the duplicate check of the current material.
            let gap = (hit.distance - from).max(0.);
            loss += (power.base - loss).max(0.) * (0.5 * gap).min(1.);
        }
        let Some(material) = hit.material else {
            if power.base - loss <= 0. {
                break;
            }
            if shell.kind == Kind::HollowCharge {
                jet_from = Some(hit.distance);
            }
            continue;
        };
        let identity = (hit.component, hit.kind);
        if material.collide_once_only && crossed.contains(&identity) {
            continue;
        }
        let remaining = (power.base - loss).max(0.);
        let first = shell.kind != Kind::HollowCharge || jet_from.is_none();
        let (verdict, effective_armor) = plate(shell, &material, hit.angle_cos, remaining, first);
        let mut contact = Contact {
            verdict,
            hit,
            accumulated_loss: loss,
            effective_armor,
            piercing: remaining,
        };
        if material.structural() {
            return Some(contact);
        }
        if shell.kind == Kind::HighExplosive {
            // A burst never carries solid penetration through a screen.
            contact.verdict = Verdict::Resisted;
            return Some(contact);
        }
        if verdict != Verdict::Pierced {
            return Some(contact);
        }
        loss += effective_armor;
        if power.base - loss <= 0. {
            contact.verdict = Verdict::Resisted;
            return Some(contact);
        }
        if shell.kind == Kind::HollowCharge {
            jet_from = Some(hit.distance + material.armor * 0.001);
        }
        if material.collide_once_only {
            crossed.push(identity);
        }
    }
    None
}

#[derive(Clone, Copy, Debug)]
pub struct Blast {
    pub damage: u32,
    pub distance: f64,
    pub point: Vec3,
    pub hit: Hit,
}

/// First structural plate reached by one blast ray inside the burst radius.
pub fn blast(
    shell: &Shell,
    burst: Vec3,
    start: Vec3,
    end: Vec3,
    hits: &[Hit],
    rolled: f64,
) -> Option<Blast> {
    let radius = shell.explosion?.radius;
    let delta = end - start;
    let length = delta.length();
    if length <= 0. {
        return None;
    }
    let direction = delta * (1. / length);
    let along = (burst - start).dot(direction);
    for &hit in hits {
        if hit.distance < 0. || hit.distance > length || hit.distance < along - 1e-3 {
            continue;
        }
        let point = start + direction * hit.distance;
        let distance = (point - burst).length();
        let structural = hit.material.filter(Material::structural);
        match structural {
            // A structural plate outside the sphere still shields later ones.
            Some(_) if distance > radius => return None,
            Some(material) => {
                return Some(Blast {
                    damage: shell.blast_damage(rolled, material.armor, distance / radius),
                    distance,
                    point,
                    hit,
                });
            }
            None => {}
        }
    }
    None
}

#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub vertices: [Vec3; 3],
    pub kind: u32,
}

/// WGBspCollisionModel::collideSegment: every two-sided face intersection,
/// ordered by distance. Doubled coincident faces of one kind report once.
/// `direction` must be a unit vector.
pub fn faces_hit(
    faces: &[Face],
    origin: Vec3,
    direction: Vec3,
    length: f64,
) -> Vec<(f64, f64, Vec3, u32)> {
    let mut found: Vec<(f64, Vec3, u32)> = Vec::new();
    for face in faces {
        let [a, b, c] = face.vertices;
        let (first, second) = (b - a, c - a);
        let p = direction.cross(second);
        let determinant = first.dot(p);
        if determinant.abs() < 1e-6 {
            continue;
        }
        let t = origin - a;
        let u = t.dot(p) / determinant;
        let q = t.cross(first);
        let v = direction.dot(q) / determinant;
        let distance = second.dot(q) / determinant;
        if u < 0. || v < 0. || u + v > 1. || distance <= 0. || distance > length {
            continue;
        }
        let normal = first.cross(second);
        if !found.iter().any(|&(other, raw, kind)| {
            kind == face.kind && raw == normal && (other - distance).abs() < DUPLICATE_DISTANCE
        }) {
            found.push((distance, normal, face.kind));
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found
        .into_iter()
        .map(|(distance, normal, kind)| {
            let normal = normal * (1. / normal.length());
            let cosine = normal.dot(direction);
            let facing = if cosine > 0. { normal * -1. } else { normal };
            (distance, cosine.abs().min(1.), facing, kind)
        })
        .collect()
}
