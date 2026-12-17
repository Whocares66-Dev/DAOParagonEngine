//! The creature's requirements: its model's load and its gore (`CCCreature::OnCreated`, `OnModelLoaded`, the gore level
//! the model's threshold is given and the depths the shaders read it at).

use super::*;
use crate::world::creature::gore::{body_depth, face_depth, tag, threshold};
use crate::world::creature::model_loaded::{MODEL_LEVEL_SWAPPED, MODEL_LOADED, on_created, on_model_loaded};

/// The model callback `OnModelLoadedCallback` gives `c` in `mode`.
fn model_callback(w: &mut World, c: u32, mode: i32) {
    on_model_loaded(&mut crate::scripting::delivery::functions(w).game, c, mode);
}

/// The innate interactive effects (type 2) `c` holds, valid.
fn interactive_effects(w: &World, c: u32) -> usize {
    w.effects(c)
        .unwrap()
        .iter()
        .filter(|e| e.kind == 2 && e.duration_type == crate::game::effects::DURATION_INNATE && !e.invalid)
        .count()
}

/// When the creature's model is first loaded, the creature shall immediately give its statue byte to SetIsStatue: a
/// statue's commands hard-cleared, a non-statue's kept, the change filed for the host. [OnModelLoaded 0x006C04C0:
/// 0x006C0621, 0x006C062B; SetIsStatue 0x0069F4A0]
#[test]
fn the_model_load_gives_the_statue_byte_to_set_is_statue() {
    struct Row {
        case: &'static str,
        statue: i32,
        template_drawn: bool,
        commands_left: usize,
        drawn: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a statue: its commands cleared", statue: 1, template_drawn: false, commands_left: 0, drawn: false },
        Row { case: "not a statue: its commands kept", statue: 0, template_drawn: false, commands_left: 1, drawn: false },
        Row { case: "a statue whose template is drawn: drawn, then a statue", statue: 1, template_drawn: true, commands_left: 0, drawn: true },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        arm(&mut w, c, 0, false, false, row.template_drawn);
        template_field(&mut w, c, "creature.statue.is_statue", row.statue);
        queue_command(&mut w, c, crate::game::commands::SHEATHING);
        model_callback(&mut w, c, MODEL_LOADED);
        assert_eq!(w.orders(c).unwrap().commands.len(), row.commands_left, "{}", row.case);
        assert_eq!(w.creature_data(c).combat.weapons_drawn(), row.drawn, "{}", row.case);
        assert_eq!(statues_told(&w), [(c, row.statue != 0)], "{}", row.case);
    }
}

/// When a creature is made a statue, its movement speed multiplier shall be set to 0, and made a creature again, to 1,
/// whatever its movement rate effects made it: the statue stands where it is ordered to move, and a thaw ends a haste's
/// or a slow's product. [SetIsStatue 0x0069F4A0: SetMovementSpeedMultiplier 0x006A3700 at 0x0069F500, 0x0069F524]
#[test]
fn a_statue_moves_at_speed_0_and_a_thawed_creature_at_1() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.creature_data_mut(c).speed_multiplier = Some(1.5);
    crate::world::creature::setters::set_is_statue(&mut w, &crate::game::NoTables, c, true);
    assert_eq!(w.creature_data(c).speed_multiplier, Some(0.0), "a statue");
    crate::world::creature::setters::set_is_statue(&mut w, &crate::game::NoTables, c, false);
    assert_eq!(w.creature_data(c).speed_multiplier, Some(1.0), "a creature again");
}

