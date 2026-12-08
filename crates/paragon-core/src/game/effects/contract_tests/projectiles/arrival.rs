use super::*;
use crate::game::effects::projectiles::{
    ProjectileArrival, StickHooks, arrival_on, attach_to_hold_node, stick_in_target,
};

fn near_turn(a: Quat, b: Quat) -> bool {
    a.to_array().iter().zip(b.to_array()).all(|(x, y)| (x - y).abs() < 1e-5)
}

/// Cells by (worksheet number, or the table's file where it is read by name; row; column in lower case).
#[derive(Default)]
struct Cells {
    ints: std::collections::HashMap<(String, i32, String), i32>,
    floats: std::collections::HashMap<(String, i32, String), f32>,
    texts: std::collections::HashMap<(String, i32, String), String>,
}

impl Cells {
    fn key(table: i32, file: &str, row: i32, column: &str) -> (String, i32, String) {
        let table = if file.is_empty() {
            table.to_string()
        } else {
            file.to_owned()
        };
        (table, row, column.to_ascii_lowercase())
    }

    fn int(mut self, table: &str, row: i32, column: &str, v: i32) -> Self {
        self.ints.insert((table.into(), row, column.to_ascii_lowercase()), v);
        self
    }

    fn float(mut self, table: &str, row: i32, column: &str, v: f32) -> Self {
        self.floats.insert((table.into(), row, column.to_ascii_lowercase()), v);
        self
    }

    fn text(mut self, table: &str, row: i32, column: &str, v: &str) -> Self {
        self.texts
            .insert((table.into(), row, column.to_ascii_lowercase()), v.into());
        self
    }
}

impl Data for Cells {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        self.ints.get(&Self::key(table, file, row, column)).copied()
    }

    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        self.floats.get(&Self::key(table, file, row, column)).copied()
    }

    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.texts.get(&Self::key(table, file, row, column)).cloned()
    }
}

/// Fixture: a prj_base row, its sound material, a chest's material type and the sound material that turns into, and a
/// placeable's appearance.
const ARRIVING_ROW: i32 = 4;

const SOUND_MATERIAL: i32 = 21;

const CHEST_MATERIAL: i32 = 5;

const CHAIN: i32 = 12;

const CRATE: i32 = 40;

/// The sound tables of the fixture, and prj_base's row with the `timeout` and the `material` given.
fn arriving(timeout: Option<f32>, material: Option<i32>) -> Cells {
    let prj = TABLE_PROJECTILES.to_string();
    let mut t = Cells::default()
        .int("materialtypes", CHEST_MATERIAL, "Sound_MatType", CHAIN)
        .text("sound_item_materials", CHAIN, "Label", "Armor-Chain")
        .text("sound_item_materials", SOUND_MATERIAL, "Label", "Arrow")
        .text("sound_weapon_hits", SOUND_MATERIAL, "Armor-Chain", "hits/arrow/chain")
        .text("sound_weapon_hits", SOUND_MATERIAL, "Unknown", "hits/arrow/unknown")
        .text("placeable_types", CRATE, "Arrow", "crate/arrow");
    if let Some(timeout) = timeout {
        t = t.float(&prj, ARRIVING_ROW, "ImpactTimeout", timeout);
    }
    if let Some(material) = material {
        t = t.int(&prj, ARRIVING_ROW, "SoundMatType", material);
    }
    t
}

/// A world with a creature in chain, a placeable of the fixture's appearance and a waypoint, in one area: (world,
/// creature, placeable, waypoint).
fn ended_on() -> (World, u32, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let creature = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    w.creature_data_mut(creature).slot_looks.material[0] = CHEST_MATERIAL;
    let placeable = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
    w.model_state_mut(placeable).unwrap().appearance = CRATE;
    let waypoint = w.add(ObjectType::Waypoint, "w", "", area, Vec3::ZERO);
    (w, creature, placeable, waypoint)
}

/// When the host asks the arrival on the object a projectile ended on, the projectile shall answer nothing if no object
/// is there. [CProjectile::Arrive 0x007E90B0: GetObjectById at 0x007E90D9, the JZ 0x007E90E2]
#[test]
fn an_arrival_on_no_object_does_nothing() {
    let (mut w, creature, _, _) = ended_on();
    let t = arriving(Some(3.0), Some(SOUND_MATERIAL));
    assert_eq!(arrival_on(&t, &w, ARRIVING_ROW, OBJECT_INVALID), None, "no object");
    assert!(arrival_on(&t, &w, ARRIVING_ROW, creature).is_some(), "a creature");
    w.destroy(creature);
    assert_eq!(arrival_on(&t, &w, ARRIVING_ROW, creature), None, "an object gone");
}

