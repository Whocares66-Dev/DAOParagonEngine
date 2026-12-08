use super::*;
use crate::gui::explore_targeting::{
    ScriptTarget, TARGET_FRIENDLY, TARGET_HOSTILE, TARGET_PLACEABLE, end_targeting, test_support::with_placeable,
};
use crate::{scripting::value::OBJECT_INVALID, world::state::object::ObjectType};

/// 0x0070F600: the names are the exe's strings (`target_circle`, `target_cone_invalid`, ...). Over walkable ground
/// an ability with the ground bit has its shape's own cursor, `_pressed` with the select button held; over ground
/// that is not walkable, or over nothing, the shape's `_invalid`.
#[test]
fn the_aims_cursor_is_its_shapes_by_the_record_under_it() {
    let w = World::default();
    let ground = crate::game::combat::ability::TARGET_GROUND;
    let over = |walkable| Pointed::Ground { walkable };
    let name = |shape, target_type, pointed, pressed| aim_cursor_name(&w, shape, target_type, pointed, None, pressed);
    assert_eq!(name(AimShape::Circle, ground, over(true), false), "target_circle");
    assert_eq!(
        name(AimShape::Circle, ground, over(true), true),
        "target_circle_pressed"
    );
    assert_eq!(name(AimShape::Cone, ground, over(true), false), "target_cone");
    assert_eq!(
        name(AimShape::Circle, ground, over(false), false),
        "target_circle_invalid"
    );
    assert_eq!(
        name(AimShape::Circle, 0, over(true), false),
        "target_circle_invalid",
        "no ground bit"
    );
    assert_eq!(
        name(AimShape::Cone, ground, Pointed::Nothing, false),
        "target_cone_invalid"
    );
    assert_eq!(
        name(AimShape::Creature, ground, Pointed::Nothing, true),
        "target_creature_invalid_pressed"
    );
}

/// 0x0070F814-0x0070FA9E: with a good record a creature's shape is "target_creature", a circle's "target_circle", a
/// cone's "target_creature" over a cursor object and "target_cone" over the ground; "_pressed" with input 0x4A
/// down.
#[test]
fn update_cursor_shape_0x0070f600_a_good_record_shows_the_shapes_own() {
    let (w, p) = with_placeable();
    let on = Pointed::Object(p);
    let ground = Pointed::Ground { walkable: true };
    let g = crate::game::combat::ability::TARGET_GROUND;
    let name = |shape, t, pointed, pressed| aim_cursor_name(&w, shape, t, pointed, None, pressed);
    assert_eq!(name(AimShape::Creature, TARGET_PLACEABLE, on, false), "target_creature");
    assert_eq!(name(AimShape::Creature, g, ground, true), "target_creature_pressed");
    assert_eq!(name(AimShape::Circle, TARGET_PLACEABLE, on, false), "target_circle");
    assert_eq!(
        name(AimShape::Circle, TARGET_PLACEABLE, on, true),
        "target_circle_pressed"
    );
    assert_eq!(name(AimShape::Cone, TARGET_PLACEABLE, on, false), "target_creature");
    assert_eq!(
        name(AimShape::Cone, TARGET_PLACEABLE, on, true),
        "target_creature_pressed"
    );
    assert_eq!(name(AimShape::Cone, g, ground, false), "target_cone");
    assert_eq!(name(AimShape::Cone, g, ground, true), "target_cone_pressed");
}

/// 0x0070FAB1-0x0070FCAC: the record bad but the cursor object valid (here a portrait's, which is no record) is
/// "target_creatureLock" for every shape, "_pressed" with input 0x4A down.
#[test]
fn update_cursor_shape_0x0070f600_a_valid_object_alone_is_the_lock() {
    let (w, p) = with_placeable();
    for shape in [AimShape::Creature, AimShape::Circle, AimShape::Cone] {
        let name = |pressed| aim_cursor_name(&w, shape, TARGET_PLACEABLE, Pointed::Object(p), Some(p), pressed);
        assert_eq!(name(false), "target_creatureLock", "{shape:?}");
        assert_eq!(name(true), "target_creatureLock_pressed", "{shape:?}");
    }
}

