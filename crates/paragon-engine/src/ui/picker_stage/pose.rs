//! Opening poses, animation transitions, and their sound and crust events.

use super::{PickerClone, clones::Revealed, entries::entry_row};
use crate::ui::gui::SharedTree;
use crate::world::level::{Install, LevelRoot};
use bevy::prelude::*;
use paragon_core::game::party::{
    PartyData,
    picker_stage::{crust_step, event_passed},
};
use paragon_core::gui::{Interface, panels::party::PickerView};
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::{
    object::{Object, ObjectType},
    object_table::Objects,
};
use paragon_data::tables::Tables;

/// What a clone's poses read of its entry: the blend tree and effect row `BuildEntries` (0x0076C170, core's
/// `build_entries`) gave it, and the animations and sounds [`entry_row`] (`ReadEntryRows` 0x00767830, the module's
/// table) reads, 0 until it has.
#[derive(Clone, Debug, Default)]
struct Row {
    /// BlendTree: the `pp_<name>.anb` holding animations 673 to 676 (none for the player's row).
    blend_tree: String,
    /// AddAnimation and RemoveAnimation: the entry's +0x14 and +0x18.
    add_animation: i32,
    remove_animation: i32,
    /// AddSound and RemoveSound: the entry's +0x1C and +0x20 (soundset entries 47 SS_YES and 54 SS_CUSS).
    add_sound: i32,
    remove_sound: i32,
    /// VFX: the entry's effect row (+0x2C; only Morrigan's 3042 and Wynne's 3043, the crust rows `fxc_mor_gui_c` and
    /// `fxc_wyn_gui_c`), 0 for none.
    vfx: i32,
}

/// An animation row's `TransitionTo` (FUN_005CA6B0, anim_base column 0xFFC372E7), 1 (the pause) where it has none.
fn transition_to(install: &paragon_assets::Index, animation: i32) -> i32 {
    match install.table_number("anim_base.gda", animation, "TransitionTo") {
        Ok(n) if n as i32 != 0 => n as i32,
        _ => 1,
    }
}

/// How an animation is faded in: the play call's blend argument (DAOLib dev/ANIMATION.md, "Blend"): -1.0 at once, -2.0
/// over a fifth of the clip's length, a positive number a rate (weight a second).
#[derive(Clone, Copy)]
enum Blend {
    Instant,
    Fifth,
    Rate(f32),
}

/// The Done handler's blend when a one-shot's TransitionTo takes over (0x00696C50, 3.0).
const DONE_BLEND: f32 = 3.0;

/// One animation of a clone's mix: its weight going to a target, and its own clock.
struct Layer {
    node: bevy::animation::graph::AnimationNodeIndex,
    weight: f32,
    to: f32,
    rate: f32,
    t: f32,
    len: f32,
    repeat: bool,
}

/// A clip of a clone: its node, length and whether it loops.
type Clip = (bevy::animation::graph::AnimationNodeIndex, f32, bool);

/// A clone's poses (the engine's, FUN_00766AB0, FUN_00766040 and FUN_007661B0): its entry's state, the clips it can
/// play by anim_base row (the pause 1 and the party poses 673 to 676 of its `pp_<name>.anb`), and the mix now.
///
/// The clones' animation runs on the real clock, here by hand (the engine updates the clones every frame whatever the
/// world does, 0x00765880; the app's virtual clock is held while the picker is up, gui_party.rs `hold`, and Bevy's own
/// advance and transitions run on it).
#[derive(Component)]
pub(super) struct PickerPose {
    id: u32,
    /// The entry's state now: 1 chosen, 2 available, 3 unavailable, 7 locked.
    pub(super) state: i32,
    row: Row,
    clips: std::collections::HashMap<i32, Clip>,
    layers: Vec<Layer>,
    /// The TransitionTo a one-shot goes on to, and the seconds until its clip is done.
    then: Option<(i32, f32)>,
    /// By clip node: the seconds of its animation event 8 whose string is not 0 (`CCCreature::OnAnimationEvent`
    /// 0x006C0BF0 files the string's integer at the creature's +0xCF4).
    crust_events: std::collections::HashMap<bevy::animation::graph::AnimationNodeIndex, Vec<f32>>,
    /// By clip node: its sound events (`Event 20` PLAY_SOUND, `Event 14` footsteps/scuffs, `Event 17` foley, etc.),
    /// swept manually because `PickerPose` drives `AnimationPlayer` via `set_seek_time` with speed 0.
    sound_events:
        std::collections::HashMap<bevy::animation::graph::AnimationNodeIndex, crate::audio::creature_sound::ClipSounds>,
    /// +0xCF4 is set: an event 8 has played since the entry's update last took it (0x007658D4).
    crust_flag: bool,
    /// The entry's effect (+0x30): the entity of the placed effect, none for -1.
    effect: Option<Entity>,
    /// Whether the entry was picked at the last effect step; none before the first (the opening poses').
    crust_picked: Option<bool>,
}

