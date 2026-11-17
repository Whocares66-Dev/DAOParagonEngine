//! A creature's head and eyes turned toward what it looks at, as the engine's look-at does it
//! (lib-agent-2, animlayer section 3 and face-eyes: `CCCreature::GetLookAt` 0x0069E9D0, the
//! `look_at` table 229, `PartLookAtController::Update` 0x007F53E0).
//!
//! The Head takes the direction to the target relative to the creature's facing, and the Eyes what
//! the head's turn leaves of it, each limited to what it may turn (the head 45 degrees of yaw and 10 of pitch, the eyes 20 and
//! 10), and turns toward it at its own speed (the eyes 360 degrees a second, the head 20 to 200 by
//! how far there is to go, both times a multiplier). The yaw is played as the time in a 6 s
//! additive clip (-45 to +45 degrees across it), the pitch as the weights of the centre, up and down
//! clips (`mh_o.headmid`, `headhigh`, `headlow`, and `eyemid`, `eyehigh`, `eyelow`).
//!
//! Where the engine adds those clips to the pose, this reads their keys and adds them itself, to the
//! bones after the animation has been written, the clips' play nodes not being in the creature's
//! graph. An additive clip's key is a turn in the bone's parent's frame, put on as `delta * pose`
//! (the sampler 0x00545020 through 0x008111E0, dev/ANIMATION.md "Additive and override clips"): on
//! the eyes, whose rest is a 120 degree turn, a delta on the other side turns them about another axis
//! (the eyes rolled up and aside, much white showing).
//!
//! The limit is one on the whole turn, blended by its axis (`limited`, ANIMATION.md "Clamp").
//!
//! Targets (automatic mode, 0x006CAD80), its slots tried in order, the first that is in front of the
//! creature and near enough: slot 1, a conversation's (no limit): at a line with no cut the speaker and
//! the controlled creature look at each other (ShowLine 0x0068E250, `SetLookAtTarget` 0x0069EAA0) until
//! the conversation ends, and a bark's line has its speaker and listener look at each other until its entry ends
//! (`CAmbientDialogManager::PlayLine` 0x006FE4A0, `EndEntry` 0x006FF020: `World::talk_look_ats`); slot 3, a glance at the controlled creature within 5 m, from a decision made
//! every 1.5 to 4 s (70 % to look at it when not looking, half to keep looking when it was), which the
//! controlled creature makes none of. Slot 2 is the controlled creature's own, the object under the cursor
//! (after 250 to 500 ms, `UpdateCursorShape` 0x0070FE99) or the target `SelectTarget` (0x0070D147) selected, the last writer
//! winning; the candidates are tried 0 (attack), 1, 2 (25 m), 3, the first present, not stealthed, in front and in range
//! wins (0x006CAD80). With no target at all the controlled creature's resting offset (`SetLookAtOffset` 0x0069EAC0) is the
//! camera's heading and pitch less its facing, each frame (`UpdateLookAtOffset` 0x0070B7D0): [`controlled_look`].
//!
//! A creature a cut binds has its look-at put back to neutral and switched off (0x007F2460: 0x006CAB90,
//! `+0x16C = 0`), and on again, from neutral at a multiplier of 1, when it is let go (0x007F2800); in a
//! conversation that is at its end. Meanwhile only the cut's head tracking (action 28) turns it, toward
//! the eyes of the actor it names, and it holds where it was left between. The frame it turns from is the actor's as the
//! cut has it now: each step of an actor with a head tracking that makes the call (0x007D8610 and 0x007D0D00 → 0x007D0850) hands
//! the look-at the actor's current place and orientation (0x007D07A0 → 0x006CA040: +0xE0 and +0x100), and the model's eye offset
//! (+0x110) only as the actor's realign flags pass it (`Realign`, core's cutscene.rs): at the cut's start, by a realigning action or
//! by `RealignCont`, and when it is beyond the limit of the one held; otherwise the look-at keeps its offset (#348: a facing kept
//! from the conversation's first cut turned Gorim's head away from the hero in the next).

use crate::conversation::cutscene::{Acting, Cutscenes};
use crate::conversation::dialogue::open_conversation::Dialogue;
use crate::creature::clipset::ClipSet;
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::vector::{ToCore, ToGlam};
use bevy::app::AnimationSystems;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use paragon_core::animation::clip_set::compose_additive_rotation;
use paragon_core::animation::look_at::{
    Aim, Controller, CursorHover, FAR_SNAP_SECONDS, Glance, Globals, LookStep, Mode, ModelPose, PartConfig, Parts,
    Slot2, Which, attack_slot, controlled_look_offset, eyes_of, get_model_placement, model_level_at_most_2_or_null,
    object_eye_placement, pick, set_target_slot, update_look_at,
};
use paragon_core::input::cursor::{HoverStep, cursor_hover_step};
use paragon_core::math::Quat as CoreQuat;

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

/// Where a cut's head tracking looks on an actor that is no creature of the script world (no model's eyes to find): above its place.
const NO_MODEL_EYES: f32 = 1.6;

pub struct LookAtPlugin;

impl Plugin for LookAtPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<crate::input::cursor::ResetCursor>().add_systems(
            PostUpdate,
            (controlled_look, look_at)
                .chain()
                .after(AnimationSystems)
                .before(TransformSystems::Propagate),
        );
    }
}

