//! A playing clip's events reach the game.
//!
//! An animation clip carries marks along its length: the frame a sword lands, the frame a head comes off, the frame a
//! hood is hidden, the frame the game slows for a kill. The game does not work out beforehand when these fall. It
//! waits for the picture: when a creature's playhead crosses a mark, the creature hears of it in its next update, and
//! that is when the blow is struck, the blood is spilt, the node is hidden. A clip that is cut short, slowed, or not
//! played at all strikes late, or never.
//!
//! What this holds: [`ClipEvents`], on the world: the events raised and not yet handed out, in the order they were
//! raised, each with its owner.
//!
//! What happens, in order:
//! 1. After a frame's update the body moves its playheads and raises one [`ClipEvent`] for each mark crossed
//!    ([`ClipEvents::raise`]). An event is therefore a frame old when it is heard.
//! 2. In the next frame's client pass ([`hand_out_clip_events`]), before any creature moves or steps its commands:
//!    nothing happens while the world's clocks are stopped, and the events wait. Else each object on the shown list,
//!    in the list's order, is handed its own events in the order raised ([`hand_out_to`]).
//! 3. A creature's event goes through the creature's readers in a fixed order (`creature_hears`): first the reader
//!    of its kind (`creature_reader`: the blow, the evade, the blood, the tie to a partner, the controller, a node
//!    hidden or shown); then the movement's animation, which takes its own kinds from any clip; last, where no
//!    creature's reader took it, the reader every object has (`object_reader`: a clip's BlendStart, the game's speed,
//!    a visual effect played once). Any other object's event goes to that last reader alone.
//! 4. What nobody took by the end of the pass is dropped: the owner was not shown, so it never hears it.
//!
//! In the exe: the list is `Animation::AnimationManager`'s (`AddEvent` 0x0080EFF0 from the animation task's sweep of
//! each playing clip, `ModelAnimation::SweepEvents` 0x00815990; `TakeEventsFor` 0x0080F380; `ClearEvents` 0x0080E3A0).
//! The pass is `ClientAIMaster::Update` 0x0064A2D0, which calls each listed object's client update
//! (`CCCreature::AIUpdate` 0x006BD4D0) and that `CCObject::DispatchAnimationEvents` 0x0069A600; the creature's
//! readers are the switch of `CCCreature::OnAnimationEvent` 0x006C0BF0, the object's `CCObject::OnAnimationEvent`
//! 0x00694EE0.
//!
//! Two departures in shape. The exe hands an object's events out at the head of that object's own client update,
//! between the movement of the object before it on the list and its own; here every listed object's events are
//! handed out before any object moves, as the host's frame runs its passes one after another. And the event's sound
//! (`CCCreature::PlayAnimationEventSound` 0x006B6290, called for every event after the reader of its kind) is not
//! handed through here: it changes nothing the game reads, so the body plays it from the mark itself.
//!
//! Kinds whose readers stand elsewhere, each with its reason, are named on [`ClipEventKind`].

use crate::ai::movement;
use crate::animation::character;
use crate::animation::sync_align;
use crate::game::Game;
use crate::game::combat::attack::swing;
use crate::game::combat::attack::swing::on_attack_impact_reaction_event;
use crate::game::effects::engine_adds;
use crate::world::objects::script_commands;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

pub use crate::world::resources::ClipEvents;

mod projectiles;

/// What a mark on a clip is for: its row of events.gda, the number a clip's `.evt` file holds for it. The number is
/// turned into a kind as the event is raised ([`ClipEventKind::of`]) and back only for the body's own readers
/// ([`ClipEventKind::id`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipEventKind {
    /// 1: a swing's blow lands.
    AttackImpact,
    /// 2: the moment a swing's target may evade a miss.
    AttackImpactReaction,
    /// 3 to 6: EquipR, EquipL, UnequipR and UnequipL (OnEquipAnimationEvent 0x006AAC00).
    WeaponMoves(u32),
    /// 7: the current animation's ability impact (RaiseAbilityImpact 0x006AF430).
    AbilityImpact,
    /// 8: a number kept on the creature (`animationSignal`, its +0xCF4, 0x006C0C6B): the mark's text, read as a number
    /// ([`CreatureData::animation_signal`](crate::game::combat::CreatureData::animation_signal)).
    AnimationSignal,
    /// 9 and 10: a projectile is made in the hand, and leaves it (`OnAnimEventProjectileLoad` 0x006B6F60,
    /// `RaiseProjectileLaunched` 0x006AFA40).
    ProjectileLoad,
    ProjectileLaunch,
    /// 11: a clip begins to blend out, a mark of its `.evt` (the draw and sheathe overlays carry one, and the
    /// movement's start and stop clips). The reader every object has hands it to the body
    /// ([`ClipEventBody::blend_start`]), whose clip it is, under [`crate::animation::clip_end`]'s rules.
    BlendStart,
    /// 13: a one-shot clip is done. The animation task makes it at the clip's end, no clip's file holds it. The body
    /// applies [`crate::animation::clip_end::clip_done`] as its main clip ends; here it reaches the movement's
    /// animation alone, which ends the transition clip it holds on it.
    AnimationDone,
    /// 16: an emitter is detonated (`OnAnimEventDetonateEmitter` 0x006958A0). Not handed out here: it only draws.
    DetonateEmitter,
    /// 21: a blocked weapon's spark (`OnAnimEventWeaponBlocked` 0x006A5B70,
    /// [`engine_adds::on_anim_event_weapon_blocked`]): where the creature's model is at level of detail 2 or nearer the
    /// visual effect 8 is placed on it, and the event is taken either way.
    WeaponBlocked,
    /// 23 and 24: a start clip locks and unlocks the movement's animation; 25: a clip names the stop clip to play next;
    /// 26: a clip sets the phase the walk and run loops restart at. The movement's animation takes these
    /// (`MovementAnimController::OnAnimEvent` 0x00A6BFA0).
    MovementLock,
    MovementUnlock,
    MovementSetTransition,
    MovementSetOffset,
    /// 28: the creature loses its head.
    Decapitate,
    /// 29: the blood of a decapitation.
    DecapitateBlood,
    /// 30: the blood of a deathblow.
    DeathblowDamage,
    /// 31 and 32: a deathblow's second clips, the creature's own attack row for its weapons and the death row its
    /// killer's weapons give (`OnDeathblowAttackEvent` 0x006AABB0, `OnAnimEventDeathblowDieMerge` 0x006BFC80:
    /// [`on_deathblow_clip_event`]).
    DeathblowAttack,
    DeathblowDieMerge,
    /// 33: the game's speed, a deathblow's slow motion.
    GameSpeed,
    /// 34 and 37: a creature tied to a partner is drawn to the partner's attach point, the victim's end and the
    /// attacker's.
    VictimAttach,
    AttackerAttach,
    /// 35: the creature's controller stops meeting others (`DisableControllerCollision` 0x006A0DF0).
    ControllerOff,
    /// 36: the creature's controller meets others again.
    ControllerOn,
    /// 38: a visual effect played once.
    VfxInstant,
    /// 39 and 40: a node of the model is hidden, and shown.
    HideNode,
    ShowNode,
    /// Any other row: a footstep, a voice, a sound alone.
    Other(u32),
}

