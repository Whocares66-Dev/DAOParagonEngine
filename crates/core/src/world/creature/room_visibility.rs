//! `CCCreature::SetShownInRoom` and the cutscene's suspend and resume.

use crate::world::state::object::ObjectType;

/// `CCCreature::GetShownInRoom` (0x006A0E70, vtable +0x138; the safe-location discs ask it; `GETISVISIBLE` does not, it reads the byte +0x23C itself): the object's room
/// flag (`CCObject::GetShownInRoom`, +0x23C, [`refresh_shown_in_room`]) and, besides, either it is in the party (+0x4F8) or its
/// stealth word (+0x7F0) is 0: a stealthed creature outside the party is not shown even in a room in view.
pub fn shown_in_room(world: &crate::world::World, creature: u32) -> bool {
    world.get(creature).is_some_and(|o| {
        o.shown_in_room
            && (crate::game::party::membership::in_party(world, creature)
                || o.state.get("stealth").copied().unwrap_or(0) == 0)
    })
}

/// Whether an object's room lets its model be drawn:
/// - A creature by its shown-in-room flag as `CCObject::ApplyShownInRoomFlag` (0x0069A7A0) reads it, through the creature's
///   `GetShownInRoom` (vtable +0x138, CALL at 0x0069A7CF, [`shown_in_room`]: the room's darkness below 0.7, and a stealthed
///   creature outside the party not shown). The function sets (slot +0x9C, 0x0069A8B5) or clears (slot +0xA0, 0x0069A8E5)
///   flag 1 on every graphics object the creature lists (`CCCreature::AppendModelObjects` 0x006B7330, vtable +0x1BC, CALL at
///   0x0069A7F5: its model and its two wielded weapons) and on each of its effects' ([`holder_emits`]). With the flag cleared
///   the object's nodes leave the visibility query (DAOLib dev/COLLISION.md, "Show"), so the creature is not drawn in a room
///   seen before or never seen. Its scripts and AI run on.
/// - A placeable by its flag (+0x23C) as its update makes it from its rooms' state (`CCPlaceable::AIUpdate` 0x0074D8C0,
///   [`crate::world::objects::placeables::placeable_ai_update`]) and `CCPlaceable::SetShownInRoom` (0x0074BDC0) applies it: drawn in a room in view or
///   seen before.
/// - Any other object by its room (`rooms.hidden`, the app's world/rooms.rs): not drawn in a room the party has never seen.
pub fn shown_in_its_room(
    world: &crate::world::World,
    rooms: &crate::world::rooms::RoomVisibility,
    object: u32,
) -> bool {
    match world.get(object).map(|o| o.kind) {
        Some(ObjectType::Creature) => shown_in_room(world, object),
        Some(ObjectType::Placeable) => world.get(object).is_some_and(|o| o.shown_in_room),
        _ => !rooms.hidden.contains(&object),
    }
}

/// The emit bit of the effects on `holder`, tested before the spawn count (0x005530DC; DAOLib EFFECTS.md, "The emit bit"): what
/// `CCObject::ApplyShownInRoomFlag` (0x0069A7A0) puts on each effect of the object (`VfxManager::CollectEffectsOfObject`
/// 0x0079E4C0, CALL at 0x0069A81C), set (slot +0x9C) or cleared (slot +0xA0) by its `GetShownInRoom` (vtable +0x138, CALL at
/// 0x0069A7CF). For a creature that is [`shown_in_room`]: the client update makes it from the room's darkness
/// (`RefreshIsInParty` 0x006BD4D0, below 0.7), so a creature's effects stop their births in a room seen before or never seen,
/// and a stealthed creature's outside the party; a cut sets it on its own (`SuspendForCutscene` 0x0067C980: off for the party,
/// on for the rest, then on for each object the cut binds; `ResumeAfterCutscene` 0x0067CAD0 on for all). What is alive goes
/// on ageing. A placeable's is its flag (+0x23C) as its update makes it from its rooms' state (`CCPlaceable::AIUpdate`
/// 0x0074D8C0 through slot +0x134, 0x0074BDC0, [`crate::world::objects::placeables::placeable_ai_update`]): its effects emit in a room in view or seen
/// before. Not ported: any other object's flag, which the world does not keep, so the effects of one emit always.
pub fn holder_emits(world: &crate::world::World, holder: Option<u32>) -> bool {
    match holder.and_then(|h| world.get(h).map(|o| (h, o))) {
        Some((h, o)) if o.kind == ObjectType::Creature => shown_in_room(world, h),
        Some((_, o)) if o.kind == ObjectType::Placeable => o.shown_in_room,
        _ => true,
    }
}