/// The controlled creature's look, from the explore mode: each frame the resting offset from the camera
/// (`GameModeExplore::UpdateLookAtOffset` 0x0070B7D0, from `UpdateCamera` 0x0070B6C0: [`controlled_look_offset`]), every other
/// creature's at 0 (`CCParty::SetSelection` 0x00636A74 and `Leave` 0x00711598 reset the one that loses it), and slot 2's two
/// writers: the cursor's hover (`UpdateCursorShape` 0x0070F600, [`CursorHover`]) and `SelectTarget`'s selected target
/// ([`SelectedTarget`], the global 0x00C06794: a change of it is a call), the last winning. The hover is stepped only where the
/// cursor's choice reaches it (core's `cursor_hover_step`: not while panning, the select button held or an ability aimed). The
/// mode's leave clears the hover.
pub(crate) fn controlled_look(
    time: Res<Time>,
    mut world: ResMut<ScriptWorld>,
    inputs: Option<Res<crate::input::Inputs>>,
    camera: Option<Res<crate::camera::GameCamera>>,
    under: Option<Res<crate::input::controls::UnderCursor>>,
    selected: Option<Res<crate::input::target_cycle::SelectedTarget>>,
    pointer: (
        Option<Res<crate::ui::hud::PointerOverGui>>,
        Option<Res<crate::input::aim::AbilityTargeting>>,
    ),
    controlled: Query<(Entity, &ScriptObject, &Transform), With<crate::movement::follow::Controlled>>,
    mut figures: Query<(&crate::creature::figure::FigureOf, &mut LookAt)>,
    mut hover: Local<CursorHover>,
    mut was_active: Local<bool>,
    mut last_selected: Local<Option<u32>>,
    mut resets: MessageWriter<crate::input::cursor::ResetCursor>,
) {
    let dt = time.delta_secs().min(0.1);
    let lead = controlled.iter().next();
    let camera = camera.as_deref().filter(|c| c.is_on());
    let active = world.0.game_mode_controller.mode().is_explore_or_combat() && lead.is_some() && camera.is_some();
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
        offset = controlled_look_offset(view, facing.core(), free_look, camera.is_tactical_view());
        let globals = figures
            .iter()
            .find(|(of, _)| of.0 == lead_entity)
            .map(|(_, look)| look.globals)
            .unwrap_or_else(Globals::shipped);
        // The object under the cursor (+0xCC), stealthed by the creature's word +0x7F0.
        let spot = match under.as_deref() {
            Some(crate::input::controls::UnderCursor::Object(id)) => world
                .0
                .get(*id)
                .map(|o| (*id, o.state.get("stealth").is_some_and(|&v| v != 0))),
            _ => None,
        };
        // Whether the cursor's choice (0x0070F600) reaches the hover this frame, read as `input::cursor::choose` reads it.
        let (over, targeting) = &pointer;
        let panning = inputs
            .as_deref()
            .is_some_and(|i| crate::input::cursor::panning(i, Some(camera)).is_some());
        let selecting = inputs
            .as_deref()
            .is_some_and(|i| i.is_down(paragon_core::input::tables::NumberedInput::PreSelection));
        let over_interface = over.as_deref().is_some_and(|o| o.over);
        let aiming = targeting.as_deref().is_some_and(|t| t.is_in_targeting_mode());
        let object = match under.as_deref() {
            Some(crate::input::controls::UnderCursor::Object(_)) => Some(spot.is_some()),
            _ => None,
        };
        let hovered = match cursor_hover_step(panning, over_interface, object, selecting, aiming) {
            HoverStep::Untouched => None,
            HoverStep::Clear => hover.clear_cursor_look_target(),
            HoverStep::Hover => hover.update(dt, spot, &globals, &mut world.bypass_change_detection().0.random),
        };
        cursor_cleared |= hovered == Some(Slot2::Clear);
        writes.extend(hovered);
        let now = selected.as_deref().and_then(|s| s.0);
        if now != *last_selected {
            *last_selected = now;
            writes.push(now.map_or(Slot2::Clear, Slot2::Set));
        }
    } else if std::mem::take(&mut *was_active) {
        let cleared = hover.clear_cursor_look_target();
        cursor_cleared |= cleared.is_some();
        writes.extend(cleared);
    }
    // Clearing a remembered look target (0x0070BF00) also sets the GUI cursor to "standard", unlike the selected target's change.
    if cursor_cleared {
        resets.write(crate::input::cursor::ResetCursor);
    }
    *was_active = active;
    let lead_entity = lead.map(|l| l.0);
    let lead_object = lead.map_or(paragon_core::scripting::value::OBJECT_INVALID, |l| l.1.0);
    for (of, mut look) in &mut figures {
        let mine = Some(of.0) == lead_entity;
        let (yaw, pitch) = if mine { offset } else { (0.0, 0.0) };
        look.aim.set_look_at_offset(yaw, pitch);
        if mine {
            for write in &writes {
                look.slot2 = match *write {
                    // The creature itself is stored as none (`SetTargetSlot` 0x006CA950).
                    Slot2::Set(id) => set_target_slot(lead_object, id),
                    Slot2::Clear => None,
                };
            }
        }
    }
}

/// One of the keyed rotations of a look clip: its bone, and its keys by time.
type Keyed = Vec<(Entity, Vec<(f32, Quat)>)>;

/// The three clips of a part: centre, up and down, each its length.
struct Clips {
    set: [Keyed; 3],
    length: f32,
}

/// `Actor::Reset` (0x007D8920) ran on the creature's actor, as the cut's teardown (`CutscenePlayer::Teardown` 0x007E10A0) runs it on every
/// actor: its look-at is reset to neutral and its clips begun again unless the cut's conversation lists the creature
/// ([`paragon_core::conversation::cutscene::actor_realign::resets_look_at_at_cut_end`]). Taken by the look-at's system.
#[derive(Component)]
pub struct ActorReset {
    pub participant: bool,
}

