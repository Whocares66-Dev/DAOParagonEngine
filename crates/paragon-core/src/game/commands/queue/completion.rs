use super::orders::move_end_drops_walk;
use crate::ai::movement;
use crate::animation::{play, sync_align};
use crate::game::combat::melee_ring;
use crate::game::commands::interact;
use crate::game::commands::{
    ATTACK, CommandData, DEATHBLOW, EXECUTE_EFFECT, FLY, INTERACT, MOVE_TO_LOCATION, MOVE_TO_POINTS,
    PATH_ACTION_REQUIRED, PLAY_ANIMATION, SUCCESSFUL, TURN, USE_ABILITY,
};
use crate::game::effects::animation;
use crate::game::effects::death;
use crate::game::items::can_use;
use crate::game::performing::{BLEND_CODE_FIFTH, PAUSE_ROW};
use crate::scripting::event_types::command_complete;
use crate::scripting::events::Queued;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::creature::setters;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

impl World {
    /// A command taken off as under way ended: `command_completed`, then a pending deactivation
    /// carried out. Lib-agent-2's reading of the move's end (0x00746D60; MoveToMultiLocations' end
    /// 0x00746DC0 chains to it): the byte +0x421 is read first, whatever the result (arrival, a
    /// failure, or a clear's -2); the shared end sends COMMAND_COMPLETE; then, the byte set, the
    /// direct SetActive(false) (slot +0x140, no animation): the mark cleared, the object made
    /// inactive and ClearAllCommands(1, 1) run, the rest of its queue dropped; a creature in the
    /// active party only has its mark cleared (CCCreature 0x006B5D90, IsFollower). A failure also
    /// stops the creature first (0x006A2A20): the host's walk stops with the failure it reports.
    /// A stale mark, from an animated SetObjectActive(FALSE), would deactivate at such an end too;
    /// that animated path is not modelled here, so only a move with the flag sets one.
    ///
    /// The order against COMMAND_COMPLETE (`MoveToLocationEnd` 0x00746D60: the mark read, `EndShared`, then slot
    /// 0x140(0)): on arrival or failure (`immediate`) the event runs at once, inside the end and before the
    /// deactivation, so its handler sees the creature active with the mark, and the deactivation's clear then drops
    /// whatever the handler queued. On a clear the event is queued and the deactivation comes first.
    /// `CSCommandHandler::End` (0x00742190) keeps the result and the extra and runs the type's end handler.
    #[cfg(test)]
    pub(crate) fn command_ended(
        &mut self,
        tables: &dyn Data,
        object: u32,
        done: &CommandData,
        status: i32,
        immediate: bool,
    ) {
        self.finish_command_owned(tables, object, done.clone(), status, immediate);
    }

    /// [`Self::command_ended`] taking an owned `CommandData` so the hot path moves `done` into
    /// `Orders::previous` without cloning its data arrays.
    pub(crate) fn finish_command_owned(
        &mut self,
        tables: &dyn Data,
        object: u32,
        done: CommandData,
        status: i32,
        immediate: bool,
    ) {
        // Its steps let go (`CurrentActionQueue::ReleaseSubActions` 0x00745B10, before `Commands::End` in the clear,
        // 0x0073C78E, and in `EndShared` 0x00746900 for the step's own ends).
        if let Some(o) = self.orders_mut(object) {
            o.sub_actions.release();
            o.cast_impact_texts = Default::default();
        }
        let kind = done.kind;
        let first_object = done.objects.first().copied();
        let ability = if kind == USE_ABILITY { done.int(0) } else { 0 };
        let player_issued = done.player_issued;
        self.mod_core_events_mut()
            .push_command_ended(crate::modding::CommandEndedRecord {
                object,
                kind,
                status,
                ability,
                target: done.object(0),
                player_issued,
            });
        // The deactivation pending (+0x421) is carried out by the end of a move (MoveToLocationEnd) or of a
        // PlayAnimation (`PlayAnimationEnd` 0x00746E80, the animated SetObjectActive(FALSE)'s command): each reads the
        // byte before `EndShared` and calls slot 0x140(0) after it.
        let pending = matches!(kind, MOVE_TO_LOCATION | MOVE_TO_POINTS | PLAY_ANIMATION)
            && self.activity(object).is_some_and(|o| o.deactivating);
        self.command_completed_owned(tables, object, done, status, immediate);
        // `EndShared` (0x00746900): `SendCommandComplete` (0x00746A07; an immediate end's event run inside it, a
        // clear's queued, a silent command's not sent, 0x007469EE), then the creature's records reset (0x00746A0C
        // onward).
        self.end_shared_creature_fields(object, kind, first_object, status);
        if !pending {
            return;
        }
        // The object's own `SetActive(0)` (the virtual at slot 0x140, 0x00746DA9 and 0x00746EEF): a creature's
        // (`CCCreature::SetActive` 0x006B5D90: a member of the active party only loses the mark; else its scene, its
        // effects' visuals, its pair, its triggers, its pool reference made available and its waiting commands not
        // static dropped, `ClearAllCommands(1, 1)` 0x0073C930), a placeable's (its walk patch lifted with its shapes).
        crate::world::objects::script_commands::set_active(
            &mut crate::game::Game::new(self, tables, None),
            object,
            false,
        );
    }