/// `CCCreature::SetShownInRoom` (0x006A0EA0, vtable +0x134): the flag (+0x23C) is written when it changes
/// (`CCObject::SetShownInRoom` 0x0069B640, which applies it to the effect visuals' emit bit, `ApplyShownInRoomFlag` 0x0069A7A0),
/// and a creature turned on stores the throttle's wake-up value (+0xD00, 0x00AE2E00 = -1.0). Answers whether it was turned on, for
/// the host to wake the throttle ([`crate::game::creature_throttle::UpdateThrottle::wake`]).
///
/// The same slot of a placeable is `CCPlaceable::SetShownInRoom` (0x0074BDC0): the byte is written (0x0074BDC4) and applied
/// (`ApplyShownInRoomFlag`, CALL at 0x0074BDCA) with no test of the old value, which ends as the guarded write does, the apply
/// only setting or clearing flags; it stores no wake-up value, so nothing but a creature answers turned on (the other kinds'
/// slot is `CCObject::SetShownInRoom` itself, which stores none either). The apply of a placeable's byte is read where it is
/// drawn and emits ([`shown_in_its_room`], [`holder_emits`]). Its update makes that byte again every frame from the placeable's
/// rooms (`CCPlaceable::AIUpdate` 0x0074D8C0, its calls of this slot at 0x0074D9F7 and 0x0074DA10,
/// [`crate::world::objects::placeables::placeable_ai_update`]), over what a cut wrote.
pub fn set_shown_in_room(world: &mut crate::world::World, creature: u32, shown: bool) -> bool {
    match world.get_mut(creature) {
        Some(o) if o.shown_in_room != shown => {
            o.shown_in_room = shown;
            shown && o.kind == ObjectType::Creature
        }
        _ => false,
    }
}

/// The client update's own call of it (`CCCreature::RefreshIsInParty` 0x006BD4D0, 0x006BD591-0x006BD5D0, after the corpse decay):
/// a creature whose +0x23D is set has the flag made again, on when it has a room (+0x41C, `CCObject::SetRoom` 0x00695D10) whose
/// darkness (`CRoom::GetDarknessLevel` 0x005D33E0, the room's vtable +0x6C) is below 0.7 (0x00B58750,
/// [`world::rooms::DARK_SEEN_BEFORE`]): a room in view, or one fading in. A room seen before is dimmed to exactly 0.7 and so is not,
/// and one never seen is at 1.0: what stands in them is not shown. `darkness` is the room's now, none for a creature with no room.
/// Answers whether it was turned on (see [`set_shown_in_room`]).
pub fn refresh_shown_in_room(world: &mut crate::world::World, creature: u32, darkness: Option<f32>) -> bool {
    if !world.get(creature).is_some_and(|o| o.shown_automatic) {
        return false;
    }
    set_shown_in_room(
        world,
        creature,
        darkness.is_some_and(|d| d < crate::world::rooms::DARK_SEEN_BEFORE),
    )
}

/// `CCArea::SuspendForCutscene` (0x0067C980, `CutscenePlayer::Update` 0x007E3F76 with 1, once the cut's actors are bound), the
/// part over the area's object list (+0x694, [`crate::world::World`]'s objects of `area`): a party member's flag is turned off
/// (slot 0x134, [`set_shown_in_room`]) and its +0x23D cleared, so the creature update stops making it from its room; every other
/// object takes `emit` (the cut player passes 1). The rooms, the area's update and +0x608 are the host's (world/rooms.rs).
/// The objects turned on are filed in `World::shown_on`, for the host to wake their throttles.
pub fn suspend_for_cutscene(world: &mut crate::world::World, area: u32, emit: bool) {
    for id in world.ids() {
        if !world.get(id).is_some_and(|o| o.kind.is_object() && o.area == area) {
            continue;
        }
        let party = crate::game::party::membership::in_party(world, id);
        if set_shown_in_room(world, id, if party { false } else { emit }) {
            world.shown_on.push(id);
        }
        if party && let Some(o) = world.get_mut(id) {
            o.shown_automatic = false;
        }
    }
}

