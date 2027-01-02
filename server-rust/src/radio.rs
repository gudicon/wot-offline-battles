//! What players ask of server crews by the stock radio: a port of
//! `_apply_team_order` and `_team_order_focus` of server_bot_ai.py.
//!
//! The waiting room admits a call, chooses who answers it and for how long. The
//! battle only carries out its present list of calls.
use crate::{geometry::Vec3, navigation::Graph, tactics::Mode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// An escort keeps room for both hulls.
const ESCORT_BEHIND: f64 = 18.;
const ESCORT_APART: f64 = 12.;
/// Stands which are tried along one side of a map square.
const SQUARE_STANDS: u32 = 9;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "command", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Wish {
    Attack,
    Stop,
    #[serde(rename = "TURNBACK")]
    TurnBack,
    #[serde(rename = "BACKTOBASE")]
    BackToBase,
    #[serde(rename = "ATTENTIONTOCELL")]
    Square {
        cell: u32,
    },
    /// Stay with the vehicle which called.
    #[serde(rename = "FOLLOWME", alias = "HELPME", alias = "HELPMEEX")]
    Follow,
    #[serde(rename = "ATTACKENEMY", alias = "SUPPORTMEWITHFIRE")]
    Target {
        target: u32,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Call {
    #[serde(flatten)]
    pub wish: Wish,
    pub issuer: u32,
    pub crews: Vec<u32>,
}

/// One crew's present call, translated to this map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Errand {
    /// On along the own lane, or back along it, whatever the tactics say.
    Lane {
        back: bool,
    },
    Stand,
    Go {
        mode: Mode,
        place: Vec3,
    },
    Shoot(u32),
}

/// A drivable place of one square of the stock minimap, near its middle.
fn square(graph: &Graph, cell: u32) -> Option<Vec3> {
    let [left, bottom, right, top] = graph.bounds();
    let (column, row) = (cell / 10, cell % 10);
    let (width, height) = ((right - left) / 10., (top - bottom) / 10.);
    let middle = Vec3([
        left + (f64::from(column) + 0.5) * width,
        0.,
        top - (f64::from(row) + 0.5) * height,
    ]);
    let step = |index: u32| f64::from(index + 1) / f64::from(SQUARE_STANDS + 1) - 0.5;
    (0..SQUARE_STANDS * SQUARE_STANDS)
        .map(|index| {
            let [across, along] = [index % SQUARE_STANDS, index / SQUARE_STANDS].map(step);
            middle + Vec3([across * width, 0., along * height])
        })
        .filter(|place| graph.supports(*place))
        .min_by(|a, b| {
            let away = |place: &Vec3| crate::navigation::distance(*place, middle);
            away(a).total_cmp(&away(b))
        })
}

impl Call {
    /// What one of the called crews does. `issuer` is the living caller's pose.
    pub fn errand(
        &self,
        crew: u32,
        issuer: Option<(Vec3, f64)>,
        own_base: Option<Vec3>,
        graph: Option<&Graph>,
    ) -> Option<Errand> {
        let go = |mode, place| Errand::Go { mode, place };
        match self.wish {
            Wish::Attack => Some(Errand::Lane { back: false }),
            Wish::TurnBack => Some(Errand::Lane { back: true }),
            Wish::Stop => Some(Errand::Stand),
            Wish::Target { target } => Some(Errand::Shoot(target)),
            Wish::BackToBase => own_base.map(|place| go(Mode::CalledHome, place)),
            Wish::Square { cell } => {
                square(graph?, cell).map(|place| go(Mode::CalledToSquare, place))
            }
            Wish::Follow => {
                let (place, yaw) = issuer?;
                let slot = self.crews.iter().position(|id| *id == crew)? as f64;
                let aside = (slot - (self.crews.len() - 1) as f64 * 0.5) * ESCORT_APART;
                let (sin, cos) = yaw.sin_cos();
                let offset = Vec3([
                    -sin * ESCORT_BEHIND + cos * aside,
                    0.,
                    -cos * ESCORT_BEHIND - sin * aside,
                ]);
                Some(go(Mode::CalledToFollow, place + offset))
            }
        }
    }
}

/// The last call which names a crew holds.
pub fn latest(calls: &[Call]) -> BTreeMap<u32, &Call> {
    calls
        .iter()
        .flat_map(|call| call.crews.iter().map(move |crew| (*crew, call)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(value: serde_json::Value) -> Call {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn an_escort_stands_behind_its_caller_side_by_side() {
        let called = call(serde_json::json!({"command":"HELPME","issuer":1,"crews":[4,6]}));
        let at = |crew| called.errand(crew, Some((Vec3([10., 0., 50.]), 0.)), None, None);
        let place = |x| {
            Some(Errand::Go {
                mode: Mode::CalledToFollow,
                place: Vec3([x, 0., 32.]),
            })
        };
        assert_eq!((at(4), at(6)), (place(4.), place(16.)));
        // Nobody follows a caller who is gone.
        assert_eq!(called.errand(4, None, None, None), None);
    }

    #[test]
    fn a_square_is_a_drivable_place_inside_its_part_of_the_map() {
        let source = crate::navigation::tests::corpus()["graph"].to_string();
        let graph = Graph::read(source.as_bytes()).unwrap();
        let [left, bottom, right, top] = graph.bounds();
        let mut found = 0;
        for cell in 0..100 {
            let Some(place) = square(&graph, cell) else {
                continue;
            };
            found += 1;
            assert!(graph.supports(place));
            let column = (place.0[0] - left) / (right - left) * 10.;
            let row = (top - place.0[2]) / (top - bottom) * 10.;
            assert_eq!((column as u32, row as u32), (cell / 10, cell % 10));
        }
        assert!(found > 10, "{found}");
    }

    #[test]
    fn a_crew_goes_home_only_to_a_known_base() {
        let called = call(serde_json::json!({"command":"BACKTOBASE","issuer":1,"crews":[4]}));
        let (mode, place) = (Mode::CalledHome, Vec3([5., 0., 9.]));
        let home = Some(Errand::Go { mode, place });
        assert_eq!(called.errand(4, None, Some(place), None), home);
        assert_eq!(called.errand(4, None, None, None), None);
    }

    #[test]
    fn the_last_call_to_a_crew_holds() {
        let calls = [
            call(serde_json::json!({"command":"STOP","issuer":1,"crews":[4,6]})),
            call(serde_json::json!({"command":"ATTENTIONTOCELL","cell":23,"issuer":1,"crews":[6]})),
        ];
        let latest = latest(&calls);
        assert_eq!(latest[&4].wish, Wish::Stop);
        assert_eq!(latest[&6].wish, Wish::Square { cell: 23 });
    }
}
