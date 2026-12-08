use super::teardown::stage_end_place;
use super::*;
use crate::math::{Quat, Vec3};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// Fixture: a cut resource of `len` bytes headed `head` (the rest zero).
fn cut_bytes(head: &[u8], len: usize) -> Vec<u8> {
    let mut data = head.to_vec();
    data.resize(len, 0);
    data
}

/// Fixture: a header of `run_time` seconds at 10 frames a second, with an end script.
fn header(run_time: f32) -> CutHeader {
    CutHeader {
        fps: 10,
        run_time,
        end_script: "end".into(),
        ..Default::default()
    }
}

/// Fixture: a player at the origin with no skip markers, not yet started.
fn unstarted(name: &str, header: CutHeader, holder: Holder) -> CutscenePlayer {
    CutscenePlayer::new(name.into(), header, holder, (Vec3::ZERO, Quat::IDENTITY), Vec::new())
}

/// Fixture: a started script's cut of `run_time` seconds with these skip markers.
fn script_cut(run_time: f32, markers: Vec<f32>) -> CutscenePlayer {
    let mut p = CutscenePlayer::new(
        "cut".into(),
        header(run_time),
        Holder::Script,
        (Vec3::ZERO, Quat::IDENTITY),
        markers,
    );
    p.start();
    p
}

/// 0x007E29ED, 0x007E2A1C, 0x007E2A1E, 0x007E2A26: no resource, one of 0x1C bytes or fewer, or one not headed `GFF
/// V4.0` byte for byte makes no player; a cut that requires an area makes none with no area current (0x007E1A14),
/// one that does not makes one.
#[test]
fn a_cut_loads_only_as_a_gff4_file_with_its_area() {
    let good = cut_bytes(b"GFF V4.0", 0x1D);
    assert!(!loads(None, || false, true), "not found");
    assert!(
        !loads(Some(cut_bytes(b"GFF V4.0", 0x1C).as_slice()), || false, true),
        "header only"
    );
    for head in [b"GFF V4.1", b"gff V4.0", b"GFF v4.0", b"ERF V4.0", b"GFFV4.0 "] {
        assert!(
            !loads(Some(cut_bytes(head, 0x40).as_slice()), || false, true),
            "{head:?}"
        );
    }
    assert!(loads(Some(good.as_slice()), || true, true));
    assert!(
        !loads(Some(good.as_slice()), || true, false),
        "requires an area, none current"
    );
    assert!(loads(Some(good.as_slice()), || false, false), "requires none");
}

/// `Skip` 0x007CD0F0: the played-through byte (+0x119) is set where the time shown has reached the run time, equal
/// included, and not where it is short of it; nothing but `Start` clears it.
#[test]
fn a_skip_marks_played_through_only_at_or_past_the_run_time() {
    let mut world = World::default();
    let mut early = script_cut(10.0, Vec::new());
    early.update(0.0, &mut world);
    early.skip();
    assert!(early.is_over() && !early.played_through(), "skipped early");
    let mut ended = script_cut(0.5, Vec::new());
    for _ in 0..3 {
        ended.update(0.5, &mut world);
    }
    assert!(
        ended.is_over() && ended.played_through(),
        "skipped by its own end, at the run time"
    );
    ended.start();
    assert!(!ended.played_through(), "Start clears it");
}

/// `Update` 0x007E3D30: a script's cut is over in the update that reaches its last frame; a line's holds and plays
/// on.
#[test]
fn a_scripts_cut_ends_at_its_last_frame_and_a_lines_holds() {
    let mut world = World::default();
    let mut script = script_cut(0.5, Vec::new());
    let mut line = unstarted(
        "line",
        header(0.5),
        Holder::Line {
            stage_at_speaker: false,
        },
    );
    line.start();
    for _ in 0..2 {
        script.update(0.5, &mut world);
        line.update(0.5, &mut world);
    }
    assert!(matches!(
        script.update(0.5, &mut world),
        PlayerUpdate::Step { over: true, .. }
    ));
    assert_eq!(script.update(0.5, &mut world), PlayerUpdate::Over);
    assert!(matches!(
        line.update(0.5, &mut world),
        PlayerUpdate::Step { over: false, .. }
    ));
    line.update(0.5, &mut world);
    assert!(line.time() > 0.5 && !line.is_over(), "held, running on");
}

