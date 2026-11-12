//! The attack command's contracts: how `Commands::AttackStart` (0x00742FD0) chooses the approach and its range
//! (`CCCreature::HasRangedWeapon` 0x006A2AD0), a creature's personal space (`CCCreature::PersonalSpace` 0x006A21A0), the turn to
//! face (`CSSubActionHandler::TurnToward` 0x007A51F0), the swing's every-run tests (`CSSubActionHandler::Swing` 0x007A87C0) and
//! the melee ring's claim (`CCCreature::MeleeRingSpot` 0x006A8EE0).

mod common;

use common::{call, creature, set_health, world};
use paragon_core::script_commands::{
    ADD_TACTIC_PRESET_ID, ENGINE_APPLY_EFFECT_ON_OBJECT, GET_CREATURE_PROPERTY, SET_TACTIC_PRESET_ID,
};
use paragon_core::{
    APPEARANCE_RADIUS, CommandData, Data, FAILED, Functions, ItemData, ItemTemplate, OBJECT_INVALID, ObjectType,
    SUCCESSFUL, TURN_DISABLED, TurnRun, World, attack_end, melee_ring_spot, per_space_of, ranged_range,
    swing::aim_wait_failure, swing_run_failure, turn_toward_run,
};

/// apr_base (2): appearance 1 a humanoid (`CombatModelTree` naming combat_humanoid), 2 a beast, 3 a humanoid of `PerSpace` 0,
/// 4 a humanoid whose `DefaultEffectFlags` are `flags`; bitm_base (6): base item 10 a bow (Type 6, Range 45), 11 a bow with no
/// Range, 12 a staff (5), 13 a sword (2).
struct Tables {
    flags: i32,
}

impl Data for Tables {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (6, "Type", 10 | 11) => Some(6),
            (6, "Type", 12) => Some(5),
            (6, "Type", 13) => Some(2),
            (2, "DefaultEffectFlags", 4) => Some(self.flags),
            _ => None,
        }
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        match (table, column, row) {
            (6, "Range", 10) => Some(45.0),
            (2, "PerSpace", 3) => Some(0.0),
            _ => None,
        }
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == 2 && column == "CombatModelTree")
            .then(|| if row == 2 { "combat_beast" } else { "combat_humanoid" }.into())
    }
}

const PLAIN: Tables = Tables { flags: 0 };

/// A creature of `appearance` holding an item of `base_item` in its main hand (none for none), alive.
fn armed(w: &mut World, area: u32, appearance: i32, base_item: Option<i32>) -> u32 {
    let c = creature(w, area, 0, [0.0; 3]);
    w.get_mut(c).unwrap().appearance = appearance;
    set_health(w, c, 10.0);
    if let Some(base_item) = base_item {
        let item = w.add(ObjectType::Item, "i", "i", paragon_core::OBJECT_INVALID, [0.0; 3]);
        w.get_mut(item).unwrap().item = Some(ItemData::of(&ItemTemplate {
            base_item,
            stack: 1,
            ..Default::default()
        }));
        w.get_mut(c).unwrap().equipped.insert(0, item);
    }
    c
}

fn range(w: &mut World, data: Option<&dyn Data>, c: u32) -> Option<f32> {
    let mut f = Functions::new(w);
    f.data = data;
    ranged_range(&f, c)
}

