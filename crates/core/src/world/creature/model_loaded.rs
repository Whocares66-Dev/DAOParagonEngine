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
pub fn on_created(game: &mut crate::game::Game<'_>, creature: u32) {
    let disabled = f
        .game
        .world
        .get(creature)
        .is_some_and(|o| o.locals.ints.get(crate::gui::PHYSICS_DISABLED).is_some_and(|&v| v != 0));
    if disabled {
        crate::ai::movement::set_controller_interaction_count(game.world, creature, 0); // CALL 0x0069EBB0 at 0x006C2074
    }
    on_model_loaded(game, creature, MODEL_LOADED); // LoadAppearance 0x006C1E00 at 0x006C20CD
    if f.game
        .world
        .get(creature)
        .is_some_and(|o| crate::game::effects::death::has_top_death_effect(o, false))
    {
        crate::game::effects::shimmer::add_marker(game, creature); // CALL 0x0069B900 at 0x006C212D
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
pub fn on_model_loaded(game: &mut crate::game::Game<'_>, creature: u32, mode: i32) {
    if !f
        .game
        .world
        .get(creature)
        .is_some_and(|o| o.kind == ObjectType::Creature)
    {
        return;
    }
    match mode {
        MODEL_LOADED => {
            crate::game::combat::melee_ring::create_melee_rings(game.world, game.tables(), creature); // CALL 0x006AC2A0 at 0x006C058E
            let world = &mut *game.world;
            let Some(o) = world.get_mut(creature) else { return };
            recheck_instant(o, false); // CALL 0x006A8580 at 0x006C061C
            let statue = o.state.get("statue").copied().unwrap_or(0) != 0; // MOVZX EAX, byte [ESI + 0xC94]
            set_is_statue(world, creature, statue); // CALL 0x0069F4A0 at 0x006C062B
        }
        MODEL_LEVEL_SWAPPED => {
            crate::animation::sync_align::refresh_with_partner(game.world, creature); // CALL 0x007C1A60 at 0x006C06B9
            if let Some(o) = game.world.get_mut(creature) {
                o.creature.timers.stealth_dirty = true; // MOV byte [ESI + 0x7F8], 1 at 0x006C06BE
            }
        }
        _ => {}
    }
}
