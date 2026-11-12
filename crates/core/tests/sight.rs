//! The attack's sight contracts (`Combat::LineOfSight` 0x0067C750): the ray it casts at a creature and at a placeable, where
//! it starts and how high, what it aims at and under which mask (`CCCreature::GetHeight` 0x006A1A30, `CCPlaceable::HasLosMask`
//! 0x0074D250, `CCPlaceable::GetStrikePoint` 0x0074D580).

mod common;

use common::{call, creature, world};
use paragon_core::Value::{Int as I, Object as O};
use paragon_core::script_commands::CHECK_LINE_OF_SIGHT_OBJECT;
use paragon_core::{
    CREATURE_SIGHT_MASK, DEFAULT_HEAD, Functions, OBJECT_INVALID, ObjectType, PLACEABLE_SIGHT_MASK,
    PLC_AT_DEST_AREA_TAG, World, attack_sight_ray, doors, has_los_mask, head_height, line_of_sight_passes, sight_ray,
};

/// What `CCArea::LineOfSight`'s closest hit does to the sight (0x0067C3F0): a shape that is not a placeable's, the level's,
/// blocks (0x0067C4B2); a placeable's lets it through when it is the one ignored (0x0067C4BB) or does not block sight
/// (0x0067C4D6), and blocks when no placeable is found for it (0x0067C4CB), so a script's line of sight through a shape
/// whose owner is gone is blocked. A block copies the hit out only where the caller gave a buffer (0x0067C4E2), none here.
#[test]
fn line_of_sight_0x0067c3f0_blocks_on_a_hit_with_no_placeable() {
    assert!(!line_of_sight_passes(false, None, OBJECT_INVALID), "the level's shape");
    assert!(
        !line_of_sight_passes(true, None, OBJECT_INVALID),
        "a placeable's shape with its owner not found"
    );
    assert!(
        line_of_sight_passes(true, Some((7, false)), OBJECT_INVALID),
        "a see-through placeable"
    );
    assert!(!line_of_sight_passes(true, Some((7, true)), OBJECT_INVALID), "a door");
    assert!(line_of_sight_passes(true, Some((7, true)), 7), "the door ignored");
}

/// With no scene to cast in (0x0067C428 no scene instance, 0x0067C436 no physics scene) or no hit (0x0067C4AB), the ray is
/// clear: CheckLineOfSightObject (46) between two creatures of one area, with no level loaded, answers TRUE.
#[test]
fn line_of_sight_0x0067c3f0_is_clear_with_no_scene() {
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, [0.0; 3]);
    let b = creature(&mut w, area, 0, [5.0, 0.0, 0.0]);
    assert_eq!(call(&mut w, a, CHECK_LINE_OF_SIGHT_OBJECT, &[O(a), O(b)]), [I(1)]);
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-5)
}

/// A door at `at` (BaseType 1, the `base_type` state), its local `PLC_AT_DEST_AREA_TAG` set to `tag` where given.
fn door(w: &mut World, area: u32, at: [f32; 3], tag: Option<&str>) -> u32 {
    let d = w.add(ObjectType::Placeable, "door", "door", area, at);
    let o = w.get_mut(d).unwrap();
    o.state.insert("base_type", 1);
    if let Some(tag) = tag {
        o.locals.strings.insert(PLC_AT_DEST_AREA_TAG.into(), tag.into());
    }
    d
}