/// `CCCreature::HasRangedWeapon` (0x006A2AD0) as `Commands::AttackStart` asks it (0x0074304B): a humanoid (0x006A2ADE) with a
/// main-hand item (0x006A2AF6) of Type 6 (0x006A2B26) or 5 (0x006A2B37) is ranged; a beast holding a bow, a sword's wielder, an
/// empty hand and a world with no tables (`g_rules` null, 0x006A2B04) are not. The range is the bow's `Range`, 65505 where it
/// has none (0x0074305D, the float at 0x00B07ECC; 0x0074307E with the item), capped at 60.
#[test]
fn has_ranged_weapon_is_a_humanoid_with_a_bow_or_staff() {
    let (mut w, area) = world();
    let bow = armed(&mut w, area, 1, Some(10));
    let beast = armed(&mut w, area, 2, Some(10));
    let bare = armed(&mut w, area, 1, Some(11));
    let staff = armed(&mut w, area, 1, Some(12));
    let sword = armed(&mut w, area, 1, Some(13));
    let empty = armed(&mut w, area, 1, None);
    let got: Vec<Option<f32>> = [bow, beast, bare, staff, sword, empty]
        .iter()
        .map(|&c| range(&mut w, Some(&PLAIN), c))
        .collect();
    assert_eq!(got, [Some(45.0), None, Some(60.0), Some(60.0), None, None]);
    assert_eq!(range(&mut w, None, bow), None);
}

/// `Commands::AttackStart` (0x00742FD0): nothing starts for an attacker that is no creature (0x00743006) or a target naming no
/// object (0x0074302C); else the approach is chosen once (0x00743057), so a bow put away mid-command leaves the ranged
/// approach and its range (the sub-actions' data, 0x007430D6 and 0x00743162 fresh, 0x00743209 the command's copied, are made
/// then, and nothing after reads the hands again).
#[test]
fn attack_start_chooses_the_approach_once() {
    let (mut w, area) = world();
    let me = armed(&mut w, area, 1, Some(10));
    let foe = creature(&mut w, area, 1, [10.0, 0.0, 0.0]);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, [1.0, 0.0, 0.0]);
    let command = CommandData::default();
    let start = |w: &mut World, attacker: u32, target: u32| {
        let mut f = Functions::new(w);
        f.data = Some(&PLAIN);
        paragon_core::swing::attack_start(&f, attacker, target, &command, 0.0).map(|s| s.ranged)
    };
    assert_eq!(start(&mut w, me, foe), Some(Some(45.0)));
    assert_eq!(start(&mut w, chest, foe), None);
    assert_eq!(start(&mut w, me, 9999), None);
    let mut f = Functions::new(&mut w);
    f.data = Some(&PLAIN);
    let state = paragon_core::swing::attack_start(&f, me, foe, &command, 0.0).unwrap();
    w.get_mut(me).unwrap().equipped.clear();
    assert_eq!((state.ranged, range(&mut w, Some(&PLAIN), me)), (Some(45.0), None));
}

/// `CCCreature::PersonalSpace` (0x006A21A0, the record there: 0x006A21A8 not taken) is the radius `SizeFromAprBase` (0x00748A40)
/// stored: apr_base's `PerSpace` as the cell holds it, a 0 too, and 0.6 where the row has none.
#[test]
fn personal_space_is_the_cell_as_stored() {
    assert_eq!(per_space_of(Some(&PLAIN), 3), 0.0);
    assert_eq!(per_space_of(Some(&PLAIN), 1), APPEARANCE_RADIUS);
    assert_eq!(APPEARANCE_RADIUS, 0.6);
}

/// `CSSubActionHandler::TurnToward` (0x007A51F0), each run: a way of no length is done (0x007A522A); within 1.0 degree (the
/// float at 0x00B596AC; 0x007A52C6 at the first run, 0x007A52D3, and 0x007A53F8 later) done; over it the effects' bit 2 fails
/// -8 (0x007A52F5, 0x007A5301) on every run, else it turns on. The way is the caller's each run (0x007A5345, `SetDesiredFacing`
/// and `SetMoveTarget` again), so a target that moves is followed. Its first-run flag (0x007A52C0) changes no answer; the
/// object that is no creature (0x007A531C, 0x007A543D) and the step of one not drawn (0x007A534E) are the host's.
#[test]
fn turn_toward_is_done_within_a_degree_and_fails_disabled_over_it() {
    let (mut w, area) = world();
    let me = armed(&mut w, area, 1, None);
    let held = armed(&mut w, area, 4, None);
    let disabled = Tables { flags: 2 };
    let run = |w: &mut World, c: u32, facing: f32, way: [f32; 3]| {
        let mut f = Functions::new(w);
        f.data = Some(&disabled);
        turn_toward_run(&mut f, c, way, facing)
    };
    let ahead = [0.0, 1.0, 0.0];
    assert_eq!(run(&mut w, me, -1.0, ahead), TurnRun::Done);
    assert_eq!(run(&mut w, me, -1.5, ahead), TurnRun::Turning);
    assert_eq!(run(&mut w, me, 90.0, [0.0; 3]), TurnRun::Done);
    assert_eq!(run(&mut w, held, -0.5, ahead), TurnRun::Done);
    assert_eq!(run(&mut w, held, -1.5, ahead), TurnRun::Disabled);
    // The target moved round to the left: the same facing is now off by 90 degrees.
    assert_eq!(run(&mut w, me, 0.0, [-1.0, 0.0, 0.0]), TurnRun::Turning);
    assert_eq!(TURN_DISABLED, -8);
}

