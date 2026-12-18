//! The requirements of the jumps, to a location and to an object.

use super::*;

// The jumps.

/// When a jump to a location runs, it shall immediately put its owner on the safe spot, facing the location's vector as
/// it is, and end with success at the next step. [JumpToLocationStart 0x00742770, JumpToLocation 0x007A4100:
/// 0x007A42F1..0x007A4306, 0x007A4352; with no grid the location is the spot]
#[test]
fn a_jump_to_a_location_places_its_owner_in_the_step_that_starts_it() {
    // On the stage, from the script commands.
    const THERE: Vec3 = Vec3::new(4.0, 3.0, 0.0);

    let there = Vec3::new(3.0, 0.0, 0.0);
    let spot = Vec3::new(3.5, 0.5, 0.0);
    // (case, the location's orientation, the safe spot found over open ground (None: no grid), where it lands)
    #[rustfmt::skip]
    let cases = [
        ("no grid: on the location", Vec3::X, None, there),
        ("on the safe spot found", Vec3::X, Some(spot), spot),
        ("an orientation not unit kept raw", Vec3::new(0.0, 2.0, 0.0), None, there),
    ];
    for (case, orientation, landing, lands) in cases {
        let (mut w, c) = jumping_to_location(there, orientation, None);
        let mut host = on_a_path(landing);
        match landing {
            Some(_) => step_on(&mut w, &mut host, c, 0.0, &mut open_ground()),
            None => step(&mut w, &mut host, c, 0.0),
        }
        let o = w.place(c).unwrap();
        assert_eq!((o.position, o.orientation), (lands, orientation), "{case}");
        assert!(searching(&w, c).is_none(), "{case}: a jump does not walk");
        assert_eq!(
            crate::game::commands::current_command_type(&w, c),
            JUMP_TO_LOCATION,
            "{case}: current in that step"
        );
        assert!(completes(&mut w, c).is_empty(), "{case}: the start ends nothing");
        assert_eq!(ended(&mut w, c), [(JUMP_TO_LOCATION, SUCCESSFUL)], "{case}");
    }
    let (mut s, c) = alone();
    let place = Location {
        area: s.area,
        position: THERE,
        ..Location::empty()
    };
    let place = crate::game::commands::script_commands::location_value(place);
    let jump = s.cmd(c, COMMAND_JUMP_TO_LOCATION, &[place]).remove(0);
    s.give(c, &jump);
    s.frame(FRAME_MS);
    assert_eq!(s.w.place(c).unwrap().position, THERE);
    assert_eq!(s.current(c), JUMP_TO_LOCATION);
    s.frame(FRAME_MS);
    assert_eq!(s.completes(c), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
}

/// When a jump to a location plays its pause, it shall begin its owner's root motion anew from where the owner stood as
/// the pause was played, before the jump moved it: a clip held before it (a walk's stop, a turn) is let go where the
/// pause's clip has no gob track, and the pause's clip is held where it has one, so nothing carries the owner back
/// toward where it jumped from. [JumpToLocation 0x007A41F5 `Play(1, 1.0, -2.0, 1)` before SetPosition 0x007A4319;
/// CCObject::Play 0x0069B3D0 -> PlayOnAnimBase 0x006958F0 with its root motion byte set -> PlayCurrentAnimation
/// 0x00A5F9C0 -> RootMotion::Start 0x00A65BD0 (the clip kept only with a gob track, AnimClip::HasGobAnim 0x00A38F20),
/// then RootMotion::Init 0x00A65C80; #604]
#[test]
fn a_jump_to_a_location_begins_its_owners_root_motion_anew() {
    struct Sway;
    impl crate::ai::movement::root_motion::GobClip for Sway {
        fn length(&self) -> f32 {
            1.0
        }
        fn translation_at(&self, seconds: f32) -> Option<Vec3> {
            Some(Vec3::new(seconds, 0.0, 0.0))
        }
        fn rotation_at(&self, _: f32) -> Option<crate::math::Quat> {
            Some(crate::math::Quat::IDENTITY)
        }
    }
    /// A host whose pause clip holds a gob track where `.0` says.
    struct PauseClip(bool);
    impl crate::world::game::Data for PauseClip {
        fn row_root_clip(&self, _: &World, _: u32, row: i32) -> Option<crate::ai::movement::root_motion::Clip> {
            (self.0 && row == crate::game::performing::PAUSE_ROW)
                .then(|| crate::ai::movement::root_motion::Clip(std::sync::Arc::new(Sway)))
        }
    }
    let there = Vec3::new(30.0, 20.0, 5.0);
    let pause = crate::game::performing::PAUSE_ROW;
    for (case, pause_holds_a_track) in [("a pause with no gob track", false), ("a pause holding one", true)] {
        let (mut w, c) = jumping_to_location(there, Vec3::X, None);
        let before = w.place(c).unwrap().position;
        w.creature_data_mut(c).root_motion = crate::ai::movement::root_motion::holding_a_clip();
        let mut host = Bare::default();
        step_with_tables(&mut w, &mut host, c, 0.0, Some(&PauseClip(pause_holds_a_track)));
        assert_eq!(w.place(c).unwrap().position, there, "{case}: jumped");
        let record = &w.creature(c).unwrap().root_motion;
        assert_eq!(
            record.is_root_motion_clip_held(),
            pause_holds_a_track,
            "{case}: the clip held"
        );
        assert_eq!(
            record.clip_row(),
            pause_holds_a_track.then_some(pause),
            "{case}: named by its row"
        );
        assert_eq!(
            record.origin(),
            before,
            "{case}: from where it stood as the pause was played"
        );
    }
}

/// When a jump to a location in another area runs, it shall immediately put its owner in that area at the location, the
/// orientation its vector raw, the pause played before the move. [JumpToLocation 0x007A42F3, 0x007A4325..0x007A4337
/// (slot 0xF8), 0x007A4352]
#[test]
fn a_jump_to_a_location_in_another_area_moves_its_owner_there() {
    let at = Vec3::new(3.0, -2.0, 0.0);
    for (case, way) in [("unit", Vec3::X), ("not unit, kept raw", Vec3::new(0.0, 2.0, 0.0))] {
        let (mut w, _, c) = live();
        let elsewhere = w.add(ObjectType::Area, "elsewhere", "elsewhere", w.module(), Vec3::ZERO);
        queue(&mut w, c, jump_to(elsewhere, at, way));
        step(&mut w, &mut Bare::default(), c, 0.0);
        let o = w.place(c).unwrap();
        assert_eq!((o.area, o.position, o.orientation), (elsewhere, at, way), "{case}");
        assert_eq!(
            crate::animation::play::pause_plays_told(&w),
            [c],
            "{case}: the pause played before the move"
        );
    }
}

/// If a jump to a location is refused (its owner dead, its location in no area, no safe spot), then its owner shall
/// stay where it stood, a dead one with no pause played. [JumpToLocation 0x007A41A0..0x007A41AD, 0x007A42A4,
/// 0x007A4375]
#[test]
fn a_refused_jump_to_a_location_leaves_its_owner_where_it_stood() {
    // (case, dead, the location's area (None: its own), over open ground, the pause played)
    #[rustfmt::skip]
    let cases: [(&str, bool, Option<u32>, bool, bool); 3] = [
        ("dead", true, None, false, false),
        ("a location in no area: fails unplayed", false, Some(OBJECT_INVALID), false, false),
        ("no safe spot: fails, the path cleared", false, None, true, true),
    ];
    for (case, dead, area, ground, paused) in cases {
        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, area);
        if dead {
            set_health(&mut w, c, 0.0);
        }
        let mut host = on_a_path(None);
        if ground {
            step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
            assert!(host.controller.path.is_empty(), "{case}: the path is cleared");
        } else {
            step(&mut w, &mut host, c, 0.0);
        }
        if !dead {
            assert_eq!(ended(&mut w, c), [(JUMP_TO_LOCATION, FAILED)], "{case}");
        }
        assert_eq!(w.place(c).unwrap().position, Vec3::ZERO, "{case}");
        assert_eq!(
            crate::animation::play::pause_plays_told(&w),
            if paused { vec![c] } else { Vec::new() },
            "{case}: the pause"
        );
    }
}