macro_rules! clip_event_ids {
    ($($id:literal => $kind:ident),+ $(,)?) => {
        impl ClipEventKind {
            /// The kind of a clip file's event number.
            pub fn of(id: u32) -> Self {
                match id {
                    $($id => Self::$kind,)+
                    3..=6 => Self::WeaponMoves(id),
                    other => Self::Other(other),
                }
            }

            /// The clip file's number for the kind.
            pub fn id(self) -> u32 {
                match self {
                    $(Self::$kind => $id,)+
                    Self::WeaponMoves(id) | Self::Other(id) => id,
                }
            }
        }
    };
}

clip_event_ids! {
    1 => AttackImpact,
    2 => AttackImpactReaction,
    7 => AbilityImpact,
    8 => AnimationSignal,
    9 => ProjectileLoad,
    10 => ProjectileLaunch,
    11 => BlendStart,
    13 => AnimationDone,
    16 => DetonateEmitter,
    21 => WeaponBlocked,
    23 => MovementLock,
    24 => MovementUnlock,
    25 => MovementSetTransition,
    26 => MovementSetOffset,
    28 => Decapitate,
    29 => DecapitateBlood,
    30 => DeathblowDamage,
    31 => DeathblowAttack,
    32 => DeathblowDieMerge,
    33 => GameSpeed,
    34 => VictimAttach,
    35 => ControllerOff,
    36 => ControllerOn,
    37 => AttackerAttach,
    38 => VfxInstant,
    39 => HideNode,
    40 => ShowNode,
}

/// One mark crossed by a playhead (the exe's `AnimationEvent` record: its id at +0, its owner at +0x14, the clip's
/// name at +0x18, its string at +0x1C).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipEvent {
    /// The object whose clip it is.
    pub owner: u32,
    pub kind: ClipEventKind,
    /// The file of the clip that raised it: the movement's animation tells its own clips by it.
    pub clip: Arc<str>,
    /// The mark's text: a hand, a rate, a node's name, a row, by its kind; made once with the clip, shared by every
    /// mark crossed.
    pub text: Arc<str>,
}

/// The body supplies clip and node information and applies visual changes. Core resolves combat.
pub trait ClipEventBody {
    /// RaiseAbilityImpact compares the event's animation to the current one at dispatch
    /// (0x006AF47B). A previous clip can still cross marks while fading out.
    fn current_ability_clip(&self, world: &crate::world::World, object: u32, file: &str) -> bool;
    /// A node of the object's model, by its name in any letter case, is hidden or shown
    /// (`CCCreature::OnHideShowNodeEvent` 0x006A05C0); a name the model lacks does nothing.
    fn show_node(&mut self, object: u32, node: &str, shown: bool);
    /// A head part's node is hidden or shown as a decapitation leaves it (the node lookup of
    /// `CAppearance::UpdateHeadPartVisibility` 0x006A6B90); whether the model has the node.
    fn set_head_node(&mut self, object: u32, node: &str, hidden: bool) -> bool;
    /// An event for the creature's movement animation, which picks its own kinds out of every event
    /// (`MovementAnimController::OnAnimEvent` 0x00A6BFA0); only a creature drawn is told.
    fn movement_animation_hears(&mut self, event: &ClipEvent);
    /// A clip of the object reached its BlendStart mark (`CCObject::OnAnimEventBlendStart` 0x00696BD0): the body, which
    /// alone knows the clip by its file (its row, how its tree plays it, whether it is the one playing), applies
    /// [`crate::animation::clip_end::blend_start`].
    fn blend_start(&mut self, object: u32, clip: &str);
    /// A line for the script trace.
    fn say(&mut self, line: String);
}

