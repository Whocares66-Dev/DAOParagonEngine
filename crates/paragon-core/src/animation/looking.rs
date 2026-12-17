//! A creature's look-at: where its body, head and eyes turn when no clip turns them (`LookAt`, 0x170 bytes, made at
//! `CCCreature+0x768`). One object holds what the exe's holds: its state (off, following, returning: the aim's
//! [`Mode`]), its four target slots by rank (the attack target, refilled from the combat target at each update; the
//! conversation's; the cursor's; the glance's), the aim at the target or the neutral offset, the turn shared among the
//! body, the head and the eyes ([`Parts`], each part handing on what it does not take), and the glances.
//!
//! Its frame, as `CCCreature::UpdateLookAt` (0x0069EAF0) runs it in the creature's own pass (`CCCreature::AIUpdate`
//! 0x006BD4D0, after the movement and the root motion and before the commands step, `AIMaster::UpdateObjects`
//! 0x0064B010):
//! 1. [`LookAt::hear`]: what was written to it since the last update, in the order the exe's callers write it: a cut's
//!    reset of its actor at the cut's end, a conversation's line and end, the bark lines' slot, the pauses, twitches
//!    and revivals that disable or enable it, a script's enable, a command's end or a play that resumes it, and a cut's
//!    binding and letting go. The world's callers make their calls on the creature's record of them
//!    ([`World::look_at`], [`LookAtWrites`]), which its look-at hears.
//! 2. [`LookAt::place_eyes`] (or, for an actor a cut has bound, [`LookAt::realign`]): its eyes and their frame from the
//!    model as last posed.
//! 3. [`LookAt::look`]: the target chosen from the slots (the first that exists, is not stealthed, is in range and in
//!    front of the eyes), the multiplier on the turn speeds drawn as a target is gained or lost, and the parts turned.
//!
//! The host draws the parts' pose (three weights and a clip time a part) on the bones after the animation is sampled.

use crate::animation::look_at::{
    Aim, AttackSlot, Controller, EyePlacement, FAR_SNAP_SECONDS, Glance, Globals, LookStep, Mode, PartConfig, Parts,
    Slot2, Which, attack_slot, eyes_of, pick, set_target_slot, update_look_at,
};
use crate::conversation::cutscene::actor_realign::Realign;
use crate::game::end_shared::LoadedShots;
use crate::math::{Quat, Vec3};
use crate::random::Randoms;
use crate::world::World;

/// How a cut holds the creature's look-at (0x007F2460 binds it, 0x007F2800 lets it go).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Cut {
    /// No cut binds it: the creature's own update runs it.
    #[default]
    Free,
    /// A cut binds it: its own update is off (+0x16C), and only the cut's head tracking turns it, from the start
    /// (seconds of the cut) of the tracking it follows.
    Bound { track: Option<f32> },
}

/// A cut's head tracking as it reaches a bound creature this frame (`ActionHeadtracking::Update` 0x007D0D00): when it
/// began, its speed (the turn speeds' multiplier), and the eyes of the actor it names, none where it names none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Track {
    pub start: f32,
    pub speed: f32,
    pub eyes: Option<Vec3>,
}

/// What the creature's own state says to its look-at this frame, besides what the world queued for it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Heard {
    /// The creature's object, none for a figure no script object owns.
    pub object: Option<u32>,
    /// The line shown with no cut: its speaker and the speaker's partner, each the other's slot 1 (`ShowLine`
    /// 0x0068E250).
    pub line: Option<(u32, u32)>,
    /// A conversation plays.
    pub talking: bool,
    /// A cut acts the creature.
    pub acting: bool,
    /// The cut's teardown reset its actor (`Actor::Reset` 0x007D8920), with whether the cut's conversation lists the
    /// creature.
    pub actor_reset: Option<bool>,
    /// The creature's stance: the combat trees (`SetCombatTrees` 0x006A7F30 switches the eyes and head off in them).
    pub combat_trees: bool,
    /// The creature's current animation row, none for one with no animation object (`GetAnimation`, null at
    /// 0x006A0050).
    pub playing: Option<i32>,
    /// That row has DisableLookAt (`GdaTables::GetAnimDisableLookAt` 0x005CA660), as the host's table says.
    pub disables_look_at: bool,
}

