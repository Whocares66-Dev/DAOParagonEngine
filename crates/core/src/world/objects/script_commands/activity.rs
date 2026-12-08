use crate::ai::ai_level;
use crate::animation::sync_align;
use crate::game::Game;
use crate::game::effects::{suspend, sync_pair};
use crate::game::party::membership;
#[cfg(test)]
use crate::scripting::delivery;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `SetActive` of an object at once (CCCreature 0x006B5D90, the body of SetObjectActive without its animation). A
/// creature in the active party is not deactivated: it only clears its +0x421 (0x00631830, 0x006B5D9C-0x006B5DC6,
/// DAOLib dev/PARTY.md), so it stays active with its commands. A deactivation pending is cleared either way
/// (0x00698CD0), and a deactivation's ClearAllCommands(1, 1) ends a static command under way too (ClearCurrentCommand
/// 0x0073C730), the death's ExecuteEffect among them: a death not yet finished raises no DEATH of the engine's.
/// Activating a creature that is active with a deactivation pending only takes the pending mark away (0x006B5DD2 +0x2C5
/// and 0x006B5DDB +0x421 both set, +0x421 cleared and the call returns): its scene, commands and the rest are left as
/// they are.
///
/// Everything is done inside the call with the game's tables, as the exe does it: the deactivating tail's
/// `EffectsHolder::RemoveSyncEffects` (CALL 0x007A0DC0 at 0x00698E3A, between the visuals' stop and the clear of the
/// commands), the activation's `ResumeEffects` (CALL 0x006978F0 at 0x00698E22, after the scene) and a show's
/// `ApplyAllEffects` (`SetVisible` 0x0069A950, CALL at 0x0069AA02), and the activation's snap
/// (`CreatePhysicsController` 0x006B1ED0 at 0x006B5ECD, `SnapToGround(1)`), which asks the host's ground and safe
/// places through the tables.
///
/// Left:
/// - `PlaceObstacle` (0x006A3BC0 at 0x006B5E27) and `MovementPath::LiftObstacle` (0x00A627D0 at 0x006B5E30) of
///   0x006B5D90: the walk grid's stamps are the host's, which lifts an inactive creature's and places an active one's
///   from the active byte ([`crate::ai::pathfinding::CreatureStamp::place_obstacle`]). An activation of a
///   creature already active, which the exe stamps again, places none until its next move or stop.
/// - `SetSelectionVfx` (0x006A5F90 at 0x006B5E67) of 0x006B5D90, with the mode's gate (slot 0x40 at 0x006B5E4C): the
///   ring is the host's, from the object's activity ([`crate::world::creature::selection_ring::set_active`]).
/// - The capsule `CreatePhysicsController` (0x006B1ED0) builds (+0x770, +0x77C to +0x784, the PhysX calls) and
///   `DestroyPhysicsController` (0x0069EDC0 at 0x006B5ED7) frees: whether a creature has one is computed from its state
///   ([`crate::world::placement::has_controller`]), an inactive creature having none.
/// - `Journal::RebuildPlotDestinations` and `RebuildPlotGivers` on a change of a plot destination's (+0x259) or a plot
///   giver's (+0x25A) byte (0x00698D1A-0x00698D4B) rebuild lists Paragon does not keep: the pins are made from the
///   objects' activity when they are read (gui/panels/map.rs).
/// - `ObjectTimer::Update` on a change (0x00698E17), for the time the creature pass hands out: the timer of an
///   inactive object is held at the frame's clock ([`crate::ai::ai_slice::begin_frame`]), which reads the same after
///   the reactivation. The object's own timer, by which its effects count, is updated here as the exe's is.
/// - The scene-controlled list's `VectorIndexOf`, `push_back` and `VectorRemoveValue` (0x00698DB6, 0x00698DCA,
///   0x00698E01): the list is derived from the objects' activity
///   ([`crate::world::objects::scene::scene_controlled_list`]).
///
/// A sound object's slot 0x140 is not `CCObject::SetActive` but `CCSoundObject::SetActive(unsigned char)` (0x007C2090,
/// [`World::sound_set_in_world`]), which never calls the base: its in-world flag (+0x4A2) alone is set, the active
/// byte (+0x2C5) staying as made, so the script's SetObjectActive (0x006618B0, which asks `IsActive` first) takes an
/// active sound object out of the world once and never puts it back; the area's next showing does.
///
/// Then a placeable's walk patch stamped or lifted (`CCPlaceable::SetActive` 0x0074F200).
pub fn set_active(game: &mut Game<'_>, o: u32, active: bool) {
    if game.world.sound_set_in_world(o, active) {
        return;
    }
    object_set_active(game, o, active);
    if game.world.get(o).is_some_and(|x| x.kind == ObjectType::Placeable) {
        game.world.placeable_set_active(o, active); // CALL 0x0074DBA0 at 0x0074F21E, 0x0074F234
    }
}