/// The client pass's hand-out of the frame (`ClientAIMaster::Update` 0x0064A2D0): while the world's clocks are
/// stopped nothing is handed out and nothing dropped (the paused branch returns first, 0x0064A30B); else each object
/// on the shown list hears its events, and what is left is dropped (0x0064A4A1).
pub fn hand_out_clip_events(game: &mut Game<'_>, body: &mut dyn ClipEventBody) {
    if game.world.client_update_held() || game.world.ecs().resource::<ClipEvents>().waiting() == 0 {
        return;
    }
    for object in game.world.visible_order().to_vec() {
        hand_out_to(game, body, object);
    }
    // Placeables (such as ballistas firing bolts on their transition clips) are not tracked by creature LOD's
    // `visible_order`, so dispatch any remaining waiting events belonging to active placeables in an area before
    // dropping untaken events (which still drops events for hidden/off-list creatures).
    let waiting_placeables: Vec<u32> = game
        .world
        .ecs()
        .resource::<ClipEvents>()
        .owners()
        .into_iter()
        .filter(|&id| {
            game.world.get(id).is_some_and(|o| o.kind == ObjectType::Placeable)
                && game.world.area(id).is_some()
                && game.world.activity(id).is_none_or(|a| a.active)
        })
        .collect();
    for placeable in waiting_placeables {
        hand_out_to(game, body, placeable);
    }
    game.world.ecs_mut().resource_mut::<ClipEvents>().drop_untaken();
}

/// One object's events handed to it in the order raised, each once (`CCObject::DispatchAnimationEvents` 0x0069A600).
/// A creature has its own readers, a placeable has its projectile load/launch readers (`CCPlaceable::OnAnimationEvent`
/// 0x0074C360), and any unhandled event falls through to the reader every object has.
pub fn hand_out_to(game: &mut Game<'_>, body: &mut dyn ClipEventBody, object: u32) {
    let kind = game.world.get(object).map(|o| o.kind);
    for event in game.world.ecs_mut().resource_mut::<ClipEvents>().take_for(object) {
        match kind {
            Some(ObjectType::Creature) => creature_hears(game, body, &event),
            Some(ObjectType::Placeable) => placeable_hears(game, body, &event),
            _ => {
                object_reader(game, body, &event);
            }
        }
    }
}

/// One event through a placeable's readers (`CCPlaceable::OnAnimationEvent` 0x0074C360): projectile load
/// (`CCPlaceable::OnAnimEventProjectileLoad` 0x00751410) and projectile fire (`CCObject::RaiseProjectileLaunched`
/// 0x006985A0 popping the placeable's loaded-shot queue and launching the projectile), falling through to the base
/// object reader otherwise.
fn placeable_hears(game: &mut Game<'_>, body: &mut dyn ClipEventBody, event: &ClipEvent) {
    match event.kind {
        ClipEventKind::ProjectileLoad => {
            crate::world::objects::placeables::placeable_on_anim_event_projectile_load(game, event.owner);
        }
        ClipEventKind::ProjectileLaunch => {
            let next = game
                .world
                .loaded_shots_mut(event.owner)
                .and_then(|s| (!s.queue.is_empty()).then(|| s.queue.remove(0)));
            if let Some(id) = next {
                crate::game::effects::projectiles::launch_projectile(game, id);
            }
        }
        _ => {
            object_reader(game, body, event);
        }
    }
}

/// One event through a creature's readers, in the exe's order (`CCCreature::OnAnimationEvent` 0x006C0BF0): the
/// reader of its kind, then the movement's animation (`ForwardAnimationEventToMovementController` 0x006A05B0, which
/// tells only a creature drawn: `MovementController::OnAnimEvent` 0x00A631F0), then the object's reader where no
/// creature's reader took it (0x006C0D2E).
fn creature_hears(game: &mut Game<'_>, body: &mut dyn ClipEventBody, event: &ClipEvent) {
    let taken = creature_reader(game, body, event);
    if movement::on_anim_event(game.world, event.owner) {
        body.movement_animation_hears(event);
    }
    if !taken {
        // CCObject::OnAnimationEvent (0x00694EE0) calls the creature's virtual handlers after movement.
        match event.kind {
            ClipEventKind::ProjectileLoad => projectiles::load(game, event.owner),
            ClipEventKind::ProjectileLaunch => projectiles::launch(game, event.owner),
            _ => {
                object_reader(game, body, event);
            }
        }
    }
}