/// Status as read by the quickbar for three known talents, two of which are active when the model loads.
fn mode_statuses_after_load(stale: bool) -> [i32; 3] {
    use crate::game::abilities::held::AbilityType;
    use crate::game::combat::modal::{is_mode_on, set_ability_gui_status};

    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let mut tables = crate::test_support::TableRows::default();
    for id in [10, 20, 30] {
        tables = tables.int(crate::tables::abi_base::ID, "AbilityType", id, 1);
        w.abilities_mut(c).unwrap().give(AbilityType::Talent, id);
    }
    crate::gui::quickbar::ensure_party_data(&mut w, c);
    w.creature_data_mut(c).modal = vec![10, 20];
    if stale {
        for id in [10, 20] {
            set_ability_gui_status(&mut w, &tables, c, id, 0);
        }
    }
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = &tables;
    on_model_loaded(&mut f.game, c, MODEL_LOADED);
    [10, 20, 30].map(|id| is_mode_on(&w, &tables, c, id))
}

/// OnModelLoaded (0x006C04C0) sets the active modes' Status to 1 through SetAbilityGuiAttribute (0x00719A40).
#[test]
fn the_model_load_shows_each_active_mode_as_on() {
    assert_eq!(mode_statuses_after_load(false), [1, 1, 0]);
}

/// The loop at 0x006C05E0 writes every active instance even when its previous Status was off.
#[test]
fn the_model_load_restores_active_modes_over_stale_statuses() {
    assert_eq!(mode_statuses_after_load(true), [1, 1, 0]);
}

/// When a model of another level of detail takes over (mode 1), the creature shall immediately refresh its synced
/// partner's alignment record bound to it, then its own, from the hooks the host has now. [OnModelLoaded 0x006C04C0:
/// 0x006C06B9; SyncAlign::RefreshWithPartner 0x007C1A60]
#[test]
fn a_level_swap_refreshes_the_synced_partners_record_and_its_own() {
    use crate::animation::sync_align::{HOOK_ID, attach_record};
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, Vec3::ZERO);
    let b = creature(&mut w, area, 0, Vec3::ZERO);
    // a's record bound to b, then b's bound to a, both made before either model has its hook.
    w.sync_bind(a, b);
    attach_record(&mut w, a, true);
    w.sync_bind(b, a);
    attach_record(&mut w, b, false);
    let slot = |w: &World, o: u32| w.sync_align(o).and_then(|s| s.record()).and_then(|r| r.a);
    for c in [a, b] {
        w.model_state_mut(c).unwrap().posed.crust_nodes = vec![(HOOK_ID, Vec3::ZERO)];
    }
    model_callback(&mut w, b, MODEL_LEVEL_SWAPPED);
    assert_eq!(slot(&w, a), Some(HOOK_ID as u32), "the partner's record, bound to b");
    assert_eq!(slot(&w, b), Some(HOOK_ID as u32), "its own");
}

/// When a model callback runs, the creature shall immediately do only its mode's steps (0 the weapons and statue, 1 the
/// stealth and alignment), and nothing for another mode or an object not a creature. [OnModelLoadedCallback 0x006C13B0:
/// 0x006C13BB; OnModelLoaded 0x006C04C0: 0x006C0509, 0x006C0635, 0x006C0638]
#[test]
fn a_model_callback_does_its_modes_steps_alone() {
    struct Row {
        case: &'static str,
        is_creature: bool,
        mode: i32,
        drawn: bool,
        statue_filed: bool,
        stealth_due: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "mode 0: no stealth due", is_creature: true, mode: MODEL_LOADED, drawn: true, statue_filed: true, stealth_due: false },
        Row { case: "mode 1: no re-check, no statue", is_creature: true, mode: MODEL_LEVEL_SWAPPED, drawn: false, statue_filed: false, stealth_due: true },
        Row { case: "mode 2: nothing", is_creature: true, mode: 2, drawn: false, statue_filed: false, stealth_due: false },
        Row { case: "a placeable, mode 0: nothing", is_creature: false, mode: MODEL_LOADED, drawn: false, statue_filed: false, stealth_due: false },
        Row { case: "a placeable, mode 1: nothing", is_creature: false, mode: MODEL_LEVEL_SWAPPED, drawn: false, statue_filed: false, stealth_due: false },
    ];
    for row in rows {
        let (mut w, area) = world();
        let o = if row.is_creature {
            creature(&mut w, area, 0, Vec3::ZERO)
        } else {
            placeable(&mut w, area, Vec3::ZERO)
        };
        arm(&mut w, o, 0, false, false, true);
        template_field(&mut w, o, "creature.statue.is_statue", 1);
        model_callback(&mut w, o, row.mode);
        let x = w.creature(o);
        assert_eq!(x.is_some_and(|c| c.combat.weapons_drawn()), row.drawn, "{}", row.case);
        assert_eq!(!statues_told(&w).is_empty(), row.statue_filed, "{}", row.case);
        assert_eq!(
            x.is_some_and(|c| c.timers.stealth_dirty),
            row.stealth_due,
            "{}",
            row.case
        );
    }
    let (mut w, area) = world();
    let none = gone(&mut w, area);
    for mode in [MODEL_LOADED, MODEL_LEVEL_SWAPPED] {
        model_callback(&mut w, none, mode);
    }
    assert!(statues_told(&w).is_empty(), "no object: nothing");
}

