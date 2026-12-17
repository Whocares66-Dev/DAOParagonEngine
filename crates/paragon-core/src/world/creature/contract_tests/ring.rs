//! The creature's requirements: its selection ring, the row chosen and when it is placed again or taken away
//! (`CCCreature::UpdateSelectionRing`, `SetSelectionVfx`, `SetActive`, `SetLocation`, `SetCursorTargeted`, and the
//! explore mode's slot 0x40 that lets the rings show).

use super::*;
use crate::world::creature::selection_ring::{
    ENEMY, ENEMY_TARGETED, PARTY, RingInputs, SELECTED, explore_mode_shows_rings, set_active, set_location,
    set_selection_vfx, update_selection_ring,
};

/// A creature outside the party in a mode that shows rings, alive, active, seen by the party and interactive.
const SEEN: RingInputs = RingInputs {
    mode_shows: true,
    dead: false,
    active: true,
    party: false,
    selected: false,
    seen: true,
    interactive: true,
    hostile: false,
    in_combat: false,
    targeted: false,
    controlled_has_ability: false,
};
/// [`SEEN`] and hostile.
const HOSTILE: RingInputs = RingInputs { hostile: true, ..SEEN };
/// [`SEEN`] and a party member.
const MEMBER: RingInputs = RingInputs { party: true, ..SEEN };

/// When the creature chooses its selection ring, the creature shall immediately pick none in a mode hiding rings, or
/// dead or inactive, else its standing's row (party, sight, hostility, combat, cursor, 0x15); a party member's row
/// shall be the selected one for every member of the party's selection, the controlled one or not. [UpdateSelectionRing
/// 0x006AAC50: 0x006AAC5B-0x006AAC75, IsSelected 0x006316D0 at 0x006AACBA, 0x006AAD10, 0x006AAD5F; SetCursorTargeted
/// 0x006AAE00: 0x006AAE04]
#[test]
fn the_ring_row_is_chosen_from_the_creatures_standing() {
    struct Row {
        case: &'static str,
        inputs: RingInputs,
        ring: Option<i64>,
    }
    // Literal VFX row IDs from 0x006AAC50 so a change to the selected table row fails the test.
    #[rustfmt::skip]
    let rows = [
        Row { case: "a member", inputs: MEMBER, ring: Some(30005) },
        Row { case: "a member needs no sight", inputs: RingInputs { seen: false, interactive: false, ..MEMBER }, ring: Some(30005) },
        Row { case: "a selected member", inputs: RingInputs { selected: true, ..MEMBER }, ring: Some(30006) },
        Row { case: "a member under the cursor", inputs: RingInputs { targeted: true, hostile: true, ..MEMBER }, ring: Some(30005) },
        Row { case: "a selected member under the cursor", inputs: RingInputs { targeted: true, selected: true, ..MEMBER }, ring: Some(30006) },
        Row { case: "a hostile", inputs: HOSTILE, ring: Some(30011) },
        Row { case: "a hostile under the cursor", inputs: RingInputs { targeted: true, ..HOSTILE }, ring: Some(30012) },
        Row { case: "a hostile, the controlled has 0x15", inputs: RingInputs { controlled_has_ability: true, ..HOSTILE }, ring: Some(30025) },
        Row { case: "a hostile under the cursor, 0x15", inputs: RingInputs { targeted: true, controlled_has_ability: true, ..HOSTILE }, ring: Some(30026) },
        Row { case: "a hostile not seen", inputs: RingInputs { seen: false, ..HOSTILE }, ring: None },
        Row { case: "a hostile not interactive", inputs: RingInputs { interactive: false, ..HOSTILE }, ring: None },
        Row { case: "a neutral out of combat", inputs: SEEN, ring: None },
        Row { case: "a neutral in combat", inputs: RingInputs { in_combat: true, ..SEEN }, ring: Some(30002) },
        Row { case: "a neutral in combat, targeted, 0x15", inputs: RingInputs { in_combat: true, targeted: true, controlled_has_ability: true, ..SEEN }, ring: Some(30002) },
        Row { case: "a member, the mode hiding rings", inputs: RingInputs { mode_shows: false, ..MEMBER }, ring: None },
        Row { case: "a member, dead", inputs: RingInputs { dead: true, ..MEMBER }, ring: None },
        Row { case: "a member, inactive", inputs: RingInputs { active: false, ..MEMBER }, ring: None },
        Row { case: "a targeted hostile, the mode hiding rings", inputs: RingInputs { mode_shows: false, targeted: true, ..HOSTILE }, ring: None },
        Row { case: "a targeted hostile, dead", inputs: RingInputs { dead: true, targeted: true, ..HOSTILE }, ring: None },
        Row { case: "a targeted hostile, inactive", inputs: RingInputs { active: false, targeted: true, ..HOSTILE }, ring: None },
    ];
    for row in rows {
        assert_eq!(update_selection_ring(row.inputs), row.ring, "{}", row.case);
    }
}

