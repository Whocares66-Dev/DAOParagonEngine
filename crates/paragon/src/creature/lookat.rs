//! A creature's head and eyes turned toward what it looks at, as the engine's look-at does it (lib-agent-2, animlayer
//! section 3 and face-eyes: `CCCreature::GetLookAt` 0x0069E9D0, the `look_at` table 229, `PartLookAtController::Update`
//! 0x007F53E0).
//!
//! The look-at itself is core's (`paragon_core::animation::looking::LookAt`: its state, slots, aim, parts and glances,
//! and its frame). This holds it on the creature's figure with the clips its parts play, gathers what the frame needs
//! of the app (the conversation's line, the cut's head tracking, the model's eyes, its level of detail) and runs the
//! frame in the creature's own pass ([`update_look_at`], before the commands step, as `CCCreature::UpdateLookAt`
//! 0x0069EAF0 runs in `CCCreature::AIUpdate` 0x006BD4D0), then, after Bevy's animation has written the pose, draws the
//! parts' clips on the bones ([`look_at`]). The controlled creature's resting offset and its cursor's slot are the
//! explore mode's, written after the world pass and read by the next frame's look-at ([`controlled_look`]).
//!
//! The Head takes the direction to the target relative to the creature's facing, and the Eyes what the head's turn
//! leaves of it, each limited to what it may turn (the head 45 degrees of yaw and 10 of pitch, the eyes 20 and 10), and
//! turns toward it at its own speed (the eyes 360 degrees a second, the head 20 to 200 by how far there is to go, both
//! times a multiplier). The yaw is played as the time in a 6 s additive clip (-45 to +45 degrees across it), the pitch
//! as the weights of the centre, up and down clips (`mh_o.headmid`, `headhigh`, `headlow`, and `eyemid`, `eyehigh`,
//! `eyelow`).
//!
//! Where the engine adds those clips to the pose, this reads their keys and adds them itself, to the bones after the
//! animation has been written, the clips' play nodes not being in the creature's graph. An additive clip's key is a
//! turn in the bone's parent's frame, put on as `delta * pose` (the sampler 0x00545020 through 0x008111E0,
//! dev/ANIMATION.md "Additive and override clips"): on the eyes, whose rest is a 120 degree turn, a delta on the other
//! side turns them about another axis (the eyes rolled up and aside, much white showing).
//!
//! The limit is one on the whole turn, blended by its axis (`limited`, ANIMATION.md "Clamp").
//!
//! Targets (automatic mode, 0x006CAD80), its slots tried in order, the first that is in front of the creature and near
//! enough: slot 1, a conversation's (no limit): at a line with no cut the speaker and the controlled creature look at
//! each other (ShowLine 0x0068E250, `SetLookAtTarget` 0x0069EAA0) until the conversation ends, and a bark's line has
//! its speaker and listener look at each other until its entry ends (`CAmbientDialogManager::PlayLine` 0x006FE4A0,
//! `EndEntry` 0x006FF020: calls on core's `World::look_at`); slot 3, a glance at the controlled creature within 5 m,
//! from a decision made every 1.5 to 4 s (70 % to look at it when not looking, half to keep looking when it was), which
//! the controlled creature makes none of. Slot 2 is the controlled creature's own, the object under the cursor (after
//! 250 to 500 ms, `UpdateCursorShape` 0x0070FE99) or the target `SelectTarget` (0x0070D147) selected, the last writer
//! winning; the candidates are tried 0 (attack), 1, 2 (25 m), 3, the first present, not stealthed, in front and in
//! range wins (0x006CAD80). With no target at all the controlled creature's resting offset (`SetLookAtOffset`
//! 0x0069EAC0) is the camera's heading and pitch less its facing, each frame (`UpdateLookAtOffset` 0x0070B7D0):
//! [`controlled_look`].
//!
//! A creature a cut binds has its look-at put back to neutral and switched off (0x007F2460: 0x006CAB90, `+0x16C = 0`),
//! and on again, from neutral at a multiplier of 1, when it is let go (0x007F2800); in a conversation that is at its
//! end. Meanwhile only the cut's head tracking (action 28) turns it, toward the eyes of the actor it names, and it
//! holds where it was left between. The frame it turns from is the actor's as the cut has it now: each step of an actor
//! with a head tracking that makes the call (0x007D8610 and 0x007D0D00 → 0x007D0850) hands the look-at the actor's
//! current place and orientation (0x007D07A0 → 0x006CA040: +0xE0 and +0x100), and the model's eye offset (+0x110) only
//! as the actor's realign flags pass it (`Realign`, core's cutscene.rs): at the cut's start, by a realigning action or
//! by `RealignCont`, and when it is beyond the limit of the one held; otherwise the look-at keeps its offset (#348: a
//! facing kept from the conversation's first cut turned Gorim's head away from the hero in the next).