/// RunCurrentCommand (0x0073CB60) dispatches the step even for a dead owner.
/// JumpToLocation (0x007A4100) then returns -1 and StepCommands (0x0073D320) ends it.
#[test]
fn a_dead_owners_jump_to_a_location_ends_in_failure() {
    let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
    set_health(&mut w, c, 0.0);
    step(&mut w, &mut on_a_path(None), c, 0.0);
    assert_eq!(ended(&mut w, c), [(JUMP_TO_LOCATION, FAILED)]);
}

/// While the hero is in no area, its jump to a location shall stay under way, nothing played or moved. [JumpToLocation
/// 0x007A41B3..0x007A41D2]
#[test]
fn a_heros_jump_to_a_location_stays_under_way_while_it_is_in_no_area() {
    let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
    w.creature_data_mut(c).profile.char_type = 1;
    w.put_in_area(c, GONE);
    step(&mut w, &mut Bare::default(), c, 0.0);
    assert!(ended(&mut w, c).is_empty(), "not ended");
    let place = w.place(c).unwrap();
    assert_eq!(
        w.orders(c).unwrap().current.as_ref().map(|q| q.kind),
        Some(JUMP_TO_LOCATION)
    );
    assert_eq!(place.position, Vec3::ZERO);
    assert!(
        crate::animation::play::pause_plays_told(&w).is_empty(),
        "no pause played"
    );
}

