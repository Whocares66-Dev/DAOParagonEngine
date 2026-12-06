//! The creature's requirements: shown in its room or not, the client update's flag from the room's darkness, what is
//! drawn and what emits by it, and a cut's suspend and resume of an area's objects (`CCCreature::GetShownInRoom`,
//! `SetShownInRoom`, `RefreshIsInParty`, `CCObject::ApplyShownInRoomFlag`, `CCArea::SuspendForCutscene`,
//! `ResumeAfterCutscene`).

use super::*;
use crate::world::creature::room_visibility::{
    holder_emits, refresh_shown_in_room, resume_after_cutscene, set_shown_in_room, shown_in_its_room, shown_in_room,
    suspend_for_cutscene,
};
use crate::world::rooms::{DARK_HIDDEN, DARK_SEEN_BEFORE, RoomVisibility};

/// A room fading in, halfway between in view and seen before.
const FADING_IN: f32 = 0.5;

/// When asked whether a creature is shown in its room, the creature shall immediately answer true exactly when its room
/// flag is set and it is in the party or its stealth word is 0; a new object's flag is 0. [CCCreature::GetShownInRoom
/// 0x006A0E70: 0x006A0E7A, 0x006A0E89, 0x006A0E8B, 0x006A0E92; CCObject::GetShownInRoom 0x006951C0; CCObject
/// 0x006998B3]
#[test]
fn a_creature_is_shown_by_its_room_flag_and_its_stealth() {
    struct Row {
        case: &'static str,
        member: bool,
        stealth: i32,
        flag: Option<bool>,
        shown: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "new, never set", member: false, stealth: 0, flag: None, shown: false },
        Row { case: "flag set, not stealthed", member: false, stealth: 0, flag: Some(true), shown: true },
        Row { case: "flag set, stealthed, outside the party", member: false, stealth: 1, flag: Some(true), shown: false },
        Row { case: "flag set, stealthed, in the party", member: true, stealth: 1, flag: Some(true), shown: true },
        Row { case: "flag set, a member not stealthed", member: true, stealth: 0, flag: Some(true), shown: true },
        Row { case: "flag clear, not stealthed", member: false, stealth: 0, flag: Some(false), shown: false },
        Row { case: "flag clear, a stealthed member", member: true, stealth: 1, flag: Some(false), shown: false },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = if row.member {
            w.hero()
        } else {
            creature(&mut w, area, 0, Vec3::ZERO)
        };
        template_field(&mut w, c, "creature.concealment.stealth_mode", row.stealth);
        if let Some(on) = row.flag {
            set_shown_in_room(&mut w, c, !on);
            set_shown_in_room(&mut w, c, on);
        }
        assert_eq!(shown_in_room(&w, c), row.shown, "{}", row.case);
    }
}

/// When the client update makes an automatic creature's flag again, the creature shall immediately set it on exactly
/// when it has a room whose darkness is below 0.7 (a NaN, 0.7, 1.0 and no room turn it off). [RefreshIsInParty
/// 0x006BD4D0: 0x006BD591-0x006BD5D0, 0x006BD5A1, 0x006BD5B0-0x006BD5BD; CRoom::GetDarknessLevel 0x005D33E0]
#[test]
fn the_client_update_shows_a_creature_in_a_room_below_0_7_dark() {
    struct Row {
        case: &'static str,
        darkness: Option<f32>,
        shown: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "in view", darkness: Some(0.0), shown: true },
        Row { case: "fading in", darkness: Some(FADING_IN), shown: true },
        Row { case: "just below 0.7", darkness: Some(0.69), shown: true },
        Row { case: "seen before", darkness: Some(DARK_SEEN_BEFORE), shown: false },
        Row { case: "never seen", darkness: Some(DARK_HIDDEN), shown: false },
        Row { case: "a NaN darkness", darkness: Some(f32::NAN), shown: false },
        Row { case: "no room", darkness: None, shown: false },
    ];
    for row in rows {
        for before in [false, true] {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            set_shown_in_room(&mut w, c, before);
            refresh_shown_in_room(&mut w, c, row.darkness);
            assert_eq!(
                w.model_state(c).unwrap().shown_in_room,
                row.shown,
                "{}, before {before}",
                row.case
            );
            assert_eq!(shown_in_room(&w, c), row.shown, "{}, before {before}", row.case);
        }
    }
}

