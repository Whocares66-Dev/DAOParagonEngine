//! `CCCreature::OnCreated` and `OnModelLoaded`.

use crate::scripting::commands::Functions;
use crate::world::creature::drawn_weapons::recheck_instant;
use crate::world::creature::setters::set_is_statue;
use crate::world::state::object::ObjectType;

/// The mode `AnimBase::OnModelActivated` (0x00A5D660) hands the creature's callback for its model's first activation, the model
/// just added to the scene (0x00A5D66B): `CCCreature::OnModelLoaded`'s test against 0 (`CMP EAX, EBX` with EBX 0, 0x006C0509).
pub const MODEL_LOADED: i32 = 0;
/// The mode for a model of another level of detail taking over (`AnimModelLods::ActivatePendingModel` 0x00A68910, 0x00A5D6AC):
/// `OnModelLoaded`'s `CMP EAX, 0x1` (0x006C0635).
pub const MODEL_LEVEL_SWAPPED: i32 = 1;

/// `CCCreature::OnCreated` (0x006C2010), a creature's last step of its load, in its order:
/// - a creature whose local `PHYSICS_DISABLED` (the well-known variable 11, key {0, 0xB} at 0x006C2052; absent is 0) is not
///   0 has its controller interaction count set to 0 (`SetControllerInteractionCount` 0x0069EBB0, 0x006C2074): its controller
///   is EXCLUDEd, met by no other's sweep;
/// - the mover's appearance type (0x00A63D10) and the module's tag slot (`CCModule::SetNamedSlot` 0x00602650) are the host's;
/// - its appearance loaded (`LoadAppearance(appearance, struct, 0, 1)` 0x006C1E00 -> `SetAppearance` 0x006C1400), whose model's
///   first activation runs [`on_model_loaded`] in [`MODEL_LOADED`];
/// - the twitch countdown's first roll (`ResetTwitchCountdown` 0x006C2118, its initial
///   [`crate::animation::idle_twitch::load_offset_ms`]) is drawn at the creature's first twitch pass ([`crate::animation::idle_twitch::update`]),
///   where the creature has no countdown yet (`World::twitch_countdowns`; `EndShared`'s reset waits there too,
///   `World::twitch_resets`): the hostility to the controlled creature and the game mode are read then, not here;
/// - a creature whose top effect is a valid death one (`SEffectsHolder::HasTopDeathEffect(0)` 0x0079F4A0, 0x006C2122: a dead
///   creature restored from a save) gets the interactive effect (`CCObject::AddInteractiveEffect` 0x0069B900, 0x006C212D), the
///   shimmer of a body that holds loot.
///
/// Left: the debug name `"(%u)%ls"` of the id and tag handed to slot +0x70 (0x006C2183), which no rule reads, and slot +0x64's
/// call (0x006C218C), whose answer is dropped.
pub fn on_created(f: &mut Functions, creature: u32) {
    let disabled = f
        .world
        .get(creature)
        .is_some_and(|o| o.locals.ints.get(crate::gui::PHYSICS_DISABLED).is_some_and(|&v| v != 0));
    if disabled {
        crate::ai::movement::set_controller_interaction_count(f.world, creature, 0); // CALL 0x0069EBB0 at 0x006C2074
    }
    on_model_loaded(f, creature, MODEL_LOADED); // LoadAppearance 0x006C1E00 at 0x006C20CD
    if f.world
        .get(creature)
        .is_some_and(|o| crate::game::effects::death::has_top_death_effect(o, false))
    {
        f.add_marker(creature); // CALL 0x0069B900 at 0x006C212D
    }
}