    /// What the shared end does to a creature once COMMAND_COMPLETE is sent (`Commands::EndShared` 0x00746900,
    /// 0x00746A0C-0x00746AE8), at every command's end, whatever its kind and however it ended (DAOLib
    /// dev/TURN_BASED.md, "A soft ClearAllCommands mid-swing"; spells_combat.md, "Reset at every command's end"),
    /// `status` the command's result, which a move's own end reads before it (the walk dropped for any but success,
    /// [`crate::game::end_shared::CommandEnd::drop_walk`]):
    /// - the creature's place on the ring of the command's object 0 let go (`CCCreature::ReleaseMeleeRingClaim`
    ///   0x006A3610, `MeleeRings::ReleaseClaim`), for the id the command's data gives at 0x00A5A2B0(0);
    /// - both hands' attack records put back, and the combat data's two times zeroed
    ///   ([`AttackRecord::end_command`](crate::game::combat::attack::attack_record::AttackRecord::end_command));
    /// - the cast record's reset (`CastRecord::Reset` 0x00695420, at 0x00746AB8).
    ///
    /// The rest of it is the host's, each as the surrounding code models it: the look-at resumed
    /// ([`crate::animation::looking::LookAtWrites::resume`], `ResumeLookAt` 0x006A0040), the idle countdown restarted
    /// (`ResetTwitchCountdown` 0x006A59D0, 0), the movement controller stopped unless the keys drive it
    /// (`MovementController::RequestStop` 0x00A63AC0, and its walker data zeroed, 0x00746A0C-0x00746A47), the primary
    /// path selected again (0x00A632C0), the projectiles made and not yet fired let go (the queue at +0x158,
    /// 0x00745D70), the animation controller's three placement flags (+0xE8 to +0xEA) cleared. The look-at's byte
    /// +0x0E, which 0x00745D70 clears, is set by the animation event "Projectile Load"
    /// (`CCCreature::OnAnimEventProjectileLoad`, at 0x006B72EE, after it queues the made projectile and turns the part
    /// flags at +0x0B..+0x0D to 0, 0, 1) and cleared by the launch (`RaiseProjectileLaunched`, 0x006AFA6F): it picks
    /// which of the look-at's two sets of part flags `LookAt::Apply` (0x006CA150) uses, the loaded one with parts 0 and
    /// 1 off and part 2 on; Paragon's look-at has no such set, so the clear has no counterpart yet.
    #[cfg(test)]
    pub(crate) fn end_shared_creature(&mut self, object: u32, done: &CommandData, status: i32) {
        self.end_shared_creature_fields(object, done.kind, done.objects.first().copied(), status);
    }