/// The creature's reader for an event's kind (the switch at 0x006C0C3E); whether one took it. A reader's own answer
/// is not kept apart from "taken": the object's reader has no case for a kind a creature's reader has.
fn creature_reader(game: &mut Game<'_>, body: &mut dyn ClipEventBody, event: &ClipEvent) -> bool {
    let (creature, text) = (event.owner, &*event.text);
    match event.kind {
        ClipEventKind::WeaponMoves(id) => {
            // HandleEquipAnimationEvent (0x006A64B0) takes the mark even from a fading clip or an empty hand.
            if let Some(owner) = game.world.creature_mut(creature) {
                crate::world::creature::drawn_weapons::equip_animation_event(owner, id as i32);
            }
        }
        ClipEventKind::AbilityImpact => {
            // RaiseAbilityImpact (0x006AF47B) checks the playing row and the armed cast.
            // Both UseAbility and ExecuteEffect hear the mark before the world advances.
            if body.current_ability_clip(game.world, creature, &event.clip) {
                crate::game::combat::ability::animation_impact(game.world, game.tables, creature, text);
            }
        }
        // Case 8 (0x006C0C6B): the mark's text as `wcstol` base 0 reads it (`ECString::WideToLongSigned` 0x004C0950)
        // is kept on the creature. The case leaves the event untaken, so the object's reader is asked after it.
        ClipEventKind::AnimationSignal => {
            if let Some(owner) = game.world.creature_mut(creature) {
                owner.animation_signal = crate::scripting::strings::wcstol(text);
            }
            return false;
        }
        ClipEventKind::AttackImpact => {
            if let Some((target, result)) = swing::on_anim_event_attack_impact(game, creature, text) {
                let now = game.world.clock().now;
                body.say(format!("{now:.2} s: object {creature} strikes {target}: {result}"));
            }
        }
        ClipEventKind::AttackImpactReaction => {
            use crate::game::performing::{EVADE_V1, play_miss_evade_reaction};
            if let Some(target) = on_attack_impact_reaction_event(game.world, creature, text)
                && let Some(row) = play_miss_evade_reaction(
                    game,
                    creature,
                    target,
                    game.tables.has_animation(game.world, target, EVADE_V1) == Some(true),
                    crate::random::Randoms::crt_rand,
                )
            {
                let now = game.world.clock().now;
                body.say(format!("{now:.2} s: object {target} evades {creature} (row {row})"));
            }
        }
        ClipEventKind::Decapitate => {
            // `CCCreature::OnDecapitateEvent` 0x006AAC20.
            character::on_decapitate_event(game.world, creature, |node, hidden| {
                body.set_head_node(creature, node, hidden)
            });
        }
        // The effects' readers (`OnAnimEventDecapitateVFX` 0x006A5C10, `OnAnimEventDeathblowDamage` 0x006A62F0).
        ClipEventKind::DecapitateBlood => {
            engine_adds::on_anim_event_decapitate_vfx(game.world, game.tables, creature);
        }
        ClipEventKind::DeathblowDamage => engine_adds::on_anim_event_deathblow_damage(game, creature, text),
        ClipEventKind::WeaponBlocked => engine_adds::on_anim_event_weapon_blocked(game.world, creature),
        ClipEventKind::VictimAttach | ClipEventKind::AttackerAttach => {
            // `CCCreature::OnAttachPointEvent` 0x0069E5B0.
            let kind = event.kind.id() as i32;
            sync_align::on_attach_point_event(game.world, creature, kind, text);
        }
        ClipEventKind::DeathblowAttack | ClipEventKind::DeathblowDieMerge => {
            return on_deathblow_clip_event(game, creature, event.kind);
        }
        // 0x006C0CC6 and 0x006C0CCF: the two marks are read from the same playhead. A death or
        // flight interrupted before mark 35 must not disable its controller after it has ended.
        ClipEventKind::ControllerOff => movement::disable_controller_collision(game.world, creature),
        ClipEventKind::ControllerOn => movement::enable_controller_collision(game.world, game.tables, creature),
        // 0x006A0605-0x006A0640 constructs the lookup name from the complete event
        // value. Whitespace is part of the node name, not argument padding.
        ClipEventKind::HideNode => body.show_node(creature, text, false),
        ClipEventKind::ShowNode => body.show_node(creature, text, true),
        _ => return false,
    }
    true
}

/// A deathblow's clip reached the mark that plays its second clip (`CCCreature::OnDeathblowAttackEvent` 0x006AABB0 for
/// 31, `CCCreature::OnAnimEventDeathblowDieMerge` 0x006BFC80 for 32); whether the event was taken.
///
/// The row is the creature's own deathblow attack for the weapons it holds (31, `GetDeathblowAttackAnimationId`
/// 0x006A9140: 0x150 to 0x152), or the death its killer's weapons give (32, `GetKillerDeathAnimation` 0x006BF8A0: 0x16C
/// to 0x16E, the killer the creator of the first death effect it holds). With a row, the creature's root motion is let
/// go (`ResetRootMotion` 0x006A2150) and the row played at speed 1.0 with the weight jumping at once (`Play(row, 1.0,
/// -1.0, 0)`, [`crate::animation::play::played`]: the root motion begun anew on the row's clip, its pair kept, the
/// fourth argument 0), in that order. With none (no weapon set that has one, no killer that is a creature) nothing is done and the event
/// is not taken, so it goes on to the reader every object has, which has no case for it.
fn on_deathblow_clip_event(game: &mut Game<'_>, creature: u32, kind: ClipEventKind) -> bool {
    let world = &mut *game.world;
    let Some((attack, death)) = crate::game::effects::death::killer_rows(world, creature) else {
        return false;
    };
    let row = if kind == ClipEventKind::DeathblowDieMerge {
        death
    } else {
        attack
    };
    if row == 0 {
        return false;
    }
    if let Some(c) = world.creature_mut(creature) {
        c.root_motion.reset(); // `ResetRootMotion` 0x006A2150
    }
    crate::animation::play::played(world, game.tables, creature, row, 1.0, -1.0, false);
    true
}