use crate::conversation::cutscene::{Acting, Cutscenes};
use crate::conversation::dialogue::open_conversation::Dialogue;
use crate::creature::clipset::ClipSet;
use crate::scripting::objects::{Naming, named};
use crate::scripting::{Draws, rules};
use crate::vector::{ToCore, ToGlam};
use bevy::app::AnimationSystems;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use paragon_core::animation::clip_set::compose_additive_rotation;
use paragon_core::animation::look_at::{
    Controller, CursorHover, Globals, ModelPose, PartConfig, Slot2, Which, controlled_look_offset, get_model_placement,
    model_level_at_most_2_or_null, object_eye_placement,
};
use paragon_core::animation::looking::{Heard, Look, Track};
use paragon_core::input::cursor::{HoverStep, cursor_hover_step};

/// The bones the look turns, by name in lower case: the head's, the eyes' and the body's.
pub const BONES: [&str; 9] = [
    "neck",
    "neck1",
    "head",
    "eye_left",
    "eye_right",
    "lowerback",
    "chest",
    "chest1",
    "chest2",
];

/// Where a cut's head tracking looks on an actor that is no creature of the script world (no model's eyes to find):
/// above its place.
const NO_MODEL_EYES: f32 = 1.6;

pub struct LookAtPlugin;

impl Plugin for LookAtPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<crate::input::cursor::ResetCursor>()
            .add_systems(
                Update,
                (cursor_spot.pipe(controlled_look).in_set(crate::frame::ModeUpdateSet),),
            )
            // `UpdateLookAt`, the client pass's (`CCCreature::AIUpdate` 0x006BD4D0), after the movement and its root
            // motion.
            .add_systems(
                crate::scripting::world_pass::ClientPass,
                update_look_at.after(crate::creature::root_motion::RootMotionSet),
            )
            .add_systems(
                PostUpdate,
                look_at.after(AnimationSystems).before(TransformSystems::Propagate),
            );
    }
}

/// The controlled creature's look, from the explore mode after the world pass: each frame in explore (not in combat,
/// whose slot is empty) the resting offset from the camera (`GameModeExplore::UpdateLookAtOffset` 0x0070B7D0, from
/// `UpdateCamera` 0x0070B6C0: [`controlled_look_offset`]), every other creature's at 0 (`CCParty::SetSelection`
/// 0x00636A74 and `Leave` 0x00711598 reset the one that loses it), and slot 2's two writers: the cursor's hover
/// (`UpdateCursorShape` 0x0070F600, [`CursorHover`]) and `SelectTarget`'s selected target (core's
/// `ExploreInput::selected_target`, the global 0x00C06794: a change of it is a call), the last winning. The hover is
/// stepped only where the cursor's choice reaches it (core's `cursor_hover_step`: not while panning, the select button
/// held or an ability aimed). The mode's leave clears the hover.
///
/// The creature under the cursor is read from the rules' objects first ([`cursor_spot`]); the hover's draws are the
/// world's random's.
pub(crate) fn controlled_look(
    In(spot): In<Option<(u32, bool)>>,
    time: Res<Time>,
    mut random: ResMut<paragon_core::random::Randoms>,
    controller: Res<paragon_core::game_modes::game_mode_controller::GameModeController>,
    input: Res<paragon_core::input::InputState>,
    inputs: Option<Res<crate::input::Inputs>>,
    camera: Option<Res<crate::camera::GameCamera>>,
    under: Option<Res<crate::input::controls::UnderCursor>>,
    over: Option<Res<crate::ui::hud::PointerOverGui>>,
    cutoff: Option<Res<crate::camera::cutoff::Cutoff>>,
    controlled: Query<(Entity, Option<&Draws>, &Transform), With<crate::movement::follow::Controlled>>,
    ids: Query<&paragon_core::world::state::object_table::ObjectId>,
    mut figures: Query<(&crate::creature::figure::FigureOf, &mut LookAt)>,
    mut hover: Local<CursorHover>,
    mut was_active: Local<bool>,
    mut last_selected: Local<Option<u32>>,
    mut resets: MessageWriter<crate::input::cursor::ResetCursor>,
) {
    let dt = time.delta_secs().min(0.1);
    let lead = controlled.iter().next();
    let camera = camera.as_deref().filter(|c| c.is_on());
    let active = controller.mode().is_explore_or_combat() && lead.is_some() && camera.is_some();
    let mut writes: Vec<Slot2> = Vec::new();
    let mut cursor_cleared = false;
    let mut offset = (0.0, 0.0);
    if let (true, Some((lead_entity, _, at)), Some(camera)) = (active, lead, camera) {
        let view = camera.eye_and_focus().map(|(eye, focus)| (focus - eye).core());
        let facing = at.rotation.to_euler(EulerRot::ZXY).0;
        let facing = Vec3::new(-facing.sin(), facing.cos(), 0.0);
        let free_look = inputs
            .as_deref()
            .is_some_and(|i| i.is_down(paragon_core::input::tables::NumberedInput::FreeLookMode));
        // Combat's `UpdateLookAtOffset` does nothing (core's `GameMode::updates_look_at_offset`): the offset stays (0,
        // 0).
        if controller.mode().updates_look_at_offset() {
            // The pitch goes where the camera is above the roof cutoff over its focus (the controller's slot 0x38,
            // 0x0076F6E0, at 0x0070B91D), which is not the tactical view's flag; with no area's cutoff, the default's.
            let above = cutoff.as_deref().map_or_else(
                || crate::camera::cutoff::Cutoff::default().camera_above(camera),
                |c| c.camera_above(camera),
            );
            offset = controlled_look_offset(view, facing.core(), free_look, above);
        }
        let globals = figures
            .iter()
            .find(|(of, _)| of.0 == lead_entity)
            .map(|(_, look)| *look.look.globals())
            .unwrap_or_else(Globals::shipped);
        // Whether the cursor's choice (0x0070F600) reaches the hover this frame, read as `input::cursor::choose` reads
        // it.
        let panning = inputs
            .as_deref()
            .is_some_and(|i| crate::input::cursor::panning(i, Some(camera)).is_some());
        let selecting = inputs
            .as_deref()
            .is_some_and(|i| i.is_down(paragon_core::input::tables::NumberedInput::PreSelection));
        let over_interface = over.as_deref().is_some_and(|o| o.over);
        let aiming = input.aim.is_in_targeting_mode();
        let object = match under.as_deref() {
            Some(crate::input::controls::UnderCursor::Object(_)) => Some(spot.is_some()),
            _ => None,
        };
        let hovered = match cursor_hover_step(panning, over_interface, object, selecting, aiming) {
            HoverStep::Untouched => None,
            HoverStep::Clear => hover.clear_cursor_look_target(),
            HoverStep::Hover => hover.update(dt, spot, &globals, &mut random),
        };
        cursor_cleared |= hovered == Some(Slot2::Clear);
        writes.extend(hovered);
        let now = input.explore.selected_target;
        if now != *last_selected {
            *last_selected = now;
            writes.push(now.map_or(Slot2::Clear, Slot2::Set));
        }
    } else if std::mem::take(&mut *was_active) {
        let cleared = hover.clear_cursor_look_target();
        cursor_cleared |= cleared.is_some();
        writes.extend(cleared);
    }
    // Clearing a remembered look target (0x0070BF00) also sets the GUI cursor to "standard", unlike the selected
    // target's change.
    if cursor_cleared {
        resets.write(crate::input::cursor::ResetCursor);
    }
    *was_active = active;
    let lead_entity = lead.map(|l| l.0);
    let lead_object = lead
        .and_then(|l| l.1)
        .and_then(|d| ids.get(d.0).ok())
        .map_or(paragon_core::scripting::value::OBJECT_INVALID, |id| id.0);
    for (of, mut look) in &mut figures {
        let mine = Some(of.0) == lead_entity;
        let (yaw, pitch) = if mine { offset } else { (0.0, 0.0) };
        look.look.set_look_at_offset(yaw, pitch);
        if mine {
            for write in &writes {
                look.look.set_cursor_target(lead_object, *write);
            }
        }
    }
}