/// 0x0070FCB1-0x0070FE1C: neither good is the shape's own "_invalid", "_pressed" with input 0x4A down, over an
/// object not taken and over nothing alike.
#[test]
fn update_cursor_shape_0x0070f600_neither_good_is_the_shapes_invalid() {
    let (w, p) = with_placeable();
    for (shape, invalid) in [
        (AimShape::Creature, "target_creature_invalid"),
        (AimShape::Circle, "target_circle_invalid"),
        (AimShape::Cone, "target_cone_invalid"),
    ] {
        for pointed in [
            Pointed::Object(p),
            Pointed::Nothing,
            Pointed::Ground { walkable: false },
        ] {
            assert_eq!(
                aim_cursor_name(&w, shape, TARGET_HOSTILE, pointed, None, false),
                invalid
            );
            assert_eq!(
                aim_cursor_name(&w, shape, TARGET_HOSTILE, pointed, None, true),
                format!("{invalid}_pressed")
            );
        }
    }
}

const WALKABLE: Pointed = Pointed::Ground { walkable: true };

/// 0x0070F04D-0x0070F054: walkable ground is good for an ability with the ground bit, alone or among others; only
/// bit 5 is read (0x0070F051), so every other bit set leaves it bad. 0x0070F04B: ground the cursor may not walk to
/// (+0x18 clear) falls to the type-2 test and is bad, ground bit or not.
#[test]
fn aim_record_valid_walkable_ground_is_good_by_the_ground_bit_alone() {
    let w = World::default();
    let ground = crate::game::combat::ability::TARGET_GROUND;
    assert!(aim_record_valid(&w, ground, WALKABLE, None));
    assert!(aim_record_valid(&w, ground | TARGET_HOSTILE, WALKABLE, None));
    assert!(!aim_record_valid(&w, 0, WALKABLE, None));
    assert!(!aim_record_valid(&w, !ground, WALKABLE, None));
    let unwalkable = Pointed::Ground { walkable: false };
    assert!(!aim_record_valid(&w, ground, unwalkable, None));
    assert!(!aim_record_valid(&w, -1, unwalkable, None));
}

/// 0x0070F05F-0x0070F076: an object record is good exactly when `ValidTarget` takes it for the target type.
#[test]
fn aim_record_valid_an_object_is_good_as_valid_target_takes_it() {
    let (w, p) = with_placeable();
    assert!(aim_record_valid(&w, TARGET_PLACEABLE, Pointed::Object(p), None));
    assert!(!aim_record_valid(&w, TARGET_HOSTILE, Pointed::Object(p), None));
    for t in [0, TARGET_PLACEABLE, TARGET_HOSTILE, TARGET_FRIENDLY | TARGET_PLACEABLE] {
        assert_eq!(
            aim_record_valid(&w, t, Pointed::Object(p), None),
            valid_target(&w, p, t),
            "{t:#x}"
        );
    }
}

/// 0x0070F05A: an object record goes to `ValidTarget` alone; the ground bit does not make a refused object good.
/// 0x0070F069: an object record whose id finds no object (`GetObjectById` none) is refused by `ValidTarget`.
/// 0x0070F039, 0x0070F040: no record, or a record of type 0 (the pick met nothing), is bad whatever the target
/// type.
#[test]
fn aim_record_valid_a_refused_object_or_no_record_is_bad() {
    let (w, p) = with_placeable();
    let ground = crate::game::combat::ability::TARGET_GROUND;
    assert!(!aim_record_valid(&w, ground, Pointed::Object(p), None));
    assert!(!aim_record_valid(&w, -1, Pointed::Object(OBJECT_INVALID), None));
    assert!(!aim_record_valid(&w, -1, Pointed::Nothing, None));
    assert!(!aim_record_valid(&w, 0, Pointed::Nothing, None));
}