/// When the creature is given a ring row, the creature shall immediately do nothing for the row it holds unforced, and
/// otherwise remove the ring it holds and place the new row unless none, holding it after. [SetSelectionVfx
/// 0x006A5F90; SetCursorTargeted 0x006AAE00: 0x006AAE0A, 0x006AAE12]
#[test]
fn a_ring_row_given_replaces_the_ring_held() {
    struct Row {
        case: &'static str,
        held: Option<i64>,
        given: Option<i64>,
        force: bool,
        remove: bool,
        place: Option<i64>,
        after: Option<i64>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "the row held, unforced: nothing", held: Some(PARTY), given: Some(PARTY), force: false, remove: false, place: None, after: Some(PARTY) },
        Row { case: "the row held, forced: placed again", held: Some(PARTY), given: Some(PARTY), force: true, remove: true, place: Some(PARTY), after: Some(PARTY) },
        Row { case: "another row: replaced", held: Some(PARTY), given: Some(SELECTED), force: false, remove: true, place: Some(SELECTED), after: Some(SELECTED) },
        Row { case: "the first ring", held: None, given: Some(ENEMY), force: false, remove: false, place: Some(ENEMY), after: Some(ENEMY) },
        Row { case: "none given: removed", held: Some(ENEMY), given: None, force: false, remove: true, place: None, after: None },
        Row { case: "the cursor on: the targeted row", held: Some(ENEMY), given: Some(ENEMY_TARGETED), force: false, remove: true, place: Some(ENEMY_TARGETED), after: Some(ENEMY_TARGETED) },
        Row { case: "the cursor off: the plain row", held: Some(ENEMY_TARGETED), given: Some(ENEMY), force: false, remove: true, place: Some(ENEMY), after: Some(ENEMY) },
        Row { case: "the cursor on again: nothing", held: Some(ENEMY_TARGETED), given: Some(ENEMY_TARGETED), force: false, remove: false, place: None, after: Some(ENEMY_TARGETED) },
    ];
    for row in rows {
        let p = set_selection_vfx(row.held, row.given, row.force);
        assert_eq!(
            (p.remove, p.place, p.held),
            (row.remove, row.place, row.after),
            "{}",
            row.case
        );
    }
}

/// When the creature is activated with the mode showing rings, or moved, the creature shall immediately place its held
/// row again (forced); deactivated, or activated with the mode hiding rings, it shall remove it. [SetActive 0x006B5D90:
/// 0x006B5E67; SetLocation 0x006B6BC0: 0x006B6DE3]
#[test]
fn activation_and_a_move_place_the_ring_again() {
    #[derive(Clone, Copy)]
    enum Change {
        Activated { mode_shows: bool },
        Deactivated,
        Moved,
    }
    struct Row {
        case: &'static str,
        held: Option<i64>,
        change: Change,
        remove: bool,
        place: Option<i64>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "activated, the mode showing rings", held: Some(PARTY), change: Change::Activated { mode_shows: true }, remove: true, place: Some(PARTY) },
        Row { case: "activated, the mode hiding rings", held: Some(PARTY), change: Change::Activated { mode_shows: false }, remove: true, place: None },
        Row { case: "deactivated", held: Some(PARTY), change: Change::Deactivated, remove: true, place: None },
        Row { case: "moved", held: Some(ENEMY_TARGETED), change: Change::Moved, remove: true, place: Some(ENEMY_TARGETED) },
        Row { case: "moved, no ring held", held: None, change: Change::Moved, remove: false, place: None },
    ];
    for row in rows {
        let p = match row.change {
            Change::Activated { mode_shows } => set_active(row.held, true, mode_shows),
            Change::Deactivated => set_active(row.held, false, true),
            Change::Moved => set_location(row.held),
        };
        assert_eq!(
            (p.remove, p.place, p.held),
            (row.remove, row.place, row.place),
            "{}",
            row.case
        );
    }
}

/// In the explore mode, the creature shall immediately show its ring only while the mode is combat, the camera is in
/// the tactical view, or RadialPartySelectMode (input 0x3A) is held. [GameModeExplore slot 0x40 0x0070B540: 0x0070B545,
/// 0x0070B55E, 0x0070B573, 0x0070B57A, 0x0070B57C, 0x0070B580]
#[test]
fn the_explore_mode_shows_the_rings_in_combat_the_tactical_view_or_the_radial() {
    // (combat, tactical view, radial held, rings shown)
    for (combat, tactical_view, radial_held, shown) in [
        (false, false, false, false),
        (true, false, false, true),
        (false, true, false, true),
        (false, false, true, true),
        (true, true, false, true),
        (true, false, true, true),
        (false, true, true, true),
        (true, true, true, true),
    ] {
        assert_eq!(
            explore_mode_shows_rings(combat, tactical_view, radial_held),
            shown,
            "combat {combat}, tactical {tactical_view}, radial {radial_held}"
        );
    }
}

/// When a script's SetLocation moves a creature into another area, the creature shall immediately be filed for the host
/// to place its ring again; a move within its area files none. [SetLocation 0x0065B41F; CCCreature::SetLocation
/// 0x006B6BC0: 0x006B6DE3]
#[test]
fn a_move_to_another_area_files_the_creature_for_its_ring() {
    use crate::scripting::commands::names::{GET_LOCATION, SET_LOCATION};
    let (mut w, area) = world();
    let module = w.module();
    let elsewhere = object(&mut w, module, ObjectType::Area, "b", Vec3::ZERO);
    let a = creature(&mut w, area, 0, Vec3::ZERO);
    let b = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    let c = creature(&mut w, elsewhere, 0, Vec3::new(1.0, 0.0, 0.0));
    w.forget_told_on::<crate::world::creature::selection_ring::Located>();
    let here = call(&mut w, a, GET_LOCATION, &[O(a)]).remove(0);
    call(&mut w, b, SET_LOCATION, &[O(b), here.clone()]);
    assert!(
        w.told_on::<crate::world::creature::selection_ring::Located>()
            .is_empty(),
        "within the area"
    );
    call(&mut w, c, SET_LOCATION, &[O(c), here]);
    assert_eq!(w.told_on::<crate::world::creature::selection_ring::Located>(), [c]);
}