impl PickerPose {
    fn play(&mut self, animation: i32, blend: Blend) {
        let Some(&(node, len, repeat)) = self.clips.get(&animation) else {
            return;
        };
        // A looping clip asked again neither restarts nor blends (`PlayCurrentAnimation` 0x00A5F9C0's return at
        // 0x00A5FA21, for a looping row only); a one-shot starts again.
        if repeat && self.layers.iter().any(|l| l.node == node && l.to == 1.0) {
            return;
        }
        let seconds = match blend {
            Blend::Instant => 0.0,
            Blend::Fifth => 0.2 * len,
            Blend::Rate(r) => 1.0 / r,
        };
        let rate = if seconds > 0.0 { 1.0 / seconds } else { 1.0e6 };
        let from = self.layers.iter().find(|l| l.node == node).map_or(0.0, |l| l.weight);
        self.layers.retain(|l| l.node != node);
        for l in &mut self.layers {
            l.to = 0.0;
            l.rate = rate;
            if seconds == 0.0 {
                l.weight = 0.0;
            }
        }
        self.layers.push(Layer {
            node,
            weight: if seconds == 0.0 { 1.0 } else { from },
            to: 1.0,
            rate,
            t: 0.0,
            len,
            repeat,
        });
    }

    /// A play of a one-shot row, its TransitionTo to take over when the clip is done.
    fn play_then(&mut self, install: &paragon_assets::Index, animation: i32, blend: Blend) {
        self.play(animation, blend);
        if let Some(&(_, len, repeat)) = self.clips.get(&animation)
            && !repeat
        {
            self.then = Some((transition_to(install, animation), len));
        }
    }

    fn tick(
        &mut self,
        dt: f32,
        entity: Entity,
        player: &mut AnimationPlayer,
        out_sounds: &mut Vec<crate::audio::creature_sound::ClipSound>,
    ) {
        for l in &mut self.layers {
            let before = l.t;
            let step = l.rate * dt;
            l.weight = if l.weight < l.to {
                (l.weight + step).min(l.to)
            } else {
                (l.weight - step).max(l.to)
            };
            l.t = if l.repeat {
                (l.t + dt) % l.len.max(1e-3)
            } else {
                (l.t + dt).min((l.len - 1e-3).max(0.0))
            };
            if let Some(at) = self.crust_events.get(&l.node)
                && at.iter().any(|&e| event_passed(before, l.t, l.len, l.repeat, e))
            {
                self.crust_flag = true;
            }
            if crate::creature::anim::sampling::marks_raised(l.weight)
                && l.t != before
                && let Some(sounds) = self.sound_events.get(&l.node)
            {
                out_sounds.extend(sounds.crossed(before, l.t).map(|e| sounds.sound(entity, e, l.weight)));
            }
        }
        self.layers.retain(|l| {
            let keep = l.weight > 0.0 || l.to > 0.0;
            if !keep {
                player.stop(l.node);
            }
            keep
        });
        for l in &self.layers {
            if !player.is_playing_animation(l.node) {
                let active = player.play(l.node);
                if l.repeat {
                    active.repeat();
                }
            }
            if let Some(active) = player.animation_mut(l.node) {
                active.set_weight(l.weight).set_speed(0.0).set_seek_time(l.t);
            }
        }
    }
}