/// `CCArea::ResumeAfterCutscene` (0x0067CAD0, `CutscenePlayer` teardown 0x007E1784), the part over the area's object list: every
/// object is shown and takes its automatic showing back (+0x23D set), so the creature update makes the flag from its room again.
/// The objects turned on are filed as [`suspend_for_cutscene`] files them.
pub fn resume_after_cutscene(world: &mut crate::world::World, area: u32) {
    for id in world.ids() {
        if !world.get(id).is_some_and(|o| o.kind.is_object() && o.area == area) {
            continue;
        }
        if set_shown_in_room(world, id, true) {
            world.shown_on.push(id);
        }
        if let Some(o) = world.get_mut(id) {
            o.shown_automatic = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// `GetShownInRoom` (0x006A0E70) and `IsWithinCameraRange` (0x006A3E80).
    #[test]
    fn what_a_creature_shows_and_when() {
        let mut w = World::default();
        let hero = w.hero();
        let other = w.add(ObjectType::Creature, "o", "o", w.module(), Vec3::ZERO);
        // A stealthed creature is hidden unless it is in the party, in a room in view.
        w.get_mut(other).unwrap().state.insert("stealth", 1);
        w.get_mut(hero).unwrap().state.insert("stealth", 1);
        super::set_shown_in_room(&mut w, other, true);
        super::set_shown_in_room(&mut w, hero, true);
        assert!(!super::shown_in_room(&w, other));
        assert!(super::shown_in_room(&w, hero));
        w.get_mut(other).unwrap().state.insert("stealth", 0);
        assert!(super::shown_in_room(&w, other));
        super::set_shown_in_room(&mut w, other, false);
        assert!(!super::shown_in_room(&w, other), "a room out of view hides anyone");
        // Within the camera's range only once the party has seen it.
        assert!(!crate::world::creature::effect_queries::within_camera_range(
            &w, other, true
        ));
        w.get_mut(other).unwrap().creature.seen_by_party = true;
        assert!(crate::world::creature::effect_queries::within_camera_range(
            &w, other, true
        ));
        assert!(!crate::world::creature::effect_queries::within_camera_range(
            &w, other, false
        ));
    }

    /// CCArea::SuspendForCutscene 0x0067C980 and ResumeAfterCutscene 0x0067CAD0: a cut hides the party and stops its automatic
    /// showing (so the creature update does not turn it on from its room); the release shows everyone and gives the showing back.
    #[test]
    fn suspend_hides_the_party_and_resume_restores_it() {
        use crate::world::creature::room_visibility::refresh_shown_in_room;
        use crate::world::creature::room_visibility::resume_after_cutscene;
        use crate::world::creature::room_visibility::set_shown_in_room;
        use crate::world::creature::room_visibility::shown_in_room;
        use crate::world::creature::room_visibility::suspend_for_cutscene;
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        set_shown_in_room(&mut w, hero, true);
        suspend_for_cutscene(&mut w, area, true);
        assert!(!shown_in_room(&w, hero), "a party member's flag is turned off");
        assert!(
            !refresh_shown_in_room(&mut w, hero, Some(0.0)),
            "and the creature update no longer makes it from its room"
        );
        assert!(!shown_in_room(&w, hero));
        resume_after_cutscene(&mut w, area);
        assert!(shown_in_room(&w, hero), "the resume shows it");
        set_shown_in_room(&mut w, hero, false);
        assert!(
            refresh_shown_in_room(&mut w, hero, Some(0.0)),
            "and the automatic showing is back"
        );
    }

    /// CCArea::SuspendForCutscene 0x0067C980: an object outside the party takes the argument the cut player passes; objects of
    /// another area are not touched.
    #[test]
    fn suspend_gives_a_non_party_object_the_argument() {
        use crate::test_support::{creature, world};
        use crate::world::creature::room_visibility::shown_in_room;
        use crate::world::creature::room_visibility::suspend_for_cutscene;
        let (mut w, area) = world();
        let other_area = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let c = creature(&mut w, area, 1, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let far = creature(&mut w, other_area, 1, Vec3::ZERO);
        suspend_for_cutscene(&mut w, area, true);
        assert!(shown_in_room(&w, c) && shown_in_room(&w, p));
        assert!(!shown_in_room(&w, far));
        suspend_for_cutscene(&mut w, area, false);
        assert!(!shown_in_room(&w, c) && !shown_in_room(&w, p));
    }

    /// CCArea::SuspendForCutscene 0x0067C980: a party member's flag goes off with `emit` 1 or 0 (slot +0x134 with 0, 0x0067CAA6)
    /// and its +0x23D is cleared (0x0067CAA8); an object outside the party keeps its +0x23D (the branch at 0x0067CAB1 writes none).
    #[test]
    fn suspend_turns_the_party_off_for_either_emit_and_keeps_the_rest_automatic() {
        use crate::test_support::{creature, world};
        use crate::world::creature::room_visibility::set_shown_in_room;
        use crate::world::creature::room_visibility::shown_in_room;
        use crate::world::creature::room_visibility::suspend_for_cutscene;
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 1, Vec3::ZERO);
        for emit in [true, false] {
            set_shown_in_room(&mut w, hero, true);
            w.get_mut(hero).unwrap().shown_automatic = true;
            suspend_for_cutscene(&mut w, area, emit);
            assert!(!shown_in_room(&w, hero), "emit {emit}");
            assert!(!w.get(hero).unwrap().shown_automatic, "emit {emit}");
            assert!(w.get(c).unwrap().shown_automatic, "emit {emit}");
        }
    }

    /// CCArea::ResumeAfterCutscene 0x0067CAD0: every object of the area, party or not, creature or placeable, is turned on (slot
    /// +0x134 with 1, 0x0067CB83) and has its +0x23D set (0x0067CB85); an object of another area is not touched.
    #[test]
    fn resume_shows_every_object_of_the_area_and_gives_its_showing_back() {
        use crate::test_support::{creature, world};
        use crate::world::creature::room_visibility::resume_after_cutscene;
        use crate::world::creature::room_visibility::shown_in_room;
        let (mut w, area) = world();
        let other_area = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let hero = w.hero();
        let c = creature(&mut w, area, 1, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let far = creature(&mut w, other_area, 1, Vec3::ZERO);
        for o in [hero, c, p, far] {
            w.get_mut(o).unwrap().shown_automatic = false;
        }
        resume_after_cutscene(&mut w, area);
        for o in [hero, c, p] {
            assert!(shown_in_room(&w, o), "{o} shown");
            assert!(w.get(o).unwrap().shown_automatic, "{o} automatic");
        }
        assert!(!shown_in_room(&w, far) && !w.get(far).unwrap().shown_automatic);
    }

    /// CCArea::ResumeAfterCutscene 0x0067CAD0: an object the release turns on is filed in `shown_on` for its throttle's wake
    /// (`CCCreature::SetShownInRoom` 0x006A0EA0); one already on is not.
    #[test]
    fn resume_files_only_the_objects_it_turns_on() {
        use crate::test_support::{creature, world};
        use crate::world::creature::room_visibility::resume_after_cutscene;
        use crate::world::creature::room_visibility::set_shown_in_room;
        let (mut w, area) = world();
        let hero = w.hero();
        set_shown_in_room(&mut w, hero, true);
        let off = creature(&mut w, area, 1, Vec3::ZERO);
        w.shown_on.clear();
        resume_after_cutscene(&mut w, area);
        assert_eq!(w.shown_on, [off]);
    }

    /// CCArea::SuspendForCutscene 0x0067C980: an object its slot +0x134 turns on (`CCCreature::SetShownInRoom` 0x006A0EA0 storing
    /// the throttle's wake value) is filed in `shown_on`; one already on, and a party member turned off, are not.
    #[test]
    fn suspend_files_only_the_objects_it_turns_on() {
        use crate::test_support::{creature, world};
        use crate::world::creature::room_visibility::set_shown_in_room;
        use crate::world::creature::room_visibility::suspend_for_cutscene;
        let (mut w, area) = world();
        let hero = w.hero();
        set_shown_in_room(&mut w, hero, true);
        let off = creature(&mut w, area, 1, Vec3::ZERO);
        let on = creature(&mut w, area, 1, Vec3::ZERO);
        set_shown_in_room(&mut w, on, true);
        w.shown_on.clear();
        suspend_for_cutscene(&mut w, area, true);
        assert_eq!(w.shown_on, [off]);
    }
}

/// Contracts of a creature's client update, through core's public API (DAOLib dev/EFFECTS.md, COMBAT.md; the exe's address in each
/// name). A refactor that breaks one changes what scripts read or what is drawn.
#[cfg(test)]
mod creature_tests {
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::creature::room_visibility::refresh_shown_in_room;
    use crate::world::creature::room_visibility::set_shown_in_room;
    use crate::world::creature::room_visibility::shown_in_room;
    use crate::world::creature::tests_support::creature;
    use crate::world::state::object::ObjectType;

    /// CCCreature::RefreshIsInParty 0x006BD4D0 (0x006BD591-0x006BD5D0), CRoom::GetDarknessLevel 0x005D33E0: an automatic creature's
    /// shown-in-room flag is on exactly when it has a room whose darkness is below 0.7; a room seen before (0.7) and one never seen
    /// (1.0) show nothing, and a creature with no room is not shown.
    #[test]
    fn refresh_is_in_party_shows_a_creature_in_a_room_below_point_seven() {
        let mut w = World::default();
        let c = creature(&mut w);
        assert!(!shown_in_room(&w, c), "the constructor's flag is 0 (0x006998B3)");
        for (darkness, shown) in [
            (Some(0.0), true),
            (Some(0.69), true),
            (Some(0.7), false),
            (Some(1.0), false),
            (None, false),
        ] {
            refresh_shown_in_room(&mut w, c, darkness);
            assert_eq!(shown_in_room(&w, c), shown, "darkness {darkness:?}");
        }
    }

    /// RefreshIsInParty 0x006BD4D0 at 0x006BD5B0-0x006BD5BD: `FLD 0.7; FCOMPP; TEST AH, 0x41; JNZ off`, so on only for
    /// 0.7 > darkness: a NaN darkness (unordered, C0 and C3 set) is off, as exactly 0.7 is.
    #[test]
    fn refresh_is_in_party_0x006bd5ba_a_nan_darkness_is_not_shown() {
        use crate::world::rooms::DARK_SEEN_BEFORE;
        let mut w = World::default();
        let c = creature(&mut w);
        set_shown_in_room(&mut w, c, true);
        refresh_shown_in_room(&mut w, c, Some(f32::NAN));
        assert!(!shown_in_room(&w, c));
        refresh_shown_in_room(&mut w, c, Some(0.69));
        assert!(shown_in_room(&w, c));
        refresh_shown_in_room(&mut w, c, Some(DARK_SEEN_BEFORE));
        assert!(!shown_in_room(&w, c));
    }

    /// RefreshIsInParty 0x006BD598 `JZ 0x006BD5D2`: with +0x23D clear the flag is not made at all, left on or off as it
    /// stands, whatever the room's darkness, and nothing wakes.
    #[test]
    fn refresh_is_in_party_0x006bd598_without_automatic_showing_leaves_the_flag() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.get_mut(c).unwrap().shown_automatic = false;
        for darkness in [Some(0.0), Some(1.0), None] {
            assert!(!refresh_shown_in_room(&mut w, c, darkness));
            assert!(!shown_in_room(&w, c), "left off, darkness {darkness:?}");
        }
        set_shown_in_room(&mut w, c, true);
        for darkness in [Some(1.0), None, Some(0.0)] {
            assert!(!refresh_shown_in_room(&mut w, c, darkness));
            assert!(shown_in_room(&w, c), "left on, darkness {darkness:?}");
        }
    }

    /// RefreshIsInParty 0x006BD5A1 `JZ 0x006BD5C3`: with +0x23D set and no room (+0x41C null) the flag is turned off.
    #[test]
    fn refresh_is_in_party_0x006bd5a1_no_room_turns_the_flag_off() {
        let mut w = World::default();
        let c = creature(&mut w);
        set_shown_in_room(&mut w, c, true);
        assert!(!refresh_shown_in_room(&mut w, c, None));
        assert!(!shown_in_room(&w, c));
    }

    /// RefreshIsInParty 0x006BD5D0 through slot 0x134 (`SetShownInRoom` 0x006A0EA0): the refresh answers a turn to on, for the
    /// host to wake the throttle, once; on again, or off, wakes nothing.
    #[test]
    fn refresh_is_in_party_0x006bd5d0_wakes_the_throttle_only_on_a_turn_on() {
        let mut w = World::default();
        let c = creature(&mut w);
        assert!(refresh_shown_in_room(&mut w, c, Some(0.0)));
        assert!(!refresh_shown_in_room(&mut w, c, Some(0.5)));
        assert!(!refresh_shown_in_room(&mut w, c, Some(1.0)));
        assert!(refresh_shown_in_room(&mut w, c, Some(0.25)));
    }

    /// CCCreature::SetShownInRoom 0x006A0EA0: a creature turned on stores the throttle's wake-up value, so the host is told only of the
    /// change to on; the same value again changes nothing.
    #[test]
    fn set_shown_in_room_answers_only_a_change_to_on() {
        let mut w = World::default();
        let c = creature(&mut w);
        assert!(set_shown_in_room(&mut w, c, true));
        assert!(!set_shown_in_room(&mut w, c, true));
        assert!(!set_shown_in_room(&mut w, c, false));
        assert!(set_shown_in_room(&mut w, c, true));
        assert!(!refresh_shown_in_room(&mut w, c, Some(0.0)));
    }

    /// CCCreature::GetShownInRoom 0x006A0E70: a stealthed creature outside the party (+0x4F8 clear, +0x7F0 set) is not shown
    /// even with its room flag set (`JNZ 0x006A0E9B` at 0x006A0E92).
    #[test]
    fn get_shown_in_room_hides_a_stealthed_creature_outside_the_party() {
        let mut w = World::default();
        let other = creature(&mut w);
        w.get_mut(other).unwrap().state.insert("stealth", 1);
        set_shown_in_room(&mut w, other, true);
        assert!(!shown_in_room(&w, other));
    }

    /// CCCreature::GetShownInRoom 0x006A0E70: with the room flag (+0x23C, `CCObject::GetShownInRoom` 0x006951C0) clear the
    /// answer is false at once (`JZ 0x006A0E9B` at 0x006A0E7A), for a party member and for a creature not stealthed alike.
    #[test]
    fn get_shown_in_room_is_false_without_the_room_flag() {
        let mut w = World::default();
        let hero = w.hero();
        let other = creature(&mut w);
        for c in [hero, other] {
            set_shown_in_room(&mut w, c, false);
            assert!(!shown_in_room(&w, c));
        }
        w.get_mut(hero).unwrap().state.insert("stealth", 1);
        assert!(!shown_in_room(&w, hero), "a stealthed party member out of view");
    }

    /// CCCreature::GetShownInRoom 0x006A0E70: with the room flag set, a stealth word (+0x7F0) of 0 shows the creature, in the
    /// party or not (`CMP dword [ESI+0x7F0], 0` at 0x006A0E8B falling through to the true return).
    #[test]
    fn get_shown_in_room_shows_a_creature_not_stealthed() {
        let mut w = World::default();
        let hero = w.hero();
        let other = creature(&mut w);
        for c in [hero, other] {
            w.get_mut(c).unwrap().state.insert("stealth", 0);
            set_shown_in_room(&mut w, c, true);
            assert!(shown_in_room(&w, c));
        }
    }

    /// CCCreature::GetShownInRoom 0x006A0E70: a party member (+0x4F8 set, the hero here) with the room flag set is shown while
    /// stealthed (`JNZ 0x006A0E94` at 0x006A0E89 skips the stealth test).
    #[test]
    fn get_shown_in_room_shows_a_stealthed_party_member() {
        let mut w = World::default();
        let hero = w.hero();
        w.get_mut(hero).unwrap().state.insert("stealth", 1);
        set_shown_in_room(&mut w, hero, true);
        assert!(shown_in_room(&w, hero));
    }

    /// `CCObject::GetShownInRoom` (0x006951C0) reads +0x23C, which the constructor makes 0 (0x006998B3): a new object, creature
    /// or not, is not shown in its room.
    #[test]
    fn ccobject_get_shown_in_room_0x006951c0_reads_0_for_a_new_object() {
        let mut w = World::default();
        let c = creature(&mut w);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        assert!(!w.get(c).unwrap().shown_in_room);
        assert!(!w.get(p).unwrap().shown_in_room);
        assert!(!shown_in_room(&w, c));
    }

    /// The getter answers the last value written to +0x23C (`CCCreature::SetShownInRoom` 0x006A0EA0): on reads on, off again
    /// reads off, for any object.
    #[test]
    fn ccobject_get_shown_in_room_0x006951c0_reads_the_last_value_set() {
        let mut w = World::default();
        let c = creature(&mut w);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        for shown in [true, false, true, false] {
            set_shown_in_room(&mut w, c, shown);
            set_shown_in_room(&mut w, p, shown);
            assert_eq!(shown_in_room(&w, c), shown);
            assert_eq!(w.get(c).unwrap().shown_in_room, shown);
            assert_eq!(w.get(p).unwrap().shown_in_room, shown);
        }
    }

    /// Through `CCCreature::GetShownInRoom` (0x006A0E70) the byte is what the client update made from the room's darkness
    /// (`RefreshIsInParty` 0x006BD4D0): on below `DARK_SEEN_BEFORE`, off at it and above.
    #[test]
    fn ccobject_get_shown_in_room_0x006951c0_reads_what_the_room_made() {
        use crate::world::rooms::{DARK_HIDDEN, DARK_SEEN_BEFORE};
        let mut w = World::default();
        let c = creature(&mut w);
        for (darkness, shown) in [
            (0.0, true),
            (DARK_SEEN_BEFORE, false),
            (0.25, true),
            (DARK_HIDDEN, false),
        ] {
            refresh_shown_in_room(&mut w, c, Some(darkness));
            assert_eq!(w.get(c).unwrap().shown_in_room, shown, "darkness {darkness}");
            assert_eq!(shown_in_room(&w, c), shown, "darkness {darkness}");
        }
    }
}

#[cfg(test)]
mod shown_in_its_room_tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::rooms::DARK_HIDDEN;
    use crate::world::rooms::DARK_SEEN_BEFORE;
    use crate::world::rooms::RoomVisibility;

    /// A world with a creature and a placeable in its module.
    fn creature_and_placeable() -> (World, u32, u32) {
        let mut world = World::default();
        let area = world.module();
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        (world, creature, placeable)
    }

    /// `CCObject::ApplyShownInRoomFlag` (0x0069A7A0) shows a creature's models by `GetShownInRoom` (vtable +0x138), which the
    /// client update makes from its room's darkness (`RefreshIsInParty` 0x006BD4D0, below 0.7): a creature in a room seen before
    /// (0.7) is not drawn, as one never seen (1.0) is not; one in view is. A placeable goes by its own flag, which its update
    /// sets for a room seen before (`CCPlaceable::AIUpdate` 0x0074D8C0).
    #[test]
    fn a_creature_in_a_room_seen_before_is_not_drawn_and_a_placeable_is() {
        let (mut world, creature, placeable) = creature_and_placeable();
        let rooms = RoomVisibility::default();
        set_shown_in_room(&mut world, placeable, true);
        for (darkness, drawn) in [
            (Some(0.0), true),
            (Some(DARK_SEEN_BEFORE), false),
            (Some(DARK_HIDDEN), false),
        ] {
            refresh_shown_in_room(&mut world, creature, darkness);
            assert_eq!(
                shown_in_its_room(&world, &rooms, creature),
                drawn,
                "darkness {darkness:?}"
            );
            assert!(
                shown_in_its_room(&world, &rooms, placeable),
                "a placeable in a room seen is drawn"
            );
        }
        set_shown_in_room(&mut world, placeable, false);
        assert!(!shown_in_its_room(&world, &rooms, placeable));
    }

    /// `CCCreature::GetShownInRoom` (0x006A0E70), which `ApplyShownInRoomFlag` asks: a stealthed creature outside the party is not
    /// drawn in a room in view; a stealthed party member is.
    #[test]
    fn a_stealthed_creature_outside_the_party_is_not_drawn() {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.get(hero).unwrap().area;
        let other = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let rooms = RoomVisibility::default();
        for c in [hero, other] {
            world.get_mut(c).unwrap().state.insert("stealth", 1);
            refresh_shown_in_room(&mut world, c, Some(0.0));
        }
        assert!(shown_in_its_room(&world, &rooms, hero));
        assert!(!shown_in_its_room(&world, &rooms, other));
    }

    /// `ApplyShownInRoomFlag` (0x0069A7A0) gives a creature's effects its `GetShownInRoom`: made from its room's darkness by the
    /// client update (`RefreshIsInParty` 0x006BD4D0, below 0.7), so they stop their births in a room seen before (0.7) or never
    /// seen (1.0) and go on in one in view or fading in. An effect with no creature for its holder emits.
    #[test]
    fn a_creatures_effects_stop_their_births_at_its_rooms_darkness_of_point_seven() {
        /// Fixture: a room fading in, halfway.
        const FADING_IN: f32 = 0.5;
        let (mut world, creature, placeable) = creature_and_placeable();
        for (darkness, emits) in [
            (Some(0.0), true),
            (Some(FADING_IN), true),
            (Some(DARK_SEEN_BEFORE), false),
            (Some(DARK_HIDDEN), false),
            (None, false),
        ] {
            refresh_shown_in_room(&mut world, creature, darkness);
            assert_eq!(holder_emits(&world, Some(creature)), emits, "darkness {darkness:?}");
        }
        set_shown_in_room(&mut world, placeable, true);
        assert!(holder_emits(&world, Some(placeable)));
        assert!(holder_emits(&world, None));
    }

    /// `CCObject::SetShownInRoom` (0x0069B640) applies a changed flag (`ApplyShownInRoomFlag` 0x0069A7A0, CALL at 0x0069B652).
    /// Turned off, the creature's models are not drawn and its effects stop emitting. Turned on again, both come back.
    #[test]
    fn ccobject_set_shown_in_room_0x0069b640_applies_a_change_to_models_and_effects() {
        let (mut world, creature, _) = creature_and_placeable();
        let rooms = RoomVisibility::default();
        for shown in [true, false, true] {
            set_shown_in_room(&mut world, creature, shown);
            assert_eq!(shown_in_its_room(&world, &rooms, creature), shown, "drawn, set {shown}");
            assert_eq!(holder_emits(&world, Some(creature)), shown, "emits, set {shown}");
        }
    }

    /// `CCObject::SetShownInRoom` (0x0069B640): a value equal to the stored one is neither written nor applied (JZ at
    /// 0x0069B64A). The flag, the drawing and the emitting stay as they were, and the caller is told of no change.
    #[test]
    fn ccobject_set_shown_in_room_0x0069b640_the_same_value_changes_nothing() {
        let (mut world, creature, _) = creature_and_placeable();
        let rooms = RoomVisibility::default();
        for shown in [false, true] {
            set_shown_in_room(&mut world, creature, shown);
            assert!(
                !set_shown_in_room(&mut world, creature, shown),
                "again {shown}: no change"
            );
            assert_eq!(world.get(creature).unwrap().shown_in_room, shown);
            assert_eq!(shown_in_its_room(&world, &rooms, creature), shown);
            assert_eq!(holder_emits(&world, Some(creature)), shown);
        }
    }

    /// `CCPlaceable::SetShownInRoom` (0x0074BDC0): the value given is stored in +0x23C (`MOV byte ptr [ECX + 0x23c], AL` at
    /// 0x0074BDC4), on or off, whatever the byte held before.
    #[test]
    fn ccplaceable_set_shown_in_room_0x0074bdc0_stores_the_value_given() {
        let (mut world, _, placeable) = creature_and_placeable();
        for shown in [true, false, false, true, true, false] {
            set_shown_in_room(&mut world, placeable, shown);
            assert_eq!(world.get(placeable).unwrap().shown_in_room, shown, "set {shown}");
        }
    }

    /// `CCPlaceable::SetShownInRoom` (0x0074BDC0): unlike `CCCreature::SetShownInRoom` (0x006A0EA0, the store to +0xD00 at
    /// 0x006A0EC0), a placeable turned on stores no throttle wake-up value, so the caller is told of no wake. A creature
    /// turned on is.
    #[test]
    fn ccplaceable_set_shown_in_room_0x0074bdc0_a_placeable_turned_on_wakes_nothing() {
        let (mut world, creature, placeable) = creature_and_placeable();
        assert!(!set_shown_in_room(&mut world, placeable, true));
        assert!(world.get(placeable).unwrap().shown_in_room);
        assert!(set_shown_in_room(&mut world, creature, true));
    }

    /// `CCPlaceable::SetShownInRoom` (0x0074BDC0) does not compare the old value: it writes and applies again, and the apply
    /// (0x0069A7A0) only sets or clears flags, so the same value twice leaves the byte as one setting does, and no wake is
    /// told either time.
    #[test]
    fn ccplaceable_set_shown_in_room_0x0074bdc0_the_same_value_again_ends_the_same() {
        let (mut world, _, placeable) = creature_and_placeable();
        for shown in [true, false] {
            assert!(!set_shown_in_room(&mut world, placeable, shown));
            assert!(!set_shown_in_room(&mut world, placeable, shown));
            assert_eq!(world.get(placeable).unwrap().shown_in_room, shown, "set {shown} twice");
        }
    }

    /// `CCPlaceable::SetShownInRoom` (0x0074BDC0) applies the flag (CALL 0x0069A7A0 at 0x0074BDCA): a cut's suspension and
    /// release (`SuspendForCutscene` 0x0067C980 with 1, `ResumeAfterCutscene` 0x0067CAD0) turn a placeable on through slot
    /// +0x134, and its effects emit; the placeable is not filed for a throttle's wake.
    #[test]
    fn ccplaceable_set_shown_in_room_0x0074bdc0_a_cut_shows_a_placeable_and_its_effects_emit() {
        let (mut world, _, placeable) = creature_and_placeable();
        let area = world.get(placeable).unwrap().area;
        world.shown_on.clear();
        crate::world::creature::room_visibility::suspend_for_cutscene(&mut world, area, true);
        assert!(world.get(placeable).unwrap().shown_in_room);
        assert!(holder_emits(&world, Some(placeable)));
        assert!(!world.shown_on.contains(&placeable));
        set_shown_in_room(&mut world, placeable, false);
        crate::world::creature::room_visibility::resume_after_cutscene(&mut world, area);
        assert!(world.get(placeable).unwrap().shown_in_room);
        assert!(holder_emits(&world, Some(placeable)));
        assert!(!world.shown_on.contains(&placeable));
    }
}