/// A creature's look-at: its clips' keys, where it looks, and its glances.
#[derive(Component)]
pub struct LookAt {
    head: Clips,
    eyes: Clips,
    body: Clips,
    parts: Parts,
    /// Where it is aimed (core's `Aim`: the target place, the eye placement and offset, the mode, `SetLookAtEnabled`'s byte).
    aim: Aim,
    /// The globals table's numbers the glances read, once.
    globals: Globals,
    /// The object a conversation has it look at (slot 1), and its glances (slot 3; the rules are core's).
    talk: Option<u32>,
    /// Whether the dialogue's line shown is what filled slot 1 (`ShowLine` 0x0068E250), which the conversation's end then
    /// clears with the eye offset it held (`~Conversation`, 0x007F108A); a bark's line fills the slot without it.
    shown: bool,
    glance: Glance,
    /// Slot 2 (`SetLookAtTarget(id, 2)`): the cursor's hover or the selected target, which only the controlled creature is given.
    slot2: Option<u32>,
    /// Whether a cut has bound it, its look-at off until it is let go, and the start of the cut's head
    /// tracking it follows.
    bound: bool,
    track: Option<f32>,
    /// Whether the look-at is on (the engine's mode 1; mode 0 does nothing, LookAt::Apply 0x006CA990): a command's end
    /// puts it off when the current animation has DisableLookAt and on otherwise (`CCCreature::ResumeLookAt` 0x006A0040), and
    /// the commands ended on the creature it has seen.
    on: bool,
    /// What it wrote to each bone last and the delta that was, to take the delta off again where the
    /// animation did not write the bone anew.
    written: HashMap<Entity, (Quat, Quat)>,
    /// Run by its owner's own update and not by the creatures' pass ([`look_at`]): a party picker's stage clone
    /// (`PartyPickerEntry::Update` 0x00765880 calls `UpdateLookAt` on its clone, on the mode's clock).
    by_owner: bool,
}

/// The look-at of a creature drawn with these bones (by name in lower case): the three parts' settings from the look_at table,
/// each part with its clips where the creature's trees have its centre clip (the table's rows: the eyes' 12, 13, 14, the head's 4, 5,
/// 6, the body's 7, 8, 9 of anim_base). A part without them stays at neutral and hands the target on, as the exe's controller
/// does (`PartLookAtController::Update` 0x007F53E0); a creature with none of the three has no look-at.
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
    // A part has its clips where the creature has its centre clip (`StartClips` 0x007F5A20 asks `HasAnimationById` of the
    // centre row alone, 0x007F5A9C), and the sweep is that clip's length (`GetNodeLengthById` of it, 0x007F5AC8). An up or
    // down clip the creature lacks keys nothing.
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
        parts: Parts::new(config, lengths),
        aim: Aim::default(),
        globals,
        talk: None,
        shown: false,
        glance: Glance::default(),
        slot2: None,
        bound: false,
        track: None,
        on: true,
        written: HashMap::default(),
        by_owner: false,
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
            parts: Parts::new(PartConfig::shipped(), [Some(1.0); 3]),
            aim: Aim::default(),
            globals: Globals::shipped(),
            talk: None,
            shown: false,
            glance: Glance::default(),
            slot2: None,
            bound: false,
            track: None,
            on: true,
            written: HashMap::default(),
            by_owner: false,
        }
    }
}

impl LookAt {
    /// The look-at of a creature its owner runs, enabled as `GameModePartyPicker::CreateStageClone` (0x007662A0) enables its
    /// clone's (`LookAt::Enable` 0x006CAB00 at 0x0076645C: automatic mode, the parts' turns forgotten): [`look_at`] leaves it
    /// to [`Self::update_by_owner`].
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub(crate) fn enabled_by_owner(mut self) -> Self {
        self.by_owner = true;
        self.aim.enable(&mut self.parts);
        self
    }