/// `CSSubActionHandler::Swing` (0x007A87C0) tests its attacker on every run, the waits after the first too: no creature
/// (0x007A880B) or dead (0x007A8820) is -1, the effects' bit 4 (0x007A8830) -8; so a swing whose attacker is disabled mid-clip
/// ends there, its later blows never landing.
#[test]
fn swing_retests_its_attacker_every_run() {
    let (mut w, area) = world();
    let me = armed(&mut w, area, 1, None);
    let held = armed(&mut w, area, 4, None);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, [1.0, 0.0, 0.0]);
    let disabled = Tables { flags: 4 };
    let ask = |w: &mut World, c: u32| {
        let mut f = Functions::new(w);
        f.data = Some(&disabled);
        swing_run_failure(&f, c)
    };
    assert_eq!(ask(&mut w, me), None);
    assert_eq!(ask(&mut w, held), Some(-8));
    assert_eq!(ask(&mut w, chest), Some(-1));
    set_health(&mut w, me, 0.0);
    assert_eq!(ask(&mut w, me), Some(-1));
}

/// `CCCreature::MeleeRingSpot` (0x006A8EE0): an attacker id naming no creature (0x006A8EFC) claims nothing. The lift of the
/// attacker's own stamp around the claim (0x006A8F25, 0x006A8F30, 0x006A8F7D) is the host's walk grid's.
#[test]
fn melee_ring_spot_needs_its_attacker() {
    let (mut w, area) = world();
    let target = creature(&mut w, area, 1, [0.0; 3]);
    /// Fixture: an id no object has.
    const NO_CREATURE: u32 = 9999;
    assert!(melee_ring_spot(&mut Functions::new(&mut w), NO_CREATURE, target, true, &|_| Some(0.0)).is_none());
}

/// `ForScript_GetCreatureProperty` (0x0066CF60 under script command 738): the answer starts at -1.0 and is written only for a
/// creature (0x0066CFC3) and a kind of 1 to 4 (0x0066CFE9). A placeable, no object, or another kind answers -1.0.
#[test]
fn get_creature_property_0x0066cf60_answers_minus_one_unless_a_creature_and_a_kind_of_1_to_4() {
    use paragon_core::Value::{Float, Int, Object};
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    set_health(&mut w, c, 25.0);
    let placeable = w.add(paragon_core::ObjectType::Placeable, "p", "p", area, [2.0, 0.0, 0.0]);
    let ask = |w: &mut World, o: u32, kind: i32| {
        call(
            w,
            hero,
            GET_CREATURE_PROPERTY,
            &[Object(o), Int(paragon_core::HEALTH), Int(kind)],
        )
    };
    assert_eq!(ask(&mut w, c, 3), [Float(25.0)], "CURRENT of a creature");
    assert_eq!(ask(&mut w, placeable, 3), [Float(-1.0)]);
    assert_eq!(ask(&mut w, paragon_core::OBJECT_INVALID, 3), [Float(-1.0)]);
    assert_eq!(ask(&mut w, c, 0), [Float(-1.0)]);
    assert_eq!(ask(&mut w, c, 5), [Float(-1.0)]);
}