/// What [`animate`] reads of the rules for a clone not yet posed: its object's tag, the tag its table row is found by
/// (none where the object is no creature, `GetCreatureById` at 0x00767989), and its state on the stage (core's
/// `picker_state`).
struct CloneState {
    tag: String,
    is_creature: bool,
    blend_tree: String,
    vfx: i32,
    state: i32,
}

/// The module's picker table and the entry data for each clone waiting for its opening pose.
pub(super) struct CloneStates {
    table: String,
    of: std::collections::HashMap<Entity, CloneState>,
}

/// The stage's pose state, with its locked and chosen slots taking precedence over the follower's state.
fn picker_state(party: &PartyData, picker: &PickerView, id: u32) -> i32 {
    use paragon_core::game::party::membership::{ACTIVE, AVAILABLE, LOCKED_ACTIVE, SUSPENDED, UNAVAILABLE};

    if picker.locked.contains(&id) {
        LOCKED_ACTIVE
    } else if picker.chosen.contains(&id) {
        ACTIVE
    } else {
        match party.membership.record(id).map(|follower| follower.state.script()) {
            Some(state @ (UNAVAILABLE | SUSPENDED)) => state,
            _ => AVAILABLE,
        }
    }
}

/// The rules [`animate`] reads, for each clone not yet posed: none while no picker is up.
pub(super) fn clone_states(
    party: Res<PartyData>,
    tree: Res<SharedTree>,
    table: Res<Objects>,
    objects: Query<&Object>,
    interface: Res<Interface>,
    figures: Query<(Entity, &PickerClone), (With<Revealed>, Without<PickerPose>)>,
) -> Option<CloneStates> {
    if figures.is_empty() {
        return None;
    }
    let tree = tree.lock();
    let picker = tree.picker.as_ref()?;
    let of = figures
        .iter()
        .filter_map(|(figure, PickerClone(id))| {
            let object = objects.get(table.entity(*id)?).ok()?;
            let entry = picker.entries.iter().find(|entry| entry.creature == *id);
            Some((
                figure,
                CloneState {
                    tag: object.tag.clone(),
                    is_creature: object.kind == ObjectType::Creature,
                    blend_tree: entry.map_or_else(String::new, |entry| entry.blend_tree.clone()),
                    vfx: entry.map_or(0, |entry| entry.vfx),
                    state: picker_state(&party, picker, *id),
                },
            ))
        })
        .collect();
    Some(CloneStates {
        table: interface.party_picker_table.clone(),
        of,
    })
}