/// What the world's callers wrote to one creature's look-at since its last update, each kind in the order of its calls.
/// The exe makes each call on the creature's `LookAt` itself (`CCCreature+0x768`); the look-at here is the creature's
/// figure's, which hears the record at its next update ([`LookAt::hear`], or [`LookAt::take_writes`] where the creature
/// is not updated). One record a creature, a component of its entity found by its id ([`World::look_at`]); every record
/// is let go once heard ([`writes_heard`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct LookAtWrites {
    /// Disabled (false) and enabled (true), in the order of the calls.
    switches: Vec<bool>,
    /// A script's `SetLookAtEnabled`, in the order of the calls.
    asked: Vec<bool>,
    /// The resumes asked.
    resumes: u32,
    /// Slot 1's writes, in the order of the calls: the object to look at, none for the -1 that clears it.
    conversation: Vec<Option<u32>>,
    /// The eye offset cleared and no longer kept.
    eye_offset_released: bool,
}

impl LookAtWrites {
    /// Part of `LookAt::Disable` (0x006C9E60): the call recorded for the look-at's next update, which makes it
    /// ([`crate::animation::look_at::Aim::disable`]): an idle twitch queued for the creature (called at 0x006AB8D7 by
    /// `UpdateIdleTwitch`), or its animation paused (`CCCreature::SetAnimationPaused` 0x0069F590, at 0x0069F5AC).
    pub fn disable(&mut self) {
        self.switches.push(false);
    }

    /// Part of `LookAt::Enable` (0x006CAB00): the call recorded for the look-at's next update, which makes it
    /// ([`crate::animation::look_at::Aim::enable`]): its animation resumed (0x0069F5B6), or the creature revived
    /// (`CCCreature::SEffectsHolder_OnRevive` 0x006B3690, at 0x006B369D).
    pub fn enable(&mut self) {
        self.switches.push(true);
    }

    /// Part of `CCCreature::SetLookAtEnabled` (0x0069EA50): the call recorded for the look-at's next update, which
    /// makes it ([`crate::animation::look_at::Aim::set_look_at_enabled`]); a script's (805: case 0x325 of
    /// `ScriptCommand::SetObjectProperty` 0x0066BE50): the byte +0x76C that `UpdateLookAt` 0x0069EAF0 tests, after a
    /// `ResetToNeutral` when it turns an enabled one off.
    pub fn set_look_at_enabled(&mut self, enabled: bool) {
        self.asked.push(enabled);
    }

    /// Part of `CCCreature::ResumeLookAt` (0x006A0040): the call recorded for the look-at's next update, which makes it
    /// ([`LookAt::hear`]); from a play (`CCObject::Play`'s slot 0x114,
    /// `CCCreature::ClearByte_0x250` 0x006A53D0) or a conversation's end (0x007F1091). It reads the creature's playing
    /// row, which is its body's: heard at the look-at's update with that row ([`Heard::playing`]).
    pub fn resume(&mut self) {
        self.resumes += 1;
    }

    /// `CCCreature::SetLookAtTarget(id, 1)` (0x0069EAA0), the conversation's slot: `target` the object to look at, none
    /// for the -1 that clears it.
    pub fn set_conversation_target(&mut self, target: Option<u32>) {
        self.conversation.push(target);
    }

    /// A conversation's end (`~Conversation` 0x007F0F50): the eye offset cleared (`ClearEyeOffsetRotation` 0x006CA130
    /// at 0x007F1071) and no longer kept (+0x16D zeroed at 0x007F1083).
    pub fn release_eye_offset(&mut self) {
        self.eye_offset_released = true;
    }

    /// The disables (false) and enables (true) asked, in order.
    pub fn switches(&self) -> &[bool] {
        &self.switches
    }

    /// The scripts' `SetLookAtEnabled` asked, in order.
    pub fn asked(&self) -> &[bool] {
        &self.asked
    }

    /// How many resumes were asked.
    pub fn resumes(&self) -> u32 {
        self.resumes
    }

    /// Slot 1's writes, in order.
    pub fn conversation_targets(&self) -> &[Option<u32>] {
        &self.conversation
    }
}

