//! Sub-action progress tracking and action-bar floaty state (`SubActionProgress`, `ActionBarSent`).

use crate::world::World;

/// The sub-action types whose step keeps the creature's progress bar (`CSSubActionHandler`'s list at +0x50, filled by
/// `Initialize` 0x007AB8D0 with the one value 7): the conjure.
const PROGRESS_KINDS: [u32; 1] = [crate::game::commands::SUBACTION_CONJURE];

/// A creature's sub-action progress (`SubActionProgress`, a `ClampedUnitFloat`: the kind of sub-action it shows, its
/// value in [0, 1] and the byte at +0x14 that says a different one holds it; `CCCreature::GetOrCreateSubActionProgress`
/// 0x006AB440).
///
/// The record `CCCreature` keeps at +0xB64, a component of the object's entity beside its
/// [`Object`](crate::world::state::object::Object). Every object is made with a zeroed one, the same as none
/// ([`World::add_as`]). The rules reach it by the object's id ([`World::progress`], [`World::progress_mut`]); a host
/// through `Query<&SubActionProgress>` on the object's entity, which a drawing's `Draws` names.
#[derive(Clone, Copy, Debug, Default, PartialEq, bevy_ecs::component::Component)]
pub struct SubActionProgress {
    pub kind: u32,
    pub value: f32,
    pub held: bool,
}

impl SubActionProgress {
    /// `ClampedUnitFloat::SetValue`: any value but 0 and 1 clears the held byte; the value is clamped to [0, 1].
    pub fn set(&mut self, value: f32) {
        if value != 0.0 && value != 1.0 {
            self.held = false;
        }
        self.value = value.clamp(0.0, 1.0);
    }

    /// Part of `CSSubActionHandler::Execute` (0x007A7300): before a step, on the step that has spent no time, the bar
    /// is taken for this kind when it has none, is empty or full, or the kind is one that keeps a bar (starting empty);
    /// otherwise the other kind holds it. The comparison constants 0x00B190A4 and 0x00ADDC94 are 0.0 and 1.0.
    pub fn begin(&mut self, kind: u32, time_spent: i32) {
        if time_spent != 0 {
            return;
        }
        if self.kind == 0 || self.value == 0.0 || self.value == 1.0 || PROGRESS_KINDS.contains(&kind) {
            self.kind = kind;
            self.set(0.0);
        } else {
            self.held = true;
        }
    }

    /// `CSSubActionHandler::UseAbilityPending` (0x007A83F0, sub-action 50) once it has queued sub-actions 7 and 8: the
    /// record is zeroed, kind, value and held byte (0x007A8744 region: `*p = 0`, `SetValue(0.0)`, the byte at +0x14 =
    /// 0), whatever an earlier use left on it.
    pub fn clear(&mut self) {
        self.kind = 0;
        self.set(0.0);
        self.held = false;
    }

    /// `Execute` after a step, for the kinds that keep a bar: `CSSubActionHandler::StoreProgress` (0x007A3130), the
    /// sub-action's own progress (`SubAction::GetProgress` 0x00742160: time spent over its length, 1 for an untimed
    /// one) while it goes on (result 0), full when done (1), empty on any failure.
    pub fn end(&mut self, kind: u32, spent_ms: i32, length_ms: i32, result: i32) {
        if !PROGRESS_KINDS.contains(&kind) {
            return;
        }
        let own = if length_ms > 0 {
            spent_ms as f32 / length_ms as f32
        } else {
            1.0
        };
        self.set(match result {
            0 => own,
            1 => 1.0,
            _ => 0.0,
        });
    }
}

impl World {
    /// The sub-action progress of the object of id `id`, whatever its kind; none for an id naming no object.
    pub fn progress(&self, id: u32) -> Option<&SubActionProgress> {
        let entity = self.entity_of(id)?;
        self.ecs().get::<SubActionProgress>(entity)
    }

    /// [`World::progress`], to change it.
    pub(crate) fn progress_mut(&mut self, id: u32) -> Option<&mut SubActionProgress> {
        let entity = self.entity_of(id)?;
        self.ecs_mut()
            .get_mut::<SubActionProgress>(entity)
            .map(bevy_ecs::change_detection::Mut::into_inner)
    }
}

/// Part of `CSSubActionHandler::Execute` (0x007A7300): before a sub-action's step on a creature, its progress record
/// taken or held ([`SubActionProgress::begin`]). `time_spent` is the sub-action's own (record +0xC); the creature's
/// runner calls it before every handler. A creature that is gone has no record (the handler's
/// `GetOrCreateSubActionProgress` answers a creature's).
pub(crate) fn sub_action_begin(world: &mut World, creature: u32, kind: u32, time_spent: i32) {
    if let Some(o) = world.progress_mut(creature) {
        o.begin(kind, time_spent);
    }
}

/// `Execute` after a step ([`SubActionProgress::end`]): the handler's answer `result` (0 going on, 1 done, anything
/// else a failure) stored for the kinds that keep a bar.
pub(crate) fn sub_action_end(world: &mut World, creature: u32, kind: u32, spent_ms: i32, length_ms: i32, result: i32) {
    if let Some(o) = world.progress_mut(creature) {
        o.end(kind, spent_ms, length_ms, result);
    }
}

/// `UseAbilityPending` (0x007A83F0) done on a creature: its progress record cleared ([`SubActionProgress::clear`]).
pub(crate) fn sub_action_pending_done(world: &mut World, creature: u32) {
    if let Some(o) = world.progress_mut(creature) {
        o.clear();
    }
}

/// What an `ActionBarFloaty` has last sent its movie (`ActionBarFloaty::Init` 0x00764AE0: the value -1.0 and the held
/// byte 0, so the first update always sends).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActionBarSent {
    pub value: f32,
    pub held: bool,
}

impl Default for ActionBarSent {
    fn default() -> Self {
        Self {
            value: -1.0,
            held: false,
        }
    }
}

impl ActionBarSent {
    /// `ActionBarFloaty::Update` (0x00764B20) past the base update: the owner's progress compared with what was last
    /// sent; when either the value or the held byte differs, the arguments of
    /// `FloatyLayer.UpdateActionBarFloatyData(id, value, held)` (the id is the caller's). Both are remembered either
    /// way.
    pub fn update(&mut self, progress: &SubActionProgress) -> Option<(f32, bool)> {
        let changed = self.value != progress.value || self.held != progress.held;
        self.value = progress.value;
        self.held = progress.held;
        changed.then_some((progress.value, progress.held))
    }
}

/// Whether a creature gets an action-bar floaty (`CCCreature::UpdateInteractionMarker` 0x006A52C0, past its stats
/// part): its progress value is not 0 or its held byte is set. Once made the floaty stays until the creature goes
/// (`~CCCreature` 0x006BB4B5).
pub(crate) fn wants_action_bar(progress: &SubActionProgress) -> bool {
    progress.value != 0.0 || progress.held
}