/// The clones' clips and the opening poses (`SetOpeningPoses` 0x00766AB0, core's `set_opening_poses`): the clips of the
/// row's `pp_<name>.anb` and the creature's own pause, the row core picks played at once (blend -1.0). The rules are
/// read by [`clone_states`].
pub(super) fn animate(
    In(read): In<Option<CloneStates>>,
    install: Res<Install>,
    figures: Query<
        (
            Entity,
            &PickerClone,
            &crate::world::level::creature_spawn::ClipTree,
            &crate::world::level::creature_spawn::ClipRest,
        ),
        (With<Revealed>, Without<PickerPose>),
    >,
    mut clips: crate::audio::creature_sound::NamedClips,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut commands: Commands,
) {
    let Some(CloneStates { table, mut of }) = read else {
        return;
    };
    for (figure, PickerClone(id), look, rest) in &figures {
        let Some(object) = of.remove(&figure) else { continue };
        // The entry's blend tree (`ApplyAnimationTree` at 0x0076C3FB) and effect row, as `BuildEntries` read them.
        let mut row = Row {
            blend_tree: object.blend_tree,
            vfx: object.vfx,
            ..Row::default()
        };
        // The poses' animations and sounds: `ReadEntryRows` (0x00767830), the creature's tag as it is (none where the
        // id is no creature, `GetCreatureById` at 0x00767989) in the module's table.
        let tag = object.is_creature.then_some(object.tag.as_str());
        if let Some(read) = entry_row(&install.0, &table, tag) {
            row.add_animation = read.add_animation;
            row.remove_animation = read.remove_animation;
            row.add_sound = read.add_sound;
            row.remove_sound = read.remove_sound;
        }
        let mut handles = Vec::new();
        let mut rows = Vec::new();
        let mut events8: Vec<Vec<f32>> = Vec::new();
        let mut clip_sound_lists: Vec<crate::audio::creature_sound::ClipSounds> = Vec::new();
        let mut add = |animation: i32, file: Option<String>| {
            let Some(file) = file else { return };
            let Ok(clip) = paragon_data::animation_clips::read_clip(&install.0, &file) else {
                return;
            };
            let repeat = install
                .0
                .table_number("anim_base.gda", animation, "Type")
                .is_ok_and(|t| t as i32 & 1 != 0);
            // Its crust and sound events are timed from the file itself, not raised by Bevy's player.
            handles.push(crate::creature::anim::figure_clip(
                &mut clips,
                &install.0,
                &file,
                &clip,
                &rest.0,
                rest.1,
                crate::creature::anim::Marks::Left,
            ));
            rows.push((animation, clip.length, repeat));
            events8.push(crust_event_times(&install.0, &file));
            clip_sound_lists.push(crate::audio::creature_sound::ClipSounds::read(&install.0, &file));
        };
        add(1, install.0.anim_clip(look.appearance, look.gender, 1));
        if !row.blend_tree.is_empty() {
            for animation in 673..=676 {
                add(animation, install.0.anim_clip_in_tree(&row.blend_tree, animation));
            }
        }
        if handles.is_empty() {
            continue;
        }
        let (graph, nodes) = AnimationGraph::from_clips(handles);
        let state = object.state;
        let crust_events = nodes
            .iter()
            .copied()
            .zip(events8)
            .filter(|(_, e)| !e.is_empty())
            .collect();
        let sound_events = nodes.iter().copied().zip(clip_sound_lists).collect();
        // `SetOpeningPoses` (0x00766AB0, core's `set_opening_poses`).
        let data = crate::scripting::install_data::InstallData::new(&install.0, None);
        let opening = paragon_core::game::party::picker_stage::set_opening_poses(
            &data,
            state,
            row.add_animation,
            row.remove_animation,
        );
        info!(
            "party picker: stage: {} state {state}: opens in row {opening} of {:?}, clips {:?}",
            object.tag,
            row.blend_tree,
            rows.iter().map(|r| r.0).collect::<Vec<_>>()
        );
        let mut pose = PickerPose {
            id: *id,
            state,
            row,
            clips: rows
                .iter()
                .zip(&nodes)
                .map(|(&(a, len, repeat), &n)| (a, (n, len, repeat)))
                .collect(),
            layers: Vec::new(),
            then: None,
            crust_events,
            sound_events,
            crust_flag: false,
            effect: None,
            crust_picked: None,
        };
        pose.play(opening, Blend::Instant);
        // The clone's bones are this figure's player's (its draw made them its targets).
        commands.entity(figure).insert((
            AnimationPlayer::default(),
            AnimationGraphHandle(graphs.add(graph)),
            pose,
        ));
    }
}

/// A line of the entry's soundset on the clone, at most once in 0.1 s (0x00C0D718): the Select (FUN_00766040) and
/// Deselect (FUN_007661B0) functions play the row's AddSound and RemoveSound through ForScript_PlaySoundSet
/// (0x006B5740) with probability 1.0, which the world's sound requests carry to the host. No sound for a refusal
/// (FUN_00768AE0 plays none).
const SOUND_GAP: f64 = 0.1;