/// `Update` 0x007E3D30, state 2 (0x007E421A-0x007E427E): a cut with a movie of its own hands it to the movie mode
/// once, filed and not switched, with no step; every update after answers false. A cut not started waits.
#[test]
fn a_cut_with_its_own_movie_hands_it_over_once() {
    let mut world = World::default();
    let before = world.game_mode_controller().mode();
    let mut p = unstarted(
        "cut",
        CutHeader {
            animatic: "intro".into(),
            ..header(10.0)
        },
        Holder::Script,
    );
    assert_eq!(p.update(0.1, &mut world), PlayerUpdate::Waiting);
    p.start();
    assert_eq!(p.update(0.1, &mut world), PlayerUpdate::Movie);
    assert_eq!(world.interface().movies, vec!["intro.bik".to_owned()]);
    assert!(world.game_mode_controller().request_waiting());
    assert_eq!(world.game_mode_controller().mode(), before, "filed, not switched");
    assert_eq!(p.update(0.1, &mut world), PlayerUpdate::Over);
    assert_eq!(world.interface().movies.len(), 1, "asked for once");
    assert!(!p.clock().has_ended(), "the movie is not the clock's end");
}

/// `Actor::Bind` 0x007E36B0 (0x007E37EF..0x007E3837): every object of a script's cut is put back; in a line's cut
/// only the party leader, under stage-at-current-location.
#[test]
fn a_scripts_cut_puts_every_object_back_and_a_line_only_its_staged_leader() {
    let at = |stage_at_speaker| unstarted("c", header(1.0), Holder::Line { stage_at_speaker });
    assert!(script_cut(1.0, Vec::new()).puts_back(1, 2));
    assert!(at(true).puts_back(2, 2));
    assert!(!at(true).puts_back(1, 2), "not the leader");
    assert!(!at(false).puts_back(2, 2), "the leader, not staged at the speaker");
}

/// A world with an area and one object of `kind` at `at` facing `facing`.
fn one(kind: ObjectType, at: Vec3, facing: f32) -> (World, u32) {
    let mut w = World::default();
    let module = w.module();
    let area = w.add(ObjectType::Area, "area", "area", module, Vec3::ZERO);
    let o = w.add(kind, "o", "o", area, at);
    w.place_mut(o).unwrap().set_facing(facing);
    (w, o)
}

fn record(w: &World, o: u32, put_back: bool) -> BindRecord {
    let object = w.place(o).unwrap();
    BindRecord {
        object: o,
        position: object.position,
        facing: object.facing(),
        final_position: Vec3::new(10.0, 0.0, 0.0),
        final_orientation: Quat::IDENTITY,
        put_back,
    }
}

/// 0x007E1359: an object neither a creature nor a placeable, or gone, is passed by.
#[test]
fn the_end_passes_by_an_object_neither_creature_nor_placeable() {
    let p = script_cut(1.0, Vec::new());
    for kind in [ObjectType::Item, ObjectType::Waypoint, ObjectType::Trigger] {
        let (w, o) = one(kind, Vec3::ZERO, 0.0);
        assert_eq!(p.end_place(&w, &record(&w, o, true)), None, "{kind:?}");
    }
    let (w, o) = one(ObjectType::Creature, Vec3::ZERO, 0.0);
    let gone = BindRecord {
        object: o + 1000,
        ..record(&w, o, false)
    };
    assert_eq!(p.end_place(&w, &gone), None);
}

/// 0x007E138B, 0x007E1513: a placeable goes back whatever its record; a creature goes back where the record puts it
/// back, moved or not; one not put back goes to its stage end place unmoved, and stays where it stands moved
/// (0x007E13D5, 0x007E13FC: the place, then the facing, exactly).
#[test]
fn the_end_place_of_each_kind_of_bound_object() {
    let p = script_cut(1.0, Vec::new());
    let at = Vec3::new(1.0, 2.0, 3.0);
    let (mut w, placeable) = one(ObjectType::Placeable, at, 90.0);
    let kept = record(&w, placeable, false);
    w.place_mut(placeable).unwrap().position = Vec3::ZERO;
    assert_eq!(p.end_place(&w, &kept), Some(EndPlace::Bound));
    let (mut w, c) = one(ObjectType::Creature, at, 45.0);
    let put_back = record(&w, c, true);
    let kept = record(&w, c, false);
    assert_eq!(
        p.end_place(&w, &kept),
        Some(EndPlace::Stage {
            position: Vec3::new(10.0, 0.0, 0.0),
            facing: 0.0
        })
    );
    w.place_mut(c).unwrap().position = Vec3::new(1.0, 2.0, 4.0);
    assert_eq!(p.end_place(&w, &put_back), Some(EndPlace::Bound));
    assert_eq!(p.end_place(&w, &kept), Some(EndPlace::Current), "moved");
    w.place_mut(c).unwrap().position = at;
    w.place_mut(c).unwrap().set_facing(55.0);
    assert_eq!(p.end_place(&w, &kept), Some(EndPlace::Current), "turned");
}