/// `Combat::LineOfSight` at a placeable (0x0067C88C taken, the branch at 0x0067C8D0): the ray runs from the attacker's place
/// raised by its own head height to the placeable's strike point unraised (0x0067C928), that point the end a hit near which
/// is let through, under mask 4 (0x0067C8E1, 0x0067C8EC not taken: a plain door). At a creature (0x0067C88C not taken) both
/// ends are raised by their own heads and the mask is 0x24. So a swing at a door is not stopped by the door's own shape.
#[test]
fn line_of_sight_rays_to_a_placeables_strike_point_unraised() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, [0.0, 0.0, 1.0]);
    w.get_mut(me).unwrap().creature.head = Some(1.6);
    let plain = door(&mut w, area, [3.0, 0.0, 0.0], None);
    let ray = attack_sight_ray(&Functions::new(&mut w), me, plain).unwrap();
    assert!(close(ray.from, [0.0, 0.0, 2.6]), "{ray:?}");
    assert!(close(ray.to, [3.0, 0.0, 0.0]) && ray.end == ray.to, "{ray:?}");
    assert_eq!(ray.mask, PLACEABLE_SIGHT_MASK);
    let foe = creature(&mut w, area, 1, [3.0, 0.0, 0.0]);
    let ray = attack_sight_ray(&Functions::new(&mut w), me, foe).unwrap();
    assert!(
        close(ray.to, [3.0, 0.0, DEFAULT_HEAD]) && close(ray.end, [3.0, 0.0, 0.0]),
        "{ray:?}"
    );
    assert_eq!(ray.mask, CREATURE_SIGHT_MASK);
}

/// `Combat::LineOfSight` answers false with no area (0x0067C77D): an attacker in none has no ray.
#[test]
fn line_of_sight_needs_the_attackers_area() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, [0.0; 3]);
    let foe = creature(&mut w, area, 1, [3.0, 0.0, 0.0]);
    w.get_mut(me).unwrap().area = paragon_core::OBJECT_INVALID;
    assert!(attack_sight_ray(&Functions::new(&mut w), me, foe).is_none());
}

/// The start's sideways shift (0x0067C7B1 not taken, a creature; 0x0067C7D7 to 0x0067C827): along the attacker's right,
/// normalize(normalize(dir) x up), each `Vector3::Normalized` (0x00451A30) giving (1, 0, 0) for a vector too short. So with a
/// target straight above, the shift is along +x; with the target at the same place, along -y. A start given (0x0067C789, a
/// use spot's) is taken as it is, raised by the head alone.
#[test]
fn line_of_sight_shifts_a_degenerate_start_as_the_exe_normalizes() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, [0.0; 3]);
    let above = creature(&mut w, area, 1, [0.0, 0.0, 5.0]);
    let here = creature(&mut w, area, 1, [0.0; 3]);
    let ahead = creature(&mut w, area, 1, [0.0, 4.0, 0.0]);
    let (a, up, same, front) = (
        w.get(me).unwrap(),
        w.get(above).unwrap(),
        w.get(here).unwrap(),
        w.get(ahead).unwrap(),
    );
    assert!(close(sight_ray(a, up, None, 0.5).from, [0.5, 0.0, DEFAULT_HEAD]));
    assert!(close(sight_ray(a, same, None, 0.5).from, [0.0, -0.5, DEFAULT_HEAD]));
    // Facing +y the right is +x.
    assert!(close(sight_ray(a, front, None, 0.35).from, [0.35, 0.0, DEFAULT_HEAD]));
    let given = sight_ray(a, front, Some([7.0, 8.0, 0.5]), 0.35);
    assert!(close(given.from, [7.0, 8.0, 0.5 + DEFAULT_HEAD]), "{given:?}");
}

/// `CCCreature::GetHeight(1)` (0x006A1A30): the argument 1 (0x006A1A69 taken) passes the appearance's height (0x006A1A63) by
/// for the head node's height above the model's place (0x006A1AF6 found); with no model, animation base or node (0x006A1A8F,
/// 0x006A1A9D, 0x006A1AAE, 0x006A1AF6 taken) 1.75 (0x00B0F44C). A tall creature's eye is its own, not perception's 1.8.
#[test]
fn get_height_one_is_the_head_node_else_one_seventy_five() {
    let (mut w, area) = world();
    let ogre = creature(&mut w, area, 0, [0.0; 3]);
    assert_eq!(head_height(w.get(ogre).unwrap()), 1.75);
    w.get_mut(ogre).unwrap().creature.head = Some(2.9);
    assert_eq!(head_height(w.get(ogre).unwrap()), 2.9);
}

