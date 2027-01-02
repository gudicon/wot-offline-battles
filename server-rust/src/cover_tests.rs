//! What the source corpus does not reach: failed places and lost enemies.
use super::*;

const ENEMY: (u32, Vec3) = (9, Vec3([0., 0., 100.]));
const AWAY: Vec3 = Vec3([0., 0., -60.]);

fn place(id: i64, x: f64) -> Candidate {
    Candidate {
        id,
        place: Vec3([x, 0., 0.]),
        peek: Vec3([x + 6., 0., 0.]),
        travel: x.abs(),
        occlusion: 1.,
        ..Candidate::default()
    }
}

fn traits() -> Personality {
    Personality {
        aggression: 0.5,
        caution: 0.5,
        patience: 0.5,
        ..Personality::default()
    }
}

fn cover(places: Vec<Candidate>) -> Cover {
    let mut cover = Cover::new(1., &mut Random::seeded(1));
    cover.learn(ENEMY.0, places, 0.);
    cover
}

fn step(cover: &mut Cover, need: Need, at: Vec3, gun: &Gun, now: f64) -> Option<Step> {
    cover.step(ENEMY, need, &traits(), at, gun, &BTreeSet::new(), now)
}

#[test]
fn a_crew_gives_up_a_place_which_it_cannot_reach() {
    let mut cover = cover(vec![place(1, 10.), place(2, 20.)]);
    let gun = Gun::default();
    let goal = |cover: &mut Cover, now| {
        let step = step(cover, Need::Tactical, AWAY, &gun, now).unwrap();
        assert_eq!(step.mode, Mode::TakeCover);
        step.goal.0[0]
    };
    assert_eq!(goal(&mut cover, 0.), 10.);
    assert_eq!(goal(&mut cover, 7.9), 10.);
    assert_eq!(goal(&mut cover, 8.), 20.);
}

#[test]
fn another_crew_does_not_take_the_same_place() {
    let mut cover = cover(vec![place(1, 10.), place(2, 30.)]);
    let taken = BTreeSet::from([cell(Vec3([10., 0., 0.]))]);
    let gun = Gun::default();
    let step = cover.step(ENEMY, Need::Urgent, &traits(), AWAY, &gun, &taken, 0.);
    assert_eq!(step.unwrap().goal.0[0], 30.);
}

#[test]
fn a_crew_comes_out_only_with_a_round_and_stands_before_its_time_runs() {
    let mut cover = cover(vec![place(1, 0.)]);
    let (home, out) = (Vec3::default(), Vec3([5., 0., 0.]));
    let mut gun = Gun::default();
    let mut mode = |need, at, gun: &Gun, now| step(&mut cover, need, at, gun, now).unwrap().mode;
    assert_eq!(mode(Need::Tactical, home, &gun, 0.), Mode::CoverHold);
    assert_eq!(mode(Need::Tactical, home, &gun, 5.), Mode::CoverHold);
    gun.ready = true;
    assert_eq!(mode(Need::Tactical, home, &gun, 5.1), Mode::CoverPeek);
    gun.rolling = true;
    assert_eq!(mode(Need::Tactical, out, &gun, 6.), Mode::CoverPeek);
    assert_eq!(mode(Need::Tactical, out, &gun, 9.), Mode::CoverPeek);
    gun.rolling = false;
    assert_eq!(mode(Need::Tactical, out, &gun, 9.5), Mode::CoverPeek);
    assert_eq!(mode(Need::Tactical, out, &gun, 10.), Mode::CoverPeek);
    gun.shots = 1;
    assert_eq!(mode(Need::Tactical, out, &gun, 10.1), Mode::CoverReturn);
}

#[test]
fn a_sheltering_crew_stays_and_a_hit_one_returns_at_once() {
    let mut cover = cover(vec![place(1, 0.)]);
    let gun = Gun {
        ready: true,
        ..Gun::default()
    };
    let (home, out) = (Vec3::default(), Vec3([5., 0., 0.]));
    for now in [0., 5., 10.] {
        let step = step(&mut cover, Need::Shelter, home, &gun, now).unwrap();
        assert_eq!(step.mode, Mode::CoverHold);
    }
    let peek = step(&mut cover, Need::Tactical, home, &gun, 11.).unwrap();
    assert_eq!(peek.mode, Mode::CoverPeek);
    let hit = step(&mut cover, Need::Urgent, out, &gun, 11.5).unwrap();
    assert_eq!(hit.mode, Mode::CoverReturn);
}

#[test]
fn cover_from_a_lost_enemy_is_forgotten() {
    let mut cover = cover(vec![place(1, 10.)]);
    let gun = Gun::default();
    assert!(step(&mut cover, Need::Tactical, AWAY, &gun, 0.).is_some());
    cover.forget_unseen(&BTreeSet::from([9]));
    assert_eq!(cover.target(), Some(9));
    cover.forget_unseen(&BTreeSet::from([8]));
    assert_eq!(cover.target(), None);
    assert!(step(&mut cover, Need::Tactical, AWAY, &gun, 1.).is_none());
}