/// When a projectile arrives on an object, the projectile shall stick in it exactly when its row's ImpactTimeout is
/// above 0. [CProjectile::Arrive 0x007E90B0: FLDZ / FCOMP / TEST AH,0x5 / JP at 0x007E90F5..0x007E90FF]
#[test]
fn an_arrival_sticks_where_the_impact_timeout_is_above_0() {
    struct Case {
        case: &'static str,
        timeout: Option<f32>,
        sticks: bool,
    }
    #[rustfmt::skip]
    const CASES: [Case; 6] = [
        Case { case: "three seconds", timeout: Some(3.0), sticks: true },
        Case { case: "the least above 0", timeout: Some(f32::MIN_POSITIVE), sticks: true },
        Case { case: "0", timeout: Some(0.0), sticks: false },
        Case { case: "a negative", timeout: Some(-1.0), sticks: false },
        Case { case: "a NaN", timeout: Some(f32::NAN), sticks: false },
        Case { case: "no cell", timeout: None, sticks: false },
    ];

    let (w, creature, _, _) = ended_on();
    for Case { case, timeout, sticks } in CASES {
        let arrival = arrival_on(&arriving(timeout, None), &w, ARRIVING_ROW, creature).expect(case);
        assert_eq!(arrival.stick, sticks, "{case}");
    }
}

/// When a projectile arrives on an object, the projectile shall hand the host the impact sound of the row's
/// SoundMatType on that object, a creature's or a placeable's, else none. [Arrive 0x007E90B0: 0x007E912A, 0x007E9131,
/// slot +0xD8 at 0x007E9147: PlayImpactSound 0x006A0220, CCPlaceable::PlayImpactSound 0x0074C110]
#[test]
fn an_arrival_sounds_the_rows_material_on_the_object() {
    struct Case {
        case: &'static str,
        timeout: f32,
        material: Option<i32>,
        on: u32,
        stick: bool,
        sound: Option<&'static str>,
    }

    let (w, creature, placeable, waypoint) = ended_on();
    #[rustfmt::skip]
    let cases: [Case; 5] = [
        Case { case: "a creature: its armour's label", timeout: 3.0, material: Some(SOUND_MATERIAL), on: creature, stick: true, sound: Some("hits/arrow/chain") },
        Case { case: "a placeable: its own cell", timeout: 3.0, material: Some(SOUND_MATERIAL), on: placeable, stick: true, sound: Some("crate/arrow") },
        Case { case: "another kind of object", timeout: 3.0, material: Some(SOUND_MATERIAL), on: waypoint, stick: true, sound: None },
        Case { case: "a row with no sound material", timeout: 3.0, material: None, on: creature, stick: true, sound: None },
        Case { case: "a row that does not stick", timeout: 0.0, material: Some(SOUND_MATERIAL), on: creature, stick: false, sound: Some("hits/arrow/chain") },
    ];
    for Case {
        case,
        timeout,
        material,
        on,
        stick,
        sound,
    } in cases
    {
        let arrival = arrival_on(&arriving(Some(timeout), material), &w, ARRIVING_ROW, on);
        let expect = ProjectileArrival {
            stick,
            impact_sound: sound.map(str::to_owned),
        };
        assert_eq!(arrival, Some(expect), "{case}");
    }
}

/// A model's two nodes, spawnhook a metre along +x of impacthook.
const HOOKS: StickHooks = StickHooks {
    spawn: Vec3::new(5.0, 2.0, 1.0),
    impact: Vec3::new(4.0, 2.0, 1.0),
};

/// One case of [`a_stuck_arrows_offset_is_its_hooks_in_the_hooks_frame`]: (case, the hook's turn, the nodes, blocked or
/// missed, position, destination, the offset).
struct Stuck {
    case: &'static str,
    hook: Quat,
    hooks: StickHooks,
    blocked: bool,
    position: Vec3,
    destination: Vec3,
    offset: Vec3,
}