    fn end_shared_creature_fields(&mut self, object: u32, kind: i32, first_object: Option<u32>, status: i32) {
        if self.creature(object).is_none() {
            return;
        }
        if let Some(target) = first_object {
            melee_ring::release_melee_ring_claim(self, object, target);
        }
        if let Some(o) = self.creature_mut(object) {
            o.attack.end_command();
            o.combat.end_command();
            // `Commands::AttackEnd` (0x00746B30) runs `CCCreature::ClearRootMotionFlags` (0x006A3CD0, at 0x00746B7E)
            // first, zeroing the end time with the flags; every end's `EndShared` clears the ease and no-clip bytes
            // (+0xE8..+0xEA, 0x00746AD3-0x00746AE1): a swing's lunge is over, the clip held kept.
            if kind == ATTACK {
                o.root_motion.clear_root_motion_flags();
            } else {
                o.root_motion.clear_flags();
            }
        }
        crate::game::combat::ability::reset_cast_record(self, object);
        // The loaded shot let go (0x00745D70): the look-at's byte cleared and what was queued handed to the projectile
        // manager's `RemoveProjectile` (0x00679B90, at 0x00745DB0), which destroys each: no impact, no ammunition, no
        // event.
        let released = self
            .loaded_shots_mut(object)
            .map_or_default(crate::game::end_shared::LoadedShots::release_look_at_and_projectiles);
        for projectile in released {
            self.destroy(projectile);
        }
        self.push_command_end(crate::game::end_shared::CommandEnd {
            object,
            // `Commands::TurnEnd` (0x00746E10) for an object whose creature cast (slot +0x10, 0x00746E28) is not null:
            // the desired facing zeroed and state 0 before `EndShared` (0x00746E5E).
            turn_end: kind == TURN,
            // A move that did not succeed drops its walk in its own end, before this (`MoveToLocationEnd` 0x00746D60).
            drop_walk: move_end_drops_walk(kind, status),
            kind,
            status,
        });
    }

    /// A command ended (the exe's shared end, 0x00746900, which every end handler chains to):
    /// kept as the object's previous command (`GetPreviousCommand`), whether it completed, failed
    /// or was cleared (commands.md); then COMMAND_COMPLETE (`Commands::SendCommandComplete`
    /// 0x00743DD0, DAOLib dev/COMBAT.md and dev/ABILITIES.md): object 0 the object itself, object 1
    /// the command's own object 0 (none for a command without objects), int 0 the command's type,
    /// 1 the status, 2 the ability for a use-ability command, else 0. Object 1 is what `rules_core`
    /// hands the AI as the last target of an attack or an ability (`GetEventObject(ev, 1)`), so the
    /// controlled creature's partial AI attacks it again after each swing (#294).
    ///
    /// How it is sent turns on the end's +0x4C (0x00743EED). `immediate` (1: the step's head, a failure), the exe runs
    /// it at once on the object's script (`CCObject::RunEventScript` 0x00698960 at 0x00743EFA): it goes on the queue as
    /// one delivered at once, which a held world still delivers, for the caller with the scripts to take straight back
    /// and run (`events::end_finished_command`). Any other end (a clear's) goes through
    /// `AIMaster::AddEventDeltaTime(0, 0, id, id, 10, ev)` (0x00743F2C): due now, and waiting while the world is held
    /// ([`World::queue`]).
    ///
    /// The type's end handler runs its work inside the end, as the exe's does: the ends that let a manual placement go
    /// snap the creature to the ground there (`EndManualPlacement` 0x006BA870), and a deathblow's end puts its attacker
    /// on its safe place there (`DeathblowEnd` 0x00747403-0x00747459), both over `tables`' walk grid.
    #[cfg(test)]
    pub(crate) fn command_completed(
        &mut self,
        tables: &dyn Data,
        object: u32,
        done: &CommandData,
        status: i32,
        immediate: bool,
    ) {
        self.command_completed_owned(tables, object, done.clone(), status, immediate);
    }