    /// `CCCreature::UpdateLookAt` (0x0069EAF0) for a creature its owner updates, the party picker's stage clone
    /// (`PartyPickerEntry::Update` 0x00765880): `LookAt::Update` (0x006CAD80) in automatic mode for a live owner drawn at its
    /// level 0. `at` is the owner's place and turn and `pose` its model as last drawn (its eyes' hook), `slots` the four
    /// candidates' places (a stage clone's: core's `stage_clone_look_slots`), `dt` the owner's clock's step. The first
    /// candidate near enough and in front is aimed at, the turn speed's multiplier drawn as a target is found or lost, the
    /// parts turned and their clips' deltas put on the bones.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub(crate) fn update_by_owner<F: bevy::ecs::query::QueryFilter>(
        &mut self,
        at: &Transform,
        pose: Option<&ModelPose>,
        slots: [Option<paragon_core::math::Vec3>; 4],
        dt: f32,
        random: &mut paragon_core::random::Randoms,
        bones: &mut Query<&mut Transform, F>,
    ) {
        // UpdateLookAt runs LookAt::Update only with the creature's byte +0x76C set.
        if !self.aim.is_updating() || self.aim.mode != Mode::Automatic {
            return;
        }
        let facing = at.rotation.to_euler(EulerRot::ZXY).0;
        let placement = object_eye_placement(
            pose.filter(|pose| !pose.hooks.is_empty()),
            at.translation.core(),
            Vec3::new(-facing.sin(), facing.cos(), 0.0).core(),
            Some(&self.parts),
            None,
        );
        let forward = self.aim.place(
            placement.position,
            placement.rotation.unwrap_or(CoreQuat::IDENTITY),
            placement.up.unwrap_or(CoreQuat::IDENTITY),
        );
        let globals = self.globals;
        let target = pick(placement.position, forward, slots, globals.slot_limits());
        self.glance
            .acquire(&mut self.aim, &mut self.parts, target, &globals, random);
        let rotation = self.aim.recompute_target_rotation();
        let rest = self.parts.apply(rotation, dt);
        self.aim.finish_apply(rest);
        self.write(bones);
    }

    /// The writes to the look-at of the creature `me` that wait in the world, made on the look-at itself in the exe and so
    /// whether or not the creature is updated (one out of the scene, off `ClientAIMaster`'s list, is written to as well).
    /// A conversation deleted (`~Conversation` 0x007F0F50, core's `conversation_end_look_ats`): each participant's eye
    /// offset cleared and let go (0x007F1071, 0x007F1083, `World::eye_offset_releases`), so no longer held as a line shown
    /// holds it; its resume comes through `World::look_resumes`. Then the writes of slot 1 in the order of their calls
    /// (`World::talk_look_ats`): a bark's line sets it on its speaker and listener (`PlayLine` 0x006FE7F6, 0x006FE808), its
    /// entry's end clears it (`EndEntry` 0x006FF10D, 0x006FF12E), and a conversation deleted clears each participant's
    /// (0x007F108A). `SetLookAtTarget` (0x0069EAA0) writes the slot and nothing else: no offset held, no resume.
    fn take_writes(&mut self, world: &paragon_core::world::World, me: u32) {
        if world.eye_offset_releases.contains(&me) {
            self.aim.release_offset();
            self.shown = false;
        }
        for &(_, target) in world.talk_look_ats.iter().filter(|(who, _)| *who == me) {
            self.talk = target.and_then(|t| set_target_slot(me, t));
        }
    }

    /// The parts' clips' deltas put on the bones, each over what the animation left there: where a bone still holds what was
    /// written last, the delta that was is taken off first.
    fn write<F: bevy::ecs::query::QueryFilter>(&mut self, bones: &mut Query<&mut Transform, F>) {
        let mut deltas_now = deltas(&self.head, &self.parts.head);
        deltas_now.extend(deltas(&self.eyes, &self.parts.eyes));
        deltas_now.extend(deltas(&self.body, &self.parts.body));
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

    /// The look-at put back to neutral, as a creature's death hook does (`SEffectsHolder_OnDeath` 0x006B3620, for a SimulateDeath's
    /// holder): no conversation partner, no glance, no cut's tracking, the look-at back to neutral and off
    /// (`ResetToNeutralNoRestart` 0x006CAB40) until the revive enables it.
    pub fn neutral(&mut self) {
        self.talk = None;
        self.shown = false;
        self.glance.target = None;
        self.track = None;
        self.aim.reset_to_neutral_no_restart(&mut self.parts);
        self.on = false;
    }

    /// The parts' clips begun again where they are (`LookAt::StartPartClips` 0x006C9EF0), as `CCCreature::ApplyAnimationTree`
    /// (0x006B5B30, CALL at 0x006B5CD8) does after its change of the creature's trees.
    pub fn start_part_clips(&mut self) {
        self.parts.start_part_clips();
    }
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

/// The conversation's pair at a line with no cut: its speaker and the controlled creature, each the
/// other's slot 1 (ShowLine 0x0068E60A-0x0068E6EB). The speaker's partner is the camera's (`GetCameraPartner` 0x0068D270: the
/// controlled creature, unless it owns the conversation, and then the hero, `paragon_core::game_modes::staging::partner_is`).
fn talk_pair(dialogue: Option<&Dialogue>, world: &ScriptWorld, controlled: u32) -> Option<(u32, u32)> {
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
        world.0.hero(),
        paragon_core::scripting::value::OBJECT_INVALID,
    );
    Some((dialogue.speaker(world)?, partner))
}

