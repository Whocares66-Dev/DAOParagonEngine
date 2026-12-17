//! Update a creature’s combat or exploration animation stance.

use crate::creature::clipset::{ClipSet, PAUSE_ROW};
use crate::scripting::install_data::InstallData;
use crate::scripting::objects::Draws;
use crate::scripting::performer::{Performer, combat_moves::play_overlay_for_weapons};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::sync_align::{SyncAlign, SyncRequest};
use paragon_core::game::combat::CreatureData;
use paragon_core::game::combat::combat_state::{self, PendingCombatBody};
use paragon_core::game::performing::is_animation_active;
use paragon_core::world::game::Data;
use paragon_core::world::resources::SyncRequests;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::state::timer::WorldClock;

/// A creature in combat (its combat state set) stands and moves as its combat trees have it: their
/// pause its idle, their run its move at the appearance's Game_CbtSpeed (the engine's combat
/// movement, apr_base); out of combat its exploring pause and walk again. An idle creature takes up
/// the new idle at once; one under way keeps its clip until its command ends. The hero's walk cycle
/// and pause are walk.rs's (its Walker's), swapped the same way.
pub(in crate::scripting) fn stance(
    mut commands: Commands,
    clock: Option<Res<WorldClock>>,
    pass: Option<Res<crate::scripting::world_pass::PassCreature>>,
    install: Option<Res<crate::world::level::Install>>,
    mut frame: super::StanceFrame,
    mut replays: Option<MessageWriter<paragon_core::animation::play::RowPlay>>,
) {
    // Worksheet 1 is the merged abi_base table (core's animation::trees::mode_trees).
    const ABILITIES_WORKSHEET: i32 = 1;

    let (Some(clock), Some(entity)) = (clock, pass.and_then(|p| p.entity)) else {
        return;
    };
    let Ok((draws, mut performer, mut player, mut transitions, mut walker, clip_tree)) = frame.bodies.get_mut(entity)
    else {
        return;
    };
    let (Ok((obj, creature, pending)), Some(mut rows)) = (frame.objects.get_mut(draws.0), frame.rows.of_mut(entity))
    else {
        return;
    };
    let object = obj.id;
    let now = clock.now as f32;
    let asked = if let Some(mut pending) = pending {
        commands.entity(draws.0).try_remove::<PendingCombatBody>();
        std::mem::take(&mut pending.0)
    } else {
        Vec::new()
    };
    // `SetCombatTrees` (0x006A7F30) has no dead test: a creature's trees follow its asks dead or alive, so a
    // `LeaveCombat` (0x006ABBF0) that reaches them on a corpse is not lost to its revival.
    let Some(o) = creature else {
        return;
    };
    let install = install.as_ref().map(|i| i.0.as_ref());
    let replay = (|| {
        if !performer.stance_known {
            // The creature's load.
            let keeps_drawn = o.combat.keeps_weapons_drawn();
            performer.stance_known = true;
            performer.stance_wanted =
                combat_state::combat_trees_at_load(o.combat.state(), keeps_drawn, o.combat.weapons_drawn());
        }
        for change in asked {
            match change {
                combat_state::BodyChange::Overlay { row, unless } => {
                    // `CCObject::IsAnimationActive` (0x00694E20): the row's clip has weight, as the playing animation
                    // (`GetPlayingAnimation` 0x006956B8, the recorded +0x13C) or the overlay under way.
                    let playing = Some(rows.current());
                    if !unless
                        .iter()
                        .any(|&r| is_animation_active(playing, performer.drawing, r, now))
                    {
                        let draw = row == combat_state::OVERLAY_DRAW;
                        play_overlay_for_weapons(&mut performer, &mut player, o.combat.weapons_drawn(), draw, now);
                    }
                }
                combat_state::BodyChange::Trees(on) => performer.stance_wanted = on,
            }
        }
        if performer.stance_wanted == performer.in_combat() {
            return None;
        }
        let fighting = performer.stance_wanted;
        let to = if fighting {
            performer.fighting
        } else {
            performer.exploring
        }?;
        // The animation playing (AnimBase +0x13C) and the file its row comes from, before and after the trees' order
        // changes: the exe replays it where the tree it is found in changed (0x006A82DA), whatever the animation is,
        // and not otherwise. The recorded row (`GetPlayingAnimation` 0x006956B8): the movement controller's 0 while it
        // walks, which no tree holds.
        let current = Some(rows.current()); // SetCombatTrees reads +0x13C at 0x006A80FF
        let file_of = |performer: &Performer, row: i32| {
            install
                .zip(clip_tree)
                .and_then(|(i, tree)| crate::scripting::performer::clips::row_file(i, *tree, performer, row))
                .map(|(file, _)| file)
        };
        let before = current.and_then(|row| file_of(&performer, row));
        // `SetCombatTrees` (0x006A7F30): the list's moves with the creature's modes, and the combat flag. An appearance
        // whose ModelTree or CombatModelTree is empty has its trees left alone and nothing replayed (0x006A82DA is not
        // reached).
        let mut trees_touched = false;
        if let (Some(i), Some(tree)) = (install, clip_tree) {
            let data = InstallData::new(i, None);
            let appearance = paragon_core::animation::trees::AppearanceTrees::of(&data, tree.appearance);
            trees_touched = !appearance.model.is_empty() && !appearance.combat_model.is_empty();
            frame.modes.clear();
            frame.modes.extend(
                o.modal
                    .iter()
                    .filter_map(|&ability| data.m2da_string(ABILITIES_WORKSHEET, "BlendTree", ability, ""))
                    .filter(|tree| !tree.is_empty()),
            );
            // The body's list moved (the rows' own, the base's +0x64), and the clips followed.
            rows.trees_mut().set_combat_trees(fighting, &appearance, &frame.modes);
            performer.clips.follow(rows.trees(), |set, row| {
                crate::scripting::performer::clips::tree_file(i, *tree, set, row)
            });
        }
        performer.clips.set_combat_flag(fighting);
        let after = current.and_then(|row| file_of(&performer, row));
        // The root tree name of the animation playing, before and after (0x006A82DA), for the pause row as for any
        // other: its clip is that of the first tree of the list that has it.
        let replay = current.filter(|_| {
            trees_touched && paragon_core::game::performing::combat_trees_replay(before.as_deref(), after.as_deref()) // SetWeaponState's call of SetCombatTrees, 0x007A5020
        });
        performer.pause = to.pause;
        if performer.walk.is_some() {
            performer.walk = to.walk;
            performer.run = to.run;
        }
        if walker.walk.is_some() || walker.run.is_some() {
            walker.walk = to.walk.map(|(node, _)| node);
            walker.run = to.run.map(|(node, _)| node);
            walker.pause = Some(to.pause);
        }
        walker.walk_speed = to.speed;
        walker.clip_speed = to.clip_speed;
        walker.run_speed = to.run_speed;
        walker.run_clip_speed = to.run_clip_speed;
        match replay {
            Some(row) if row == crate::creature::clipset::PAUSE_ROW => {
                let blend =
                    std::time::Duration::from_secs_f32(1.0 / paragon_core::game::performing::COMBAT_TREES_REPLAY_BLEND);
                transitions
                    .play(&mut rows, &mut player, PAUSE_ROW, to.pause, blend)
                    .repeat();
                // The replay is `CCCreature::Play(anim, 1.0, 2.5, 1)` (0x006A8301), which lets go of the pair
                // (0x006AA820).
                if let Some(sync) = &mut frame.sync {
                    sync.stop_pair(object, draws.0);
                }
                None
            }
            other => other,
        }
    })();
    if let (Some(row), Some(replays)) = (replay, replays.as_mut()) {
        replays.write(paragon_core::animation::play::RowPlay {
            blend: paragon_core::game::performing::COMBAT_TREES_REPLAY_BLEND,
            object,
            row,
        });
    }
}