impl World {
    /// The record of what is written to the look-at of the creature `o` since its last update, made empty where none is
    /// ([`LookAtWrites`]); none for an id naming no object.
    pub fn look_at(&mut self, o: u32) -> Option<&mut LookAtWrites> {
        self.made_part(o, LookAtWrites::default)
    }

    /// What is written to the look-at of `o` since its last update, none where nothing is.
    pub fn look_at_written(&self, o: u32) -> Option<&LookAtWrites> {
        self.part(o)
    }

    /// Every record of writes to a look-at let go ([`writes_heard`]).
    pub fn clear_look_at_writes(&mut self) {
        self.remove_from_all::<LookAtWrites>();
    }
}

/// What the frame's choice of a target needs of the host.
#[derive(Clone, Copy, Debug)]
pub struct Look<'a> {
    pub object: Option<u32>,
    /// The creature's own step, seconds.
    pub dt: f32,
    /// Its eyes and the forward the candidates are tested against ([`LookAt::place_eyes`]).
    pub eye: Vec3,
    pub forward: Vec3,
    pub dead: bool,
    /// Its model is drawn above level of detail 2 (`Lod::IsModelLevelAtMost2OrNull` 0x007C4970 false).
    pub far: bool,
    /// The creature the glances go to: the controlled one, the hero where none is.
    pub player: u32,
    /// A bound creature's cut head tracking this frame, and the steps the cut's update took for it since the last
    /// frame.
    pub track: Option<Track>,
    pub cut_steps: &'a [f32],
}

/// A creature's look-at (`LookAt`).
#[derive(Clone, Debug)]
pub struct LookAt {
    /// Where it is aimed, and its state (`+0xDC`): the target place, the eye placement and offset, `SetLookAtEnabled`'s
    /// byte.
    aim: Aim,
    /// The body, the head and the eyes, each its turn and its clips' pose.
    parts: Parts,
    /// The globals table's numbers the glances and the slots' ranges read.
    globals: Globals,
    /// Slot 1: the object a conversation has it look at.
    conversation: Option<u32>,
    /// The line shown filled slot 1 and holds the eye offset clear (`ShowLine` 0x0068E250), until the conversation's
    /// end.
    line_held: bool,
    /// Slot 2: the cursor's object or the selected target, which only the controlled creature is given.
    cursor: Option<u32>,
    /// Slot 3 and the countdown to the next glance.
    glance: Glance,
    cut: Cut,
}

impl LookAt {
    /// A look-at with the `look_at` table's three part settings and the clips' lengths the creature has (none for a
    /// part without its centre clip, which stays at neutral and hands the turn on), made enabled: in automatic mode,
    /// the parts' turns forgotten (`LookAt::Enable` 0x006CAB00).
    pub fn new(config: [PartConfig; 3], clip_lengths: [Option<f32>; 3], globals: Globals) -> Self {
        let mut look = Self {
            aim: Aim::default(),
            parts: Parts::new(config, clip_lengths),
            globals,
            conversation: None,
            line_held: false,
            cursor: None,
            glance: Glance::default(),
            cut: Cut::Free,
        };
        look.aim.enable(&mut look.parts);
        look
    }

    /// The parts, for the host's drawing of their clips.
    pub fn parts(&self) -> &Parts {
        &self.parts
    }

    /// The part controllers, eyes, head, body.
    pub fn part(&self, which: Which) -> &Controller {
        match which {
            Which::Eyes => &self.parts.eyes,
            Which::Head => &self.parts.head,
            Which::Body => &self.parts.body,
        }
    }

    /// The globals table's numbers the glances and the slots' ranges read.
    pub fn globals(&self) -> &Globals {
        &self.globals
    }

    /// Its state (`+0xDC`).
    pub fn mode(&self) -> Mode {
        self.aim.mode
    }

    /// The slots' objects as they stand: the conversation's, the cursor's, the glance's.
    pub fn slots(&self) -> [Option<u32>; 3] {
        [self.conversation, self.cursor, self.glance.target]
    }

    /// `CCCreature::SetLookAtOffset` (0x0069EAC0): the yaw and the pitch, in degrees, handed in that order to its
    /// look-at's `SetNeutralOffset` (0x006C9FE0, [`Aim::set_neutral_offset`]).
    pub fn set_look_at_offset(&mut self, yaw_degrees: f32, pitch_degrees: f32) {
        self.aim.set_neutral_offset(yaw_degrees, pitch_degrees);
    }