/// The look-at of each creature, a frame at a time: `LookAt::Update` (0x006CAD80), whose CALL of `LookAt::Apply` is at 0x006CB30A.
pub(crate) fn look_at(
    time: Res<Time>,
    mut world: ResMut<ScriptWorld>,
    dialogue: Option<Res<Dialogue>>,
    mut cutscenes: Option<ResMut<Cutscenes>>,
    mut figures: Query<(
        &crate::creature::figure::FigureOf,
        &mut LookAt,
        Option<&crate::creature::model_lod::ModelLods>,
    )>,
    creatures: Query<(Option<&ScriptObject>, Has<Acting>)>,
    resets: Query<&ActorReset>,
    mut commands: Commands,
    install: Option<Res<crate::world::level::Install>>,
    performers: Query<(&crate::scripting::performer::Performer, &ClipSet)>,
    controlled: Query<&ScriptObject, With<crate::movement::follow::Controlled>>,
    mut bones: Query<&mut Transform, Without<LookAt>>,
) {
    let dt = time.delta_secs().min(0.1);
    let leader = controlled.iter().next().map(|o| o.0);
    // The creature the glances go to: the controlled one (0x005D5CA0), the hero where none is.
    let player = leader.unwrap_or_else(|| world.0.hero());
    let talking = dialogue.as_ref().is_some_and(|d| d.is_playing());
    let pair = talk_pair(
        dialogue.as_deref(),
        &world,
        leader.unwrap_or(paragon_core::scripting::value::OBJECT_INVALID),
    );
    // A cut's head tracking, by the entity that tracks: the action and where the actor it looks at has its eyes.
    let tracks: HashMap<Entity, (crate::conversation::cutscene::Headtrack, Option<Vec3>)> = cutscenes
        .as_ref()
        .and_then(|c| c.playing.as_ref())
        .map(|p| p.headtracks())
        .unwrap_or_default()
        .into_iter()
        .map(|(entity, track, target)| {
            // The target actor's eyes (`GetModelPlacement` 0x007D07A0 on the target, the CALL at 0x007D0E13, its place alone):
            // its model's (the creature's, in the script world), else the actor's own place. An actor that is no creature of
            // the script world has no posed model here: above its place.
            let eyes = target.and_then(|t| {
                let at = bones.get(t).ok()?;
                let object = creatures.get(t).ok().and_then(|(o, _)| o.map(|o| o.0));
                let Some(o) = object.and_then(|o| world.0.get(o)) else {
                    return Some(at.translation + Vec3::Z * NO_MODEL_EYES);
                };
                let pose = ModelPose::of(&o.creature);
                Some(
                    get_model_placement(Some(&pose), None, at.translation.core(), at.rotation.core())
                        .position
                        .glam(),
                )
            });
            (entity, (track, eyes))
        })
        .collect();
    for (of, mut look, lods) in &mut figures {
        // The steps the cut's head tracking took for the creature since the last frame (`LookAt::Apply` CALL 0x007D0E9A, core's
        // `ActorState::head_steps`), taken whatever becomes of the look-at below: an `Apply` of a look-at that is off does
        // nothing (0x006CA996), so a step it does not turn by is gone, not kept for a later frame.
        let cut_steps = cutscenes
            .as_mut()
            .and_then(|c| c.bypass_change_detection().playing.as_mut())
            .map(|p| p.take_head_steps(of.0))
            .unwrap_or_default();
        // Its owner's own update runs it (`update_by_owner`).
        if look.by_owner {
            continue;
        }
        // The creature the look-at is the figure's of: its place and facing, its object, whether a cut acts it.
        let entity = of.0;
        let (Ok((object, acting)), Ok(at)) = (creatures.get(entity), bones.get(entity).copied()) else {
            continue;
        };
        let object = object.map(|o| o.0);
        // `UpdateLookAt` (0x0069EAF0) is the client update's (slot 0x160), which `ClientAIMaster::Update` (0x0064A2D0) runs only
        // for the objects on its list: a creature out of the scene keeps its look where it was.
        // What was written to its look-at meanwhile was written to it all the same (`Self::take_writes`).
        if let Some(o) = object.filter(|&o| !paragon_core::world::objects::scene::client_listed(&world.0, o)) {
            look.take_writes(&world.0, o);
            continue;
        }
        // The current animation's row, followed every frame; ResumeLookAt reads it (0x006A0040).
        // A creature with no performer has no animation object (`GetAnimation`, slot 0x60, null at 0x006A0050).
        let animated = performers.get(entity).is_ok();
        let (row, combat) = performers
            .get(entity)
            .ok()
            .map_or((None, false), |(p, t)| (Some(t.row()), p.clips.combat_trees())); // the recorded +0x13C, 0x006956B8
        // The stance switch (0x006A7F30): the eyes and head are off in the combat trees; a loaded shot is the alternate set,
        // which has the body on (`LookAt::Apply` 0x006CA990).
        look.parts.switches.set_parts_for_combat(combat);
        let shots = object.and_then(|o| world.0.get(o)).map(|o| &o.creature.loaded);
        look.parts.switches.loaded = shots.is_some_and(|s| s.look_loaded);
        // The alternate set the projectile load wrote (0x006B72DD).
        if let Some(shots) = shots {
            look.parts.switches.alternate = shots.look_parts;
        }
        // `Actor::Reset` (0x007D8920) at the cut's teardown, before the creature is let go (its `ResumeLookAt` below): the look-at to
        // neutral, off (`ResetToNeutralNoRestart` 0x006CAB40), and its clips begun again at where the parts are (`StartPartClips` 0x006C9EF0).
        if let Ok(reset) = resets.get(entity) {
            commands.entity(entity).remove::<ActorReset>();
            // GetLookAt CALL 0x007D8ACD, FindConversationParticipant CALL 0x007D8AD6, the tests at 0x007D8ADD and 0x007D8AE1.
            let neutral =
                paragon_core::conversation::cutscene::actor_realign::resets_look_at_at_cut_end(true, reset.participant); // CALL 0x007D8AD6
            if neutral {
                let look = &mut *look;
                look.aim.reset_to_neutral_no_restart(&mut look.parts); // ResetToNeutralNoRestart CALL 0x006CAB40 at 0x007D8AE5
                look.on = false;
                look.parts.start_part_clips(); // StartPartClips CALL 0x006C9EF0 at 0x007D8AEC
            }
        }
        // ResumeLookAt (0x006A0040): the animation's DisableLookAt puts the look-at to neutral and off
        // (ResetToNeutralNoRestart 0x006CAB40); otherwise it goes on (CCreatureAnimController::Resume 0x006CAB00, which
        // does nothing in mode 1 or 2). Run where the engine runs it: a command's end (EndShared 0x00746900), the end of a
        // conversation for each participant (Conversation::~Conversation 0x007F0F50, CALL at 0x007F1091;
        // `World::look_resumes`) and a cut's letting go (Conversation::ReleaseLookAt 0x007F2800).
        let mut resume = false;
        if let Some(o) = object {
            resume |= world.0.commands_ended.contains(&o);
            // A play call's slot 0x114 (`CCObject::Play` 0x0069B3D0, `CCCreature::ClearByte_0x250` 0x006A53D0).
            resume |= world.0.look_resumes.contains(&o);
        }
        let dead = object.is_some_and(|o| world.0.creature_dead(o));
        let facing_now = at.rotation.to_euler(EulerRot::ZXY).0;
        // Its eyes (`GetObjectEyePlacement` 0x006CABF0): its model's hook 5, 6 or 1 as the model was last posed, with the model's
        // rotation and the offset the hook gives, else its own place and facing.
        let pose = object
            .and_then(|o| world.0.get(o))
            .map(|o| ModelPose::of(&o.creature))
            .filter(|pose| !pose.hooks.is_empty());
        let placement = object_eye_placement(
            pose.as_ref(),
            at.translation.core(),
            Vec3::new(-facing_now.sin(), facing_now.cos(), 0.0).core(),
            Some(&look.parts),
            None,
        );
        let eye = placement.position.glam();
        // Slot 1: set at each line with no cut, cleared for every participant at the conversation's end
        // (0x007F108A, through `World::talk_look_ats` below); a speaker who is its own partner is given none (`SetTargetSlot`
        // 0x006CA950).
        let was_talking = look.shown;
        match (pair, object) {
            (Some((speaker, other)), Some(me)) if me == speaker => {
                look.talk = set_target_slot(me, other);
                look.shown = look.talk.is_some();
            }
            (Some((speaker, other)), Some(me)) if me == other => {
                look.talk = set_target_slot(me, speaker);
                look.shown = look.talk.is_some();
            }
            _ => {}
        }
        resume |= was_talking && !look.shown;
        // A line with no cut clears the eye offset of its speaker and listener and keeps it so (ShowLine 0x0068E694 to
        // 0x0068E6E4).
        if look.shown {
            look.aim.hold_clear_offset();
        }
        if was_talking && !look.shown {
            look.aim.release_offset();
        }
        // A conversation deleted and the ambient manager's writes of slot 1, after the line's own above.
        if let Some(me) = object {
            look.take_writes(&world.0, me);
        }
        // SetLookAtEnabled (0x0069EA50): off returns it to neutral (ResetToNeutral 0x006CAB90), whatever mode it was in, and
        // the creature then does not update its look-at (UpdateLookAt 0x0069EAF0); on sets the byte and nothing else.
        look.aim.mode = match (look.on, look.aim.mode) {
            (false, _) => Mode::Off,
            (true, Mode::Returning) => Mode::Returning,
            (true, _) => Mode::Automatic,
        };
        // An idle twitch queued a twitch for it, or its animation was paused: the look-at is disabled (`LookAt::Disable`
        // 0x006C9E60 at 0x006AB8D7, at 0x0069F5AC). Its animation resumed, or it was revived: enabled (`LookAt::Enable`
        // 0x006CAB00 at 0x0069F5B6, at 0x006B369D).
        // Each in the order it was called, so a pause and a resume of one frame end as the later one.
        if let Some(object) = object {
            for &(_, on) in world.0.look_at_switches.iter().filter(|(who, _)| *who == object) {
                let look = &mut *look;
                if on {
                    look.aim.enable(&mut look.parts);
                } else {
                    look.aim.disable();
                }
            }
            for &(_, enabled) in world.0.look_at_asked.iter().filter(|(who, _)| *who == object) {
                let look = &mut *look;
                look.aim.set_look_at_enabled(enabled, &mut look.parts);
            }
        }
        look.on = look.aim.mode != Mode::Off;
        // Bound by a cut: back to neutral at once and off (0x007F2460, once in a conversation); let go (the cut
        // over, and its conversation): on again from neutral at a multiplier of 1 (0x007F2800).
        if acting && !look.bound {
            look.bound = true;
            look.track = None;
            let look = &mut *look;
            look.aim.reset_to_neutral(&mut look.parts); // ResetToNeutral CALL 0x006CAB90 at 0x007F25CB
            look.on = look.aim.mode != Mode::Off;
        } else if look.bound && !acting && !talking {
            look.bound = false;
            look.track = None;
            look.glance.multiplier = 1.0;
            let look = &mut *look;
            look.aim.reset_to_neutral(&mut look.parts); // ResetToNeutral CALL 0x006CAB90 at 0x007F2AB2
            look.parts.set_turn_speed_multiplier(1.0);
            // ResetToNeutral leaves an automatic look-at on and any other off (0x006CABC6); ResumeLookAt (CALL 0x006A0040 at
            // 0x007F2AE9) follows, and enables it where the creature has an animation.
            look.on = look.aim.mode != Mode::Off;
            resume = true;
        }
        // No animation object: `ResumeLookAt` returns with the look-at as it is (the jump at 0x006A0050).
        resume &= animated;
        if resume && let (Some(install), Some(row)) = (install.as_deref(), row) {
            if crate::scripting::performer::stops::disables_look_at(&install.0, row) {
                let look = &mut *look;
                look.aim.reset_to_neutral_no_restart(&mut look.parts); // ResetToNeutralNoRestart 0x006CAB40
                look.on = false;
            } else {
                look.on = true;
            }
        } else if resume {
            look.on = true;
        }
        // The frame it turns from, bound or not, is the model's orientation now (0x007D0850 each step of a cut's head
        // tracking: +0x100 the actor's orientation), and the offset the model's eye hook gives (+0x110, `GetModelEyePlacement`
        // 0x006CA450's outUp); a line's start clears it (above). The placement is made in automatic mode alone
        // (`LookAt::Update` 0x006CAD80, 0x006CADFD).
        let level = object.map(|_| lods.map_or(-1, |l| l.level()));
        let far = !model_level_at_most_2_or_null(level);
        let mut forward = Vec3::Y.core();
        // A head-tracking actor a cut has bound is placed as `RealignOrientation` places it (0x007D0850, which `UpdateBetweenCategories`
        // calls at 0x007D871F for an actor `HasHeadtrackingAction` says has one, 0x007D86B9, and `ActionHeadtracking::Update` at
        // 0x007D0DB4): at a step that made the call only, with `GetModelPlacement` (CALL at 0x007D091A), the model's offset passed
        // as its flags and the `Dot4` limit (CALL at 0x007D093D) say, to `SetEyePlacement` (CALL at 0x007D09A7). Any other is
        // placed from the model each update (`LookAt::Update` 0x006CAD80, CALL from `UpdateLookAt` at 0x0069EB16: its
        // `GetObjectEyePlacement` at 0x006CAE8E and the `Multiply` at 0x006CAECC).
        let reset = cutscenes
            .as_mut()
            .and_then(|c| c.bypass_change_detection().playing.as_mut())
            .filter(|_| look.bound && acting)
            .is_some_and(|p| p.take_reset_to_neutral(entity)); // the crossing's reset, 0x007D8692 and 0x007D86A0
        if reset {
            let look = &mut *look;
            look.aim.reset_to_neutral(&mut look.parts); // ResetToNeutral CALL 0x006CAB90 at 0x007D8692
            look.on = look.aim.mode != Mode::Off; // a returning look-at ends off (0x006CABCC)
            look.aim.clear_eye_offset_rotation(); // ClearEyeOffsetRotation CALL 0x006CA130 at 0x007D86A0
        }
        let realign = cutscenes
            .as_mut()
            .and_then(|c| c.bypass_change_detection().playing.as_mut())
            .filter(|_| look.bound && acting)
            .and_then(|p| p.take_realign(entity)); // HasHeadtrackingAction CALL 0x007D86B9, RealignOrientation CALL 0x007D871F
        let rotation = placement.rotation.unwrap_or(CoreQuat::IDENTITY);
        let up = placement.up.unwrap_or(CoreQuat::IDENTITY);
        match realign {
            Some((realign, true)) => {
                // The actor's placement (`GetModelPlacement` 0x007D07A0): the model's eyes, else its own place and whole turn.
                let actor = get_model_placement(
                    pose.as_ref(),
                    Some(&look.parts),
                    at.translation.core(),
                    at.rotation.core(),
                );
                let (eye, rotation) = (actor.position, actor.rotation.unwrap_or(CoreQuat::IDENTITY));
                let up = actor.up.unwrap_or(CoreQuat::IDENTITY);
                look.aim.realign_placement(eye, rotation, up, realign) // GetModelPlacement 0x007D091A, Dot4 0x007D093D, SetEyePlacement 0x007D09A7
            }
            Some((_, false)) => {}
            // UpdateLookAt (CALL from RefreshIsInParty at 0x006BD575) runs LookAt::Update only with the byte set.
            None if look.aim.is_updating() /* CALL 0x006BD575 */ && look.aim.mode == Mode::Automatic && !dead && !far =>
            {
                forward = look.aim.place(eye.core(), rotation, up); // 0x006CAE8E 0x006CAECC 0x0069EB16
            }
            None => {}
        }
        let mut hold = false;
        // A cut's head tracking begins with a Resume (0x007D0D00), whatever the last row disabled.
        if look.bound && acting && tracks.get(&entity).is_some_and(|(t, _)| look.track != Some(t.start)) {
            look.on = true;
        }
        // `LookAt::Update` (0x006CAD80): a dead owner returns at once (0x006CADD3: no target, no apply, the parts where they were);
        // an owner whose model is above level of detail 2 (`Lod::IsModelLevelAtMost2OrNull` 0x007C4970) in automatic mode with a
        // target has the target cleared and is applied for 9999 s, to neutral (0x006CADE8), else nothing is done.
        let mut dt = dt;
        let updating = look.aim.is_updating(); // CALL 0x006BD575
        let aimed = look.aim.mode == Mode::Automatic && look.aim.is_aimed();
        let returning = look.aim.mode == Mode::Returning;
        let step = update_look_at(updating, dead, far, aimed, returning); // CALL 0x006BD575 (RefreshIsInParty)
        // A near owner's update ends, whatever its mode, in the multiplier's draw and `SetTargetPosition` (0x006CB1AB to
        // 0x006CB2FC, core's `Glance::acquire`); a bound creature's look-at is not updated (+0x16C clear, 0x006CADB4).
        let mut tail = false;
        // A bound creature's look-at is applied by the cut's look steps (0x007D0E9A), not for the frame's time.
        let mut stepped = false;
        let mut keep_target = false;
        let target: Option<paragon_core::math::Vec3> = if step == LookStep::Hold {
            hold = true;
            None
        } else if step == LookStep::Snap {
            dt = FAR_SNAP_SECONDS;
            None
        } else if step == LookStep::Neutral {
            tail = !look.bound;
            None
        } else if !look.on {
            // Off (mode 0): LookAt::Apply does nothing, the parts at neutral.
            tail = !look.bound;
            hold = true;
            None
        } else if look.bound {
            // A cut's head tracking (0x007D0D00): from its start the look-at is on again (Resume) at the action's
            // speed as its multiplier, toward the target actor's eyes with no test of distance or side; with no
            // target, toward neutral. It turns by the steps the cut's update took (`LookAt::Apply` CALL 0x007D0E9A, each
            // a frame of the cut's), not by the frame's time: with none taken it holds where it is, the creature's own
            // update being off.
            stepped = true;
            hold = cut_steps.is_empty();
            match acting.then(|| tracks.get(&entity)).flatten() {
                Some(&(track, eyes)) => {
                    if look.track != Some(track.start) {
                        look.track = Some(track.start);
                        look.glance.multiplier = track.speed;
                        look.parts.set_turn_speed_multiplier(track.speed);
                        // Its first update with no target: the neutral itself, no offset (`SetNeutralOffset(0, 0)`, CALL
                        // 0x007D0D6D).
                        if eyes.is_none() {
                            look.aim.set_neutral_offset(0.0, 0.0);
                        }
                    }
                    eyes.core()
                }
                // A tracking whose last update fell within the frame (at its stop) took its steps toward the target it
                // set then, which the aim still holds.
                None => {
                    keep_target = true;
                    None
                }
            }
        } else {
            // The glance decision (core: every 1.5 to 4 s, 70 % to look at the player when not looking, half to go on
            // looking when looking; the controlled creature has none), then the slots in order: slot 1 with no limit, slot
            // 3 within 5 m.
            // The controlled creature is the one whose id is the glances' (`CMP EBX, EAX` at 0x006CAF1F), the hero too where
            // none is controlled: it never glances at itself.
            let globals = look.globals;
            look.glance.decide(
                dt,
                object == Some(player),
                player,
                &globals,
                &mut world.bypass_change_detection().0.random,
            );
            // The four slots' objects' eyes: the attack target (or a loaded shot's), a conversation's, the glance's.
            // A candidate gone, or a stealthed creature, fails (0x006CAD80's loop).
            // FillAttackTargetSlot (0x006CACD0) fills the aim info every candidate's eyes are asked with (0x006CAD18).
            let filled = object.map(|me| attack_slot(&world.0, me)).unwrap_or_default();
            let place = |id: Option<u32>| {
                let id = id.filter(|&t| t != paragon_core::scripting::value::OBJECT_INVALID)?;
                let stealthed = world.0.get(id)?.state.get("stealth").is_some_and(|&v| v != 0);
                (!stealthed).then(|| eyes_of(&world.0, id, Some(&filled.aim))).flatten()
            };
            let target = pick(
                eye.core(),
                forward,
                [
                    place(filled.slot),
                    place(look.talk),
                    place(look.slot2),
                    place(look.glance.target),
                ],
                globals.slot_limits(),
            );
            tail = true;
            target
        };
        let look = &mut *look;
        if tail {
            // The multiplier on the turn speeds, drawn as a target is acquired or lost (globals rows 3 to 6), then the target.
            let globals = look.globals;
            look.glance.acquire(
                &mut look.aim,
                &mut look.parts,
                target,
                &globals,
                &mut world.bypass_change_detection().0.random,
            );
        }
        if !hold {
            // The target goes to the aim, which makes the rotation (RecomputeTargetRotation 0x006CA250); the parts in the
            // engine's order, the body, the head and the eyes, each handed what the one before left (core's `Parts::apply`).
            if look.aim.mode != Mode::Returning {
                look.aim.mode = Mode::Automatic;
            }
            if !tail && !keep_target {
                look.aim.set_target_position(target);
            }
            let frame = [dt];
            let steps: &[f32] = if stepped { &cut_steps } else { &frame };
            look.aim.apply_steps(&mut look.parts, steps);
            // Returning ends in off once what the parts left of the aim is neutral (`Apply`'s tail 0x006CAA59): it stays off
            // until resumed.
            if look.aim.mode == Mode::Off {
                look.on = false;
            }
        }
        look.write(&mut bones);
    }
    // What was asked this frame is seen (drained without waking what watches the world).
    let asked = world.bypass_change_detection();
    asked.0.commands_ended.clear();
    asked.0.walk_drops.clear();
    asked.0.look_at_asked.clear();
    asked.0.look_at_switches.clear();
    asked.0.look_resumes.clear();
    asked.0.talk_look_ats.clear();
    asked.0.eye_offset_releases.clear();
}