/// If a creature's automatic showing is off (a cut's suspend of a party member), then the creature shall never change
/// its room flag at the client update nor wake its throttle, whatever the darkness. [RefreshIsInParty 0x006BD4D0:
/// 0x006BD598; SuspendForCutscene 0x0067C980: 0x0067CAA8]
#[test]
fn without_automatic_showing_the_client_update_leaves_the_flag() {
    for flag in [false, true] {
        let (mut w, area) = world();
        let hero = w.hero();
        suspend_for_cutscene(&mut w, area, true);
        set_shown_in_room(&mut w, hero, flag);
        for darkness in [Some(0.0), Some(DARK_HIDDEN), None] {
            assert!(
                !refresh_shown_in_room(&mut w, hero, darkness),
                "{flag}, {darkness:?}: no wake"
            );
            assert_eq!(
                w.model_state(hero).unwrap().shown_in_room,
                flag,
                "{flag}, {darkness:?}: left"
            );
        }
    }
}

/// When a creature's room flag is turned from off to on, the creature shall immediately answer a wake for its throttle;
/// a write of the value held, a turn off, or any write to a placeable shall answer none. [CCCreature::SetShownInRoom
/// 0x006A0EA0: 0x006A0EC0; CCObject::SetShownInRoom 0x0069B640: 0x0069B64A; CCPlaceable::SetShownInRoom 0x0074BDC0:
/// 0x0074BDC4; RefreshIsInParty 0x006BD4D0: 0x006BD5D0]
#[test]
fn a_creatures_turn_to_on_wakes_its_throttle() {
    #[derive(Clone, Copy)]
    enum Write {
        Set(bool),
        Refresh(f32),
    }
    struct Row {
        case: &'static str,
        write: Write,
        wakes: bool,
        flag: bool,
    }
    // The writes in this order, on one creature, then on one placeable.
    #[rustfmt::skip]
    let creature_rows = [
        Row { case: "on from new", write: Write::Set(true), wakes: true, flag: true },
        Row { case: "on again", write: Write::Set(true), wakes: false, flag: true },
        Row { case: "off", write: Write::Set(false), wakes: false, flag: false },
        Row { case: "on after off", write: Write::Set(true), wakes: true, flag: true },
        Row { case: "the refresh, on already", write: Write::Refresh(0.0), wakes: false, flag: true },
        Row { case: "the refresh, off", write: Write::Refresh(DARK_HIDDEN), wakes: false, flag: false },
        Row { case: "the refresh, on", write: Write::Refresh(0.25), wakes: true, flag: true },
    ];
    #[rustfmt::skip]
    let placeable_rows = [
        Row { case: "a placeable on", write: Write::Set(true), wakes: false, flag: true },
        Row { case: "a placeable on again, stored", write: Write::Set(true), wakes: false, flag: true },
        Row { case: "a placeable off", write: Write::Set(false), wakes: false, flag: false },
        Row { case: "a placeable off again", write: Write::Set(false), wakes: false, flag: false },
        Row { case: "a placeable on after off", write: Write::Set(true), wakes: false, flag: true },
    ];
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let p = placeable(&mut w, area, Vec3::ZERO);
    for (o, rows) in [(c, creature_rows.as_slice()), (p, placeable_rows.as_slice())] {
        for row in rows {
            let wakes = match row.write {
                Write::Set(on) => set_shown_in_room(&mut w, o, on),
                Write::Refresh(d) => refresh_shown_in_room(&mut w, o, Some(d)),
            };
            assert_eq!(wakes, row.wakes, "{}", row.case);
            assert_eq!(w.model_state(o).unwrap().shown_in_room, row.flag, "{}", row.case);
        }
    }
}