#[derive(SystemParam)]
pub(in crate::scripting) struct StanceFrame<'w, 's> {
    bodies: Query<
        'w,
        's,
        (
            &'static Draws,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static mut ClipSet,
            &'static mut crate::world::level::Walker,
            Option<&'static crate::world::level::ClipTree>,
        ),
    >,
    objects: Query<
        'w,
        's,
        (
            &'static Object,
            Option<&'static CreatureData>,
            Option<&'static mut PendingCombatBody>,
        ),
    >,
    rows: crate::creature::clipset::RowsMut<'w, 's>,
    sync: Option<StanceSync<'w, 's>>,
    modes: Local<'s, Vec<String>>,
}

#[derive(SystemParam)]
struct StanceSync<'w, 's> {
    objects: Res<'w, Objects>,
    kinds: Query<'w, 's, &'static Object>,
    aligns: Query<'w, 's, &'static mut SyncAlign>,
    requests: ResMut<'w, SyncRequests>,
}

impl StanceSync<'_, '_> {
    fn stop_pair(&mut self, owner: u32, entity: Entity) {
        self.stop_rate(owner, entity);
        // Setting the owner's rate may unlink the partner. Resolve the link afterward, as after_play does.
        if let Some(partner) = self.aligns.get(entity).ok().and_then(|align| align.partner)
            && let Some(target) = self.objects.entity(partner)
            && self
                .kinds
                .get(target)
                .is_ok_and(|object| object.kind == ObjectType::Creature)
            && self.aligns.get(target).is_ok_and(|align| align.partner_bound_to(owner))
        {
            self.stop_rate(partner, target);
        }
    }

    fn stop_rate(&mut self, owner: u32, entity: Entity) {
        let Ok(mut align) = self.aligns.get_mut(entity) else {
            return;
        };
        let effects = align.set_rate(0.0);
        if let Some(unlinked) = effects.unlink.and_then(|id| self.objects.entity(id))
            && let Ok(mut align) = self.aligns.get_mut(unlinked)
        {
            align.partner = None;
        }
        if effects.clear_root_motion_flags {
            self.requests.0.push(SyncRequest::ClearRootMotionFlags(owner));
        }
        if effects.rebase_root_motion {
            self.requests.0.push(SyncRequest::RebaseRootMotion(owner));
        }
    }
}