#[cfg(test)]
mod figure_tests {
    use super::*;
    use crate::creature::figure::fixture::{change_shape, dangling, draw};

    /// The look-at turns the bones of the figure it is a component of, through shape changes: the new figure's turns its own,
    /// and no list on the creature is left holding the old.
    #[test]
    fn a_look_at_runs_through_shape_changes() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<ScriptWorld>()
            .add_systems(Update, look_at);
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

    /// `~Conversation` (0x007F0F50) writes to each participant's look-at itself (0x007F1071, 0x007F1083, 0x007F108A), so a
    /// creature that is not updated is written to as well: its line's hold of the eye offset ends and its slot 1 is cleared;
    /// the writes of slot 1 land in the order of their calls, and another creature's are not taken.
    #[test]
    fn conversation_dtor_0x007f0f50_writes_reach_the_look_at_of_the_creature_named() {
        let (me, speaker, other) = (5, 7, 9);
        let mut world = paragon_core::world::World::default();
        world.eye_offset_releases.push(me);
        world.talk_look_ats.push((me, None));
        let mut look = LookAt::for_test(&[]);
        look.shown = true;
        look.talk = Some(speaker);
        let mut bystander = LookAt::for_test(&[]);
        bystander.shown = true;
        bystander.talk = Some(speaker);
        look.take_writes(&world, me);
        bystander.take_writes(&world, other);
        assert!(!look.shown);
        assert_eq!(look.talk, None);
        assert!(bystander.shown);
        assert_eq!(bystander.talk, Some(speaker));
        // A bark's line after the end sets the slot again; a creature is never its own target (`SetTargetSlot` 0x006CA950).
        world.talk_look_ats.push((me, Some(speaker)));
        look.take_writes(&world, me);
        assert_eq!(look.talk, Some(speaker));
        world.talk_look_ats.push((me, Some(me)));
        look.take_writes(&world, me);
        assert_eq!(look.talk, None);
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
    /// (`Quaternion::Multiply` 0x004CB640, `RotateVector` 0x004CB6D0, `Slerp` 0x004CBC10), and turns as glam's does within
    /// a tolerance: the product, a vector turned and slerp. The exe's slerp differs by design in the last digits (its own
    /// fast sine and arctangent, and a straight-line case it does not normalise), so it is held to the same rotation, not
    /// the same bits. Its yaw and pitch (`Quaternion::Yaw` 0x004EE310, `Pitch` 0x004EE370, degrees) are glam's ZXY angles.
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