/// The posed clones' states on the stage (core's `picker_state`), read over the rules for [`poses`]: none while the
/// picker is closing or not up.
pub(super) fn pose_states(
    party: Res<PartyData>,
    tree: Res<SharedTree>,
    figures: Query<(Entity, &PickerPose)>,
) -> Option<std::collections::HashMap<Entity, i32>> {
    let tree = tree.lock();
    // A closing picker's update only waits (`GameModePartyPicker::Update` 0x0076C720, core's `runs`).
    if !tree.picker_phase.runs() {
        return None;
    }
    let picker = tree.picker.as_ref()?;
    Some(
        figures
            .iter()
            .filter_map(|(figure, pose)| {
                let state = picker_state(&party, picker, pose.id);
                (state != pose.state).then_some((figure, state))
            })
            .collect(),
    )
}

/// The poses and their changes: an entry that becomes chosen plays its AddAnimation (673) at blend -2.0 and goes on to
/// its TransitionTo (674) as the clip is done (the Done handler, blend 3.0), with AddSound (SS_YES); one that is let go
/// the RemoveAnimation (675, then 676) and RemoveSound (SS_CUSS). The states are [`pose_states`]'s.
pub(super) fn poses(
    In(states): In<Option<std::collections::HashMap<Entity, i32>>>,
    time: Res<Time<Real>>,
    install: Res<Install>,
    mut sounds: MessageWriter<paragon_core::gui::sound::SoundRequest>,
    mut clip_sounds: MessageWriter<crate::audio::creature_sound::ClipSound>,
    mut figures: Query<(Entity, &mut PickerPose, &mut AnimationPlayer)>,
    (table, creatures): (
        Res<paragon_core::world::state::object_table::Objects>,
        Query<&paragon_core::game::combat::CreatureData>,
    ),
    mut last_sound: Local<f64>,
    mut raised_sounds: Local<Vec<crate::audio::creature_sound::ClipSound>>,
) {
    let Some(states) = states else {
        return;
    };
    let dt = time.delta_secs();
    let now = time.elapsed_secs_f64();
    raised_sounds.clear();
    for (figure, mut pose, mut player) in &mut figures {
        let before = pose.state;
        let state = states.get(&figure).copied().unwrap_or(before);
        pose.state = state;
        let picked = |s: i32| matches!(s, 1 | 7);
        let sound = if picked(state) && !picked(before) {
            let animation = pose.row.add_animation;
            pose.play_then(&install.0, animation, Blend::Fifth);
            Some(pose.row.add_sound)
        } else if !picked(state) && picked(before) {
            let animation = pose.row.remove_animation;
            pose.play_then(&install.0, animation, Blend::Fifth);
            Some(pose.row.remove_sound)
        } else {
            None
        };
        if let Some(entry) = sound {
            info!(
                "party picker: stage: {} {before} -> {state}, sound entry {entry}",
                pose.id
            );
        }
        if let Some(entry) = sound
            && now - *last_sound > SOUND_GAP
        {
            *last_sound = now;
            // The follower's set as the select's `PlaySoundSet` (0x007660F2) reads it.
            let creature = table.entity(pose.id).and_then(|e| creatures.get(e).ok());
            sounds.write(paragon_core::gui::sound::SoundRequest::SoundSet {
                creature: pose.id,
                set: creature.map_or_else(String::new, |c| c.voice.sound_set.clone()),
                entry,
                probability: 1.0,
                force: false,
            });
        }
        if let Some((next, left)) = pose.then {
            if left - dt <= 0.0 {
                pose.then = None;
                pose.play(next, Blend::Rate(DONE_BLEND));
            } else {
                pose.then = Some((next, left - dt));
            }
        }
        pose.tick(dt, figure, &mut player, &mut raised_sounds);
    }
    if !raised_sounds.is_empty() {
        clip_sounds.write_batch(raised_sounds.drain(..));
    }
}

/// The animation event that sets a creature's +0xCF4 (`CCCreature::OnAnimationEvent` 0x006C0BF0, case 8: the event's
/// string to an integer by `ForScript_StringToInt`). The entry's update (`PartyPickerEntry::Update` 0x007658D4) takes a
/// non-zero one and ends its effect.
const CRUST_EVENT: u32 = 8;