/// `~CutscenePlayer` 0x007E10A0 (CutscenePlayer.cpp:475-518) sets each place through `SetPosition(p, true)`
/// 0x00695540 alone: a creature sent to its stage end place, far from the controller the cut never moved, is
/// snapped to the ground (`CCCreature::OnPositionChanged` 0x006B5EF0); a creature put back stands where it was
/// bound, and a placeable (`CCPlaceable::OnPositionChanged` 0x0074BB70, its room only) goes back exactly, whatever
/// the ground under it.
#[test]
fn place_at_end_0x007e10a0_snaps_only_a_creature_sent_to_its_stage_end_place() {
    const GROUND: crate::test_support::Collision = crate::ai::pathfinding::contract_support::flat_ground(2.0);
    let p = script_cut(1.0, Vec::new());
    let above = Vec3::new(1.0, 2.0, 5.0);
    let (mut w, c) = one(ObjectType::Creature, above, 45.0);
    w.activity_mut(c).unwrap().active = true;
    let sent = record(&w, c, false);
    assert!(matches!(
        p.place_at_end(&mut w, &GROUND, &sent),
        Some(EndPlace::Stage { .. })
    ));
    assert_eq!(
        w.place(c).unwrap().position,
        Vec3::new(10.0, 0.0, 2.0),
        "snapped at its stage end place"
    );
    assert!(w.place(c).unwrap().facing().abs() < 1e-4);

    let (mut w, c) = one(ObjectType::Creature, above, 45.0);
    w.activity_mut(c).unwrap().active = true;
    let put_back = record(&w, c, true);
    assert_eq!(p.place_at_end(&mut w, &GROUND, &put_back), Some(EndPlace::Bound));
    assert_eq!(
        w.place(c).unwrap().position,
        above,
        "put back where it was bound, unsnapped"
    );
    assert!((w.place(c).unwrap().facing() - put_back.facing).abs() < 1e-4);

    let (mut w, placeable) = one(ObjectType::Placeable, above, 90.0);
    let kept = record(&w, placeable, false);
    w.place_mut(placeable).unwrap().position = Vec3::ZERO;
    w.place_mut(placeable).unwrap().set_facing(0.0);
    assert_eq!(p.place_at_end(&mut w, &GROUND, &kept), Some(EndPlace::Bound));
    assert_eq!(w.place(placeable).unwrap().position, above, "a placeable back exactly");
    assert!((w.place(placeable).unwrap().facing() - kept.facing).abs() < 1e-4);
}

/// 0x007E142D..0x007E14A5: the stage end place is the stage's place plus the final place turned by the stage; the
/// facing is the bearing of the forward axis turned by stage x final orientation with its z dropped, so a pitch
/// adds nothing.
#[test]
fn the_stage_end_place_is_on_the_stage_and_its_facing_flat() {
    let quarter_z = Quat::from_xyzw(
        0.0,
        0.0,
        std::f32::consts::FRAC_1_SQRT_2,
        std::f32::consts::FRAC_1_SQRT_2,
    );
    let pitch = 30f32.to_radians() / 2.0;
    let pitched = Quat::from_xyzw(pitch.sin(), 0.0, 0.0, pitch.cos());
    let (at, facing) = stage_end_place(
        (Vec3::new(100.0, 0.0, 5.0), quarter_z),
        Vec3::new(10.0, 0.0, 2.0),
        pitched,
    );
    let want = Vec3::new(100.0, 10.0, 7.0);
    assert!((at.x - want.x).abs() < 1e-4 && (at.y - want.y).abs() < 1e-4 && (at.z - want.z).abs() < 1e-4);
    assert!((facing - 90.0).abs() < 1e-3, "{facing}");
    let (at, facing) = stage_end_place(
        (Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY),
        Vec3::new(10.0, 0.0, 0.0),
        quarter_z,
    );
    assert_eq!(at, Vec3::new(11.0, 2.0, 3.0));
    assert!((facing - 90.0).abs() < 1e-3, "{facing}");
}

/// `Update` 0x007E3D30 (`operator+` at 0x007E424D): the cut's own movie always takes ".bik", even where its name
/// holds a '.', unlike a movie action's (`action_play_movie`).
#[test]
fn the_cuts_own_movie_always_takes_bik() {
    let mut world = World::default();
    let mut p = unstarted(
        "cut",
        CutHeader {
            animatic: "intro.bik".into(),
            ..header(10.0)
        },
        Holder::Script,
    );
    p.start();
    p.update(0.1, &mut world);
    assert_eq!(world.interface().movies, vec!["intro.bik.bik".to_owned()]);
    assert_eq!(
        crate::conversation::cutscene::actions::action_play_movie("intro.bik"),
        "intro.bik"
    );
}