/// When a jump to a location passes its refusals, it shall in this order: play the pause, then ask the safe spot,
/// whether it lands or finds no spot. [JumpToLocation 0x007A41D5..0x007A41F5, then GetSafeLocation 0x007A426F]
#[test]
fn a_jump_to_a_location_plays_the_pause_before_it_asks_the_safe_spot() {
    // (case, over open ground with no spot, the result)
    let cases = [("lands", false, SUCCESSFUL), ("no safe spot", true, FAILED)];
    for (case, ground, result) in cases {
        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
        let mut host = Bare::default();
        if ground {
            step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
            assert!(host.jump_asked.take().is_some(), "{case}: the spot asked");
        } else {
            step(&mut w, &mut host, c, 0.0);
        }
        assert_eq!(ended(&mut w, c), [(JUMP_TO_LOCATION, result)], "{case}");
        assert_eq!(
            crate::animation::play::pause_plays_told(&w),
            [c],
            "{case}: played though no spot is found"
        );
    }
}

/// When a jump passes its refusals, it shall immediately let go of its owner's sync pair (its own rate and its
/// partner's), landing or not. [JumpToLocation 0x007A41F3 (CCCreature::Play 0x006AA83B), 0x007A42C0..0x007A42C7;
/// JumpToObject 0x007A3F5B..0x007A3F62]
#[test]
fn a_jump_lets_go_of_its_owners_sync_pair() {
    // (case, the result) for a jump to a location over open ground, the spot found or not.
    let cases = [
        ("no safe spot", None, FAILED),
        ("a landing", Some(Vec3::new(3.5, 0.5, 0.0)), SUCCESSFUL),
    ];
    for (case, landing, result) in cases {
        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
        let partner = paired(&mut w, c);
        let mut host = on_a_path(landing);
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert_eq!(ended(&mut w, c), [(JUMP_TO_LOCATION, result)], "{case}");
        assert!(host.controller.path.is_empty(), "{case}: the path is cleared");
        assert!(!w.sync_rate_runs(c), "{case}: its own rate");
        assert!(!w.sync_rate_runs(partner), "{case}: its partner's rate");
    }
    let (mut w, c, _) = jumping(ObjectType::Waypoint, Vec3::new(3.0, -2.0, 0.0));
    let partner = paired(&mut w, c);
    step(&mut w, &mut Bare::default(), c, 0.0);
    assert_eq!(ended(&mut w, c), [(JUMP_TO_OBJECT, SUCCESSFUL)]);
    assert!(
        !w.sync_rate_runs(c) && !w.sync_rate_runs(partner),
        "a jump to an object"
    );
}

