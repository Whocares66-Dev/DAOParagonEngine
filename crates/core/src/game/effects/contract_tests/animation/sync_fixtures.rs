//! Shared table rows and fixtures for sync animation tests.

use super::*;
use crate::game::combat::deathblow::COLUMN_DWARF_OFFSET;
use crate::game::sync::{TABLE_SYNC_ABILITIES, TYPE_OVERWHELMED, TYPE_OVERWHELMING};

/// effects.gda (m2da 136).
const TABLE_EFFECTS: i32 = 136;

/// The ogre's grab and the giant spider's overwhelm, the two sync abilities of [`PAIR_ROWS`]; an ability with a sync
/// row and no `Distance`; an ability with no sync row.
pub(super) const GRAB: i32 = 90036;

pub(super) const OVERWHELM: i32 = 90133;

pub(super) const NO_DISTANCE: i32 = 90200;

pub(super) const NOT_SYNC: i32 = 90037;

/// What the grab's row allows between the two (its `Distance`).
pub(super) const GRAB_REACH: f32 = 2.33;

/// An appearance row whose `OverrideTree` names a tree, one whose `OverrideTree` is empty, and the grab's dwarf offset.
pub(super) const TREE_APPEARANCE: i32 = 40;

pub(super) const EMPTY_TREE_APPEARANCE: i32 = 41;

pub(super) const GRAB_DWARF_OFFSET: f32 = 1.4;

pub(super) const VICTIMS: i32 = 20;

pub(super) const SHOWN_ID: i32 = 30;

/// An id no object of the world has.
pub(super) const GONE: u32 = 999;

/// effects.gda's `Priority` and `Animation` of the grabs, the overwhelms and the knockdown; the sync abilities' rows;
/// the two appearance rows.
pub(super) const PAIR_ROWS: Tables = Tables {
    ints: &[
        (TABLE_EFFECTS, "Priority", TYPE_GRABBED, 989),
        (TABLE_EFFECTS, "Priority", TYPE_GRABBING, 990),
        (TABLE_EFFECTS, "Priority", TYPE_OVERWHELMED, 10),
        (TABLE_EFFECTS, "Priority", TYPE_OVERWHELMING, 10),
        (TABLE_EFFECTS, "Priority", KNOCKDOWN, 981),
        (TABLE_EFFECTS, "Animation", TYPE_GRABBED, 2012),
        (TABLE_EFFECTS, "Animation", TYPE_GRABBING, 2009),
        (TABLE_EFFECTS, "Animation", TYPE_OVERWHELMED, 2055),
        (TABLE_EFFECTS, "Animation", TYPE_OVERWHELMING, 2019),
        (TABLE_EFFECTS, "Animation", KNOCKDOWN, 148),
    ],
    floats: &[
        (TABLE_SYNC_ABILITIES, "Percentage", GRAB, 0.001),
        (TABLE_SYNC_ABILITIES, "Distance", GRAB, GRAB_REACH),
        (TABLE_SYNC_ABILITIES, COLUMN_DWARF_OFFSET, GRAB, GRAB_DWARF_OFFSET),
        (TABLE_SYNC_ABILITIES, "Percentage", OVERWHELM, 0.1),
        (TABLE_SYNC_ABILITIES, "Distance", OVERWHELM, 2.1),
        (TABLE_SYNC_ABILITIES, "Percentage", NO_DISTANCE, 0.1),
    ],
    strings: &[
        (crate::TABLE_APPEARANCE, "OverrideTree", TREE_APPEARANCE, "sync_tree"),
        (crate::TABLE_APPEARANCE, "OverrideTree", EMPTY_TREE_APPEARANCE, ""),
    ],
};

/// A half as it is made (`ReadEffectRow` 0x00A650C0): its animation and priority from effects.gda's row for its type,
/// permanent, by `creator` through `ability`, naming `victim` in its object 1.
pub(super) fn half(id: i32, kind: i32, creator: u32, ability: i32, victim: u32) -> EffectData {
    EffectData {
        id,
        kind,
        creator,
        ability,
        duration_type: DURATION_PERMANENT,
        animation: PAIR_ROWS.m2da_int(TABLE_EFFECTS, "Animation", kind, "").unwrap_or(0),
        priority: PAIR_ROWS.m2da_int(TABLE_EFFECTS, "Priority", kind, "").unwrap_or(0),
        script: DataArrays::from(Lists {
            objects: vec![OBJECT_INVALID, victim],
            ..Lists::default()
        }),
        ..EffectData::default()
    }
}

/// A death of the duration type given whose script integer 0 is the value given.
pub(super) fn sync_death(id: i32, script_int_0: i32, duration_type: i32) -> EffectData {
    EffectData {
        id,
        kind: TYPE_DEATH,
        duration_type,
        script: DataArrays::from(Lists {
            ints: vec![script_int_0],
            ..Lists::default()
        }),
        ..EffectData::default()
    }
}

/// A creature at a place, its script the one that prints each effect event it is told.
pub(super) fn pair_creature(w: &mut World, at: Vec3) -> u32 {
    let c = w.add(ObjectType::Creature, "c", "c", 0, at);
    w.script_state_mut(c).unwrap().script = "keeper".into();
    c
}

/// Whether the creature holds a valid effect of the id.
pub(super) fn holds(w: &World, creature: u32, id: i32) -> bool {
    list_of(w, creature).valid().any(|e| e.id == id)
}

/// How many sweeps the creature's controller counts for, the constructor's 1 where it was never set.
pub(super) fn controller_counts(w: &World, creature: u32) -> i32 {
    w.creature_data(creature).controller.interaction_count
}

/// Whether the creature is placed by its root motion alone.
pub(super) fn placed_by_root_motion(w: &World, creature: u32) -> bool {
    w.place(creature).unwrap().placement.manual
}

/// What the effect's start took and has not given back, as (clip, tree, controller).
pub(super) fn taken(e: &EffectData) -> (bool, bool, bool) {
    (e.took(Taken::Clip), e.took(Taken::Tree), e.took(Taken::Controller))
}
