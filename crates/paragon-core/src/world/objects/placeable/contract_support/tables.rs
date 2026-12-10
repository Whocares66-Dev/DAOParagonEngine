//! Placeable state, animation, model arrival, and interaction test data.

use super::doors::UNLOCK;
use super::scripting::functions;
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::{Data, PlaceableTransition};
use crate::world::objects::placeables::on_model_ready;

/// A placeable's state rows by appearance and state, for the tables of a test.
pub(crate) fn rows() -> crate::test_support::Placeables {
    crate::test_support::Placeables::default()
}

/// statecnt_door's rows for appearance 1: Closed_Unlocked (0) OPEN to 2 or 4, Closed_Locked (1) UNLOCK to 0, Open (2)
/// and Open_2 (4) CLOSE to 0, Dead (3) no action.
pub(crate) fn door_rows() -> crate::test_support::Placeables {
    use crate::test_support::ANY;
    rows()
        .state(1, 0, [1, 2, 4, 0, 0, 0, 1])
        .state(1, 1, [3, 0, 0, 0, 0, 0, 1])
        .state(1, 2, [2, 0, 0, 0, 0, 0, 0])
        .state(1, 4, [2, 0, 0, 0, 0, 0, 0])
        .state(1, ANY, [0; 7])
}

/// placeable_types' RemoveWhenDead: set for row `removed`, clear for every other.
pub(crate) fn removed_when_dead(removed: i32) -> crate::test_support::TableRows {
    crate::test_support::TableRows::default()
        .int(93, "RemoveWhenDead", removed, 1)
        .int(93, "RemoveWhenDead", crate::test_support::ANY, 0)
}

/// The install of the state change's requirements: appearances 1 (kept when dead) and 5 (removed when dead) have a
/// controller of four states, 0 offering Action0 1, 1 offering Action1 2, 2 offering nothing and 3 offering Action0 4
/// (Destroy); appearance 9 has none. The transitions [0][1] and [0][3] do not loop, [1][0] loops, the rest are none.
/// placeable_interactions (100): a row's StrRef is 10 times it, its DisabledStrRef 100 times it; a string's text is "s"
/// and its id.
pub(crate) struct FourStates;

impl Data for FourStates {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column) {
            (93, "RemoveWhenDead") => Some(i32::from(row == 5)),
            (100, "StrRef") => Some(row * 10),
            (100, "DisabledStrRef") => Some(row * 100),
            _ => None,
        }
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        // Every animation row has a name, so a model's tree decides (`AnimBase::IsAnimationLooping` 0x00A5E966).
        (table == 0 && column == "AnimName").then(|| format!("anim{row}"))
    }
    fn string(&self, id: i32) -> Option<String> {
        Some(format!("s{id}"))
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        if appearance != 1 && appearance != 5 {
            return None;
        }
        match state {
            0 => Some([1, 0, 0, 0, 0, 0, 0]),
            1 => Some([0, 0, 0, 2, 0, 0, 0]),
            2 => Some([0; 7]),
            3 => Some([4, 0, 0, 0, 0, 0, 0]),
            _ => None,
        }
    }
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        (appearance == 1 || appearance == 5).then_some(4)
    }
    fn placeable_transition(&self, appearance: i32, from: i32, to: i32) -> Option<PlaceableTransition> {
        self.placeable_state_count(appearance)?;
        let loops = match (from, to) {
            (0, 1 | 3) => false,
            (1, 0) => true,
            _ => return None,
        };
        Some(PlaceableTransition {
            animation: 30,
            tree_loops: Some(Some(loops)),
        })
    }
}

/// The install of how a transition's loop is decided: a controller of three states for appearance 1 (each offering
/// Action0 1); [0][1] row 20 whose tree node does not loop, [1][2] row 21 with no tree (the animation table's Type has
/// bit 0), [2][0] row 22 whose tree has no node (named, Type bit 0), [2][1] row 23 whose node loops (no AnimName).
/// placeable_types' RemoveWhenDead is set for row 5; apr_base's PerSpace is 0.5 at row 7.
pub(crate) struct Looping;

impl Data for Looping {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column) {
            (93, "RemoveWhenDead") => Some(i32::from(row == 5)),
            (0, "Type") => Some(i32::from(matches!(row, 21..=23))),
            _ => None,
        }
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        (table == 2 && column == "PerSpace" && row == 7).then_some(0.5)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == 0 && column == "AnimName" && row == 22).then(|| "named".to_owned())
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        (appearance == 1 && (0..3).contains(&state)).then_some([1, 0, 0, 0, 0, 0, 0])
    }
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        (appearance == 1).then_some(3)
    }
    fn placeable_transition(&self, appearance: i32, from: i32, to: i32) -> Option<PlaceableTransition> {
        (appearance == 1).then_some(())?;
        let (animation, tree_loops) = match (from, to) {
            (0, 1) => (20, Some(Some(false))),
            (1, 2) => (21, None),
            (2, 0) => (22, Some(None)),
            (2, 1) => (23, Some(Some(true))),
            _ => return None,
        };
        Some(PlaceableTransition { animation, tree_loops })
    }
}