/// When a creature's load ends, the creature shall immediately set its controller's interaction count to 0 (excluded
/// from others' sweeps) if its PHYSICS_DISABLED local is not 0, and leave it at 1 otherwise. [OnCreated 0x006C2010:
/// 0x006C2052, 0x006C2067, 0x006C206E, 0x006C2074; SetControllerInteractionCount 0x0069EBB0; constructor 0x006B9ED0]
#[test]
fn the_load_end_excludes_a_physics_disabled_creatures_controller() {
    use crate::ai::movement::{controller_included, interaction_count};
    struct Row {
        case: &'static str,
        local: Option<i32>,
        count: i32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "1", local: Some(1), count: 0 },
        Row { case: "2: any value but 0", local: Some(2), count: 0 },
        Row { case: "-1", local: Some(-1), count: 0 },
        Row { case: "0", local: Some(0), count: 1 },
        Row { case: "no such local", local: None, count: 1 },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        if let Some(v) = row.local {
            local_int(&mut w, c, crate::gui::PHYSICS_DISABLED, v);
        }
        // The fixture's health transition has already made a capsule and refreshed its flag
        // (OnRevive 0x006B3690, CreatePhysicsController 0x006B1ED0).
        let before = w.creature_data(c).controller.included;
        on_created(&mut crate::scripting::delivery::functions(&mut w).game, c);
        assert_eq!(interaction_count(&w, c), row.count, "{}", row.case);
        if row.count == 0 {
            assert!(!controller_included(&w, c), "{}", row.case);
        } else {
            assert_eq!(
                w.creature_data(c).controller.included,
                before,
                "{}: no flag written",
                row.case
            );
            assert!(controller_included(&w, c), "{}", row.case);
        }
    }
}

/// When a creature saved dead ends its load with a valid death effect on top, the creature shall immediately get one
/// innate interactive marker (type 2) if it has loot to show; with no such death on top, none. [OnCreated 0x006C2010:
/// 0x006C2122, 0x006C2129, 0x006C212D; HasTopDeathEffect 0x0079F4A0: 0x0079F4C0; AddInteractiveEffect 0x0069B900, its
/// slot 0x94 ShouldShowInteractiveEffect 0x006BA840]
#[test]
fn the_load_end_marks_a_body_restored_dead() {
    struct Row {
        case: &'static str,
        death_on_top: Option<bool>,
        loot: bool,
        marked: usize,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a valid death on top, loot", death_on_top: Some(false), loot: true, marked: 1 },
        Row { case: "a valid death on top, no loot to show", death_on_top: Some(false), loot: false, marked: 0 },
        Row { case: "an invalid death on top", death_on_top: Some(true), loot: true, marked: 0 },
        Row { case: "no death effect", death_on_top: None, loot: true, marked: 0 },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        load_current(&mut w, c, HEALTH, 0.0);
        if row.loot {
            w.set_money(c, 1);
        }
        if let Some(invalid) = row.death_on_top {
            let death = crate::game::effects::EffectData {
                duration_type: crate::game::effects::DURATION_DEATH,
                invalid,
                ..Default::default()
            };
            give_effect(&mut w, c, death);
        }
        on_created(&mut crate::scripting::delivery::functions(&mut w).game, c);
        assert_eq!(interactive_effects(&w, c), row.marked, "{}", row.case);
    }
}