/// Whenever the host draws an object, the creature shall have it drawn in its room as a creature's GetShownInRoom, a
/// placeable's flag or, for any other object, its room not hidden say. [CCObject::ApplyShownInRoomFlag 0x0069A7A0:
/// 0x0069A7CF, 0x0069A7F5, 0x0069A8B5, 0x0069A8E5; AppendModelObjects 0x006B7330; CCPlaceable::AIUpdate 0x0074D8C0]
#[test]
fn an_object_is_drawn_as_its_room_showing_says() {
    #[derive(Clone, Copy)]
    enum Kind {
        Creature,
        StealthedStranger,
        StealthedMember,
        Placeable,
        Waypoint,
    }
    struct Row {
        case: &'static str,
        kind: Kind,
        darkness: f32,
        hidden: bool,
        drawn: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a creature in view", kind: Kind::Creature, darkness: 0.0, hidden: false, drawn: true },
        Row { case: "a creature in a room seen before", kind: Kind::Creature, darkness: DARK_SEEN_BEFORE, hidden: false, drawn: false },
        Row { case: "a creature in a room never seen", kind: Kind::Creature, darkness: DARK_HIDDEN, hidden: false, drawn: false },
        Row { case: "a stealthed creature outside the party, in view", kind: Kind::StealthedStranger, darkness: 0.0, hidden: false, drawn: false },
        Row { case: "a stealthed party member, in view", kind: Kind::StealthedMember, darkness: 0.0, hidden: false, drawn: true },
        Row { case: "a placeable with its flag set", kind: Kind::Placeable, darkness: 0.0, hidden: false, drawn: true },
        Row { case: "a placeable with its flag clear", kind: Kind::Placeable, darkness: DARK_HIDDEN, hidden: false, drawn: false },
        Row { case: "a waypoint in a room seen", kind: Kind::Waypoint, darkness: 0.0, hidden: false, drawn: true },
        Row { case: "a waypoint in a room never seen", kind: Kind::Waypoint, darkness: 0.0, hidden: true, drawn: false },
    ];
    for row in rows {
        let (mut w, area) = world();
        let mut rooms = RoomVisibility::default();
        let o = match row.kind {
            Kind::Creature => creature(&mut w, area, 0, Vec3::ZERO),
            Kind::StealthedStranger => creature(&mut w, area, 0, Vec3::ZERO),
            Kind::StealthedMember => w.hero(),
            Kind::Placeable => placeable(&mut w, area, Vec3::ZERO),
            Kind::Waypoint => object(&mut w, area, ObjectType::Waypoint, "wp", Vec3::ZERO),
        };
        if matches!(row.kind, Kind::StealthedStranger | Kind::StealthedMember) {
            template_field(&mut w, o, "creature.concealment.stealth_mode", 1);
        }
        match row.kind {
            // A placeable's update makes its flag from its rooms' state: set for a room in view or seen before.
            Kind::Placeable => _ = set_shown_in_room(&mut w, o, row.darkness < DARK_HIDDEN),
            Kind::Waypoint => {}
            _ => _ = refresh_shown_in_room(&mut w, o, Some(row.darkness)),
        }
        if row.hidden {
            rooms.hidden.insert(o);
        }
        assert_eq!(shown_in_its_room(&w, &rooms, o), row.drawn, "{}", row.case);
    }
}

/// Whenever an effect's visuals would give birth to particles, the creature shall let them emit as its holder's room
/// showing says (a creature's GetShownInRoom, a placeable's flag), and always for no holder.
/// [CCObject::ApplyShownInRoomFlag 0x0069A7A0: 0x0069A7CF, 0x0069A81C; VfxManager::CollectEffectsOfObject 0x0079E4C0;
/// the emit bit's test 0x005530DC]
#[test]
fn an_effect_emits_as_its_holders_room_showing_says() {
    struct Row {
        case: &'static str,
        holder: Option<bool>,
        darkness: Option<f32>,
        emits: bool,
    }
    // holder: Some(true) a creature, Some(false) a placeable, None no holder.
    #[rustfmt::skip]
    let rows = [
        Row { case: "a creature in view", holder: Some(true), darkness: Some(0.0), emits: true },
        Row { case: "a creature in a room fading in", holder: Some(true), darkness: Some(FADING_IN), emits: true },
        Row { case: "a creature in a room seen before", holder: Some(true), darkness: Some(DARK_SEEN_BEFORE), emits: false },
        Row { case: "a creature in a room never seen", holder: Some(true), darkness: Some(DARK_HIDDEN), emits: false },
        Row { case: "a creature with no room", holder: Some(true), darkness: None, emits: false },
        Row { case: "a placeable with its flag set", holder: Some(false), darkness: Some(0.0), emits: true },
        Row { case: "a placeable with its flag clear", holder: Some(false), darkness: None, emits: false },
        Row { case: "no holder", holder: None, darkness: None, emits: true },
    ];
    for row in rows {
        let (mut w, area) = world();
        let holder = match row.holder {
            Some(true) => {
                let c = creature(&mut w, area, 0, Vec3::ZERO);
                refresh_shown_in_room(&mut w, c, row.darkness);
                Some(c)
            }
            Some(false) => {
                let p = placeable(&mut w, area, Vec3::ZERO);
                set_shown_in_room(&mut w, p, row.darkness.is_some());
                Some(p)
            }
            None => None,
        };
        assert_eq!(holder_emits(&w, holder), row.emits, "{}", row.case);
    }
}