/// `CCObject::SetActive` (0x00698CD0), every class's part.
fn object_set_active(game: &mut Game<'_>, o: u32, active: bool) {
    if active && let Some(x) = game.world.activity_mut(o).filter(|x| x.active && x.deactivating) {
        x.deactivating = false;
        return;
    }
    let kept = !active && membership::in_party(game.world, o);
    if let Some(x) = game.world.activity_mut(o) {
        x.deactivating = false;
    }
    if kept {
        return;
    }

    let changed = crate::world::state::object::set_object_active(game.world, o, active); // CCObject::SetActive 0x00698CD0
    // Then, changed or not, the object's slot 0x154 (`CALL EDX` at 0x00698D5A), before its `SetVisible`: a
    // creature's or a placeable's `UpdateAILevel`, which reads the byte just written (a placeable's level is -1
    // while inactive), any other class's `Stub::NoOp` (0x005BDCF0).
    ai_level::request_ai_level_update(game.world, o);
    if changed {
        // `ObjectTimer::Update` on a change of the byte (0x00698E17), before the effects are resumed or stopped: the
        // time the object spends inactive is in no step its effects are given.
        game.world.update_object_timer(o);
    }
    // A change to inactive ends in `ForScript_ClearAllCommands(1, 1)` (`CCObject::SetActive` 0x00698CD0, after the
    // active byte is written): what waits not static is freed, a static queued command kept, and the command under
    // way ended as cleared whatever it is ([`World::clear_all_commands_with`], 0x0073C730 with a4 and a5 1), its
    // COMMAND_COMPLETE queued.
    if !active && changed {
        // The tail's slot 0x8C (`RemoveVisualEffects`, CALL at 0x00698E35; the creature's 0x006A9460 also sets its
        // selection ring row 0, which the host's ring follows from the object's activity: render/vfx/rings.rs), whose
        // holder part is `StopAllEffectVisuals` (0x007A0750); it comes before `ClearAllCommands`.
        crate::game::effects::stop_all_effect_visuals(game.world, o);
        // `EffectsHolder::RemoveSyncEffects` (CALL 0x007A0DC0 at 0x00698E3A, on the holder +0x70), between the two,
        // with the game's tables, which say what is sync.
        sync_pair::remove_sync_effects(game, o);
        let tables = game.tables();
        game.world.clear_all_commands_with(tables, o, true, true);
    }
    if game.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature) {
        // `CCCreature::SetActive` (0x006B5D90) lets go of the creature's pair right after `CCObject::SetActive`:
        // `SetRate(0)` at 0x006B5E0B and `StopPartnerRate` at 0x006B5E12.
        sync_align::set_rate(game.world, o, 0.0); // CALL 0x007C1690 at 0x006B5E0B
        sync_align::stop_partner_rate(game.world, o); // CALL 0x007C1EA0 at 0x006B5E12
    }
    // `CCObject::SetActive` goes on to `SetVisible` (0x00698D87): the scene follows the activity.
    crate::world::objects::scene::active_changed(game, o, active);
    if active && changed {
        // The activating tail of `CCObject::SetActive`: `ResumeEffects` (CALL 0x006978F0 at 0x00698E22) for an
        // activation that changed the byte, after the scene and before the creature's own part goes on.
        suspend::resume_effects(game, o);
    }
    // Then the creature's triggers, inside the call (`RefreshTriggerMembership`, CALL 0x006B2F70 at 0x006B5E86,
    // when it has an area): activating finds those it stands in, deactivating none, their ENTER and EXIT queued
    // (`AddEventNow`, run when `AIMaster::Update` 0x0064AF00 drains the list), the set itself at once, so
    // `IsInTrigger` and `IsInAOE` read it before the next frame (DAOLib dev/PARTY.md, "A creature's triggers are
    // refreshed in the call").
    if game.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature) {
        crate::game::combat::aoe::refresh_trigger_membership(game.world, o);
    }
    if !active {
        // The death's ExecuteEffect went with the clear: its DEATH waits for the command again, which only an update of
        // the creature active again queues (`crate::game::effects::death::death_command_ended`).
        crate::game::effects::death::death_command_ended(game.world, o);
        // The end of 0x006B5D90 (0x006B5E9A..0x006B5EAB): a deactivated creature with a pool reference becomes
        // available again (`CreaturePoolRef::SetAvailable(1)` 0x0069E300), unless its head is gone (the appearance's
        // +0x5D, the Decapitate event 0x006AAC20; [`crate::game::combat::CreatureData::decapitated`], the byte the
        // event sets).
        let headless = game.world.creature(o).is_some_and(|c| c.decapitated);
        if !headless {
            game.world.set_pool_available(o, true);
        }
    }
    // The last of 0x006B5D90: a change of the active byte (+0x2C5 before the call against the argument, SETNZ at
    // 0x006B5DF3) to active makes the creature's physics controller (`CreatePhysicsController(-1, -1)`, CALL 0x006B1ED0
    // at 0x006B5ECD), to inactive destroys it (0x0069EDC0 at 0x006B5ED7). The controller is the creature's state
    // ([`crate::world::placement::has_controller`]); what the build does besides is its `SnapToGround(1)` (0x006B1790)
    // outside the loading mode (game mode 9 places it as it stands), a move made through `SetPosition(spot, 0)`.
    if active && changed && game.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature) {
        let data = game.tables;
        game.world.create_physics_controller(data, o);
    }
}