/// When a jump to a location asks its safe spot, it shall ask within 20 m of the location, reachable as its flag 0
/// says, the other creatures' discs tested. [JumpToLocation 0x007A426F..0x007A429C, 0x007A4178, 0x007A427B]
#[test]
fn a_jump_to_a_location_asks_its_safe_spot_within_20_m_as_its_flag_0_says() {
    let there = Vec3::new(3.0, 0.0, 0.0);
    for (case, reachable) in [("reachable", true), ("not reachable", false)] {
        let (mut w, c) = jumping_to_location(there, Vec3::X, None);
        w.orders_mut(c).unwrap().commands[0].flags = vec![reachable];
        let area = w.place(c).unwrap().area;
        let other = creature(&mut w, area, 0, Vec3::new(-3.0, -3.0, 0.0));
        set_health(&mut w, other, 10.0);
        w.activity_mut(other).unwrap().active = true;
        w.model_state_mut(other).unwrap().shown_in_room = true;
        let mut host = Bare::default();
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        let (at, reach, asked_reachable, discs) = host.jump_asked.take().expect("the safe spot asked");
        assert_eq!((at, reach, asked_reachable), (there, JUMP_REACH, reachable), "{case}");
        assert!(discs.contains(&other), "{case}: the other creatures' discs");
    }
}