/// `ForScript_ApplyEffectOnObject` (0x0065CA20): only an object whose type byte is 6 (a creature), 10 (a placeable), 12 (an area of
/// effect) or 4 takes the effect (0x0065CAFB to 0x0065CB07); for another, an item here, it is freed and nothing is applied.
#[test]
fn apply_effect_on_object_0x0065ca20_drops_the_effect_for_a_target_of_another_type() {
    use paragon_core::Value::{Engine as E, Float, Int, Object};
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    let item = w.add(paragon_core::ObjectType::Item, "i", "i", area, [2.0, 0.0, 0.0]);
    let apply = |w: &mut World, target: u32| {
        let id = w.keep(paragon_core::EngineData::Effect(paragon_core::EffectData {
            kind: 1000,
            ..Default::default()
        }));
        let effect = E(paragon_core::Engine { kind: 0x13, id });
        // The duration type, the effect, the target, the duration, the creator, the ability.
        call(
            w,
            hero,
            ENGINE_APPLY_EFFECT_ON_OBJECT,
            &[Int(1), effect, Object(target), Float(0.0), Object(hero), Int(0)],
        );
    };
    apply(&mut w, item);
    assert!(w.get(item).unwrap().effects.is_empty());
    apply(&mut w, c);
    assert!(
        w.get(c).unwrap().effects.iter().any(|e| e.kind == 1000),
        "a creature takes it"
    );
}

/// `ForScript_SetTacticPresetID` (0x007ADB40): it stores the preset index and type (0x007ADCB4) and writes no dirty flag (+0xE4): a
/// creature whose tactics were changed since the last load stays dirty.
#[test]
fn set_tactic_preset_id_0x007adb40_leaves_the_dirty_flag_as_it_was() {
    use paragon_core::Value::Int;
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    paragon_core::restore_follower_state(&mut w, c, 1);
    call(
        &mut w,
        hero,
        ADD_TACTIC_PRESET_ID,
        &[paragon_core::Value::Object(c), Int(7)],
    );
    w.get_mut(c).unwrap().creature.tactic_dirty = true;
    call(
        &mut w,
        hero,
        SET_TACTIC_PRESET_ID,
        &[paragon_core::Value::Object(c), Int(7)],
    );
    let data = &w.get(c).unwrap().creature;
    assert_eq!(data.tactic_preset_type, 2);
    assert!(data.tactic_dirty, "no write to +0xE4");
}

/// `PartyTactics` ctor 0x007B1120 (0x007B1247: Dirty built as 0) and `PartyTactics::Load` 0x007AFBF0 (0x007AFDE0: the saved
/// custom lists fill the three slots the object has): a new party member's tactics are not dirty, and a save's custom lists
/// neither add slots nor remove them.
#[test]
fn party_tactics_ctor_0x007b1247_is_clean_and_load_0x007afde0_keeps_three_custom_slots() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    paragon_core::restore_follower_state(&mut w, c, 1);
    let fresh = paragon_core::tactics_of(&w, c).expect("a follower has tactics");
    assert!(!fresh.dirty, "Dirty 0 at 0x007B1247");
    assert_eq!(fresh.custom.len(), 3);
    for lists in [0, 2, 5] {
        let mut t = fresh.clone();
        t.custom = vec![Vec::new(); lists];
        assert!(paragon_core::restore_tactics(&mut w, c, t));
        assert_eq!(
            paragon_core::tactics_of(&w, c).unwrap().custom.len(),
            3,
            "{lists} saved lists"
        );
    }
}