/// The object under the cursor (+0xCC) where it is a creature, with whether it is stealthed by its word +0x7F0: what
/// [`controlled_look`]'s hover reads of the rules' objects.
fn cursor_spot(rules: rules::Rules, under: Option<Res<crate::input::controls::UnderCursor>>) -> Option<(u32, bool)> {
    match under.as_deref() {
        Some(crate::input::controls::UnderCursor::Object(id)) => {
            rules.creature(*id).map(|o| (*id, o.concealment.stealthed()))
        }
        _ => None,
    }
}

/// One of the keyed rotations of a look clip: its bone, and its keys by time.
type Keyed = Vec<(Entity, Vec<(f32, Quat)>)>;

/// The three clips of a part: centre, up and down, each its length.
struct Clips {
    set: [Keyed; 3],
    length: f32,
}

/// `Actor::Reset` (0x007D8920) ran on the creature's actor, as the cut's teardown (`CutscenePlayer::Teardown`
/// 0x007E10A0) runs it on every actor: its look-at is reset to neutral and its clips begun again unless the cut's
/// conversation lists the creature
/// ([`paragon_core::conversation::cutscene::actor_realign::resets_look_at_at_cut_end`]). Taken by the look-at's system.
#[derive(Component)]
pub struct ActorReset {
    pub participant: bool,
}

/// A creature's look-at (core's) on its figure, with the keys of the clips its parts play and what was last written to
/// the bones.
#[derive(Component)]
pub struct LookAt {
    head: Clips,
    eyes: Clips,
    body: Clips,
    look: paragon_core::animation::looking::LookAt,
    /// What it wrote to each bone last and the delta that was, to take the delta off again where the
    /// animation did not write the bone anew.
    written: HashMap<Entity, (Quat, Quat)>,
    /// Run by its owner's own update and not by the creatures' pass ([`update_look_at`]): a party picker's stage clone
    /// (`PartyPickerEntry::Update` 0x00765880 calls `UpdateLookAt` on its clone, on the mode's clock).
    by_owner: bool,
    /// Its owner updated it this frame ([`LookAt::update_by_owner`]) and its parts' clips are yet to be drawn on the
    /// bones ([`LookAt::write_by_owner`]).
    owner_updated: bool,
}