/// The seconds of a clip's events that set the flag: id 8 with a string whose integer is not 0 (`<stem>.evt`).
fn crust_event_times(install: &paragon_assets::Index, file: &str) -> Vec<f32> {
    crate::scripting::performer::clips::clip_events(install, file)
        .unwrap_or_default()
        .into_iter()
        // The text read as `_wcstol(str, &end, 0)` reads it (0x004C0975).
        .filter(|e| e.id == CRUST_EVENT && paragon_core::scripting::strings::wcstol(&e.text) != 0)
        .map(|e| e.time as f32)
        .collect()
}

/// The crust effects of the clones (`PartyPickerEntry::PlaceEffect` and `EndEffect`): Morrigan's and Wynne's rows (VFX
/// 3042 and
/// 3043) place their crust effect on the clone while it is picked or locked, held unstarted until the pose's event 8
/// starts it at its cast; a clone let go has it removed by the next event 8. Its hooks are the clone's own (a crust row
/// draws on an owner with hooks only, as `start_effects` has it).
pub(super) fn crust(
    mut commands: Commands,
    tree: Res<SharedTree>,
    table: Res<Objects>,
    models: Query<&ModelState>,
    install: Res<Install>,
    definitions: Res<crate::world::level::MaterialDefinitions>,
    mut library: ResMut<crate::render::vfx::asset::EffectLibrary>,
    mut assets: crate::render::vfx::materials::VfxAssets,
    roots: Query<Entity, With<LevelRoot>>,
    children: Query<&Children>,
    hooks: Query<&crate::creature::model_parts::CrustHook>,
    weapon_holders: Query<(), With<crate::creature::model_parts::WeaponHolder>>,
    mut figures: Query<(Entity, &mut PickerPose)>,
    mut effects: Query<&mut crate::render::vfx::playing::VisualEffect>,
) {
    use crate::render::vfx::playing::{advance_phase, end, spawn_visual, start_held_effect};
    // The entries are updated only while the picker is open (the loop at 0x0076CB70 is the update's run, core's
    // `runs`).
    if !tree.lock().picker_phase.runs() {
        return;
    }
    let Ok(level_root) = roots.single() else { return };
    for (figure, mut pose) in &mut figures {
        let picked = matches!(pose.state, 1 | 7);
        let opening = pose.crust_picked.is_none();
        let was_picked = pose.crust_picked.unwrap_or(picked);
        pose.crust_picked = Some(picked);
        let flag = std::mem::take(&mut pose.crust_flag);
        let step = crust_step(
            pose.row.vfx > 0,
            opening,
            picked,
            was_picked,
            pose.effect.is_some(),
            flag,
        );
        let mut placed = None;
        if step.place {
            let appearance = table
                .entity(pose.id)
                .and_then(|entity| models.get(entity).ok())
                .map_or(0, |o| o.appearance);
            let size = if appearance > 0 {
                library.space_of(&install.0, appearance)
            } else {
                0.0
            };
            if let Some((asset, scale)) =
                library.effect(&install.0, &definitions.0, &mut assets, i64::from(pose.row.vfx), size)
            {
                let mut owner_hooks = Vec::new();
                crate::creature::model_parts::collect_owner_hooks(
                    &mut owner_hooks,
                    figure,
                    &children,
                    &hooks,
                    &weapon_holders,
                );
                if !(asset.row.crust && owner_hooks.is_empty()) {
                    let mut effect = crate::render::vfx::start::spawn_effect(
                        &mut commands,
                        &mut assets.meshes,
                        asset,
                        figure,
                        &owner_hooks,
                        level_root,
                        None,
                        scale,
                        assets.settings.as_deref(),
                    );
                    // Placed held (`StageEntry::PlaceEffect` 0x00765F90, held mode 1); not crust-bound, it follows the
                    // clone.
                    effect.life = crate::render::vfx::playing::life_of(&effect.asset, true);
                    effect.follows = (!crate::render::vfx::remote::crust_attached(&effect.asset))
                        .then_some(effect.asset.row.fixed_orientation);
                    placed = Some(effect);
                }
            }
        }
        // `EndEffect(immediate)` (0x00765400, `SetOpeningPoses`' PUSH 1 at 0x00766BA8): after the start, `AdvancePhase`
        // once more (0x0076545C), past the phase the start gave.
        let immediate = opening && picked;
        if let Some(mut effect) = placed {
            if step.start {
                start_held_effect(&mut effect);
                if immediate {
                    advance_phase(&mut effect);
                }
            }
            let name = Name::new(format!("vfx {} on picker clone {}", pose.row.vfx, pose.id));
            pose.effect = Some(spawn_visual(&mut commands, name, effect));
        } else if let Some(e) = pose.effect {
            if step.remove {
                end(&mut commands, e);
                pose.effect = None;
            } else if step.start
                && let Ok(mut effect) = effects.get_mut(e)
            {
                start_held_effect(&mut effect);
                if immediate {
                    advance_phase(&mut effect);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::creature_sound::{ClipSound, ClipSounds};
    use bevy::animation::graph::AnimationNodeIndex;

    /// AnimBase::PlayCurrentAnimation 0x00A5F9C0 returns early only for a loop.
    #[test]
    fn clip_sites_picker_restarts_the_same_one_shot() {
        let node = AnimationNodeIndex::new(1);
        let mut pose = PickerPose {
            id: 1,
            state: 1,
            row: Row::default(),
            clips: [(673, (node, 1.0, false))].into_iter().collect(),
            layers: Vec::new(),
            then: None,
            crust_events: default(),
            sound_events: default(),
            crust_flag: false,
            effect: None,
            crust_picked: None,
        };
        pose.play(673, Blend::Fifth);
        pose.tick(
            0.5,
            Entity::PLACEHOLDER,
            &mut AnimationPlayer::default(),
            &mut Vec::new(),
        );
        pose.play(673, Blend::Fifth);
        assert_eq!(pose.layers[0].t, 0.0);
    }

    #[test]
    fn picker_pose_tick_emits_clip_sounds_on_cross_without_double_firing_at_end() {
        let node = AnimationNodeIndex::new(1);
        let sounds = ClipSounds::new(
            "c_dog.pp_rst_p".into(),
            vec![
                paragon_assets::ClipEvent {
                    time: 0.0,
                    id: 20,
                    text: "vfx_spells/vfx_new/custom/drum_hit_1".into(),
                    ..Default::default()
                },
                paragon_assets::ClipEvent {
                    time: 0.07,
                    id: 20,
                    text: "glo_dog/dog/ss/ss_new_dog_slow_pant".into(),
                    ..Default::default()
                },
            ],
        );
        let mut pose = PickerPose {
            id: 9697,
            state: 1,
            row: Row::default(),
            clips: [(673, (node, 1.0, false))].into_iter().collect(),
            layers: Vec::new(),
            then: None,
            crust_events: Default::default(),
            sound_events: [(node, sounds)].into_iter().collect(),
            crust_flag: false,
            effect: None,
            crust_picked: None,
        };
        pose.play(673, Blend::Fifth);
        let mut player = AnimationPlayer::default();
        let mut out: Vec<ClipSound> = Vec::new();

        // First frame (0.0 -> 0.05): weight rises above 0 and t=0.0 event fires.
        pose.tick(0.05, Entity::PLACEHOLDER, &mut player, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, 20);
        assert_eq!(out[0].text, "vfx_spells/vfx_new/custom/drum_hit_1");

        // Second frame (0.05 -> 0.10): t=0.07 event fires.
        out.clear();
        pose.tick(0.05, Entity::PLACEHOLDER, &mut player, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].text, "glo_dog/dog/ss/ss_new_dog_slow_pant");

        // Advance to end and tick again while clamped at clip end: no duplicate fires.
        out.clear();
        pose.tick(2.0, Entity::PLACEHOLDER, &mut player, &mut out);
        pose.tick(0.05, Entity::PLACEHOLDER, &mut player, &mut out);
        assert!(out.is_empty());
    }
}