/// When a cut suspends its area, the creature shall immediately turn each party member's room flag and automatic
/// showing off, for the cut's emit 1 or 0, and leave the automatic showing of every other object. [SuspendForCutscene
/// 0x0067C980: 0x0067CAA6, 0x0067CAA8, 0x0067CAB1]
#[test]
fn a_cut_turns_the_party_off() {
    for emit in [true, false] {
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 1, Vec3::ZERO);
        set_shown_in_room(&mut w, hero, true);
        suspend_for_cutscene(&mut w, area, emit);
        assert!(!shown_in_room(&w, hero), "emit {emit}: the member's flag off");
        assert!(
            !w.model_state(hero).unwrap().shown_automatic,
            "emit {emit}: its automatic showing off"
        );
        assert!(w.model_state(c).unwrap().shown_automatic, "emit {emit}: another's kept");
    }
}

/// When a cut suspends its area, the creature shall immediately give every object of the area outside the party,
/// creature or placeable, the cut's emit value as its room flag, and touch no object of another area.
/// [SuspendForCutscene 0x0067C980: 0x0067CAB1; CutscenePlayer::Update 0x007E3F76]
#[test]
fn a_cut_gives_the_rest_of_its_area_the_emit_value() {
    for emit in [true, false] {
        let (mut w, area) = world();
        let module = w.module();
        let other_area = object(&mut w, module, ObjectType::Area, "b", Vec3::ZERO);
        let c = creature(&mut w, area, 1, Vec3::ZERO);
        let p = placeable(&mut w, area, Vec3::ZERO);
        let far = creature(&mut w, other_area, 1, Vec3::ZERO);
        for o in [c, p] {
            set_shown_in_room(&mut w, o, !emit);
        }
        suspend_for_cutscene(&mut w, area, emit);
        assert_eq!(
            [c, p].map(|o| w.model_state(o).unwrap().shown_in_room),
            [emit, emit],
            "emit {emit}"
        );
        assert!(
            holder_emits(&w, Some(p)) == emit,
            "emit {emit}: the placeable's effects"
        );
        assert!(
            !w.model_state(far).unwrap().shown_in_room,
            "emit {emit}: another area untouched"
        );
    }
}

/// When a cut's resume runs over its area, the creature shall immediately turn on every object of the area, party or
/// not, and give each its automatic showing back; another area's objects are untouched. [ResumeAfterCutscene
/// 0x0067CAD0: 0x0067CB83, 0x0067CB85; CutscenePlayer teardown 0x007E1784]
#[test]
fn a_cuts_resume_shows_its_area_again() {
    let (mut w, area) = world();
    let module = w.module();
    let other_area = object(&mut w, module, ObjectType::Area, "b", Vec3::ZERO);
    let hero = w.hero();
    let c = creature(&mut w, area, 1, Vec3::ZERO);
    let p = placeable(&mut w, area, Vec3::ZERO);
    let far = creature(&mut w, other_area, 1, Vec3::ZERO);
    suspend_for_cutscene(&mut w, area, false);
    resume_after_cutscene(&mut w, area);
    for o in [hero, c, p] {
        let x = w.model_state(o).unwrap();
        assert!(x.shown_in_room && x.shown_automatic, "{o}");
    }
    assert!(shown_in_room(&w, hero) && holder_emits(&w, Some(p)));
    assert!(!w.model_state(far).unwrap().shown_in_room, "another area untouched");
    set_shown_in_room(&mut w, hero, false);
    assert!(
        refresh_shown_in_room(&mut w, hero, Some(0.0)),
        "the automatic showing back"
    );
}

/// When a cut's suspend or resume turns a creature's room flag on, the creature shall immediately store its throttle's
/// wake-up value for the host's gate; one already on, turned off, or a placeable stores none. [SuspendForCutscene
/// 0x0067C980, ResumeAfterCutscene 0x0067CAD0, through CCCreature::SetShownInRoom 0x006A0EA0: 0x006A0EC0]
#[test]
fn a_cut_files_the_creatures_it_turns_on() {
    let (mut w, area) = world();
    let hero = w.hero();
    let off = creature(&mut w, area, 1, Vec3::ZERO);
    let on = creature(&mut w, area, 1, Vec3::ZERO);
    let p = placeable(&mut w, area, Vec3::ZERO);
    set_shown_in_room(&mut w, hero, true);
    set_shown_in_room(&mut w, on, true);
    throttles_woken(&mut w);
    suspend_for_cutscene(&mut w, area, true);
    assert_eq!(throttles_woken(&mut w), [off], "the suspend: the one turned on");
    resume_after_cutscene(&mut w, area);
    assert_eq!(throttles_woken(&mut w), [hero], "the resume: the member it turned on");
    assert!(w.model_state(p).unwrap().shown_in_room);
}