/// The look-at of a creature drawn with these bones (by name in lower case): the three parts' settings from the look_at
/// table, each part with its clips where the creature's trees have its centre clip (the table's rows: the eyes' 12, 13,
/// 14, the head's 4, 5, 6, the body's 7, 8, 9 of anim_base). A part without them stays at neutral and hands the target
/// on, as the exe's controller does (`PartLookAtController::Update` 0x007F53E0); a creature with none of the three has
/// no look-at.
pub fn make(
    install: &daolib_sys::Index,
    appearance: i32,
    gender: i32,
    bones: &HashMap<String, Entity>,
    _seed: u32,
) -> Option<LookAt> {
    let data = crate::scripting::install_data::InstallData::new(install, None);
    let config = PartConfig::load_all(&data)?;
    let globals = Globals::load(&data);
    // A part has its clips where the creature has its centre clip (`StartClips` 0x007F5A20 asks `HasAnimationById` of
    // the centre row alone, 0x007F5A9C), and the sweep is that clip's length (`GetNodeLengthById` of it, 0x007F5AC8).
    // An up or down clip the creature lacks keys nothing.
    let clips = |rows: [i32; 3]| -> Option<Clips> {
        let mut length = 0.0;
        let mut set: [Keyed; 3] = Default::default();
        for (i, row) in rows.into_iter().enumerate() {
            let clip = install
                .anim_clip(appearance, gender, row)
                .and_then(|file| paragon_data::animation_clips::read_clip(install, &file).ok());
            let Some(clip) = clip else {
                if i == 0 {
                    return None;
                }
                continue;
            };
            if i == 0 {
                length = clip.length;
            }
            set[i] = clip
                .channels
                .iter()
                .filter(|c| c.is_rotation)
                .filter_map(|c| {
                    let bone = *bones.get(&c.node.to_ascii_lowercase())?;
                    let keys = c
                        .keys
                        .iter()
                        .map(|(t, q)| (*t, Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize()))
                        .collect();
                    Some((bone, keys))
                })
                .collect();
        }
        Some(Clips { set, length })
    };
    let (eyes, head, body) = (
        clips(config[Which::Eyes as usize].rows),
        clips(config[Which::Head as usize].rows),
        clips(config[Which::Body as usize].rows),
    );
    if eyes.is_none() && head.is_none() && body.is_none() {
        return None;
    }
    let lengths = [eyes.as_ref(), head.as_ref(), body.as_ref()].map(|c| c.map(|c| c.length));
    let empty = || Clips {
        set: Default::default(),
        length: 1.0,
    };
    let (eyes, head, body) = (
        eyes.unwrap_or_else(empty),
        head.unwrap_or_else(empty),
        body.unwrap_or_else(empty),
    );
    info!(
        "look-at: {} head, {} eye and {} body bones keyed of {} found",
        head.set[0].len(),
        eyes.set[0].len(),
        body.set[0].len(),
        bones.len()
    );
    Some(LookAt {
        head,
        eyes,
        body,
        look: paragon_core::animation::looking::LookAt::new(config, lengths, globals),
        written: HashMap::default(),
        by_owner: false,
        owner_updated: false,
    })
}

#[cfg(test)]
impl crate::creature::figure::Holds for LookAt {
    fn held(&self) -> Vec<Entity> {
        [&self.head, &self.eyes, &self.body]
            .into_iter()
            .flat_map(|c| c.set.iter().flatten().map(|(bone, _)| *bone))
            .chain(self.written.keys().copied())
            .collect()
    }
}

#[cfg(test)]
impl LookAt {
    /// A look-at whose head clips key these bones, for the tests of the systems that read a figure.
    pub fn for_test(bones: &[Entity]) -> Self {
        let keyed = |bones: &[Entity]| -> Keyed {
            bones
                .iter()
                .map(|b| (*b, vec![(0.0, Quat::IDENTITY), (1.0, Quat::from_rotation_z(0.2))]))
                .collect()
        };
        let clips = |bones: &[Entity]| Clips {
            set: [keyed(bones), keyed(bones), keyed(bones)],
            length: 1.0,
        };
        Self {
            head: clips(bones),
            eyes: clips(&[]),
            body: clips(&[]),
            look: paragon_core::animation::looking::LookAt::new(
                PartConfig::shipped(),
                [Some(1.0); 3],
                Globals::shipped(),
            ),
            written: HashMap::default(),
            by_owner: false,
            owner_updated: false,
        }
    }
}

impl LookAt {
    /// The look-at of a creature its owner runs, enabled as `GameModePartyPicker::CreateStageClone` (0x007662A0)
    /// enables its clone's (`LookAt::Enable` 0x006CAB00 at 0x0076645C, as core's look-at is made): [`update_look_at`]
    /// leaves it to [`Self::update_by_owner`].
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub(crate) fn enabled_by_owner(mut self) -> Self {
        self.by_owner = true;
        self
    }