/// When the host sticks an arrow in a hook with both nodes, the projectile shall place it at spawnhook less
/// impacthook, or position less destination if blocked or missed, turned back by the hook's turn. [StickInTarget
/// 0x007E79D0: 0x007E7B61..0x007E7C3B, the JNZ at 0x007E7C00]
#[test]
fn a_stuck_arrows_offset_is_its_hooks_in_the_hooks_frame() {
    let pos = Vec3::new(3.0, 4.0, 5.0);
    let x30 = Vec3::new(30.0, 0.0, 0.0);
    let x2 = Vec3::new(2.0, 0.0, 0.0);
    let two_x = StickHooks {
        spawn: x2,
        impact: Vec3::ZERO,
    };
    let (q, id, z) = (quarter(), Quat::IDENTITY, Vec3::ZERO);
    #[rustfmt::skip]
    let cases = [
        Stuck { case: "a hit: the nodes, turned back", hook: q, hooks: HOOKS, blocked: false, position: x30, destination: z, offset: Vec3::new(0.0, -1.0, 0.0) },
        Stuck { case: "a hit under an unturned hook", hook: id, hooks: HOOKS, blocked: false, position: z, destination: z, offset: HOOKS.spawn - HOOKS.impact },
        Stuck { case: "only the hook's turn is undone", hook: q, hooks: two_x, blocked: false, position: z, destination: z, offset: Vec3::new(0.0, -2.0, 0.0) },
        Stuck { case: "blocked: position less destination", hook: id, hooks: HOOKS, blocked: true, position: pos, destination: ONES, offset: Vec3::new(2.0, 3.0, 4.0) },
        Stuck { case: "blocked, turned back", hook: q, hooks: HOOKS, blocked: true, position: x2, destination: z, offset: Vec3::new(0.0, -2.0, 0.0) },
    ];
    for Stuck {
        case,
        hook,
        hooks,
        blocked,
        position,
        destination,
        offset,
    } in cases
    {
        let (at, _) = stick_in_target(hook, quarter(), Some(hooks), blocked, position, destination);
        assert!(near(at, offset), "{case}: {at:?}");
    }
}

/// If the arrow's model lacks either node, then the projectile shall put it at the hook's origin, unturned, whatever
/// the result. [StickInTarget 0x007E79D0: 0x007E7B1D, 0x007E7B28]
#[test]
fn an_arrow_without_both_nodes_sticks_at_the_hooks_origin() {
    // (case, blocked or missed)
    for (case, blocked) in [("a hit", false), ("a miss", true)] {
        let (at, turn) = stick_in_target(quarter(), quarter(), None, blocked, Vec3::new(3.0, 4.0, 5.0), ONES);
        assert_eq!((at, turn), (Vec3::ZERO, Quat::IDENTITY), "{case}");
    }
}

/// When the host sticks an arrow in a hook, the projectile shall turn it by the hook's conjugate times the arrow's own
/// turn, in that order. [StickInTarget 0x007E79D0: 0x007E7C6F]
#[test]
fn a_stuck_arrows_turn_is_the_hooks_inverse_times_its_own() {
    struct Case {
        case: &'static str,
        hook: Quat,
        own: Quat,
    }
    #[rustfmt::skip]
    let cases: [Case; 2] = [
        Case { case: "a quarter-turned hook", hook: quarter(), own: Quat::from_rotation_x(FRAC_PI_2) },
        Case { case: "an unturned hook", hook: Quat::IDENTITY, own: Quat::from_rotation_y(FRAC_PI_2) },
    ];
    for Case { case, hook, own } in cases {
        let (_, turn) = stick_in_target(hook, own, Some(HOOKS), false, Vec3::ZERO, Vec3::ZERO);
        assert!(near_turn(turn, hook.conjugate() * own), "{case}: {turn:?}");
        assert!(
            near_turn(hook * turn, own),
            "{case}: put back in the hook, its own world turn"
        );
    }
    let (hook, own) = (quarter(), Quat::from_rotation_x(FRAC_PI_2));
    let (_, turn) = stick_in_target(hook, own, Some(HOOKS), false, Vec3::ZERO, Vec3::ZERO);
    assert!(!near_turn(turn, own * hook.conjugate()), "the order matters");
}

/// When the host hangs a held projectile on its maker's hold node, the projectile shall sit at (0, 0, 1) scaled by its
/// offset, in the node's frame. [AttachToHoldNode 0x007E6F70: 0x007E7006..0x007E701B, ScaledXYZ 0x00462010]
#[test]
fn a_held_projectile_hangs_along_the_nodes_z_by_its_offset() {
    struct Case {
        case: &'static str,
        offset: f32,
        at: Vec3,
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "half a metre", offset: 0.5, at: Vec3::new(0.0, 0.0, 0.5) },
        Case { case: "a negative", offset: -2.0, at: Vec3::new(0.0, 0.0, -2.0) },
        Case { case: "none", offset: 0.0, at: Vec3::ZERO },
    ];
    for Case { case, offset, at } in cases {
        assert_eq!(attach_to_hold_node(offset), at, "{case}");
    }
}