    /// `SetLookAtTarget(id, 2)`: the cursor's write of slot 2 for the creature `own` (itself is stored as none,
    /// `SetTargetSlot` 0x006CA950).
    pub fn set_cursor_target(&mut self, own: u32, write: Slot2) {
        self.cursor = match write {
            Slot2::Set(id) => set_target_slot(own, id),
            Slot2::Clear => None,
        };
    }

    /// The look-at put back to neutral by a creature's death hook (`SEffectsHolder_OnDeath` 0x006B3620): no
    /// conversation partner, no glance, no cut's tracking, the parts at neutral and the look-at off
    /// (`ResetToNeutralNoRestart` 0x006CAB40) until a revival enables it.
    pub fn neutral(&mut self) {
        self.conversation = None;
        self.line_held = false;
        self.glance.target = None;
        if let Cut::Bound { track } = &mut self.cut {
            *track = None;
        }
        self.aim.reset_to_neutral_no_restart(&mut self.parts);
    }

    /// `LookAt::StartPartClips` (0x006C9EF0): the parts' clips begun again where they are ([`Parts::start_clips`]),
    /// after a change of the creature's trees (`CCCreature::ApplyAnimationTree`
    /// 0x006B5B30, CALL at 0x006B5CD8).
    pub fn start_part_clips(&mut self) {
        self.parts.start_clips();
    }

    /// `CCCreature::ResumeLookAt` (0x006A0040): with no animation object nothing; a row with DisableLookAt puts it to
    /// neutral and off (`ResetToNeutralNoRestart` 0x006CAB40); otherwise an off look-at is enabled (`LookAt::Enable`
    /// 0x006CAB00), one following or returning (state 1 or 2) left as it is.
    fn resume(&mut self, heard: &Heard) {
        if heard.playing.is_none() {
            return;
        }
        if heard.disables_look_at {
            self.aim.reset_to_neutral_no_restart(&mut self.parts);
        } else if self.aim.mode == Mode::Off {
            self.aim.enable(&mut self.parts);
        }
    }

    /// The writes to the look-at of `me` that the world queued, made on the look-at itself in the exe and so whether or
    /// not the creature is updated. A conversation deleted (`~Conversation` 0x007F0F50): the eye offset cleared and let
    /// go (0x007F1071, 0x007F1083), so no longer held as a line shown holds it. Then the writes of slot 1 in the order
    /// of their calls: a bark's line sets it on its speaker and listener (`PlayLine` 0x006FE7F6, 0x006FE808), its
    /// entry's end clears it (`EndEntry` 0x006FF10D, 0x006FF12E), and a conversation deleted clears each participant's
    /// (0x007F108A).
    pub fn take_writes(&mut self, world: &World, me: u32) {
        if let Some(writes) = world.look_at_written(me) {
            self.apply_writes(me, writes);
        }
    }

    /// Apply queued look-at writes for `me` directly from its [`LookAtWrites`] component.
    pub fn apply_writes(&mut self, me: u32, writes: &LookAtWrites) {
        if writes.eye_offset_released {
            self.aim.release_offset();
            self.line_held = false;
        }
        for &target in &writes.conversation {
            self.conversation = target.and_then(|t| set_target_slot(me, t));
        }
    }

    /// Step 1 of the frame: what was written to the look-at since the last update, in the order the exe's callers make
    /// their writes (the module's head).
    pub fn hear(&mut self, world: &World, heard: &Heard) {
        hear_look_at(
            self,
            heard,
            heard.object.and_then(|o| world.loaded_shots(o)),
            heard.object.and_then(|o| world.look_at_written(o)),
        );
    }

    /// Whether a cut binds the creature and acts it this frame: its look-at is placed and turned by the cut alone.
    pub fn is_bound(&self) -> bool {
        matches!(self.cut, Cut::Bound { .. })
    }

    /// The reset a cut's actor makes as it crosses into a new category (0x007D8692, 0x007D86A0): `ResetToNeutral`
    /// (0x006CAB90), then `ClearEyeOffsetRotation` (0x006CA130).
    pub fn reset_for_cut(&mut self) {
        self.aim.reset_to_neutral(&mut self.parts);
        self.aim.clear_eye_offset_rotation();
    }