    /// `CCCreature::UpdateLookAt` (0x0069EAF0) for a creature its owner updates, the party picker's stage clone
    /// (`PartyPickerEntry::Update` 0x00765880, core's `LookAt::update_as_stage_clone`). `at` is the owner's place and
    /// turn and `pose` its model as last drawn (its eyes' hook), `slots` the four candidates' places (a stage clone's:
    /// core's `stage_clone_look_slots`), `dt` the owner's clock's step, `random` the world's streams its target's
    /// change draws. The parts' clips are drawn on the bones after the animation has posed them
    /// ([`Self::write_by_owner`]).
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub(crate) fn update_by_owner(
        &mut self,
        at: &Transform,
        pose: Option<&ModelPose>,
        slots: [Option<paragon_core::math::Vec3>; 4],
        dt: f32,
        random: &mut paragon_core::random::Randoms,
    ) {
        let placement = object_eye_placement(
            pose.filter(|pose| !pose.hooks.is_empty()),
            at.translation.core(),
            orientation_of(at).core(),
            Some(self.look.parts()),
            None,
        );
        self.look.update_as_stage_clone(&placement, slots, dt, random);
        self.owner_updated = true;
    }

    /// The parts' clips of a look-at its owner updated this frame ([`Self::update_by_owner`]) drawn on the bones, over
    /// what the animation left there; nothing in a frame its owner did not update it.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub(crate) fn write_by_owner<F: bevy::ecs::query::QueryFilter>(&mut self, bones: &mut Query<&mut Transform, F>) {
        if std::mem::take(&mut self.owner_updated) {
            self.write(bones);
        }
    }

    /// The parts' clips' deltas put on the bones, each over what the animation left there: where a bone still holds
    /// what was written last, the delta that was is taken off first.
    fn write<F: bevy::ecs::query::QueryFilter>(&mut self, bones: &mut Query<&mut Transform, F>) {
        let mut deltas_now = deltas(&self.head, self.look.part(Which::Head));
        deltas_now.extend(deltas(&self.eyes, self.look.part(Which::Eyes)));
        deltas_now.extend(deltas(&self.body, self.look.part(Which::Body)));
        for (bone, delta) in deltas_now {
            let Ok(mut transform) = bones.get_mut(bone) else {
                continue;
            };
            let base = match self.written.get(&bone) {
                Some((out, last)) if transform.rotation == *out => last.inverse() * *out,
                _ => transform.rotation,
            };
            let out = delta * base;
            transform.rotation = out;
            self.written.insert(bone, (out, delta));
        }
    }

    /// The look-at put back to neutral, as a creature's death hook does (core's `LookAt::neutral`).
    pub fn neutral(&mut self) {
        self.look.neutral();
    }

    /// The parts' clips begun again where they are (`LookAt::StartPartClips` 0x006C9EF0), as
    /// `CCCreature::ApplyAnimationTree` (0x006B5B30, CALL at 0x006B5CD8) does after its change of the creature's trees.
    pub fn start_part_clips(&mut self) {
        self.look.start_part_clips();
    }
}

/// The facing of a creature's drawing as the game's orientation vector (+y turned by its yaw about z).
fn orientation_of(at: &Transform) -> Vec3 {
    let facing = at.rotation.to_euler(EulerRot::ZXY).0;
    Vec3::new(-facing.sin(), facing.cos(), 0.0)
}

/// A key's rotation at a time, the keys' ends held.
fn sample(keys: &[(f32, Quat)], t: f32) -> Quat {
    match keys.iter().position(|k| k.0 >= t) {
        None => keys.last().map_or(Quat::IDENTITY, |k| k.1),
        Some(0) => keys[0].1,
        Some(i) => {
            let (a, b) = (keys[i - 1], keys[i]);
            let span = (b.0 - a.0).max(1e-6);
            a.1.slerp(b.1, ((t - a.0) / span).clamp(0.0, 1.0))
        }
    }
}

/// The rotation a part's clips add at a yaw and pitch: the yaw the time in the clips (-45 degrees at
/// their start to +45 at their end, from 1/30 s), the pitch the weights of the up or the down clip
/// and the centre's the rest.
fn deltas(clips: &Clips, part: &Controller) -> Vec<(Entity, Quat)> {
    let time = part.clip_time();
    let weights = part.pose().weights;
    let mut out: HashMap<Entity, Quat> = HashMap::default();
    for (set, weight) in clips.set.iter().zip(weights) {
        if weight <= 0.0 {
            continue;
        }
        for (bone, keys) in set {
            // Each clip's delta on the left of what is there (0x008111E0: Q = slerp(I, q, w) * Q).
            let entry = out.entry(*bone).or_insert(Quat::IDENTITY);
            *entry = compose_additive_rotation(entry.core(), sample(keys, time).core(), weight).glam();
        }
    }
    out.into_iter().collect()
}