/// 0x0070F600 calls 0x0070F030: a portrait's creature is the cursor object, not the record, so the record over it
/// is bad though `ValidTarget` takes it; another object stays judged.
#[test]
fn aim_record_valid_a_portraits_creature_is_not_the_record() {
    let (w, p) = with_placeable();
    assert!(!aim_record_valid(&w, TARGET_PLACEABLE, Pointed::Object(p), Some(p)));
    assert!(aim_record_valid(&w, TARGET_PLACEABLE, Pointed::Object(p), Some(p + 1)));
}

/// A world with a caster creature at (1, 1, 0) and two placeables, which [`TARGET_PLACEABLE`] takes and
/// [`TARGET_HOSTILE`] does not.
fn click_world() -> (World, u32, u32, u32) {
    let mut w = World::default();
    let area = w.module();
    let caster = w.add(ObjectType::Creature, "caster", "caster", area, Vec3::new(1.0, 1.0, 0.0));
    let a = w.add(ObjectType::Placeable, "a", "a", area, Vec3::new(4.0, 0.0, 0.0));
    let b = w.add(ObjectType::Placeable, "b", "b", area, Vec3::new(0.0, 4.0, 0.0));
    (w, caster, a, b)
}

/// The click (0x007116C0) with a circle's aim of reach 5 for `caster`.
fn clicked(
    w: &World,
    target_type: i32,
    caster: u32,
    portrait: Option<u32>,
    cursor: Option<u32>,
    point: Option<Vec3>,
) -> Option<CursorPick> {
    perform_ability_on_target_under_cursor_message(
        w,
        target_type,
        AimShape::Circle,
        caster,
        5.0,
        portrait,
        cursor,
        point,
    )
}

/// 0x007116D3 to 0x00711740: a portrait's creature that ValidTarget takes is picked, before the cursor object and
/// the point.
#[test]
fn perform_ability_on_target_under_cursor_message_0x007116c0_picks_a_taken_portrait_first() {
    let (w, caster, a, b) = click_world();
    let point = Some(Vec3::new(2.0, 2.0, 0.0));
    assert_eq!(
        clicked(&w, TARGET_PLACEABLE, caster, Some(a), Some(b), point),
        Some(CursorPick::Object(a))
    );
}

/// 0x00711703: a portrait's creature that ValidTarget refuses picks nothing; the cursor object and the point, both
/// good, are not looked at.
#[test]
fn perform_ability_on_target_under_cursor_message_0x007116c0_a_refused_portrait_picks_nothing() {
    let (mut w, caster, a, _) = click_world();
    let area = w.module();
    let ground = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
    let point = Some(Vec3::new(2.0, 2.0, 0.0));
    assert_eq!(clicked(&w, TARGET_HOSTILE, caster, Some(a), Some(ground), point), None);
}

/// 0x0071175D: a script's request (no ability, no caster, no reach) takes the same portrait pick, the host
/// delivering it with the object's position. A portrait id that finds no object (`GetObjectById` null, 0x007116E8)
/// is passed over to the cursor object.
#[test]
fn perform_ability_on_target_under_cursor_message_0x007116c0_a_scripts_request_picks_the_portrait_alike() {
    let (w, _, a, b) = click_world();
    let script = |portrait| {
        perform_ability_on_target_under_cursor_message(
            &w,
            TARGET_PLACEABLE,
            AimShape::Creature,
            OBJECT_INVALID,
            0.0,
            portrait,
            Some(b),
            Some(Vec3::new(2.0, 2.0, 0.0)),
        )
    };
    assert_eq!(script(Some(a)), Some(CursorPick::Object(a)));
    assert_eq!(script(Some(9999)), Some(CursorPick::Object(b)));
}