/// When a script asks a creature's gore level, the creature shall immediately answer its appearance's gore as stored,
/// unclamped, with the ShowGore option on, and 0.0 with it off. [ForScript_GetCreatureGoreLevel 0x00748520: 0x00748539,
/// 0x0074853B, 0x0074853F; SetModelGoreThreshold 0x006B1BC0: 0x006B1C8D]
#[test]
fn the_gore_level_is_the_stored_gore_with_the_option_on() {
    struct Row {
        case: &'static str,
        show_gore: bool,
        stored: f32,
        answer: f32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "on", show_gore: true, stored: 0.75, answer: 0.75 },
        Row { case: "on, none", show_gore: true, stored: 0.0, answer: 0.0 },
        Row { case: "on, past 1", show_gore: true, stored: 1.5, answer: 1.5 },
        Row { case: "on, past 1 again", show_gore: true, stored: 2.0, answer: 2.0 },
        Row { case: "on, below 0", show_gore: true, stored: -0.25, answer: -0.25 },
        Row { case: "off", show_gore: false, stored: 0.75, answer: 0.0 },
        Row { case: "off, 1", show_gore: false, stored: 1.0, answer: 0.0 },
        Row { case: "off, below 0", show_gore: false, stored: -0.25, answer: 0.0 },
        Row { case: "off, none", show_gore: false, stored: 0.0, answer: 0.0 },
    ];
    for row in rows {
        assert_eq!(threshold(row.show_gore, row.stored), row.answer, "{}", row.case);
    }
}

/// When a gore threshold reaches the model, the creature shall immediately tag its meshes with the body's depth (0, or
/// 1/3 + 2/3 of the threshold held at 0.3) and the face's (held at 0.2), to a 16-bit step. [the body families' `min
/// r0.x, c29.x, 0.3` and `lrp r0.x, 0.3333, 1, w`, the faces' `min r0.w, c49.x, 0.2`; SetModelGoreThreshold 0x006B1BC0]
#[test]
fn the_gore_tag_holds_the_body_and_face_depths() {
    /// One step of a 16-bit unorm, the tag's resolution.
    const STEP: f32 = 1.0 / 65535.0;
    struct Row {
        case: &'static str,
        threshold: f32,
        body: f32,
        face: f32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "none", threshold: 0.0, body: 0.0, face: 0.0 },
        Row { case: "below 0", threshold: -1.0, body: 0.0, face: 0.0 },
        Row { case: "0.1", threshold: 0.1, body: 0.4, face: 0.1 },
        Row { case: "0.15", threshold: 0.15, body: 0.433_333_34, face: 0.15 },
        Row { case: "at the face's cap", threshold: 0.2, body: 0.466_666_67, face: 0.2 },
        Row { case: "at the body's cap", threshold: 0.3, body: 0.533_333_36, face: 0.2 },
        Row { case: "0.7", threshold: 0.7, body: 0.533_333_36, face: 0.2 },
        Row { case: "1", threshold: 1.0, body: 0.533_333_36, face: 0.2 },
        Row { case: "5", threshold: 5.0, body: 0.533_333_36, face: 0.2 },
    ];
    for row in rows {
        let t = tag(row.threshold);
        let (body, face) = ((t & 0xffff) as f32 / 65535.0, (t >> 16) as f32 / 65535.0);
        assert!((body - row.body).abs() <= STEP, "{}: body {body}", row.case);
        assert!((face - row.face).abs() <= STEP, "{}: face {face}", row.case);
        assert!((body_depth(row.threshold) - row.body).abs() <= STEP, "{}", row.case);
        assert!((face_depth(row.threshold) - row.face).abs() <= STEP, "{}", row.case);
    }
    assert_eq!(tag(0.0), 0, "no gore is a zero tag");
}