/// The conversation's pair at a line with no cut: its speaker and the controlled creature, each the other's slot 1
/// (ShowLine 0x0068E60A-0x0068E6EB). The speaker's partner is the camera's (`GetCameraPartner` 0x0068D270: the
/// controlled creature, unless it owns the conversation, and then the hero,
/// `paragon_core::game_modes::staging::partner_is`).
fn talk_pair(dialogue: Option<&Dialogue>, hero: u32, controlled: u32) -> Option<(u32, u32)> {
    let dialogue = dialogue?;
    // A line's cut and a slideshow's line set no look-at (`ShowLine` 0x0068E476, core's `Playing::sets_look_ats`).
    if !dialogue.sets_look_ats() {
        return None;
    }
    let partner = paragon_core::game_modes::staging::partner_is(
        controlled,
        dialogue
            .owner()
            .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID),
        hero,
        paragon_core::scripting::value::OBJECT_INVALID,
    );
    Some((dialogue.speaker()?, partner))
}

/// The look-at of each creature, a frame at a time, in the creature's own pass (`CCCreature::UpdateLookAt` 0x0069EAF0
/// from `CCCreature::AIUpdate` 0x006BD4D0, before the commands step): what was written to it heard, its eyes placed,
/// its target chosen and its parts turned (core's `LookAt::hear`, `place_eyes` or `realign`, and `look`). The bones are
/// drawn later, after the animation ([`look_at`]).
///
/// Exclusive, in the client pass: the look's choice draws from the rules' world (core's `LookAt::look` over the whole
/// world), so each figure's look-at is taken out of its component for its frame and put back after; what the frame
/// reads of the app is read before, and the cut's head steps, resets and realigns are taken as they come.
pub(crate) fn update_look_at(world: &mut World, frame: &mut SystemState<LookFrame>) {
    if !rules::has_rules(world) {
        return;
    }
    let install = world
        .get_resource::<crate::world::level::Install>()
        .map(|i| i.0.clone());
    let data = install
        .as_deref()
        .map(|i| crate::scripting::install_data::InstallData::new(i, None));
    let (dt, player, talking, line, tracks, figures) = {
        let Ok(f) = frame.get(world) else { return };
        let w = rules::rules(world);
        let dt = f.time.delta_secs().min(0.1);
        let leader = f.controlled.iter().next().map(|d| {
            d.and_then(|d| d.id(world))
                .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID)
        });
        // The creature the glances go to: the controlled one (0x005D5CA0), the hero where none is.
        let player = leader.unwrap_or_else(|| w.hero());
        let talking = f.dialogue.as_ref().is_some_and(|d| d.is_playing());
        let line = talk_pair(
            f.dialogue.as_deref(),
            w.hero(),
            leader.unwrap_or(paragon_core::scripting::value::OBJECT_INVALID),
        );
        // A cut's head tracking, by the entity that tracks: the action and where the actor it looks at has its eyes.
        let tracks: HashMap<Entity, Track> = f
            .cutscenes
            .as_ref()
            .and_then(|c| c.playing.as_ref())
            .map(|p| p.headtracks())
            .unwrap_or_default()
            .into_iter()
            .map(|(entity, track, target)| {
                // The target actor's eyes (`GetModelPlacement` 0x007D07A0 on the target, the CALL at 0x007D0E13, its
                // place alone): its model's (the creature's, in the script world), else the actor's own place. An actor
                // that is no creature of the script world has no posed model here: above its place.
                let eyes = target.and_then(|t| {
                    let at = f.places.get(t).ok()?;
                    let object = f.creatures.get(t).ok().and_then(|(n, _)| named(world, n));
                    let Some((o, m)) = object.and_then(|o| w.get(o).zip(w.model_state(o))) else {
                        return Some(at.translation + Vec3::Z * NO_MODEL_EYES);
                    };
                    let pose = w.creature(o.id).map(|_| ModelPose::of(&m.posed));
                    Some(
                        get_model_placement(pose.as_ref(), None, at.translation.core(), at.rotation.core())
                            .position
                            .glam(),
                    )
                });
                let track = Track {
                    start: track.start,
                    speed: track.speed,
                    eyes: eyes.core(),
                };
                (entity, track)
            })
            .collect();
        let figures: Vec<(Entity, Entity, bool)> = f
            .figures
            .iter()
            .map(|(figure, of, look, _)| (figure, of.0, look.by_owner))
            .collect();
        (dt, player, talking, line, tracks, figures)
    };
    for (figure, entity, by_owner) in figures {
        // The steps the cut's head tracking took for the creature since the last frame (`LookAt::Apply` CALL
        // 0x007D0E9A, core's `ActorState::head_steps`), taken whatever becomes of the look-at below: an `Apply` of a
        // look-at that is off does nothing (0x006CA996), so a step it does not turn by is gone, not kept for a later
        // frame.
        let cut_steps = world
            .get_resource_mut::<Cutscenes>()
            .and_then(|mut c| {
                c.bypass_change_detection()
                    .playing
                    .as_mut()
                    .map(|p| p.take_head_steps(entity))
            })
            .unwrap_or_default();
        // Its owner's own update runs it (`update_by_owner`).
        if by_owner {
            continue;
        }
        // The creature the look-at is the figure's of: its place and facing, its object, whether a cut acts it; and the
        // figure's look-at, taken for its frame.
        let (mut look, seen) = {
            let Ok(mut f) = frame.get(world) else { continue };
            let (Ok((object, acting)), Ok(at)) = (f.creatures.get(entity), f.places.get(entity).copied()) else {
                continue;
            };
            let object = named(world, object);
            let Ok((_, _, look, lods)) = f.figures.get(figure) else {
                continue;
            };
            let mut look = look.look.clone();
            let level = object.map(|_| lods.map_or(-1, |l| l.level()));
            let w = rules::rules(world);
            // `UpdateLookAt` (0x0069EAF0) is the client update's (slot 0x160), which `ClientAIMaster::Update`
            // (0x0064A2D0) runs only for the objects on its list: a creature out of the scene keeps its look where it
            // was; what was written to its look-at meanwhile was written to it all the same.
            if let Some(o) = object.filter(|&o| !paragon_core::world::objects::scene::client_listed(w, o)) {
                look.take_writes(w, o);
                (look, None)
            } else {
                // The current animation's row (the recorded +0x13C, 0x006956B8), which ResumeLookAt reads (0x006A0040);
                // a creature with no performer has no animation object (`GetAnimation`, slot 0x60, null at 0x006A0050).
                let animated = f.performers.get(entity).ok();
                let playing = animated
                    .and_then(|_| f.rows.of(entity))
                    .map(paragon_core::animation::playing::PlayingRows::current);
                let heard = Heard {
                    object,
                    line,
                    talking,
                    acting,
                    actor_reset: f.resets.get(entity).ok().map(|r| r.participant),
                    combat_trees: animated.is_some_and(|(p, _)| p.clips.combat_trees()),
                    playing,
                    disables_look_at: match (data.as_ref(), playing) {
                        (Some(data), Some(row)) => paragon_core::game::performing::disables_look_at(data, row),
                        _ => false,
                    },
                };
                if heard.actor_reset.is_some() {
                    f.commands.entity(entity).remove::<ActorReset>();
                }
                look.hear(w, &heard);
                let dead = object.is_some_and(|o| w.creature_dead(o));
                let far = !model_level_at_most_2_or_null(level);
                // Its eyes (`GetObjectEyePlacement` 0x006CABF0): its model's hook 5, 6 or 1 as the model was last
                // posed, with the model's rotation and the offset the hook gives, else its own place and facing.
                let pose = object
                    .filter(|&o| w.creature(o).is_some())
                    .and_then(|o| w.model_state(o))
                    .map(|m| ModelPose::of(&m.posed))
                    .filter(|pose| !pose.hooks.is_empty());
                let placement = object_eye_placement(
                    pose.as_ref(),
                    at.translation.core(),
                    orientation_of(&at).core(),
                    Some(look.parts()),
                    None,
                );
                (look, Some((object, acting, at, placement, pose, dead, far)))
            }
        };
        let Some((object, acting, at, placement, pose, dead, far)) = seen else {
            put_look(world, figure, look);
            continue;
        };
        // A head-tracking actor a cut has bound: the crossing's reset (0x007D8692 and 0x007D86A0), then placed as
        // `RealignOrientation` places it (0x007D0850, which `UpdateBetweenCategories` calls at 0x007D871F for an actor
        // `HasHeadtrackingAction` says has one, 0x007D86B9): at a step that made the call only, from the actor's
        // placement (`GetModelPlacement` 0x007D07A0: the model's eyes, else its own place and whole turn). Any other is
        // placed from the model each update (core's `LookAt::place_eyes`).
        let bound_acting = look.is_bound() && acting;
        let mut forward = paragon_core::math::Vec3::new(0.0, 1.0, 0.0);
        let mut cutscenes = world.get_resource_mut::<Cutscenes>();
        let playing_cut = cutscenes
            .as_mut()
            .and_then(|c| c.bypass_change_detection().playing.as_mut())
            .filter(|_| bound_acting);
        match playing_cut {
            Some(cut) => {
                if cut.take_reset_to_neutral(entity) {
                    look.reset_for_cut();
                }
                match cut.take_realign(entity) {
                    Some((realign, true)) => {
                        let actor = get_model_placement(
                            pose.as_ref(),
                            Some(look.parts()),
                            at.translation.core(),
                            at.rotation.core(),
                        );
                        look.realign(&actor, realign);
                    }
                    Some((_, false)) => {}
                    None => forward = look.place_eyes(&placement, dead, far),
                }
            }
            None => forward = look.place_eyes(&placement, dead, far),
        }
        let step = Look {
            object,
            dt,
            eye: placement.position,
            forward,
            dead,
            far,
            player,
            track: tracks.get(&entity).copied().filter(|_| acting),
            cut_steps: &cut_steps,
        };
        look.look(rules::rules_mut(world), &step);
        put_look(world, figure, look);
    }
    // What was asked this frame is heard.
    paragon_core::animation::looking::writes_heard(rules::rules_mut(world));
    frame.apply(world);
}