/// `CSSubActionHandler::AimWait` (0x007A2410) with no object to aim at: the aim goes on at the sub-action's point only where
/// `Combat::LineOfSightToPoint` (0x0067C700, called at 0x007A252D) sees it, else -1 (0x007A2537), whatever the facing. The ray
/// it casts has both ends raised by 1.8 (0x0067C73A) and ignores no object; a shooter in no area (0x0067C713) never sees.
#[test]
fn aim_wait_0x007a2410_fails_an_unseen_point() {
    let (mut w, area) = world();
    let shooter = creature(&mut w, area, 0, [0.0; 3]);
    let point = [0.0, 5.0, 0.0];
    let run = |w: &World, sees: bool| {
        aim_wait_failure(
            w,
            shooter,
            OBJECT_INVALID,
            Some(point),
            0.0,
            || true,
            |ray| {
                assert_eq!(ray.from, [0.0, 0.0, 1.8]);
                assert_eq!(ray.to, [0.0, 5.0, 1.8]);
                sees
            },
        )
    };
    assert_eq!(run(&w, true), None, "a point seen, within the cone");
    assert_eq!(run(&w, false), Some(FAILED), "a point not seen");
    // Out of any area the sight is false without a ray cast.
    w.get_mut(shooter).unwrap().area = OBJECT_INVALID;
    let unseen = aim_wait_failure(
        &w,
        shooter,
        OBJECT_INVALID,
        Some(point),
        0.0,
        || true,
        |_| panic!("no ray"),
    );
    assert_eq!(unseen, Some(FAILED));
}

/// `CSSubActionHandler::AimWait` (0x007A2410) with no object and no point kept: `CDataArrays::GetVector` answers
/// the zero vector, which `ShotPending` (0x007A6490) gives an attack's aim, so the line of sight is asked of the origin (not
/// skipped), from the shooter, both ends raised 1.8.
#[test]
fn aim_wait_0x007a2410_tests_the_origin_where_no_point_is_kept() {
    let (mut w, area) = world();
    let shooter = creature(&mut w, area, 0, [0.0, 5.0, 0.0]);
    let got = aim_wait_failure(
        &w,
        shooter,
        OBJECT_INVALID,
        None,
        std::f32::consts::PI,
        || true,
        |ray| {
            assert_eq!(ray.to, [0.0, 0.0, 1.8]);
            false
        },
    );
    assert_eq!(got, Some(FAILED));
}

// An area of effect and the creatures in it: what a creature's placing does to the areas of effect attached to it (`CCCreature::ReattachAreasOfEffect` 0x006B3070).
mod aoe {
    use super::common::{creature, set_health, world};
    use paragon_core::script_commands::GET_CREATURES_IN_AOE;
    use paragon_core::{AoeData, Functions, ObjectType, World};