    /// Step 2 of the frame, for a creature its own update places (`LookAt::Update` 0x006CAD80: `GetObjectEyePlacement`
    /// at 0x006CAE8E and the `Multiply` at 0x006CAECC, in automatic mode only, for a living, near owner whose update
    /// runs): its eyes and their frame from the model. Answers the forward the candidates are tested against, +y where
    /// none is placed.
    pub fn place_eyes(&mut self, placement: &EyePlacement, dead: bool, far: bool) -> Vec3 {
        if self.aim.is_updating() && self.aim.mode == Mode::Automatic && !dead && !far {
            self.aim.place(
                placement.position,
                placement.rotation.unwrap_or(Quat::IDENTITY),
                placement.up.unwrap_or(Quat::IDENTITY),
            )
        } else {
            Vec3::new(0.0, 1.0, 0.0)
        }
    }

    /// Step 2 for an actor a cut has bound, at a step that made the call (`Actor::RealignOrientation` 0x007D0850): the
    /// actor's placement (`GetModelPlacement` 0x007D07A0), its eye offset passed as the actor's flags say.
    pub fn realign(&mut self, placement: &EyePlacement, realign: &mut Realign) {
        self.aim.realign_placement(
            placement.position,
            placement.rotation.unwrap_or(Quat::IDENTITY),
            placement.up.unwrap_or(Quat::IDENTITY),
            realign,
        );
    }

    /// Step 3 of the frame (`LookAt::Update` 0x006CAD80, its `Apply` at 0x006CB30A): the target chosen and the parts
    /// turned.
    pub fn look(&mut self, world: &mut World, frame: &Look) {
        world
            .ecs_mut()
            .resource_scope(|ecs, mut random: bevy_ecs::change_detection::Mut<Randoms>| {
                update_look_at_frame(self, frame, &mut random, |slots| {
                    target_eyes(World::from_ecs(ecs), frame.object, slots)
                });
            });
    }

    fn choose(
        &mut self,
        frame: &Look,
        random: &mut Randoms,
        resolve_eyes: impl FnOnce([Option<u32>; 3]) -> [Option<Vec3>; 4],
    ) -> Option<Vec3> {
        let globals = self.globals;
        self.glance.decide(
            frame.dt,
            frame.object == Some(frame.player),
            frame.player,
            &globals,
            random,
        );
        let eyes = resolve_eyes([self.conversation, self.cursor, self.glance.target]);
        pick(frame.eye, frame.forward, eyes, globals.slot_limits())
    }

    /// Part of `CCCreature::UpdateLookAt` (0x0069EAF0): the update ([`update_look_at`]) for a look-at its owner
    /// updates, the party picker's stage clone
    /// (`PartyPickerEntry::Update` 0x00765880): `LookAt::Update` (0x006CAD80) in automatic mode for a live owner drawn
    /// at its level 0, its eyes `placement`, the four candidates' places `slots`, `dt` the owner's clock's step.
    pub fn update_as_stage_clone(
        &mut self,
        placement: &EyePlacement,
        slots: [Option<Vec3>; 4],
        dt: f32,
        random: &mut crate::random::Randoms,
    ) {
        if !self.aim.is_updating() || self.aim.mode != Mode::Automatic {
            return;
        }
        let forward = self.place_eyes(placement, false, false);
        let globals = self.globals;
        let target = pick(placement.position, forward, slots, globals.slot_limits());
        self.glance
            .acquire(&mut self.aim, &mut self.parts, target, &globals, random);
        let rotation = self.aim.recompute_target_rotation();
        let rest = self.parts.apply(rotation, dt);
        self.aim.finish_apply(rest);
    }
}