/// A figure's look-at given back after its frame.
fn put_look(world: &mut World, figure: Entity, look: paragon_core::animation::looking::LookAt) {
    if let Some(mut held) = world.get_mut::<LookAt>(figure) {
        held.look = look;
    }
}

/// What the look-at's frame reads of the app: the clock, the conversation and the cut, each figure and its creature,
/// and the actors' resets it lets go.
#[derive(SystemParam)]
pub(crate) struct LookFrame<'w, 's> {
    time: Res<'w, Time>,
    dialogue: Option<Res<'w, Dialogue>>,
    cutscenes: Option<Res<'w, Cutscenes>>,
    figures: Query<
        'w,
        's,
        (
            Entity,
            &'static crate::creature::figure::FigureOf,
            &'static LookAt,
            Option<&'static crate::creature::model_lod::ModelLods>,
        ),
    >,
    creatures: Query<'w, 's, (Naming, Has<Acting>)>,
    resets: Query<'w, 's, &'static ActorReset>,
    commands: Commands<'w, 's>,
    performers: Query<'w, 's, (&'static crate::scripting::performer::Performer, &'static ClipSet)>,
    rows: crate::creature::clipset::Rows<'w, 's>,
    controlled: Query<'w, 's, Option<&'static Draws>, With<crate::movement::follow::Controlled>>,
    places: Query<'w, 's, &'static Transform, Without<LookAt>>,
}