/// The reader every object has (`CCObject::OnAnimationEvent` 0x00694EE0); whether it took the event.
fn object_reader(game: &mut Game<'_>, body: &mut dyn ClipEventBody, event: &ClipEvent) -> bool {
    let (object, text) = (event.owner, &*event.text);
    match event.kind {
        ClipEventKind::BlendStart => body.blend_start(object, &event.clip),
        // `CCObject::OnAnimEventGameSpeed` 0x00696D20.
        ClipEventKind::GameSpeed => game.world.interface_mut().time_scale.animation_event(text, object),
        // `CCObject::OnAnimEventVFXInstant` 0x00696DE0.
        ClipEventKind::VfxInstant => script_commands::anim_event_vfx_instant(game, object, text),
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{ClipEventKind, ClipEvents};
    use crate::game::commands::contract_tests::{FRAME_MS, Stage};
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// The numbers a clip's file holds for the marks the tests raise (events.gda).
    const FOOTSTEP: u32 = 17;
    const ANIMATION_SIGNAL: u32 = 8;
    const DECAPITATE: u32 = 28;
    const CONTROLLER_ON: u32 = 36;
    const VFX_INSTANT: u32 = 38;
    const HIDE_NODE: u32 = 39;
    const SHOW_NODE: u32 = 40;
    /// A row of the visual effects' table, as a VFXInstant mark's text names one.
    const EFFECT_ROW: &str = "1014";

    /// A creature that is shown: on the client pass's list.
    fn shown_creature(s: &mut Stage) -> u32 {
        let c = s.creature(Vec3::ZERO);
        s.show(c);
        c
    }

    /// A sword and shield draw moves the shield first. Both hands respond even without a weapon or command.
    #[test]
    fn weapon_marks_move_only_the_named_hand_in_clip_order() {
        let mut s = Stage::new();
        let owner = shown_creature(&mut s);
        let hands = |s: &Stage| {
            let combat = &s.w.creature(owner).unwrap().combat;
            (combat.main_hand_drawn(), combat.off_hand_drawn())
        };
        for (mark, expected) in [
            (4, (false, true)),
            (3, (true, true)),
            (5, (false, true)),
            (6, (false, false)),
        ] {
            s.raise(owner, mark, "");
            s.frame(FRAME_MS);
            assert_eq!(hands(&s), expected, "event {mark}");
        }
        for mark in [3, 4, 5] {
            s.raise(owner, mark, "");
        }
        s.frame(FRAME_MS);
        assert_eq!(hands(&s), (false, true));
    }

    /// Heal's area cast (10104, row 247) reaches event 7 before the event drain,
    /// even when the caster has no command step left to run this frame.
    #[test]
    fn heal_mark_queues_impact_before_the_command_step() {
        use crate::game::combat::{CastRecord, ability};
        use crate::game::commands::{CommandData, USE_ABILITY};
        let mut s = Stage::new();
        let owner = shown_creature(&mut s);
        let target = shown_creature(&mut s);
        s.w.orders_mut(owner).unwrap().current = Some(CommandData {
            kind: USE_ABILITY,
            ints: vec![10104],
            objects: vec![target],
            ..Default::default()
        });
        s.w.creature_data_mut(owner).cast = CastRecord {
            ability: 10104,
            target,
            ..CastRecord::RESET
        };
        s.raise(owner, 7, "");
        let hand_out = |s: &mut Stage| {
            super::hand_out_clip_events(
                &mut crate::game::Game::new(&mut s.w, &crate::game::NoTables, None),
                &mut s.heard,
            );
        };
        hand_out(&mut s);
        let impacts: Vec<_> = s
            .queued()
            .into_iter()
            .filter(|(_, e)| e.kind == ability::ABILITY_CAST_IMPACT)
            .map(|(to, e)| (to, e.data.ints()[0], e.target))
            .collect();
        assert_eq!(impacts, [(owner, 10104, target)]);
        // EndShared cleared the cast while a second mark was pending.
        s.raise(owner, 7, "");
        ability::reset_cast_record(&mut s.w, owner);
        hand_out(&mut s);
        assert!(!s.queued().iter().any(|(_, e)| e.kind == ability::ABILITY_CAST_IMPACT));
    }

    #[test]
    fn cast_marks_are_delivered_in_order_once_without_a_hit_limit() {
        use crate::game::combat::{CastRecord, ability};
        use crate::game::commands::{CommandData, EXECUTE_EFFECT, USE_ABILITY};
        let mut s = Stage::new();
        let owner = shown_creature(&mut s);
        s.w.orders_mut(owner).unwrap().current = Some(CommandData {
            kind: USE_ABILITY,
            ..Default::default()
        });
        s.w.creature_data_mut(owner).cast = CastRecord {
            ability: 700,
            target: owner,
            ..CastRecord::RESET
        };
        let drain = |s: &mut Stage| {
            super::hand_out_clip_events(
                &mut crate::game::Game::new(&mut s.w, &crate::game::NoTables, None),
                &mut s.heard,
            );
            s.queued()
                .into_iter()
                .filter(|(_, e)| e.kind == ability::ABILITY_CAST_IMPACT)
                .map(|(_, e)| (e.data.ints()[2], e.data.ints().get(3).copied()))
                .collect::<Vec<_>>()
        };
        assert!(drain(&mut s).is_empty());
        for _ in 0..3 {
            for text in ["Left", "|PlayHit", ""] {
                s.raise(owner, 7, text);
            }
        }
        assert_eq!(
            drain(&mut s),
            [
                (1, Some(0)),
                (2, Some(1)),
                (3, None),
                (4, Some(0)),
                (5, Some(1)),
                (6, None),
                (7, Some(0)),
                (8, Some(1)),
                (9, None)
            ]
        );
        assert!(drain(&mut s).is_empty());
        s.w.orders_mut(owner).unwrap().current.as_mut().unwrap().kind = EXECUTE_EFFECT;
        s.raise(owner, 7, "Left");
        assert_eq!(drain(&mut s), [(10, Some(0))]);
        s.w.creature_data_mut(owner).cast = CastRecord::RESET;
        s.raise(owner, 7, "Left");
        assert!(drain(&mut s).is_empty(), "a released cast cannot hit again");
    }

    /// The nodes hidden and shown so far, by name.
    fn nodes(s: &Stage) -> Vec<(u32, &str, bool)> {
        s.heard
            .nodes
            .iter()
            .map(|(o, n, shown)| (*o, n.as_str(), *shown))
            .collect()
    }

    /// When a deathblow's clip reaches its mark 31 the creature shall let go its root motion and play, at once, the
    /// deathblow attack of the weapons it holds; at its mark 32, the death its killer's weapons give; a creature with
    /// no such row (no weapons that have one, no killer) shall play nothing (`OnDeathblowAttackEvent` 0x006AABB0,
    /// `OnAnimEventDeathblowDieMerge` 0x006BFC80).
    #[test]
    fn a_deathblows_marks_play_the_attackers_and_the_victims_second_clips() {
        use crate::game::combat::combat_data::WeaponSet;
        const DEATHBLOW_ATTACK: u32 = 31;
        const DEATHBLOW_DIE_MERGE: u32 = 32;
        let mut s = Stage::new();
        let (killer, victim) = (shown_creature(&mut s), shown_creature(&mut s));
        for c in [killer, victim] {
            s.w.creature_data_mut(c).root_motion = crate::ai::movement::root_motion::holding_a_clip();
        }
        let wield = |s: &mut Stage, c: u32, set: WeaponSet| {
            s.w.creature_data_mut(c).combat.set_weapon_set(set);
        };
        wield(&mut s, killer, WeaponSet::TwoHanded);
        wield(&mut s, victim, WeaponSet::None);
        s.w.effects_mut(victim).unwrap().push(crate::game::effects::EffectData {
            kind: crate::game::effects::record::TYPE_DEATH,
            creator: killer,
            ..Default::default()
        });
        s.raise(killer, DEATHBLOW_ATTACK, "");
        s.raise(victim, DEATHBLOW_DIE_MERGE, "");
        // The victim holds no weapons with a deathblow of its own, and nothing killed the killer.
        s.raise(victim, DEATHBLOW_ATTACK, "");
        s.raise(killer, DEATHBLOW_DIE_MERGE, "");
        s.frame(FRAME_MS);
        let mut played: Vec<_> =
            s.w.told::<crate::animation::play::Played>()
                .iter()
                .map(|p| (p.object, p.row))
                .collect();
        played.sort_unstable();
        let mut wanted = [(killer, 0x151), (victim, 0x16D)];
        wanted.sort_unstable();
        assert_eq!(
            played, wanted,
            "the two-handed deathblow, and the death its killer's weapons give"
        );
        for c in [killer, victim] {
            assert!(
                !s.w.creature(c).unwrap().root_motion.is_root_motion_clip_held(),
                "the root motion let go before the play, which holds no clip where the row's has no gob track"
            );
        }
    }

    /// When a creature's clip crosses an AnimationSignal mark, the creature shall immediately keep the mark's text as
    /// the number `wcstol` base 0 reads from it, a later mark's replacing an earlier one's; a creature whose clips
    /// cross none keeps the 0 it was made with. [CCCreature::OnAnimationEvent 0x006C0BF0, case 8 at 0x006C0C6B:
    /// `animationSignal = ECString(value).WideToLongSigned()`; the constructor's `animationSignal(0)`]
    #[test]
    fn an_animation_signal_mark_keeps_its_number_on_the_creature() {
        let mut s = Stage::new();
        let (owner, other) = (shown_creature(&mut s), shown_creature(&mut s));
        let signal = |s: &Stage, c: u32| s.w.creature(c).unwrap().animation_signal;
        assert_eq!((signal(&s, owner), signal(&s, other)), (0, 0));
        // (the mark's text, the number kept)
        for (text, kept) in [
            ("1", 1),
            (" -3", -3),
            ("0x10", 16),
            ("7 crust", 7),
            ("", 0),
            ("crust", 0),
        ] {
            s.raise(owner, ANIMATION_SIGNAL, text);
            s.frame(FRAME_MS);
            assert_eq!(signal(&s, owner), kept, "text {text:?}");
            assert_eq!(signal(&s, other), 0, "text {text:?}");
        }
        // Two marks in one pass: the later one's number stands.
        s.raise(owner, ANIMATION_SIGNAL, "4");
        s.raise(owner, ANIMATION_SIGNAL, "5");
        s.frame(FRAME_MS);
        assert_eq!(signal(&s, owner), 5);
    }

    /// events.gda IDs used by CCCreature::OnAnimationEvent (0x006C0BF0), the movement
    /// controller (0x00A6BFA0) and CCObject::OnAnimationEvent (0x00694EE0).
    #[test]
    fn clip_event_numbers_match_their_kinds() {
        use ClipEventKind::*;

        let cases = [
            (1, AttackImpact),
            (2, AttackImpactReaction),
            (7, AbilityImpact),
            (8, AnimationSignal),
            (9, ProjectileLoad),
            (10, ProjectileLaunch),
            (11, BlendStart),
            (13, AnimationDone),
            (16, DetonateEmitter),
            (21, WeaponBlocked),
            (23, MovementLock),
            (24, MovementUnlock),
            (25, MovementSetTransition),
            (26, MovementSetOffset),
            (28, Decapitate),
            (29, DecapitateBlood),
            (30, DeathblowDamage),
            (31, DeathblowAttack),
            (32, DeathblowDieMerge),
            (33, GameSpeed),
            (34, VictimAttach),
            (35, ControllerOff),
            (36, ControllerOn),
            (37, AttackerAttach),
            (38, VfxInstant),
            (39, HideNode),
            (40, ShowNode),
        ];
        for (number, kind) in cases {
            assert_eq!(ClipEventKind::of(number), kind);
            assert_eq!(kind.id(), number);
        }
        for id in 3..=6 {
            assert_eq!(ClipEventKind::of(id), WeaponMoves(id));
            assert_eq!(WeaponMoves(id).id(), id);
        }
        for id in [0, 12, 14, 15, 17, 18, 19, 20, 22, 27, 255, 65535, u32::MAX]
            .into_iter()
            .chain(41..=64)
        {
            assert_eq!(ClipEventKind::of(id), Other(id));
            assert_eq!(Other(id).id(), id);
        }
    }

    /// One object's events come to it in the order they were raised (`TakeEventsFor` 0x0080F380 keeps the list's
    /// order), and the objects are served in the shown list's order, whoever's event was raised first.
    #[test]
    fn events_are_handed_out_object_by_object_in_the_shown_lists_order_each_objects_in_the_order_raised() {
        let mut s = Stage::new();
        let (first, second) = (shown_creature(&mut s), shown_creature(&mut s));
        s.raise(second, HIDE_NODE, "a");
        s.raise(first, HIDE_NODE, "b");
        s.raise(second, SHOW_NODE, "c");
        s.raise(first, SHOW_NODE, "d");
        s.frame(FRAME_MS);
        assert_eq!(
            nodes(&s),
            [
                (first, "b", false),
                (first, "d", true),
                (second, "a", false),
                (second, "c", true)
            ]
        );
    }

    /// An owner that is not on the shown list at the pass never hears its event: the pass drops what nobody took
    /// (`ClearEvents` 0x0080E3A0, the call at 0x0064A4A1), so being shown a frame later is too late.
    #[test]
    fn an_owner_not_shown_at_the_pass_never_hears_its_event() {
        let mut s = Stage::new();
        let c = s.creature(Vec3::ZERO);
        s.hide(c);
        s.raise(c, HIDE_NODE, "hood");
        s.frame(FRAME_MS);
        assert!(s.heard.nodes.is_empty());
        assert_eq!(
            s.w.ecs().resource::<ClipEvents>().waiting(),
            0,
            "dropped at the pass's end"
        );
        s.show(c);
        s.frame(FRAME_MS);
        assert!(s.heard.nodes.is_empty());
    }

    /// While the world's clocks are stopped the pass hands nothing out and drops nothing (the paused branch returns
    /// first, 0x0064A30B): the event waits and is heard in the first pass after the clocks run again.
    #[test]
    fn while_the_clocks_are_stopped_an_event_waits_and_is_heard_when_they_run_again() {
        let mut s = Stage::new();
        let c = shown_creature(&mut s);
        s.raise(c, HIDE_NODE, "hood");
        s.w.set_paused(true, false);
        s.frame(FRAME_MS);
        assert!(s.heard.nodes.is_empty());
        assert_eq!(s.w.ecs().resource::<ClipEvents>().waiting(), 1, "kept");
        s.w.set_paused(false, false);
        s.frame(FRAME_MS);
        assert_eq!(nodes(&s), [(c, "hood", false)]);
    }

    /// `CCCreature::OnAnimationEvent` 0x006C0BF0: after the reader of its kind every event of a drawn creature is
    /// told to its movement's animation (0x006A05B0), an event with no reader of its own too.
    #[test]
    fn a_creatures_event_goes_to_the_reader_of_its_kind_and_then_to_its_movements_animation() {
        let mut s = Stage::new();
        let c = shown_creature(&mut s);
        s.raise(c, HIDE_NODE, "hood");
        s.raise(c, FOOTSTEP, "");
        s.frame(FRAME_MS);
        assert_eq!(s.heard.order, ["node", "movement", "movement"]);
        let told: Vec<ClipEventKind> = s.heard.movement.iter().map(|e| e.kind).collect();
        assert_eq!(told, [ClipEventKind::HideNode, ClipEventKind::Other(FOOTSTEP)]);
    }

    /// An event no reader of the creature's takes goes on to the reader every object has (0x006C0D2E,
    /// `CCObject::OnAnimationEvent` 0x00694EE0): a VFXInstant mark makes the creature's instant visual effect of the
    /// row its text names.
    #[test]
    fn an_event_no_reader_of_the_creatures_takes_goes_to_the_reader_every_object_has() {
        let mut s = Stage::new();
        let c = shown_creature(&mut s);
        s.raise(c, VFX_INSTANT, EFFECT_ROW);
        s.frame(FRAME_MS);
        let made: Vec<u32> = s.w.visuals().played_once().iter().map(|(on, _)| *on).collect();
        assert_eq!(made, [c]);
    }

    /// An object that is no creature has the one reader every object has: a VFXInstant mark makes its effect, a mark
    /// only a creature reads does nothing, and nothing is told to a movement's animation.
    #[test]
    fn an_object_that_is_no_creature_hears_only_what_every_object_reads() {
        let mut s = Stage::new();
        let p = s.w.add(ObjectType::Placeable, "p", "", s.area, Vec3::ZERO);
        s.show(p);
        s.raise(p, HIDE_NODE, "lid");
        s.raise(p, VFX_INSTANT, EFFECT_ROW);
        s.frame(FRAME_MS);
        assert!(s.heard.order.is_empty());
        assert_eq!(s.w.visuals().played_once().len(), 1);
    }

    /// The creature's readers that change the game's own state (the cases of 0x006C0BF0's switch): a Decapitate mark
    /// makes the creature headless and asks its head parts' nodes of the body (`OnDecapitateEvent` 0x006AAC20); a
    /// controller-on mark counts the creature's controller in again (`EnableControllerCollision` 0x006A0E10).
    #[test]
    fn a_mark_changes_the_creature_as_the_reader_of_its_kind_says() {
        let mut s = Stage::new();
        let c = shown_creature(&mut s);
        s.raise(c, ClipEventKind::ControllerOff.id(), "");
        s.frame(FRAME_MS);
        assert_eq!(crate::ai::movement::interaction_count(&s.w, c), 0);
        assert!(s.w.place(c).unwrap().placement.manual);
        s.raise(c, DECAPITATE, "");
        s.raise(c, CONTROLLER_ON, "");
        s.frame(FRAME_MS);
        assert!(s.w.creature_data(c).decapitated);
        assert!(s.heard.order.contains(&"head"));
        assert_eq!(crate::ai::movement::interaction_count(&s.w, c), 1);
        assert!(!s.w.place(c).unwrap().placement.manual);
    }

    /// A shooting placeable (such as a ballista playing `prp_ballista_01.fire.ani`) loads its bolt on
    /// `ProjectileLoad` (9) and launches it from its posed `CrustHook2` on `ProjectileLaunch` (10).
    #[test]
    fn a_placeable_loads_and_launches_its_projectile_on_clip_events_9_and_10() {
        use crate::game::effects::projectiles::Phase;
        use crate::math::Quat;
        use crate::test_support::TableRows;

        const PROJECTILE_LOAD: u32 = 9;
        const PROJECTILE_LAUNCH: u32 = 10;

        let tables = TableRows::default()
            .int(crate::game::items::BITM_BASE, "Projectile", 51, 11)
            .int(crate::tables::prj_base::ID, "Simulation", 11, 1)
            .float(crate::tables::prj_base::ID, "InitialSpeed", 11, 35.0);

        let mut s = Stage::new();
        let ballista = s.w.add(ObjectType::Placeable, "genip_ballista", "", s.area, Vec3::ZERO);
        // Placeables whose fade/scene state takes them off `visible_order` still fire their `ProjectileLoad` /
        // `ProjectileLaunch` marks while active in an area.
        s.w.visible_objects_mut().set_listed(ballista, false);
        let bolt = s.w.add(ObjectType::Item, "gen_im_ballista_bolt", "", 0, Vec3::ZERO);
        s.w.insert_part(
            bolt,
            crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
                base_item: 51,
                stack: 1,
                ..Default::default()
            }),
        );
        s.w.holdings_mut(ballista).unwrap().inventory.push(bolt);
        let hook_pos = Vec3::new(1.0, 2.0, 3.0);
        let hook_turn = Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0);
        let posed = &mut s.w.model_state_mut(ballista).unwrap().posed;
        posed.crust_nodes.push((2, hook_pos));
        posed.crust_turns.push(hook_turn);

        // Event 9 (ProjectileLoad) creates a held projectile owned by the ballista on its loaded_shots queue.
        s.raise(ballista, PROJECTILE_LOAD, "");
        super::hand_out_clip_events(&mut crate::game::Game::new(&mut s.w, &tables, None), &mut s.heard);
        let loaded_id = s.w.loaded_shots(ballista).unwrap().queue[0];
        let proj = s.w.projectile(loaded_id).expect("projectile created");
        assert_eq!(proj.owner, ballista);
        assert_eq!(proj.kind, 11);
        assert_eq!(proj.phase, Phase::Held);

        // Event 10 (ProjectileLaunch) pops the queue and launches the projectile from CrustHook2.
        s.raise(ballista, PROJECTILE_LAUNCH, "");
        super::hand_out_clip_events(&mut crate::game::Game::new(&mut s.w, &tables, None), &mut s.heard);
        assert!(s.w.loaded_shots(ballista).unwrap().queue.is_empty());
        let proj = s.w.projectile(loaded_id).expect("projectile still in world");
        assert_eq!(proj.phase, Phase::Flying);
        assert_eq!(proj.flying.at, hook_pos);
    }
}