impl World {
    /// [`set_active`] over a game with no tables or scripts, for a test that does not ask what they give.
    #[cfg(test)]
    pub fn set_active(&mut self, o: u32, active: bool) {
        set_active(&mut delivery::functions(self).game, o, active);
    }
}

/// A conversation begun at its first shown line (BeginConversation 0x006913E0 -> `GameModeDialog::DeactivateHostiles`
/// 0x0068F6B0, its only caller; both branches, forced or not), not the dialogue mode's enter. It walks
/// `ClientAIMaster`'s id list (app+0xC4: the objects set visible and not yet faded out, in the order each was put on
/// it, [`World::visible_order`]) and takes the creatures that are not dead (IsDead 0x006A3660, slot 0x1D0), whose
/// cached IsHostile (+0x4E8, [`crate::game::combat::perception::cache_hostility`]: the party's group's hostility to the
/// creature's group when it was last grouped, not the matrix now) is set, and which are active (`CCObject::IsActive`
/// 0x00699FA0, the +0x70 interface's slot 0x6C: active and no deactivation pending). Each is deactivated
/// ([`set_active`], slot 0x140, its effects' visuals and sync effects taken off inside the call) and put on the list
/// (+0x1B8) even where the party exception left it active. The list is not emptied here (`ResetConversationState`
/// 0x0068F420 clears another vector, +0x1A4): only [`reactivate_hostiles`] does.
pub(crate) fn deactivate_hostiles(game: &mut Game<'_>) {
    for id in game.world.visible_order().to_vec() {
        let world = &*game.world;
        let hostile = world.get(id).is_some_and(|_| {
            world.creature(id).is_some_and(|c| c.hostility.is_hostile)
                && !world.creature_dead(id)
                && world
                    .activity(id)
                    .is_some_and(crate::world::state::activity::Activity::is_active)
        });
        if hostile {
            set_active(game, id, false);
            game.world.deactivated_dialog_objects_mut().0.push(id);
        }
    }
}

/// Dialogue mode left (Leave 0x006910D0 -> ReactivateHostiles 0x0068F7A0): every listed object that still exists is
/// activated ([`set_active`], its effects resumed inside the call), dead or not, hostile or not, and the list emptied.
pub(crate) fn reactivate_hostiles(game: &mut Game<'_>) {
    for id in std::mem::take(&mut game.world.deactivated_dialog_objects_mut().0) {
        if game.world.get(id).is_some() {
            set_active(game, id, true);
        }
    }
}