    /// An owner at the origin with a spherical area of effect of its own attached at `[0, 0, 0]`, the owner then standing at 10.
    fn owner_with_area_of_effect() -> (World, u32, u32) {
        let (mut w, area) = world();
        let owner = creature(&mut w, area, 0, [0.0; 3]);
        set_health(&mut w, owner, 10.0);
        let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, [0.0; 3]);
        w.get_mut(aoe).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius: 3.0,
            owner,
            ..AoeData::default()
        });
        w.get_mut(owner).unwrap().position = [10.0, 0.0, 0.0];
        (w, owner, aoe)
    }

    /// 0x006B3070: the attached areas of effect are carried to the creature's place only for a creature that is active (slot 0x6C,
    /// 0x006B3114) and alive (slot 0x1D0, 0x006B3131); an inactive or dead one's stay where they were.
    #[test]
    fn reattach_areas_of_effect_0x006b3070_carries_only_for_an_active_living_creature() {
        let (mut w, owner, aoe) = owner_with_area_of_effect();
        w.get_mut(owner).unwrap().active = false;
        Functions::new(&mut w).carry_attached(owner);
        assert_eq!(w.get(aoe).unwrap().position, [0.0; 3], "inactive");
        w.get_mut(owner).unwrap().active = true;
        set_health(&mut w, owner, 0.0);
        Functions::new(&mut w).carry_attached(owner);
        assert_eq!(w.get(aoe).unwrap().position, [0.0; 3], "dead");
        set_health(&mut w, owner, 10.0);
        Functions::new(&mut w).carry_attached(owner);
        assert_eq!(w.get(aoe).unwrap().position, [10.0, 0.0, 0.0]);
    }

    /// `CCCreature::RemoveFromArea` 0x006B6E60 (slot 0xFC, reached by a script's SetLocation to another area through
    /// `CCObject::SetLocation` 0x00696FB4): the creature's barks end (CALL 0x006B6E81), its movement path is cleared (CALL
    /// 0x006B6E93), and slot 0xFC of each area of effect it holds (CALL EAX at 0x006B6F32, `CCAreaOfEffectObject::RemoveFromArea`
    /// 0x007E5670) sends EXIT to the creatures listed in it and inside. A creature of no party goes through all of it.
    #[test]
    fn remove_from_area_0x006b6e60_ends_barks_clears_the_path_and_removes_its_areas_of_effect() {
        use paragon_core::conversation::BarkClear;
        /// Fixture: the health of the creature inside the area of effect, any above 0.
        const HEALTH: f32 = 10.0;
        let (mut w, owner, aoe) = owner_with_area_of_effect();
        let area = w.get(aoe).unwrap().area;
        let inside = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
        set_health(&mut w, inside, HEALTH);
        paragon_core::enter_regions(&mut w, inside, vec![aoe]);
        assert!(w.get(inside).unwrap().creature.regions.contains(&aoe));
        let elsewhere = w.add(ObjectType::Area, "", "", paragon_core::OBJECT_INVALID, [0.0; 3]);
        Functions::new(&mut w).set_location(owner, elsewhere, [0.0; 3], None);
        assert!(w.bark_clears.contains(&BarkClear::of(owner, true)));
        assert_eq!(w.path_clears, [owner]);
        // CALL 0x006B6F52: `ResetRootMotion` (0x006A2150), the host's to carry out for the creature.
        assert_eq!(
            w.sync_requests,
            [paragon_core::animation::sync_align::SyncRequest::ResetRootMotion(owner)]
        );
        assert!(
            !w.get(inside).unwrap().creature.regions.contains(&aoe),
            "the creature inside the area of effect is taken off its list, with EXIT"
        );
    }

    /// 0x007E5E90 `CCAreaOfEffectObject::GetCreaturesInside` walks the area's +0x680 list by index: the creatures in the
    /// order they joined the area (0x00682420 pushes), not in id order; one that left and came back is last.
    #[test]
    fn get_creatures_inside_0x007e5e90_lists_in_the_order_the_creatures_joined_the_area() {
        use paragon_core::Value;
        let (mut w, area) = world();
        let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, [0.0; 3]);
        w.get_mut(aoe).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius: 3.0,
            ..AoeData::default()
        });
        let first = creature(&mut w, area, 0, [0.0; 3]);
        let second = creature(&mut w, area, 0, [0.0; 3]);
        let elsewhere = w.add(ObjectType::Area, "", "", paragon_core::OBJECT_INVALID, [0.0; 3]);
        paragon_core::add_to_object_lists(&mut w, first, elsewhere);
        paragon_core::add_to_object_lists(&mut w, first, area);
        for c in [first, second] {
            paragon_core::enter_regions(&mut w, c, vec![aoe]);
        }
        let inside = super::common::call(&mut w, first, GET_CREATURES_IN_AOE, &[Value::Object(aoe)]);
        assert_eq!(
            inside,
            [Value::Array(0x43, vec![Value::Object(second), Value::Object(first)])]
        );
    }

    /// 0x006969F0 `CCObject::MoveLinkedObjects`, called by `OnPositionChanged` at 0x00697AE3 for any position change:
    /// an attached area of effect follows a creature that walked, active or not, with no jump or area change.
    #[test]
    fn move_linked_objects_0x006969f0_carries_attached_with_every_position_change() {
        let (mut w, owner, aoe) = owner_with_area_of_effect();
        w.get_mut(owner).unwrap().active = false;
        paragon_core::creatures_moved(&mut w);
        assert_eq!(w.get(aoe).unwrap().position, [10.0, 0.0, 0.0]);
    }
}