/// `CCCreature::OnModelLoaded` (0x006C04C0), the callback `SetAppearance` (0x006C1400) hangs on every creature's model
/// (0x006C1565; `BuildModel` 0x006BDC70 hangs it again for a combat humanoid, 0x006BDD8E) and `OnModelActivated` calls through
/// `OnModelLoadedCallback` (0x006C13B0, `GetCreatureById`: a creature alone). A creature is made with its appearance waiting
/// (`OnCreated` 0x006C2010 -> `LoadAppearance(appearance, struct, 0, 1)` at 0x006C20CD, +0x7BC set at 0x006C1625), so the first
/// mode's whole body runs once for each creature at its load; the cut-offs for no model (0x006C0513) and no appearance waiting
/// (0x006C053E) belong to the deferred load, which Paragon does not have.
///
/// - [`MODEL_LOADED`]: the model's place, facing and head parts, the build of the appearance waiting (+0x7BC) and the model's
///   shown state (slot 0x140 with `IsActive`) are the host's. Each mode in the stats' list is told to
///   the interface as on (`SetAbilityGuiAttribute(mode, 1)`, 0x006C060A), which
///   [`CreatureData::ability_status`](crate::game::combat::CreatureData::ability_status) answers for a mode with no other record. Then
///   the weapons drawn at once with no clip where the template says so (`RecheckWeaponsDrawn(1, 0)` 0x006A8580, 0x006C061C,
///   [`recheck_instant`]) and the statue byte (+0xC94) given again to `SetIsStatue` (0x0069F4A0, 0x006C062B, [`set_is_statue`]).
/// - [`MODEL_LEVEL_SWAPPED`]: the head's morph on a near model (`GetModelLodLevel` below 2, 0x006C0647) is the host's; then the
///   synced-kill alignment refreshed with its partner's (`SyncAlign::RefreshWithPartner` 0x007C1A60, 0x006C06B9,
///   [`crate::animation::sync_align::refresh_with_partner`]) and the hand items' stealth made due again (+0x7F8 = 1, 0x006C06BE).
///
/// Either way the fade is applied to the model (`ApplyFade(1)` 0x00695080, 0x006C06C9), the host's drawing of
/// [`crate::game::combat::decay::CorpseDecay::fade`]. Any other mode does nothing more.
pub fn on_model_loaded(f: &mut Functions<'_>, creature: u32, mode: i32) {
    if !f.world.get(creature).is_some_and(|o| o.kind == ObjectType::Creature) {
        return;
    }
    match mode {
        MODEL_LOADED => {
            crate::game::combat::melee_ring::create_melee_rings(f, creature); // CALL 0x006AC2A0 at 0x006C058E
            let world = &mut *f.world;
            let Some(o) = world.get_mut(creature) else { return };
            recheck_instant(o, false); // CALL 0x006A8580 at 0x006C061C
            let statue = o.state.get("statue").copied().unwrap_or(0) != 0; // MOVZX EAX, byte [ESI + 0xC94]
            set_is_statue(world, creature, statue); // CALL 0x0069F4A0 at 0x006C062B
        }
        MODEL_LEVEL_SWAPPED => {
            crate::animation::sync_align::refresh_with_partner(f.world, creature); // CALL 0x007C1A60 at 0x006C06B9
            if let Some(o) = f.world.get_mut(creature) {
                o.creature.timers.stealth_dirty = true; // MOV byte [ESI + 0x7F8], 1 at 0x006C06BE
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::creature::tests_support::created;
    use crate::world::creature::tests_support::loaded_creature;
    use crate::world::state::object::ObjectType;

    /// `OnModelLoadedCallback` (0x006C13B0) finds a creature only (`GetCreatureById`, 0x006C13BB): a placeable with a drawn
    /// template and the statue byte, and an id with no object, are left as they were in every mode.
    #[test]
    fn on_model_loaded_answers_a_creature_alone() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        w.get_mut(p).unwrap().creature.combat.set_keeps_weapons_drawn(true);
        w.get_mut(p).unwrap().state.insert("statue", 1);
        for mode in [super::MODEL_LOADED, super::MODEL_LEVEL_SWAPPED] {
            super::on_model_loaded(&mut crate::scripting::commands::Functions::new(&mut w), p, mode);
            super::on_model_loaded(&mut crate::scripting::commands::Functions::new(&mut w), 999_999, mode);
        }
        let o = w.get(p).unwrap();
        assert!(!o.creature.combat.main_hand_drawn() && !o.creature.combat.off_hand_drawn());
        assert!(!o.creature.timers.stealth_dirty);
        assert!(w.statues.is_empty());
    }

    /// 0x006C2052-0x006C2074: a PHYSICS_DISABLED local that is not 0 sets the controller interaction count to 0, so the
    /// controller is EXCLUDEd; any value but 0 counts (`TEST EAX, EAX; SETNZ` at 0x006C2067).
    #[test]
    fn on_created_0x006c2010_physics_disabled_excludes_the_controller() {
        for value in [1, 2, -1] {
            let (mut w, c) = loaded_creature();
            w.get_mut(c)
                .unwrap()
                .locals
                .set_int(crate::gui::PHYSICS_DISABLED, value);
            created(&mut w, c);
            let o = w.get(c).unwrap();
            assert_eq!(crate::ai::movement::interaction_count(o), 0, "{value}");
            assert!(!crate::ai::movement::controller_included(o), "{value}");
        }
    }

    /// 0x006C206E: PHYSICS_DISABLED 0, or no such local (`ForScript_GetLocalInt` 0x00702E90 answers 0), leaves the count at the
    /// constructor's 1 and writes no flag.
    #[test]
    fn on_created_0x006c2010_no_physics_disabled_keeps_the_count() {
        for value in [Some(0), None] {
            let (mut w, c) = loaded_creature();
            if let Some(v) = value {
                w.get_mut(c).unwrap().locals.set_int(crate::gui::PHYSICS_DISABLED, v);
            }
            created(&mut w, c);
            let o = w.get(c).unwrap();
            assert_eq!(
                crate::ai::movement::interaction_count(o),
                crate::ai::movement::INITIAL_INTERACTION_COUNT,
                "{value:?}"
            );
            assert!(
                !o.state.contains_key(crate::ai::movement::CONTROLLER_INCLUDED),
                "{value:?}"
            );
        }
    }

    /// A dead creature with loot (money 1), interactive by default.
    fn dead_with_loot() -> (World, u32) {
        let (mut w, c) = loaded_creature();
        crate::test_support::set_health(&mut w, c, 0.0);
        w.set_money(c, 1);
        (w, c)
    }

    fn interactive_effects(w: &World, c: u32) -> usize {
        w.get(c)
            .unwrap()
            .effects
            .iter()
            .filter(|e| e.kind == 2 && e.duration_type == crate::game::effects::DURATION_INNATE && !e.invalid)
            .count()
    }

    /// 0x006C2122-0x006C212D: a creature whose top effect is a valid death one (`HasTopDeathEffect(0)` 0x0079F4A0) gets the
    /// innate type 2 effect (`AddInteractiveEffect` 0x0069B900), once.
    #[test]
    fn on_created_0x006c2010_a_restored_body_gets_the_interactive_effect() {
        let (mut w, c) = dead_with_loot();
        w.get_mut(c).unwrap().effects.push(crate::game::effects::EffectData {
            duration_type: crate::game::effects::DURATION_DEATH,
            ..Default::default()
        });
        created(&mut w, c);
        assert_eq!(interactive_effects(&w, c), 1);
    }

    /// 0x006C2129: with no death effect on top (none at all, or an invalid one: `+0x48 != 0` at 0x0079F4C0) no interactive
    /// effect is added, even to a dead creature with loot.
    #[test]
    fn on_created_0x006c2010_no_death_effect_no_interactive_effect() {
        for invalid in [None, Some(true)] {
            let (mut w, c) = dead_with_loot();
            if let Some(invalid) = invalid {
                w.get_mut(c).unwrap().effects.push(crate::game::effects::EffectData {
                    duration_type: crate::game::effects::DURATION_DEATH,
                    invalid,
                    ..Default::default()
                });
            }
            created(&mut w, c);
            assert_eq!(interactive_effects(&w, c), 0, "{invalid:?}");
        }
    }

    /// Mode 0 passes force 0 (PUSH 0 at 0x006C0616): weapons already drawn as the template says raise nothing again.
    #[test]
    fn on_model_loaded_leaves_weapons_already_as_the_template_says() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().creature.combat.set_keeps_weapons_drawn(true);
        w.get_mut(c)
            .unwrap()
            .creature
            .combat
            .set_weapons_drawn(true, crate::game::combat::combat_data::DrawnHand::Both);
        super::on_model_loaded(
            &mut crate::scripting::commands::Functions::new(&mut w),
            c,
            super::MODEL_LOADED,
        );
        assert!(w.get(c).unwrap().creature.tree_orders.is_empty());
    }

    /// Mode 0 on a creature whose template is not drawn: the instant recheck does nothing, so drawn weapons stay drawn and no draw
    /// is raised.
    #[test]
    fn on_model_loaded_raises_no_draw_for_a_template_not_drawn() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c)
            .unwrap()
            .creature
            .combat
            .set_weapons_drawn(true, crate::game::combat::combat_data::DrawnHand::Both);
        super::on_model_loaded(
            &mut crate::scripting::commands::Functions::new(&mut w),
            c,
            super::MODEL_LOADED,
        );
        let o = w.get(c).unwrap();
        assert!(o.creature.tree_orders.is_empty());
        assert!(o.creature.combat.weapons_drawn());
    }

    /// Mode 0 gives the statue byte (+0xC94, 0x006C0621) to `SetIsStatue` (0x0069F4A0, 0x006C062B): a statue's commands go in the
    /// hard clear and its change is queued for the host.
    #[test]
    fn on_model_loaded_makes_a_statue_again() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().state.insert("statue", 1);
        super::on_model_loaded(
            &mut crate::scripting::commands::Functions::new(&mut w),
            c,
            super::MODEL_LOADED,
        );
        assert!(w.get(c).unwrap().commands.is_empty());
        assert_eq!(w.statues, [(c, true)]);
    }

    /// Mode 0 on a creature that is not a statue: `SetIsStatue(0)` keeps its commands and queues its unpause.
    #[test]
    fn on_model_loaded_gives_a_creature_not_a_statue_its_byte() {
        let (mut w, c) = loaded_creature();
        super::on_model_loaded(
            &mut crate::scripting::commands::Functions::new(&mut w),
            c,
            super::MODEL_LOADED,
        );
        assert_eq!(w.get(c).unwrap().commands.len(), 1);
        assert_eq!(w.statues, [(c, false)]);
    }

    /// Mode 0 runs the weapons' recheck (0x006C061C) and then `SetIsStatue` (0x006C062B): a statue whose template is drawn has
    /// both draws raised and is still made a statue.
    #[test]
    fn on_model_loaded_draws_then_makes_the_statue() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().creature.combat.set_keeps_weapons_drawn(true);
        w.get_mut(c).unwrap().state.insert("statue", 1);
        super::on_model_loaded(
            &mut crate::scripting::commands::Functions::new(&mut w),
            c,
            super::MODEL_LOADED,
        );
        let o = w.get(c).unwrap();
        assert!(o.creature.combat.weapons_drawn() && o.commands.is_empty());
        assert_eq!(w.statues, [(c, true)]);
    }

    /// Mode 0 tells the interface each mode in the stats' list is on (`SetAbilityGuiAttribute(mode, 1)`, 0x006C05E0 to
    /// 0x006C0614); an ability not in the list is not told.
    #[test]
    fn on_model_loaded_shows_each_active_mode_as_on() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().creature.modal = vec![10, 20];
        super::on_model_loaded(
            &mut crate::scripting::commands::Functions::new(&mut w),
            c,
            super::MODEL_LOADED,
        );
        let o = &w.get(c).unwrap().creature;
        assert_eq!((o.ability_status(10), o.ability_status(20)), (1, 1));
        assert_eq!(o.ability_status(30), 0);
    }

    /// Mode 1 (0x006C0635): `SyncAlign::RefreshWithPartner` (0x007C1A60, 0x006C06B9) refreshes the record of the creature its link
    /// names where that record is bound to it, then its own: each takes its bound creature's hook as the host has it now.
    #[test]
    fn on_model_loaded_refreshes_the_synced_partner_and_its_own_record() {
        use crate::animation::sync_align::{HOOK_ID, attach_record};
        let (mut w, a) = loaded_creature();
        let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
        // a's record bound to b (b's link is a), then b's bound to a: both made before either model has its hook.
        w.sync_bind(a, b);
        attach_record(&mut w, a, true);
        w.sync_bind(b, a);
        attach_record(&mut w, b, false);
        let slot = |w: &World, o: u32| w.sync_align(o).and_then(|s| s.record()).and_then(|r| r.a);
        assert_eq!((slot(&w, a), slot(&w, b)), (None, None));
        w.get_mut(a).unwrap().creature.crust_nodes = vec![(HOOK_ID, Vec3::ZERO)];
        w.get_mut(b).unwrap().creature.crust_nodes = vec![(HOOK_ID, Vec3::ZERO)];
        super::on_model_loaded(
            &mut crate::scripting::commands::Functions::new(&mut w),
            b,
            super::MODEL_LEVEL_SWAPPED,
        );
        assert_eq!(slot(&w, a), Some(HOOK_ID as u32), "the partner's record, bound to b");
        assert_eq!(slot(&w, b), Some(HOOK_ID as u32), "its own");
    }

    /// Mode 1 makes the hand items' stealth refresh due again (+0x7F8 = 1, 0x006C06BE).
    #[test]
    fn on_model_loaded_makes_the_hand_items_stealth_due() {
        let (mut w, c) = loaded_creature();
        super::on_model_loaded(
            &mut crate::scripting::commands::Functions::new(&mut w),
            c,
            super::MODEL_LEVEL_SWAPPED,
        );
        assert!(w.get(c).unwrap().creature.timers.stealth_dirty);
    }

    /// Mode 1 is not the load: no weapons' recheck, no `SetIsStatue`; mode 0 neither refreshes the alignment nor makes the
    /// stealth due.
    #[test]
    fn on_model_loaded_modes_do_only_their_own_steps() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().creature.combat.set_keeps_weapons_drawn(true);
        w.get_mut(c).unwrap().state.insert("statue", 1);
        super::on_model_loaded(
            &mut crate::scripting::commands::Functions::new(&mut w),
            c,
            super::MODEL_LEVEL_SWAPPED,
        );
        let o = w.get(c).unwrap();
        assert!(!o.creature.combat.weapons_drawn() && o.commands.len() == 1);
        assert!(w.statues.is_empty());
        let (mut w, c) = loaded_creature();
        super::on_model_loaded(
            &mut crate::scripting::commands::Functions::new(&mut w),
            c,
            super::MODEL_LOADED,
        );
        assert!(!w.get(c).unwrap().creature.timers.stealth_dirty);
    }

    /// Any other mode (JNZ 0x006C06C5 at 0x006C0638) does nothing to the creature.
    #[test]
    fn on_model_loaded_ignores_any_other_mode() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().creature.combat.set_keeps_weapons_drawn(true);
        w.get_mut(c).unwrap().state.insert("statue", 1);
        super::on_model_loaded(&mut crate::scripting::commands::Functions::new(&mut w), c, 2);
        let o = w.get(c).unwrap();
        assert!(!o.creature.combat.weapons_drawn() && o.commands.len() == 1);
        assert!(!o.creature.timers.stealth_dirty && w.statues.is_empty());
    }
}