/// Apply the writes and loaded projectile state to a look-at for this frame.
pub fn hear_look_at(look: &mut LookAt, heard: &Heard, shots: Option<&LoadedShots>, written: Option<&LookAtWrites>) {
    // The stance: the eyes and head off in the combat trees (`SetCombatTrees` 0x006A7F30); a loaded shot's
    // alternate set, which has the body on (`LookAt::Apply` 0x006CA990), as the projectile load wrote it
    // (0x006B72DD).
    look.parts.switches.set_parts_for_combat(heard.combat_trees);
    look.parts.switches.loaded = shots.is_some_and(|s| s.look_loaded);
    if let Some(shots) = shots {
        look.parts.switches.alternate = shots.look_parts;
    }
    // `Actor::Reset` (0x007D8920) at a cut's teardown, before the creature is let go: unless the cut's conversation
    // lists it, the look-at to neutral and off (`ResetToNeutralNoRestart` 0x006CAB40 at 0x007D8AE5) and its clips
    // begun again where the parts are (`StartPartClips` 0x006C9EF0 at 0x007D8AEC).
    if let Some(participant) = heard.actor_reset
        && crate::conversation::cutscene::actor_realign::resets_look_at_at_cut_end(true, participant)
    {
        look.aim.reset_to_neutral_no_restart(&mut look.parts);
        look.parts.start_clips();
    }
    // ResumeLookAt's callers: a command's end (`EndShared` 0x00746900), a play's slot 0x114 (`CCObject::Play`
    // 0x0069B3D0), the end of a conversation for each participant (CALL at 0x007F1091) and a cut's letting go
    // (0x007F2800).
    let mut resume = written.is_some_and(|w| w.resumes > 0);
    // Slot 1 at a line with no cut: the speaker and its partner each the other's (`ShowLine`
    // 0x0068E60A-0x0068E6EB); a speaker who is its own partner is given none (`SetTargetSlot` 0x006CA950). The line
    // clears their eye offset and keeps it so (0x0068E694 to 0x0068E6E4) until the conversation's end lets it go.
    let was_held = look.line_held;
    match (heard.line, heard.object) {
        (Some((speaker, other)), Some(me)) if me == speaker => {
            look.conversation = set_target_slot(me, other);
            look.line_held = look.conversation.is_some();
        }
        (Some((speaker, other)), Some(me)) if me == other => {
            look.conversation = set_target_slot(me, speaker);
            look.line_held = look.conversation.is_some();
        }
        _ => {}
    }
    resume |= was_held && !look.line_held;
    if look.line_held {
        look.aim.hold_clear_offset();
    }
    if was_held && !look.line_held {
        look.aim.release_offset();
    }
    if let (Some(me), Some(written)) = (heard.object, written) {
        look.apply_writes(me, written);
        // `LookAt::Disable` (0x006C9E60: a twitch queued at 0x006AB8D7, a pause at 0x0069F5AC) and `LookAt::Enable`
        // (0x006CAB00: a resume at 0x0069F5B6, a revival at 0x006B369D), each in the order it was called.
        for &on in &written.switches {
            if on {
                look.aim.enable(&mut look.parts);
            } else {
                look.aim.disable();
            }
        }
        // `CCCreature::SetLookAtEnabled` (0x0069EA50), a script's.
        for &enabled in &written.asked {
            look.aim.set_look_at_enabled(enabled, &mut look.parts);
        }
    }
    // Bound by a cut: back to neutral at once (`ResetToNeutral` 0x006CAB90 at 0x007F25CB) and its own update off;
    // let go (the cut over, and its conversation): from neutral at a multiplier of 1 (0x007F2AB2), then resumed
    // (CALL 0x006A0040 at 0x007F2AE9).
    match look.cut {
        Cut::Free if heard.acting => {
            look.cut = Cut::Bound { track: None };
            look.aim.reset_to_neutral(&mut look.parts);
        }
        Cut::Bound { .. } if !heard.acting && !heard.talking => {
            look.cut = Cut::Free;
            look.aim.reset_to_neutral(&mut look.parts);
            look.parts.set_turn_speed_multiplier(1.0);
            resume = true;
        }
        _ => {}
    }
    if resume {
        look.resume(heard);
    }
}