/// Where the model of [`Arrival`]'s appearance 1 has its two use-point nodes, in its own frame and order.
pub(crate) const MODEL_USE_POINTS: [Vec3; 2] = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.5)];

/// The install of a model's arrival (`OnModelReady` 0x00751FB0): appearances 1 and 5 have a controller of three states,
/// 0 and 1 offering Action0 1 and 2 none; RemoveWhenDead is set for row 5 alone; placeable_interactions' row 1 is
/// labelled "Use" with no StrRef; every transition of appearance 1 into state 1 does not loop; appearance 1's model has
/// [`MODEL_USE_POINTS`].
pub(crate) struct Arrival;

impl Data for Arrival {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == 93 && column == "RemoveWhenDead").then_some(i32::from(row == 5))
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == 100 && column == "Label" && row == 1).then(|| "Use".to_owned())
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        if !matches!(appearance, 1 | 5) {
            return None;
        }
        match state {
            0 | 1 => Some([1, 0, 0, 0, 0, 0, 0]),
            2 => Some([0; 7]),
            _ => None,
        }
    }
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        matches!(appearance, 1 | 5).then_some(3)
    }
    fn placeable_transition(&self, appearance: i32, _: i32, to: i32) -> Option<PlaceableTransition> {
        (appearance == 1 && to == 1).then_some(PlaceableTransition {
            animation: 20,
            tree_loops: Some(Some(false)),
        })
    }
    fn use_points(&self, appearance: i32) -> Vec<Vec3> {
        if appearance == 1 {
            MODEL_USE_POINTS.to_vec()
        } else {
            Vec::new()
        }
    }
}

/// The model of `p` arrived (or failed to), with [`Arrival`]'s install.
pub(crate) fn arrive(w: &mut World, p: u32, failed: bool) {
    on_model_ready(&mut functions(w, &Arrival, None).game, p, failed);
}

/// The install of the labels: appearance `a0 * 10 + a1` offers Action0 `a0` and Action1 `a1` in its one state.
/// placeable_interactions (100): row 1 has StrRef 11 and DisabledStrRef 12; row 2 has string references of 0 and its
/// label cells are the column's name and the row; row 3 has no cells; row 4 (Destroy) has StrRef 44. A string's text is
/// "s" and its id.
pub(crate) struct Interactions;

impl Data for Interactions {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table != 100 {
            return None;
        }
        match (row, column) {
            (1, "StrRef") => Some(11),
            (1, "DisabledStrRef") => Some(12),
            (2, _) => Some(0),
            (4, "StrRef") => Some(44),
            _ => None,
        }
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == 100 && row != 3).then(|| format!("{column}{row}"))
    }
    fn string(&self, id: i32) -> Option<String> {
        Some(format!("s{id}"))
    }
    fn placeable_state(&self, appearance: i32, _: i32) -> Option<[i32; 7]> {
        Some([appearance / 10, 0, 0, appearance % 10, 0, 0, 0])
    }
    fn placeable_state_count(&self, _: i32) -> Option<i32> {
        Some(1)
    }
}

/// The install of the interactive marker's answer: appearance `a0 * 100 + a1` offers Action0 `a0 + state` and Action1
/// `a1`, in four states.
pub(crate) struct Offers;

impl Data for Offers {
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        Some([appearance / 100 + state, 0, 0, appearance % 100, 0, 0, 0])
    }
    fn placeable_state_count(&self, _: i32) -> Option<i32> {
        Some(4)
    }
}

/// The install of the unlock's labels: every state offers Unlock as Action0 and nothing as Action1;
/// placeable_interactions has no StrRef, so a label is "?" and the name of the column read.
pub(crate) struct UnlockLabels;

impl Data for UnlockLabels {
    fn m2da_string(&self, _: i32, column: &str, _: i32, _: &str) -> Option<String> {
        Some(column.to_owned())
    }
    fn placeable_state(&self, _: i32, _: i32) -> Option<[i32; 7]> {
        Some([UNLOCK, 0, 0, 0, 0, 0, 0])
    }
    fn placeable_state_count(&self, _: i32) -> Option<i32> {
        Some(1)
    }
}

/// The install of a chest that is given items: [`Offers`]' states (appearance 300 offers Unlock, 100 Open) and the item
/// template `sword` (base item 1, a stack of 1).
pub(crate) struct Chest;

impl Data for Chest {
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        Offers.placeable_state(appearance, state)
    }
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        Offers.placeable_state_count(appearance)
    }
    fn item_template(&self, resref: &str) -> Option<crate::game::items::ItemTemplate> {
        (resref == "sword").then(|| crate::game::items::ItemTemplate {
            base_item: 1,
            stack: 1,
            ..Default::default()
        })
    }
}

/// placeable_types' TurnRate of every row (`ReadFields` 0x00750370 reads it by hash 0x5F75A070).
pub(crate) fn turn_rate(rate: f32) -> crate::test_support::TableRows {
    crate::test_support::TableRows::default().float(93, "TurnRate", crate::test_support::ANY, rate)
}