/// `EffectsManager::ApplyAreaOfEffect` (0x007A0230, 0x007A04BA): the effect's creator stays on the area of effect when no
/// object has that id (a caster since destroyed); only a creator found that is not a CCObject (an area) is reset to -1.
#[test]
fn apply_area_of_effect_0x007a0230_keeps_a_creator_no_object_has() {
    use paragon_core::Value::{Engine as E, Float, Int, Object};
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    let apply = |w: &mut World, creator: u32| {
        let id = w.keep(paragon_core::EngineData::Effect(paragon_core::EffectData {
            kind: 5,
            creator,
            ..Default::default()
        }));
        let effect = E(paragon_core::Engine { kind: 0x13, id });
        call(
            w,
            hero,
            ENGINE_APPLY_EFFECT_ON_OBJECT,
            &[Int(1), effect, Object(c), Float(0.0), Object(creator), Int(0)],
        );
        let ids = w.ids();
        ids.into_iter()
            .find_map(|i| w.get(i).and_then(|o| o.aoe.as_ref()).map(|a| a.creator))
            .expect("an area of effect was made")
    };
    let gone = 0x7ffe_0001;
    assert_eq!(apply(&mut w, gone), gone, "no such object: the id stays");
}

/// `Commands::AttackEnd` (0x00746B30): the pause is played only for a ranged weapon's attacker and only when the command's status
/// is not successful (the handler's +0x50 is 1).
#[test]
fn attack_end_pauses_a_ranged_attacker_unless_it_succeeded() {
    assert!(attack_end(FAILED, true));
    assert!(attack_end(TURN_DISABLED, true));
    assert!(!attack_end(SUCCESSFUL, true), "status 1 skips the pause");
    assert!(!attack_end(FAILED, false), "a melee attacker plays nothing");
}

/// `ScriptCommand::SETMAXHEALTH` 0x0065A330 on a creature is `CCCreature::SetHealth` 0x006AB5B0: the health property's own `SetCurrent`
/// (slot +0x2C, 0x0079C8D0), not `CCCreatureStats::SetCurrent` 0x0071B320, so `NotifyPropertyChanged` does not run and a health set to
/// 0 is no death (no death effect); `SetCreatureProperty` (0x00669890), which does notify with its flag 1, kills.
#[test]
fn set_max_health_0x0065a330_does_not_notify_a_health_change_as_set_creature_property_does() {
    use paragon_core::Value::{Float, Int, Object};
    use paragon_core::script_commands::{SET_CREATURE_PROPERTY, SET_MAX_HEALTH};
    /// Fixture: `PROPERTY_VALUE_CURRENT`, the value kind of a depletable's current.
    const CURRENT: i32 = 3;
    /// Fixture: health before.
    const HEALTH_BEFORE: f32 = 25.0;
    const QUIET_AT: [f32; 3] = [1.0, 0.0, 0.0];
    /// Fixture: killed at.
    const KILLED_AT: [f32; 3] = [2.0, 0.0, 0.0];
    let (mut w, area) = world();
    let hero = w.hero();
    let quiet = creature(&mut w, area, 0, QUIET_AT);
    set_health(&mut w, quiet, HEALTH_BEFORE);
    call(&mut w, hero, SET_MAX_HEALTH, &[Object(quiet), Int(0)]);
    assert_eq!(w.health_of(quiet), 0);
    assert!(
        w.get(quiet).unwrap().effects.is_empty(),
        "no OnHealthChanged: no death effect"
    );
    let killed = creature(&mut w, area, 0, KILLED_AT);
    set_health(&mut w, killed, HEALTH_BEFORE);
    call(
        &mut w,
        hero,
        SET_CREATURE_PROPERTY,
        &[Object(killed), Int(paragon_core::HEALTH), Float(0.0), Int(CURRENT)],
    );
    assert_eq!(w.health_of(killed), 0);
    assert!(
        !w.get(killed).unwrap().effects.is_empty(),
        "SetCreatureProperty notifies: the death effect"
    );
}