    fn command_completed_owned(
        &mut self,
        tables: &dyn Data,
        object: u32,
        done: CommandData,
        status: i32,
        immediate: bool,
    ) {
        // The end handlers of the commands' table (0x00747480), run by every end, a clear's too (`Commands::End` from
        // ClearCurrentCommand 0x0073C730): UseAbility's (0x00746BA0, store 0x00746D32) clears a party member's target
        // out of combat; ExecuteEffect's (`Commands::ExecuteEffectEnd` 0x00747250, then `Commands::EndShared`
        // 0x00746900) resets the cast record (`CastRecord::Reset` 0x00695420, at 0x00746AB8). EndShared resets it at
        // every command's end for a creature, whatever the command ([`World::end_shared_creature`]).
        // DeathblowEnd's (0x00747360): the time scale, the camera's follow and the controller given back, the
        // placement's snap, the safe place.
        let kind = done.kind;
        let silent = done.silent;
        let first_object = done.object(0);
        let third_int = if kind == USE_ABILITY { done.int(0) } else { 0 };
        let creature_animation = matches!(kind, PLAY_ANIMATION | EXECUTE_EFFECT)
            && self.get(object).is_some_and(|o| o.kind == ObjectType::Creature);
        if kind == DEATHBLOW {
            self.deathblow_end(tables, object, &done);
        }
        // PlayAnimationEnd's (0x00746E80): a creature's sync rate still running is turned to a reverse
        // (`SyncAlign::ReverseIfPositive` 0x007C1A30 at 0x00746EC7). Left: its `SetControllerInteractionCount(1)`
        // (0x00746EBC) for a command whose flag 5 is 1, which no PlayAnimation command carries: COMMANDPLAYANIMATION
        // (0x0066FC20) sets flag 4 alone, the idle twitch (0x006AB6E0) 3, 4 and 7, `QueuePlayAnimation` (0x0073D150)
        // none, and the flag 5 the sub-action 37 clears (0x007A4689) is its own data's (+0x1C), not the command's.
        if kind == PLAY_ANIMATION && creature_animation {
            sync_align::reverse_if_positive(self, object);
        }
        // ExecuteEffectEnd's (0x00747250), whatever the status, for an object that is a creature (its slot 0x10 at
        // 0x0074726B): its controller counted in again (`SetControllerInteractionCount(1)`, CALL 0x0069EBB0 at
        // 0x0074727F), its manual placement ended (slot +0x178 at 0x0074728E), a sync rate still running turned to a
        // reverse (`ReverseIfPositive` 0x007C1A30 at 0x00747298) and its partner's stopped (`StopPartnerRate`
        // 0x007C1EA0 at 0x0074729F): what `OnSyncEffectApplied` (0x006B9170) took for the effect's clip is given back
        // as the 32 ends.
        if kind == EXECUTE_EFFECT && creature_animation {
            movement::set_controller_interaction_count(self, object, 1);
            self.end_manual_placement(tables, object);
            sync_align::reverse_if_positive(self, object);
            sync_align::stop_partner_rate(self, object);
        }
        // Then, with a top effect (+0x158 through `SafePointer::Get` 0x004621C0, 0x007472A5..0x007472B6) that is a
        // paralysis (`CMP [EAX + 0x24], 0x8` at 0x007472B8), the holder's slot 0x4C (0x007472C9),
        // `SetAnimationPaused(0)`: the animation the paralysis paused resumes as the 32 ends. Left: the exe makes the
        // call for any object; for one that is no creature the slot is `CCObject::SetAnimationPaused` (0x00695380), the
        // animation object's pause alone, which is the host's clips and has no state here, and nothing pauses it under
        // a paralysis (the 32's sub-action 51, which pauses, is added for a creature alone: 0x00742B70).
        if kind == EXECUTE_EFFECT
            && creature_animation
            && self
                .effects(object)
                .and_then(animation::top_animation_effect)
                .is_some_and(|top| top.kind == crate::game::effects::animation::TYPE_PARALYZE)
        {
            setters::set_animation_paused(self, object, false);
        }
        // FlyEnd's (0x00747330), whatever the status, for an object that is a creature (its slot 0x10 at 0x0074733F):
        // `CCCreature::EnableControllerCollision` (CALL 0x006A0E10 at 0x00747347), its controller counted in again
        // (`SetControllerInteractionCount(1)`, CALL 0x0069EBB0 at 0x006A0E15) and its manual placement ended (slot
        // +0x178, `EndManualPlacement` 0x006BA870, at 0x006A0E25): what the flight's `DisableControllerCollision` took
        // is given back.
        if kind == FLY {
            movement::enable_controller_collision(self, tables, object);
        }
        // InteractEnd's (0x007472E0), whatever the status: a creature's controller counted in again and its manual
        // placement ended ([`crate::game::commands::interact::interact_end`]).
        if kind == INTERACT {
            interact::interact_end(self, tables, object);
        }
        // AttackEnd's (0x00746B30), for an object that is a creature: a status not 1 (0x00746B4C) with a ranged weapon
        // now (`HasRangedWeapon` 0x006A2AD0 at 0x00746B50) plays the pause, `Play(1, 1.0, -2.0, 1)`, before the shared
        // end, whatever command follows.
        if kind == ATTACK
            && crate::game::combat::attack::swing::attack_end(
                status,
                crate::game::items::equipment::has_ranged_weapon(self, tables, object),
            )
        {
            play::played(self, tables, object, PAUSE_ROW, 1.0, BLEND_CODE_FIFTH, true);
        }
        // A death's ExecuteEffect that ends before DEATH leaves the death waiting for the command again
        // (`crate::game::effects::death::death_command_ended`).
        if kind == EXECUTE_EFFECT && status != SUCCESSFUL {
            death::death_command_ended(self, object);
        }
        // UseAbilityEnd's whole body is for an object that is a creature (its slot 0x10, CALL at 0x00746BD8; else the
        // jump at 0x00746BE0 straight to EndShared).
        if kind == USE_ABILITY {
            // Improvement over the exe (35ec58cc2): `UseAbilityEnd` (0x00746BA0, CSCommandHandler.cpp:2002-2010) lets
            // go only of the item an item cast record names, but `UseAbilityPending` (0x007A83F0) reserves the item
            // before its script answers, so a use refused there kept its reservation and the stack stayed held from
            // the rest of the party. The end lets go of the command's resolved item, else the record's. Pinned by
            // `refused_item_pending_releases_actual_reserved_item`.
            if let Some(o) = self.creature_mut(object) {
                o.combat.ability_ended(o.timers.party_byte);
                let item = match done.object(1) {
                    OBJECT_INVALID => o.cast.item,
                    item => item,
                };
                if status != SUCCESSFUL {
                    // The ability's ConjureVFX is removed at once past the failure test (0x00746BEC, 0x00746C29),
                    // before the reservation and the shared end.
                    let game = &mut crate::game::Game::new(self, tables, None);
                    crate::game::cast::use_ability::remove_conjure_visual(game, object, third_int);
                    can_use::release_for_use(self, object, item);
                    // Then the pause (`Play(1, 1.0, -2.0, 1)` at 0x00746D07), whatever command follows; the form
                    // package's release after it (0x00706EB0) is the resource manager's (ledger).
                    play::played(self, tables, object, PAUSE_ROW, 1.0, BLEND_CODE_FIFTH, true);
                }
            }
        }
        if let Some(o) = self.orders_mut(object) {
            o.previous = Some(done);
        }
        // EndShared (0x00746900) calls CCCreature::ResumeLookAt (0x006A0040) itself, at 0x00746A88, for a creature,
        // after ReleaseLookAtAndProjectiles (the creature's virtual 0x006A53D0, `ClearByte_0x250`, which clears the
        // byte +0x24C and does that resume, is another way to it). Written to the object's look-at record, which its
        // look-at hears at its next update; only a creature has a look-at to hear it.
        if let Some(look) = self.look_at(object) {
            look.resume();
        }
        self.reset_twitch(object);
        // `EndShared` sends COMMAND_COMPLETE only for a command whose +8 is set (0x007469EA).
        if silent {
            return;
        }
        let third_object = if status == PATH_ACTION_REQUIRED {
            self.path_blocker(object).unwrap_or(OBJECT_INVALID)
        } else {
            OBJECT_INVALID
        };
        let event = command_complete::end_shared(object, kind, status, third_int, first_object, third_object);
        if immediate {
            self.deliver_now(object, event, None); // run at once: RunEventScript, CALL 0x00698960 at 0x00743EFA
        } else {
            let queued = Queued {
                at: self.world_ms(),
                event,
                script: None,
            };
            self.queue(queued); // CALL 0x0064ACE0 at 0x00743F2C
        }
    }
}