/// Choose and apply the look-at's rotation using the random stream. Resolve the candidates lazily,
/// after the glance roll, in attack, conversation, cursor and glance order.
pub fn update_look_at_frame(
    look: &mut LookAt,
    frame: &Look,
    random: &mut Randoms,
    resolve_eyes: impl FnOnce([Option<u32>; 3]) -> [Option<Vec3>; 4],
) {
    // A cut's head tracking begins with a Resume (0x007D0D00), whatever the last row disabled.
    let tracking = match (look.cut, frame.track) {
        (Cut::Bound { track }, Some(t)) => {
            if track != Some(t.start) {
                look.aim.enable(&mut look.parts);
            }
            Some(t)
        }
        _ => None,
    };
    let bound = look.is_bound();
    let step = update_look_at(
        look.aim.is_updating(),
        frame.dead,
        frame.far,
        look.aim.mode == Mode::Automatic && look.aim.is_aimed(),
        look.aim.mode == Mode::Returning,
    );
    let mut dt = frame.dt;
    // A near owner's update ends, whatever its mode, in the multiplier's draw and `SetTargetPosition` (0x006CB1AB
    // to 0x006CB2FC, [`Glance::acquire`]); a bound creature's own update does not run (+0x16C clear, 0x006CADB4).
    let mut acquire = false;
    let mut hold = false;
    let mut keep_target = false;
    let mut stepped = false;
    let target = match step {
        LookStep::Hold => {
            hold = true;
            None
        }
        // A far owner, automatic and aimed: its target cleared and applied for 9999 s, to neutral (0x006CADE8).
        LookStep::Snap => {
            dt = FAR_SNAP_SECONDS;
            None
        }
        LookStep::Neutral => {
            acquire = !bound;
            None
        }
        // Off (mode 0): `LookAt::Apply` does nothing (0x006CA996), the parts where they are.
        LookStep::Run if look.aim.mode == Mode::Off => {
            acquire = !bound;
            hold = true;
            None
        }
        // A cut's head tracking (0x007D0D00): from its start at the action's speed as the multiplier, toward the
        // target actor's eyes with no test of range or side, neutral with none; turned by the steps the cut's
        // update took (`LookAt::Apply` CALL 0x007D0E9A), not by the frame's time, so with none taken it holds where
        // it is.
        LookStep::Run if bound => {
            stepped = true;
            hold = frame.cut_steps.is_empty();
            if let Some(track) = tracking {
                if look.cut
                    != (Cut::Bound {
                        track: Some(track.start),
                    })
                {
                    look.cut = Cut::Bound {
                        track: Some(track.start),
                    };
                    look.parts.set_turn_speed_multiplier(track.speed);
                    // Its first update with no target: the neutral itself (`SetNeutralOffset(0, 0)`, CALL
                    // 0x007D0D6D).
                    if track.eyes.is_none() {
                        look.aim.set_neutral_offset(0.0, 0.0);
                    }
                }
                track.eyes
            } else {
                // A tracking whose last update fell within the frame took its steps toward the target it set then,
                // which the aim still holds.
                keep_target = true;
                None
            }
        }
        LookStep::Run => {
            acquire = true;
            look.choose(frame, random, resolve_eyes)
        }
    };
    if acquire {
        let globals = look.globals;
        look.glance
            .acquire(&mut look.aim, &mut look.parts, target, &globals, random);
    }
    if hold {
        return;
    }
    // The aim makes the rotation (`RecomputeTargetRotation` 0x006CA250); the parts in the engine's order, the body,
    // the head and the eyes, each handed what the one before left. Returning ends in off once what the parts left
    // of the aim is neutral (`Apply`'s tail 0x006CAA59).
    if !acquire && !keep_target {
        look.aim.set_target_position(target);
    }
    let frame_step = [dt];
    let steps: &[f32] = if stepped { frame.cut_steps } else { &frame_step };
    look.aim.apply_steps(&mut look.parts, steps);
}

fn target_eyes(world: &World, owner: Option<u32>, slots: [Option<u32>; 3]) -> [Option<Vec3>; 4] {
    let filled = owner.map_or_else(AttackSlot::default, |me| attack_slot(world, me));
    let [conversation, cursor, glance] = slots;
    [filled.slot, conversation, cursor, glance].map(|id| {
        let id = id.filter(|&t| t != crate::scripting::value::OBJECT_INVALID)?;
        world.get(id)?;
        let stealthed = world.creature(id).is_some_and(|c| c.concealment.stealthed());
        (!stealthed).then(|| eyes_of(world, id, Some(&filled.aim))).flatten()
    })
}

/// The writes the look-ats take, let go once every look-at has heard them (drained without waking what watches the
/// world): each creature's record ([`LookAtWrites`]), a command's end's resume among them.
pub fn writes_heard(world: &mut World) {
    world.clear_look_at_writes();
}