/// The parts' clips drawn on each creature's bones after the animation has written the pose: the deltas of the clips at
/// the parts' weights and times, as core's look-at left them.
pub(crate) fn look_at(mut figures: Query<&mut LookAt>, mut bones: Query<&mut Transform, Without<LookAt>>) {
    for mut look in &mut figures {
        if look.by_owner {
            continue;
        }
        look.write(&mut bones);
    }
}

#[cfg(test)]
mod figure_tests {
    use super::*;
    use crate::creature::figure::fixture::{change_shape, dangling, draw};

    /// The look-at turns the bones of the figure it is a component of, through shape changes: the new figure's turns
    /// its own, and no list on the creature is left holding the old.
    #[test]
    fn a_look_at_runs_through_shape_changes() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_resource::<Time>().add_systems(Update, look_at);
        let creature = app.world_mut().spawn(Transform::IDENTITY).id();
        let mut drawn = draw(app.world_mut(), creature, false);
        for frame in 0..8 {
            if frame == 3 || frame == 5 {
                drawn = change_shape(app.world_mut(), creature, frame == 5);
            }
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(16));
            app.update();
            let head = app.world().get::<Transform>(drawn.bones[0]).unwrap().rotation;
            assert!(head != Quat::IDENTITY, "frame {frame}: the head is turned by the clip");
        }
        assert!(dangling(app.world_mut()).is_empty());
    }
}

#[cfg(test)]
mod core_quat_tests {
    use crate::vector::{ToCore, ToGlam};
    use bevy::prelude::*;
    use paragon_core::math::Quat as Core;

    fn lcg(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (*seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
    }

    fn unit(seed: &mut u32) -> Quat {
        Quat::from_xyzw(lcg(seed), lcg(seed), lcg(seed), lcg(seed) + 0.01).normalize()
    }

    fn core(q: Quat) -> Core {
        q.core()
    }

    fn near(a: Core, b: Quat) -> bool {
        // The same rotation either sign.
        let d = a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w;
        (d.abs() - 1.0).abs() < 1e-5
    }

    /// The core's quaternion (paragon_core::math::Quat), which the look-at's and the tilt's rules run on, is the exe's
    /// (`Quaternion::Multiply` 0x004CB640, `RotateVector` 0x004CB6D0, `Slerp` 0x004CBC10), and turns as glam's does
    /// within a tolerance: the product, a vector turned and slerp. The exe's slerp differs by design in the last digits
    /// (its own fast sine and arctangent, and a straight-line case it does not normalise), so it is held to the same
    /// rotation, not the same bits. Its yaw and pitch (`Quaternion::Yaw` 0x004EE310, `Pitch` 0x004EE370, degrees) are
    /// glam's ZXY angles.
    #[test]
    fn the_cores_quaternion_turns_as_glams() {
        let mut seed = 12345;
        for _ in 0..500 {
            let (a, b) = (unit(&mut seed), unit(&mut seed));
            assert!(near(core(a) * core(b), a * b));
            let v = Vec3::new(lcg(&mut seed), lcg(&mut seed), lcg(&mut seed));
            let turned = core(a).rotate(v.core());
            assert!(turned.glam().distance(a * v) < 1e-5);
            let s = lcg(&mut seed).abs();
            let slerped = core(a).slerp(core(b), s);
            assert!(near(slerped, a.slerp(b, s)), "slerp");
            let (yaw, pitch, _) = a.to_euler(EulerRot::ZXY);
            let radians = paragon_core::math::angle::degrees_to_radians;
            let (cy, cp) = (radians(core(a).yaw()), radians(core(a).pitch()));
            assert!((cy - yaw).abs() < 1e-4 && (cp - pitch).abs() < 1e-4, "yaw and pitch");
            let (y, p) = (lcg(&mut seed) * 1.5, lcg(&mut seed) * 1.5);
            assert!(near(
                Core::from_yaw_pitch(y, p),
                Quat::from_euler(EulerRot::ZXY, y, p, 0.0)
            ));
        }
    }
}