/// `CCPlaceable::HasLosMask` (0x0074D250): only a door (0x0074D28E) whose local string 12, `PLC_AT_DEST_AREA_TAG`, is not
/// empty (0x0074D2C5) and not "none" in any case (0x0074D2F7, the answer at 0x0074D32A) widens the ray's mask to 0x24
/// (0x0067C8EC). The variable table's own test (0x0074D29C, a null placeable) and the release of the "none" string it built (0x0074D309)
/// change no answer.
#[test]
fn has_los_mask_is_an_area_transition_door() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, [0.0; 3]);
    let transition = door(&mut w, area, [3.0, 0.0, 0.0], Some("lak100ar"));
    let none = door(&mut w, area, [3.0, 0.0, 0.0], Some("NONE"));
    let empty = door(&mut w, area, [3.0, 0.0, 0.0], Some(""));
    let chest = door(&mut w, area, [3.0, 0.0, 0.0], Some("lak100ar"));
    w.get_mut(chest).unwrap().state.insert("base_type", 2);
    let answers: Vec<bool> = [transition, none, empty, chest]
        .iter()
        .map(|&d| has_los_mask(w.get(d).unwrap()))
        .collect();
    assert_eq!(answers, [true, false, false, false]);
    let ray = attack_sight_ray(&Functions::new(&mut w), me, transition).unwrap();
    assert_eq!(ray.mask, CREATURE_SIGHT_MASK);
}

/// `CCPlaceable::GetStrikePoint` (0x0074D580): a model whose crust hook 1 has a node (0x0074D5C2, 0x0074D5C6 not taken) is aimed
/// at that node's world place, which replaces the placeable's; with none (0x0074D5AF, 0x0074D5B9, 0x0074D5C6 taken), its place.
/// `Vector4f::NormalizedW` (called at 0x0074D5F1; `NormalizeW` 0x004D4650 against the 0.0 at 0x00B190A4) divides by any w but
/// 0, which leaves the point.
#[test]
fn get_strike_point_is_crust_hook_one() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, [0.0; 3]);
    let lever = w.add(ObjectType::Placeable, "lever", "lever", area, [3.0, 0.0, 0.0]);
    assert!(close(
        attack_sight_ray(&Functions::new(&mut w), me, lever).unwrap().to,
        [3.0, 0.0, 0.0]
    ));
    w.get_mut(lever).unwrap().creature.crust_nodes = vec![(4, [9.0, 9.0, 9.0]), (1, [3.0, 0.5, 1.2])];
    let ray = attack_sight_ray(&Functions::new(&mut w), me, lever).unwrap();
    assert!(close(ray.to, [3.0, 0.5, 1.2]) && ray.end == ray.to, "{ray:?}");
    assert_eq!(doors::aim_point([1.0; 3], Some([2.0, 4.0, 6.0, 2.0])), [1.0, 2.0, 3.0]);
    assert_eq!(doors::aim_point([1.0; 3], Some([2.0, 4.0, 6.0, 0.0])), [2.0, 4.0, 6.0]);
}

/// `CProjectile::GetTargetHookNode` 0x007E6F00: an arrow aims at the target's node of its own hook (+0x4A8, 0x007E6F38) and,
/// where the target's model has none, at hook 1 (0x007E6F4A); a target with no nodes is aimed at above its feet.
#[test]
fn get_target_hook_node_0x007e6f00_tries_the_projectiles_hook_before_hook_one() {
    let (mut w, area) = world();
    let target = creature(&mut w, area, 0, [1.0, 2.0, 0.0]);
    w.get_mut(target).unwrap().creature.crust_nodes = vec![(1, [1.0, 2.0, 1.0]), (3, [1.0, 2.0, 1.5])];
    let aim = |hook| paragon_core::swing::arrow_aim_of(&w, target, hook);
    assert_eq!(aim(Some(3)), Some([1.0, 2.0, 1.5]));
    assert_eq!(aim(Some(9)), Some([1.0, 2.0, 1.0]), "no such hook: hook 1");
    assert_eq!(aim(None), Some([1.0, 2.0, 1.0]));
    assert_eq!(paragon_core::swing::arrow_aim_of(&w, OBJECT_INVALID, None), None);
}