/// `CCCreature::FindDeathblowSyncPlacement` 0x006A3780: the spot is the target's position plus `Distance` along its orientation turned
/// by `FromYawPitchRoll(-AngleTarg, 0, 0)` (0x006A37A5), the engine's quaternion turn: AngleTarg 90 puts a target looking along +y's spot
/// along +x, and a spot over 1.5 m from the attacker (`s_deathblowSyncMaxDistance`, 0x00C02208) is none.
#[test]
fn find_deathblow_sync_placement_0x006a3780_turns_the_orientation_by_minus_angle_targ() {
    use paragon_core::animation::quat::Quat;
    use paragon_core::{SyncRow, deathblow_position};
    /// Fixture: angle targ.
    const ANGLE_TARG: f32 = 90.0;
    /// Fixture: tolerance.
    const TOLERANCE: f32 = 1e-5;
    /// Fixture: attacker radius.
    const ATTACKER_RADIUS: f32 = 0.5;
    const EAST: [f32; 3] = [1.0, 0.0, 0.0];
    const WEST: [f32; 3] = [-1.0, 0.0, 0.0];
    const NORTH: [f32; 3] = [0.0, 1.0, 0.0];
    let row = SyncRow {
        percentage: 1.0,
        distance: 1.0,
        angle_targ: ANGLE_TARG,
    };
    let rows = [Some(row), None, None, None, None];
    let expected = Quat::from_yaw_pitch_roll(-ANGLE_TARG, 0.0, 0.0).rotate(NORTH);
    assert!(
        (expected[0] - 1.0).abs() < TOLERANCE && expected[1].abs() < TOLERANCE,
        "{expected:?}"
    );
    assert_eq!(deathblow_position(EAST, ATTACKER_RADIUS, [0.0; 3], NORTH, rows), 1);
    assert_eq!(deathblow_position(WEST, ATTACKER_RADIUS, [0.0; 3], NORTH, rows), 0);
}

/// A dual wielder's off-hand swing (its swing record's off hand alone attacking) lands at its clip's "|Left" impact with the
/// off hand's result: `CCCreature::OnAnimEventAttackImpact` (0x006A6230) raises the off-hand record for an event whose
/// string has "Left", the main hand's otherwise. The impacts are the events of the clip played (mh_c.dw_atk_v3.evt's event 1
/// at 0.7 s says "|Left"), not those of another arrangement's clip for the same row, whose plain impact would raise the
/// main hand's empty record and strike nothing (#429: Daveth's drawn off-hand swings).
#[test]
fn an_off_hand_swing_strikes_with_its_off_hand_at_its_clips_left_impact() {
    use paragon_core::swing::{SwingEvents, swing_impacts};
    /// Fixture: the result of the off hand's roll, a hit (COMBAT_RESULT_HIT).
    const HIT: i32 = 1;
    /// Fixture: the swing's target.
    const TARGET: u32 = 7;
    /// Fixture: the impact event of mh_c.dw_atk_v3.evt (id 1, 0.7 s, "|Left").
    const DW_LEFT_IMPACT: (u32, f64, &str) = (1, 0.7, "|Left");
    let swing = paragon_core::Swing {
        hands: [
            paragon_core::Hand::default(),
            paragon_core::Hand {
                result: HIT,
                target: TARGET,
                effect: 0,
            },
        ],
        duration: None,
        aim_loop: None,
        left: true,
    };
    let events = SwingEvents::of([DW_LEFT_IMPACT]);
    let impacts = swing_impacts(Some(&events), 0.0, 1.0, 1.0);
    assert_eq!(impacts.len(), 1);
    let blow = swing.of_hand(impacts[0].hand.expect("an impact of its clip names its hand"));
    assert_eq!(blow.hands[1].result, HIT, "the off hand's record strikes");
    assert_eq!(blow.hands[0].result, 0);
}