/// 0x00711772 to 0x007117C8: with no portrait the cursor object AimObjectValid takes is picked, not the point; one
/// it refuses gives way to the point.
#[test]
fn perform_ability_on_target_under_cursor_message_0x007116c0_picks_a_taken_cursor_object_over_the_point() {
    let (w, caster, a, _) = click_world();
    let point = Vec3::new(2.0, 2.0, 0.0);
    assert_eq!(
        clicked(&w, TARGET_PLACEABLE, caster, None, Some(a), Some(point)),
        Some(CursorPick::Object(a))
    );
    assert_eq!(
        clicked(&w, TARGET_HOSTILE, caster, None, Some(a), Some(point)),
        Some(CursorPick::Point(point))
    );
}

/// 0x00711800 to 0x00711904: with no portrait and no cursor object taken, the pick's point with no target.
#[test]
fn perform_ability_on_target_under_cursor_message_0x007116c0_falls_to_the_picks_point() {
    let (w, caster, _, _) = click_world();
    let point = Vec3::new(2.0, 3.0, 0.5);
    assert_eq!(
        clicked(&w, TARGET_PLACEABLE, caster, None, None, Some(point)),
        Some(CursorPick::Point(point))
    );
}

/// 0x0071189D to 0x007118DA: a cone's point beyond its reach on the ground is brought back along the 3D way from
/// the caster to the reach: caster (1, 1, 0), point (1, 11, 0) and reach 4 give (1, 5, 0); the height is in the
/// way.
#[test]
fn perform_ability_on_target_under_cursor_message_0x007116c0_brings_a_cones_far_point_to_its_reach() {
    let (w, caster, _, _) = click_world();
    let cone = |point: Vec3| {
        perform_ability_on_target_under_cursor_message(
            &w,
            TARGET_PLACEABLE,
            AimShape::Cone,
            caster,
            4.0,
            None,
            None,
            Some(point),
        )
    };
    assert_eq!(
        cone(Vec3::new(1.0, 11.0, 0.0)),
        Some(CursorPick::Point(Vec3::new(1.0, 5.0, 0.0)))
    );
    // 3D: (0, 3, 4) from the caster, 2D distance 3 above a reach of 2: two fifths of the way, (0, 1.2, 1.6).
    let Some(CursorPick::Point(p)) = perform_ability_on_target_under_cursor_message(
        &w,
        TARGET_PLACEABLE,
        AimShape::Cone,
        caster,
        2.0,
        None,
        None,
        Some(Vec3::new(1.0, 4.0, 4.0)),
    ) else {
        panic!("a point");
    };
    assert!((p - Vec3::new(1.0, 2.2, 1.6)).length() < 1e-5, "{p:?}");
}

/// TEST AH,5 / JP at 0x00711898: a cone's point within its reach, or at it exactly, is kept as picked; a cone with
/// no caster (0x00711878) too.
#[test]
fn perform_ability_on_target_under_cursor_message_0x007116c0_keeps_a_cones_point_within_or_at_reach() {
    let (w, caster, _, _) = click_world();
    let cone = |caster: u32, point: Vec3| {
        perform_ability_on_target_under_cursor_message(
            &w,
            TARGET_PLACEABLE,
            AimShape::Cone,
            caster,
            4.0,
            None,
            None,
            Some(point),
        )
    };
    for point in [Vec3::new(1.0, 3.0, 9.0), Vec3::new(1.0, 5.0, 0.0)] {
        assert_eq!(cone(caster, point), Some(CursorPick::Point(point)));
    }
    let far = Vec3::new(1.0, 50.0, 0.0);
    assert_eq!(cone(OBJECT_INVALID, far), Some(CursorPick::Point(far)));
}

/// 0x00711823: only a cone (shape 2) is brought to its reach; a circle's or a creature-shaped aim's far point is
/// kept.
#[test]
fn perform_ability_on_target_under_cursor_message_0x007116c0_keeps_a_circles_or_creatures_far_point() {
    let (w, caster, _, _) = click_world();
    let far = Vec3::new(1.0, 50.0, 0.0);
    for shape in [AimShape::Circle, AimShape::Creature] {
        assert_eq!(
            perform_ability_on_target_under_cursor_message(
                &w,
                TARGET_PLACEABLE,
                shape,
                caster,
                4.0,
                None,
                None,
                Some(far)
            ),
            Some(CursorPick::Point(far))
        );
    }
}