/// When a party member that is not the controlled creature jumps onto the controlled creature's spot (under 0.1 m in x
/// and y), the jump shall immediately put it at its formation place instead. [JumpToLocation 0x007A420F..0x007A426A]
#[test]
fn a_party_members_jump_onto_the_controlled_creatures_spot_lands_at_its_formation_place() {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
    let on_it = Vec3::new(5.0, 5.0, 0.0);
    let h = w.place_mut(hero).unwrap();
    (h.area, h.position) = (area, on_it);
    let f = creature(&mut w, area, 0, Vec3::ZERO);
    set_health(&mut w, f, 10.0);
    crate::game::party::membership::set_follower_state(&mut w, f, crate::game::party::membership::ACTIVE);
    w.creature_data_mut(hero).perception.insert(f);
    w.creature_data_mut(f).timers.party_byte = true;
    assert_eq!(crate::game::party::selection::controlled(w.party_state()), hero);
    queue(&mut w, f, jump_to(area, on_it, Vec3::Y));
    let slot = crate::game::party::follow::place_in_party_formation(
        &mut crate::scripting::delivery::functions(&mut w).game,
        f,
        hero,
    )
    .expect("a slot");
    assert_ne!(slot, on_it);
    step(&mut w, &mut Bare::default(), f, 0.0);
    assert_eq!(ended(&mut w, f), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
    assert_eq!(w.place(f).unwrap().position, slot);
}

/// The sync table with one row, ability 1's: its effects are sync.
const SYNC_ROWS: Tables = Tables {
    floats: &[(crate::game::sync::TABLE_SYNC_ABILITIES, "Percentage", 1, 0.5)],
    ..Tables::NONE
};

/// When a jump to a location lands, it shall immediately end its owner's sync effects, an effect that is not sync
/// kept. [JumpToLocation 0x007A42AA..0x007A42AD (EffectsHolder::RemoveSyncEffects)]
#[test]
fn a_jump_to_a_location_that_lands_ends_its_owners_sync_effects() {
    let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
    let held = |id, ability| EffectData {
        id,
        kind: crate::game::sync::TYPE_GRABBED,
        duration_type: crate::game::effects::DURATION_TEMPORARY,
        ability,
        animation: 148,
        priority: 981,
        ..EffectData::default()
    };
    *w.effects_mut(c).unwrap() = vec![held(1, 1), held(2, 2)].into();
    step_with_tables(&mut w, &mut Bare::default(), c, 0.0, Some(&SYNC_ROWS));
    assert_eq!(ended(&mut w, c), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
    let kept: Vec<i32> = w
        .effects(c)
        .unwrap()
        .iter()
        .filter(|e| !e.invalid)
        .map(|e| e.id)
        .collect();
    assert_eq!(kept, [2]);
}

/// When a jump to a location lands in its owner's own area, it shall immediately set the areas of effect its owner owns
/// at the place it landed. [JumpToLocation 0x007A4303..0x007A434D (CCCreature::ReattachAreasOfEffect)]
#[test]
fn a_jump_to_a_location_that_lands_carries_its_owners_areas_of_effect() {
    let there = Vec3::new(3.0, 0.0, 0.0);
    let (mut w, c) = jumping_to_location(there, Vec3::X, None);
    w.activity_mut(c).unwrap().active = true;
    let area = w.place(c).unwrap().area;
    let ally = creature(&mut w, area, 0, there + Vec3::X);
    set_health(&mut w, ally, 10.0);
    let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
    w.insert_part(
        aoe,
        crate::game::combat::aoe::AoeData {
            shape: b'S',
            radius: 3.0,
            heartbeat_pending: false,
            owner: c,
            ..crate::game::combat::aoe::AoeData::default()
        },
    );
    step(&mut w, &mut Bare::default(), c, 0.0);
    let crossings: Vec<_> = w
        .pending_events()
        .into_iter()
        .filter(|(to, queued)| *to == aoe && queued.event.target == ally)
        .map(|(_, queued)| queued.event.kind)
        .collect();
    assert_eq!(crossings, [crate::scripting::event_types::region::ENTER]);
    assert_eq!(ended(&mut w, c), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
    assert_eq!(w.place(c).unwrap().position, there);
    assert_eq!(w.place(aoe).unwrap().position, there);
}

/// When a jump to an object in its owner's area runs, it shall immediately put its owner at object 0, facing as it
/// faces, and end with success at the next step. [JumpToObjectStart 0x007426D0, JumpToObject 0x007A3C80:
/// 0x007A3F45..0x007A3FAB; with no grid the object's place is the spot]
#[test]
fn a_jump_to_an_object_places_its_owner_at_object_0_facing_as_it_faces() {
    let (first, second) = (Vec3::new(3.0, -2.0, 0.0), Vec3::new(-5.0, 2.0, 0.0));
    let turned = Vec3::new(0.0, -1.0, 0.0);
    let (mut w, area, c) = live();
    let objects: Vec<u32> = [first, second]
        .iter()
        .map(|&p| w.add(ObjectType::Waypoint, "wp", "wp", area, p))
        .collect();
    w.place_mut(objects[0]).unwrap().orientation = turned;
    queue(&mut w, c, jump_to_object(objects));
    step(&mut w, &mut Bare::default(), c, 0.0);
    let o = w.place(c).unwrap();
    assert_eq!(
        (o.position, o.orientation),
        (first, turned),
        "object 0, its orientation"
    );
    assert!(searching(&w, c).is_none(), "a jump does not walk");
    assert!(completes(&mut w, c).is_empty(), "the start ends nothing");
    assert_eq!(ended(&mut w, c), [(JUMP_TO_OBJECT, SUCCESSFUL)]);
}

/// If a jump to an object is refused (to itself, a target in no area, no safe spot), then it shall fail with its result
/// and leave its owner where it stood, the path cleared where a spot was asked. [JumpToObject 0x007A3D0C..0x007A3D20
/// (-3), 0x007A3EE4..0x007A3EF2, 0x007A3F00..0x007A3F43]
#[test]
fn a_refused_jump_to_an_object_fails_and_leaves_its_owner_where_it_stood() {
    // (case, the refusal, the result)
    let cases: [(&str, &str, i32); 3] = [
        ("a jump to itself, no random draw", "itself", INVALID_DATA),
        ("a target in no area", "no area", FAILED),
        ("no safe spot, the path cleared", "no spot", FAILED),
    ];
    for (case, refusal, result) in cases {
        let (mut w, c, t) = jumping(ObjectType::Waypoint, Vec3::new(3.0, 0.0, 0.0));
        let mut host = on_a_path(None);
        let stream = *w.random();
        match refusal {
            "itself" => w.orders_mut(c).unwrap().commands[0].objects = vec![c],
            "no area" => {
                let module = w.module();
                w.put_in_area(t, module);
            }
            _ => {}
        }
        if refusal == "no spot" {
            step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
            assert!(host.controller.path.is_empty(), "{case}");
        } else {
            step(&mut w, &mut host, c, 0.0);
        }
        assert_eq!(ended(&mut w, c), [(JUMP_TO_OBJECT, result)], "{case}");
        assert_eq!(w.place(c).unwrap().position, Vec3::ZERO, "{case}");
        if refusal == "itself" {
            assert_eq!(*w.random(), stream, "{case}");
        }
    }
}

/// When a creature not controlled jumps to an object in another area, the jump shall immediately put it there at the
/// spot, its facing unchanged, and end with -2. [JumpToObject 0x007A3F75, 0x007A40B7..0x007A40C9,
/// CCCreature::RemoveFromArea 0x006B6E60 (ClearAllCommands at 0x006B6EB6)]
#[test]
fn a_jump_to_an_object_in_another_area_moves_its_owner_there_and_ends_cleared() {
    let at = Vec3::new(3.0, -2.0, 0.0);
    let (mut w, c, t) = jumping(ObjectType::Waypoint, at);
    let elsewhere = w.add(ObjectType::Area, "elsewhere", "elsewhere", w.module(), Vec3::ZERO);
    w.put_in_area(t, elsewhere);
    w.place_mut(t).unwrap().orientation = Vec3::new(0.0, -1.0, 0.0);
    let before = w.place(c).unwrap().orientation;
    step(&mut w, &mut Bare::default(), c, 0.0);
    assert_eq!(ended(&mut w, c), [(JUMP_TO_OBJECT, CLEARED)]);
    let o = w.place(c).unwrap();
    assert_eq!((o.area, o.position), (elsewhere, at));
    assert_eq!(o.orientation, before, "no orientation is set");
}

/// JumpToLocation 0x007A4100 and JumpToObject 0x007A3C80 call SetPosition and clear only the path.
#[test]
fn a_same_area_jump_tells_the_teleport_and_leaves_the_controller_moving() {
    use crate::ai::movement::Motion;
    use crate::world::state::movement_controller::Placed;
    let (mut w, c) = jumping_to_location(Vec3::X, Vec3::Y, None);
    let mut host = on_a_path(None);
    host.controller.motion = Motion::Moving;
    w.take_told::<Placed>();
    step(&mut w, &mut host, c, 0.0);
    assert_eq!(w.told::<Placed>(), [Placed { object: c }]);
    assert!(host.controller.path.is_empty());
    assert_eq!(host.controller.motion, Motion::Moving);
}

#[test]
fn audit_ai_cross_area_jump_searches_destination() {
    // JumpToLocation 0x007A4100 asks the area from object 0 for GetSafeLocation 0x0073E370.
    let (mut w, _, c) = live();
    let dest = w.add(ObjectType::Area, "elsewhere", "", w.module(), Vec3::ZERO);
    let at = Vec3::new(3.0, 2.0, 0.0);
    let safe = at + Vec3::X;
    let marker = creature(&mut w, dest, 0, at);
    queue(&mut w, c, jump_to(dest, at, Vec3::X));
    let mut host = on_a_path(Some(safe));
    crate::test_support::on_walk_grid(&mut w, marker, &mut open_ground(), |w| {
        step(w, &mut host, c, 0.0);
    });
    assert_eq!(w.place(c).unwrap().position, safe);
}

#[test]
fn audit_ai_dead_jumper_fails_in_its_step() {
    // JumpToLocation 0x007A4100 fails a dead owner with -1. StepCommands 0x0073D320 clears on that result.
    let (mut w, c) = jumping_to_location(Vec3::X, Vec3::X, None);
    set_health(&mut w, c, 0.0);
    step(&mut w, &mut Bare::default(), c, 0.0);
    assert_eq!(ends_by_next(&mut w, c), [(JUMP_TO_LOCATION, FAILED)]);
}