/// 0x00711970 to 0x007119AF: a member ValidTarget takes for the ability's target type is picked, its own id, for
/// the host's UseAbility. 0x007119BF to 0x007119E4: a script's request is judged by its own mask
/// (GetAimTargetType's +0x54 with no ability) and picks the member alike, for the host's DeliverTargetEvent with
/// its position. JZ 0x007119E9 at 0x00711977: a member ValidTarget refuses is not picked. 0x0071195B then
/// 0x00711970: an id GetObjectById does not find is refused by ValidTarget, whatever bits are set. 0x00711981 and
/// 0x007119C6: with no aim up (no ability, no request) nothing is picked, though the object is there. The selected
/// target's handler (`PerformAbilityOnSelectedTargetMessage` 0x00711A00: 0x00711A06 to 0x00711A2F, 0x00711A38 to
/// 0x00711A6E, JZ 0x00711AA8 at 0x00711A36 and 0x00711A85, 0x00711A1A) judges the selected object the same way: an
/// ability's aim picks the object itself (no point of its own: the zero vector at 0x00711A42 is the point passed),
/// a refused one or none is not picked.
#[test]
fn perform_ability_on_player_message_0x00711940_picks_a_member_by_the_aims_mask() {
    let (w, _, a, b) = click_world();
    for (case, mask, id, picked) in [
        ("a taken member", Some(TARGET_PLACEABLE), a, Some(a)),
        ("another taken member", Some(TARGET_PLACEABLE), b, Some(b)),
        (
            "the bit among others",
            Some(TARGET_PLACEABLE | TARGET_HOSTILE),
            a,
            Some(a),
        ),
        ("a refused member, hostile", Some(TARGET_HOSTILE), a, None),
        ("a refused member, friendly", Some(TARGET_FRIENDLY), a, None),
        ("an id with no object", Some(-1), 9999, None),
        ("no id at all", Some(-1), OBJECT_INVALID, None),
        ("no aim up", None, a, None),
    ] {
        assert_eq!(perform_ability_on_player_message(&w, mask, id), picked, "{case}");
    }
}

/// 0x00711A7E to 0x00711AA3: a script's aim, judged by its own mask, picks the selected object; the event delivered
/// carries the object and its position (+0x120), and EndTargeting then leaves no aim up.
#[test]
fn perform_ability_on_selected_target_message_0x00711a00_a_scripts_aim_delivers_the_objects_position() {
    let (w, _, a, _) = click_world();
    let request = ScriptTarget {
        target_type: TARGET_PLACEABLE,
        event: 7,
        caller: OBJECT_INVALID,
        receiver: OBJECT_INVALID,
        text: String::new(),
        size: 0.0,
    };
    let picked = perform_ability_on_player_message(&w, Some(request.target_type), a).unwrap();
    let at = w.place(picked).unwrap().position;
    let event = request.build_target_event(&w, picked, at);
    assert_eq!(event.data.objects(), vec![a]);
    assert_eq!(event.data.vectors()[0], Vec3::new(4.0, 0.0, 0.0));
    let mut aim = Some(request);
    assert_eq!(end_targeting(&mut aim), crate::input::cursor::STANDARD);
    assert_eq!(aim, None);
}

/// 0x00711802: nothing under the cursor (no portrait, no cursor object taken, no pick record) picks nothing.
#[test]
fn perform_ability_on_target_under_cursor_message_0x007116c0_nothing_under_the_cursor_picks_nothing() {
    let (w, caster, a, _) = click_world();
    assert_eq!(clicked(&w, TARGET_PLACEABLE, caster, None, None, None), None);
    assert_eq!(clicked(&w, TARGET_HOSTILE, caster, None, Some(a), None), None);
}
