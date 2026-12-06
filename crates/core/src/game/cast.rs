//! A use of an ability's timing as plain data (DAOLib dev/ABILITIES.md, read in the exe by lib-agent-2; dev/TURN_BASED.md, "A
//! command's timed phases"): how long a cast's sub-action lasts over the creature's clips, the impacts a cast raises, an aimed
//! ability's shot and where a projectile flies to. The app (`paragon`, scripting/abilities.rs) reads the creature's clips and
//! trees, calls these, and plays the clips.

pub mod use_ability;

use crate::game::swing::IMPACT_AT;
use crate::math::Vec3;
use crate::world::World;

/// A clip's length when the creature has none loaded for it (the hero's are not loaded): the
/// cast 246's 1,707 ms seen in play (dev/TURN_BASED.md).
pub const CAST_SECONDS: f32 = 1.707;
/// A node's length, in ms, where the creature's trees have none for a named animation row: 0x00A5F7A0 falls to
/// 0x00A5EE50, which asks the model (`GraphicsStructures::Object` slot 27, 0x00547210) by the row's AnimName with an
/// empty root tree's name, so each of its trees is asked (`ModelAnimationTree` 0x00813E60, which starts at -1.0 and
/// keeps it on a missing name); -1.0 s, times 1000 (0x00A5EEA0) (DAOLib 26f1d38, dev/ANIMATION.md "Its length";
/// the trees are the Object's +0x180 array of ModelAnimationTree pointers, `Object::GetClipLength` 0x00547210 reading it at
/// 0x00547261, starting at -1.0 and stopping at the first answer other than -1.0). The arcane horror's Cast Area (247,
/// `c_rah.a_end` 2.267 s) runs on into Cast Area end (291), which its trees lack: 2267 - 1000 = 1267, so its casts last
/// 1014 ms, as vanilla's 1.05 to 1.15 s with the step's lag (#213).
pub const MISSING_NODE_MS: i32 = -1000;
/// The height above the feet a projectile flies at (not read).
pub const PROJECTILE_HEIGHT: f32 = 1.4;

/// How long a cast's sub-action 37 lasts (flag 3 set by sub-action 8, 0x007A767F), in seconds: `L - L * 20 / 100` integer
/// milliseconds (0x007A44AE..0x007A44C7, 0x00694FE0), `L` the cast row's [`crate::animation::animation_step_length`].
pub fn cast_command_seconds(step_ms: i32) -> f32 {
    (step_ms - step_ms * 20 / 100) as f32 / 1000.0
}

/// The impacts a cast raises, on the creature clock, in time order, and how many are raised: one for a clip with one
/// event (or a stand-in's), each event 7 of a clip of the creature's own that has several (#304: Assault's four). Held
/// in place, so the use stays `Copy`; no cast clip read has more than six (Werewolf A's Overwhelm), and any past the
/// eighth would be dropped.
#[derive(Clone, Copy)]
pub struct Impacts {
    at: [f32; 8],
    len: u8,
    raised: u8,
}

impl Impacts {
    pub fn at(times: impl IntoIterator<Item = f32>) -> Self {
        let mut impacts = Self {
            at: [0.0; 8],
            len: 0,
            raised: 0,
        };
        for t in times.into_iter().take(8) {
            impacts.at[usize::from(impacts.len)] = t;
            impacts.len += 1;
        }
        impacts
    }

    /// How many fall due by `now` that are not raised yet, taken as raised.
    pub fn due(&mut self, now: f32) -> usize {
        let before = self.raised;
        while self.raised < self.len && self.at[usize::from(self.raised)] <= now {
            self.raised += 1;
        }
        usize::from(self.raised - before)
    }

    /// Every impact `lost` seconds later (a creature out of the scene did not run its animation).
    pub fn postpone(&mut self, lost: f32) {
        for at in &mut self.at[..usize::from(self.len)] {
            *at += lost;
        }
    }

    /// The impacts' times, raised or not.
    pub fn times(&self) -> &[f32] {
        &self.at[..usize::from(self.len)]
    }
}

/// The cast clip that follows a cast (the clip's TransitionTo: cast-end 290 and 291 after the direct and the area cast), or 0.
pub fn cast_end_row(cast_anim: i32) -> i32 {
    match cast_anim {
        246 => 290,
        247 => 291,
        _ => 0,
    }
}

/// The clip event a cast's impact comes at (0x007A7440, DAOLib dev/ABILITIES.md) from the events 7, 9 and 10 (`events`): the
/// projectile's launch (10), else its making (9), else the area's (7); with no projectile, its making (9), else the area's (7).
pub fn impact_event(flight: bool, events: [Option<f32>; 3]) -> Option<f32> {
    if flight {
        events[2].or(events[1])
    } else {
        events[1].or(events[0])
    }
}

/// The impacts of a cast begun at `now` whose command lasts `seconds`: a clip of the creature's own trees with no projectile
/// raises each of its event 7s (`own`, seconds into the clip; #304: Assault's four), else one at the clip's event (`at`) or at
/// a fraction of the cast.
pub fn cast_impacts(own: Option<&[f32]>, flight: bool, events: [Option<f32>; 3], now: f32, seconds: f32) -> Impacts {
    match own {
        Some(own) if !flight && events[1].is_none() && !own.is_empty() => Impacts::at(own.iter().map(|t| now + t)),
        _ => Impacts::at([now + impact_event(flight, events).unwrap_or(seconds * IMPACT_AT)]),
    }
}

/// An aimed ability's shot (abi_base `Flags` & 1, a bow talent), its steps as a ranged attack's (`swing::plan_shot`): Aim for its
/// step's seconds ([`crate::game::swing::aim_step`], `QueueAimFireIfSeen` 0x007A4DD0), the aim's loop for SetAimLoopDuration's seconds (`wait`) where the
/// talent's scripts set one, Fire, its impact at Fire's ProjectileFire event (`fire_launch`, else half of it), then Withdraw.
/// Each of the aim's loop, Fire and Withdraw begins at a time, none where the creature has no clip.
#[derive(Debug, PartialEq)]
pub struct AimedPlan {
    /// The aim's wait, sub-action 6, from when until when.
    pub wait: (f32, f32),
    pub loop_at: Option<f32>,
    pub fire_at: Option<f32>,
    pub withdraw_at: Option<f32>,
    pub impact_at: f32,
    pub until: f32,
}

/// The plan of an aimed ability begun at `now`: the Aim step's seconds (`aim_length`, [`crate::game::swing::aim_step`]), the wait, and Fire's and Withdraw's lengths (none: no
/// clip; a Withdraw counts only with a Fire), whether the creature has the aim's loop clip.
pub fn plan_aimed(
    now: f32,
    aim_length: f32,
    wait: f32,
    fire: Option<f32>,
    withdraw: Option<f32>,
    has_loop: bool,
    fire_launch: Option<f32>,
) -> AimedPlan {
    let wait = wait.max(0.0);
    let fire_at = now + aim_length + wait;
    let fire_length = fire.unwrap_or(0.0);
    let withdraw = withdraw.filter(|_| fire.is_some());
    let launched = fire_launch.unwrap_or(fire_length * IMPACT_AT);
    AimedPlan {
        wait: (now + aim_length, fire_at),
        loop_at: (wait > 0.0 && has_loop).then_some(now + aim_length),
        fire_at: fire.map(|_| fire_at),
        withdraw_at: withdraw.map(|_| fire_at + fire_length),
        impact_at: fire_at + launched,
        until: fire_at + fire_length + withdraw.unwrap_or(0.0),
    }
}

/// The crust hook a projectile's aim falls back to when the target's model lacks the projectile's own (`GetTargetHookNode`
/// 0x007E6F00 stores it at 0x007E6F4A and looks again, 0x007E6F59): CrustHook1.
pub const FALLBACK_TARGET_HOOK: u32 = 1;

/// The node of its target a projectile aims at (`CProjectile::GetTargetHookNode` 0x007E6F00): the target's crust node of the
/// projectile's own hook (`hook`, +0x4A8, 0x007E6F38), where the host last posed it. A model without that hook makes the
/// projectile's hook [`FALLBACK_TARGET_HOOK`] for good (0x007E6F4A), found or not, and that node is the answer (0x007E6F5D),
/// so later reads ask hook 1 first. None, the hook left as it was, where the target is gone (0x007E6F1A) or has no model
/// (0x007E6F29, 0x007E6F34): Paragon's is a target the host has posed no node of.
pub fn get_target_hook_node(world: &World, target: u32, hook: &mut u32) -> Option<Vec3> {
    let nodes = &world.model_state(target)?.posed.crust_nodes;
    if nodes.is_empty() {
        return None;
    }
    let node = |wanted: u32| {
        nodes
            .iter()
            .find(|(id, _)| u32::try_from(*id) == Ok(wanted))
            .map(|(_, at)| *at)
    };
    node(*hook).or_else(|| {
        *hook = FALLBACK_TARGET_HOOK;
        node(FALLBACK_TARGET_HOOK)
    })
}

/// Where a projectile flies to (`CProjectile::GetDestination` 0x007E7120), one rule for every projectile: the point it keeps
/// (`point`, +0x4E0) with no target (+0x4C0 is -1, 0x007E7151); with one, the place of the target's hook node
/// ([`get_target_hook_node`], 0x007E7153, which may change `hook`), and with no node the target's position as it stands
/// (+0x120, 0x007E71AA), dead or not, with no height added; a target that has gone leaves the point kept (0x007E71A8). It is
/// read afresh at each call, so a target that moves is followed.
///
/// The node's place is its transform of the origin made a point by `NormalizedW` (0x007E715C to 0x007E7185): the host
/// already writes the nodes as world places. The fourth float the exe copies with the target's position (the MOVAPS at
/// 0x007E71AA) has no part in a `Vec3`: every caller reads x, y and z.
pub fn get_destination(world: &World, target: u32, hook: &mut u32, point: Vec3) -> Vec3 {
    if target == crate::scripting::value::OBJECT_INVALID {
        return point;
    }
    if let Some(node) = get_target_hook_node(world, target, hook) {
        return node;
    }
    world.place(target).map_or(point, |o| o.position)
}

/// The conjure's loop clip takes over from its start at this time: only where both clips exist and the start is shorter than
/// the conjure (`start`, the start clip's length; `looped` whether the loop clip is there).
pub fn conjure_loop_from(now: f32, seconds: f32, start: Option<f32>, looped: bool) -> Option<f32> {
    match (start, looped) {
        (Some(length), true) if length < seconds => Some(now + length),
        _ => None,
    }
}

/// The sub-action types whose step keeps the creature's progress bar (`CSSubActionHandler`'s list at +0x50, filled by `Initialize`
/// 0x007AB8D0 with the one value 7): the conjure.
const PROGRESS_KINDS: [u32; 1] = [crate::game::commands::SUBACTION_CONJURE];

/// A creature's sub-action progress (`SubActionProgress`, a `ClampedUnitFloat`: the kind of sub-action it shows, its value in
/// [0, 1] and the byte at +0x14 that says a different one holds it; `CCCreature::GetOrCreateSubActionProgress` 0x006AB440).
///
/// The record `CCCreature` keeps at +0xB64, a component of the object's entity beside its
/// [`Object`](crate::world::state::object::Object) (#532, the objects' plan, step B5). Every object is made with a
/// zeroed one, the same as none ([`World::add_as`]), as every object held it while it was a field of `Object`. The
/// rules reach it by the object's id ([`World::progress`], [`World::progress_mut`]); a host through
/// `Query<&SubActionProgress>` on the object's entity, which a drawing's `Draws` names. A write marks this component
/// changed, not the object.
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

    /// `CSSubActionHandler::Execute` (0x007A7300) before a step, on the step that has spent no time: the bar is taken for this
    /// kind when it has none, is empty or full, or the kind is one that keeps a bar (starting empty); otherwise the other kind
    /// holds it. The comparison constants 0x00B190A4 and 0x00ADDC94 are 0.0 and 1.0.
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

    /// `CSSubActionHandler::UseAbilityPending` (0x007A83F0, sub-action 50) once it has queued sub-actions 7 and 8: the record is
    /// zeroed, kind, value and held byte (0x007A8744 region: `*p = 0`, `SetValue(0.0)`, the byte at +0x14 = 0), whatever an earlier
    /// use left on it.
    pub fn clear(&mut self) {
        self.kind = 0;
        self.set(0.0);
        self.held = false;
    }

    /// `Execute` after a step, for the kinds that keep a bar: `CSSubActionHandler::StoreProgress` (0x007A3130), the sub-action's
    /// own progress (`SubAction::GetProgress` 0x00742160: time spent over its length, 1 for an untimed one) while it goes on
    /// (result 0), full when done (1), empty on any failure.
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
    pub fn progress_mut(&mut self, id: u32) -> Option<&mut SubActionProgress> {
        let entity = self.entity_of(id)?;
        self.ecs_mut()
            .get_mut::<SubActionProgress>(entity)
            .map(bevy_ecs::change_detection::Mut::into_inner)
    }
}

/// `CSSubActionHandler::Execute` (0x007A7300) before a sub-action's step on a creature: its progress record taken or held
/// ([`SubActionProgress::begin`]). `time_spent` is the sub-action's own (record +0xC); the host calls it as each sub-action of a
/// cast starts, with 0. A creature that is gone has no record (the handler's `GetOrCreateSubActionProgress` answers a creature's).
pub fn sub_action_begin(world: &mut World, creature: u32, kind: u32, time_spent: i32) {
    if let Some(o) = world.progress_mut(creature) {
        o.begin(kind, time_spent);
    }
}

/// `Execute` after a step ([`SubActionProgress::end`]): the handler's answer `result` (0 going on, 1 done, anything else a
/// failure) stored for the kinds that keep a bar.
pub fn sub_action_end(world: &mut World, creature: u32, kind: u32, spent_ms: i32, length_ms: i32, result: i32) {
    if let Some(o) = world.progress_mut(creature) {
        o.end(kind, spent_ms, length_ms, result);
    }
}

/// `UseAbilityPending` (0x007A83F0) done on a creature: its progress record cleared ([`SubActionProgress::clear`]).
pub fn sub_action_pending_done(world: &mut World, creature: u32) {
    if let Some(o) = world.progress_mut(creature) {
        o.clear();
    }
}

/// What an `ActionBarFloaty` has last sent its movie (`ActionBarFloaty::Init` 0x00764AE0: the value -1.0 and the held byte 0, so
/// the first update always sends).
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
    /// `ActionBarFloaty::Update` (0x00764B20) past the base update: the owner's progress compared with what was last sent; when
    /// either the value or the held byte differs, the arguments of `FloatyLayer.UpdateActionBarFloatyData(id, value, held)`
    /// (the id is the caller's). Both are remembered either way.
    pub fn update(&mut self, progress: &SubActionProgress) -> Option<(f32, bool)> {
        let changed = self.value != progress.value || self.held != progress.held;
        self.value = progress.value;
        self.held = progress.held;
        changed.then_some((progress.value, progress.held))
    }
}

/// Whether a creature gets an action-bar floaty (`CCCreature::UpdateInteractionMarker` 0x006A52C0, past its stats part): its
/// progress value is not 0 or its held byte is set. Once made the floaty stays until the creature goes (`~CCCreature` 0x006BB4B5).
pub fn wants_action_bar(progress: &SubActionProgress) -> bool {
    progress.value != 0.0 || progress.held
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::state::object::ObjectType;

    /// AnimationStepLength (0x006957A0) over the arcane horror's casts, its nodes' lengths from its files: Cast Direct
    /// (246, 1300 ms) runs on into Cast Direct end (290, 767 ms), Cast Area (247, 2267 ms) into Cast Area end (291), which it
    /// lacks (-1000 ms), both to the pause (1, a loop). Four fifths of each are sub-action 37's 1654 ms and 1014 ms, as
    /// vanilla's horror's Spirit Blasts last 1.69 to 1.79 s and its area casts 1.05 to 1.15 s (#213).
    #[test]
    fn a_missing_node_counts_minus_a_second() {
        let node = |r: i32| match r {
            246 => 1300,
            290 => 767,
            247 => 2267,
            291 => MISSING_NODE_MS,
            1 => 1267,
            _ => 0,
        };
        let looping = |r: i32| r == 1;
        let next = |r: i32| match r {
            246 => 290,
            247 => 291,
            290 | 291 => 1,
            _ => 0,
        };
        let cut = |l: i32| l - l * 20 / 100;
        let step = |row: i32, node: &dyn Fn(i32) -> i32, looping: &dyn Fn(i32) -> bool, next: &dyn Fn(i32) -> i32| {
            crate::animation::animation_step_length(
                &crate::animation::StepRows {
                    length_ms: node,
                    has_node: &|_| false,
                    loops: looping,
                    transition_to: next,
                    event_ms: &|_, _| None,
                    killer: None,
                },
                row,
            )
        };
        assert_eq!(step(246, &node, &looping, &next), 2067);
        assert_eq!(cut(2067), 1654);
        assert_eq!(step(247, &node, &looping, &next), 1267);
        assert_eq!(cut(1267), 1014);
        // A loop answers its own length; a chain stops after five nodes.
        assert_eq!(step(1, &node, &looping, &next), 1267);
        let endless = |r: i32| r + 1;
        assert_eq!(step(10, &|_| 100, &|_| false, &endless), 500);
        assert!((cast_command_seconds(1267) - 1.014).abs() < 1e-6);
    }

    /// The impacts fall due in their order, each once, however many frames pass between.
    #[test]
    fn a_casts_impacts_fall_due_once_each() {
        let mut impacts = Impacts::at([0.6, 1.23, 1.8, 2.43]);
        assert_eq!(impacts.due(0.5), 0);
        assert_eq!(impacts.due(0.6), 1);
        assert_eq!(impacts.due(0.7), 0);
        assert_eq!(impacts.due(2.0), 2);
        assert_eq!(impacts.due(9.0), 1);
        assert_eq!(impacts.due(10.0), 0);
    }

    /// A spell whose target dies, or is destroyed, before it is launched flies to where the target lies or stood, never
    /// to the origin (`CProjectile::GetDestination` 0x007E7120: the object's place while it exists, else the stored point).
    #[test]
    fn a_projectile_whose_target_is_killed_does_not_fly_to_the_origin() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let target = w.add(ObjectType::Creature, "t", "", area, Vec3::new(40.0, 25.0, 0.0));
        let seen = Vec3::new(40.0, 25.0, 0.0);
        // Killed: the body is still an object, so it is where it lies (the destination does not look at its health).
        let lies = Vec3::new(41.0, 25.0, 0.0);
        w.place_mut(target).unwrap().position = lies;
        let mut hook = 0;
        assert_eq!(get_destination(&w, target, &mut hook, seen), lies);
        w.destroy(target);
        assert_eq!(get_destination(&w, target, &mut hook, seen), seen);
        assert_eq!(hook, 0, "no model was read, so the hook is as it was made");
    }

    /// An aimed ability goes Aim, its wait, Fire, Withdraw in that order, the impact at Fire's own launch event inside Fire's
    /// clip, and ends after the Withdraw; a creature with no Fire clip has neither Fire nor Withdraw (`plan_shot`'s steps for a
    /// talent, DAOLib dev/ABILITIES.md).
    #[test]
    fn an_aimed_ability_is_aim_wait_fire_withdraw_in_order() {
        let plan = plan_aimed(10.0, 1.0, 0.5, Some(0.8), Some(0.4), true, Some(0.6));
        assert_eq!(plan.wait, (11.0, 11.5));
        assert_eq!(plan.loop_at, Some(11.0));
        let (fire, withdraw) = (plan.fire_at.unwrap(), plan.withdraw_at.unwrap());
        assert!(plan.wait.1 <= fire && fire <= withdraw);
        assert!(
            plan.impact_at >= fire && plan.impact_at <= fire + 0.8,
            "the impact is inside Fire's clip"
        );
        assert!(
            (plan.until - (withdraw + 0.4)).abs() < 1e-5,
            "it ends after the Withdraw"
        );
        let no_fire = plan_aimed(10.0, 1.0, 0.5, None, Some(0.4), true, None);
        assert_eq!((no_fire.fire_at, no_fire.withdraw_at), (None, None));
        assert!((no_fire.until - 11.5).abs() < 1e-5);
        // No wait, no loop clip to hold it.
        assert_eq!(plan_aimed(10.0, 1.0, 0.0, Some(0.8), None, true, None).loop_at, None);
    }

    /// A cast's impacts fall where the clip puts them: each event 7 of a creature's own clip, else the one event of a
    /// projectile's launch, else a fraction of the cast, so a cast never lands nothing (0x007A7440, DAOLib dev/ABILITIES.md;
    /// #304: Assault's four blows).
    #[test]
    fn a_casts_impacts_fall_at_the_clips_events() {
        let now = 20.0;
        let mut own = cast_impacts(Some(&[0.2, 0.6, 1.0]), false, [Some(0.2), None, None], now, 2.0);
        assert_eq!(own.times(), [now + 0.2, now + 0.6, now + 1.0]);
        assert_eq!(own.due(now + 0.7), 2);
        // A projectile's launch (event 10) is the one impact, whatever the clip's own events.
        let flight = cast_impacts(Some(&[0.2, 0.6]), true, [Some(0.2), Some(0.4), Some(0.9)], now, 2.0);
        assert_eq!(flight.times(), [now + 0.9]);
        // Nothing read: half the cast.
        let unread = cast_impacts(None, false, [None; 3], now, 2.0);
        assert_eq!(unread.times(), [now + 2.0 * IMPACT_AT]);
    }

    /// An ability whose projectile row is 0 makes no projectile at its load event: `OnAnimEventProjectileLoad` (0x006B6F60)
    /// raises its impact there instead (0x006B731A..0x006B7323, `RaiseAbilityImpact(0)`). With a projectile the impact is the
    /// launch's, and the load only makes it.
    #[test]
    fn an_ability_with_no_projectile_raises_its_impact_at_the_load_event() {
        let events = [Some(0.2), Some(0.5), Some(0.9)];
        assert_eq!(impact_event(false, events), Some(0.5));
        assert_eq!(impact_event(true, events), Some(0.9));
        // A projectile with no launch event is launched at its load.
        assert_eq!(impact_event(true, [Some(0.2), Some(0.5), None]), Some(0.5));
        let now = 20.0;
        let none = cast_impacts(None, false, events, now, 2.0);
        assert_eq!(none.times(), [now + 0.5]);
    }

    /// A conjure's bar fills with its time and ends full on success, empty on failure; another sub-action does not take a bar that is
    /// partway (0x007A7300, 0x007A3130).
    #[test]
    fn a_conjures_bar_follows_its_step_and_a_partway_bar_is_not_taken() {
        let mut bar = SubActionProgress::default();
        bar.begin(crate::game::commands::SUBACTION_CONJURE, 0);
        bar.end(crate::game::commands::SUBACTION_CONJURE, 500, 1000, 0);
        assert_eq!(bar.value, 0.5);
        bar.begin(crate::game::commands::SUBACTION_ANIMATION, 0);
        assert!(
            bar.held && bar.kind == crate::game::commands::SUBACTION_CONJURE,
            "an animation does not take a partway bar"
        );
        bar.end(crate::game::commands::SUBACTION_CONJURE, 1000, 1000, 1);
        assert_eq!(bar.value, 1.0);
        bar.end(crate::game::commands::SUBACTION_CONJURE, 0, 1000, -1);
        assert_eq!(bar.value, 0.0);
    }

    /// The action-bar floaty tells its movie only when the bar changed, first of all at once (`ActionBarFloaty::Update` 0x00764B20,
    /// `Init` 0x00764AE0's -1.0), and a creature is given one only once it has a bar to show (`UpdateInteractionMarker` 0x006A52C0).
    #[test]
    fn the_action_bar_floaty_sends_changes_only() {
        let mut bar = SubActionProgress::default();
        let mut sent = ActionBarSent::default();
        assert!(!wants_action_bar(&bar));
        assert_eq!(sent.update(&bar), Some((0.0, false)), "the first update always sends");
        assert_eq!(sent.update(&bar), None);
        bar.begin(crate::game::commands::SUBACTION_CONJURE, 0);
        bar.end(crate::game::commands::SUBACTION_CONJURE, 250, 1000, 0);
        assert!(wants_action_bar(&bar));
        assert_eq!(sent.update(&bar), Some((0.25, false)));
        assert_eq!(sent.update(&bar), None);
        bar.begin(crate::game::commands::SUBACTION_ANIMATION, 0);
        assert_eq!(
            sent.update(&bar),
            Some((0.25, true)),
            "a held bar is sent though its value stood"
        );
    }

    /// A bar an earlier use left partway, or held, is cleared once the next use's pending step has passed (0x007A83F0), so the
    /// conjure that follows takes it from empty and an interrupted bar does not show on the next use.
    #[test]
    fn a_new_use_clears_a_bar_left_partway() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        sub_action_begin(&mut w, c, crate::game::commands::SUBACTION_CONJURE, 0);
        sub_action_end(&mut w, c, crate::game::commands::SUBACTION_CONJURE, 400, 1000, 0);
        sub_action_begin(&mut w, c, crate::game::commands::SUBACTION_PENDING, 0);
        assert!(
            w.progress(c).unwrap().held,
            "the pending step finds the old bar partway"
        );
        sub_action_pending_done(&mut w, c);
        assert_eq!(*w.progress(c).unwrap(), SubActionProgress::default());
        sub_action_begin(&mut w, c, crate::game::commands::SUBACTION_CONJURE, 0);
        assert!(!w.progress(c).unwrap().held);
    }

    /// A creature's record is its own: the conjure fills the caster's bar and no one else's.
    #[test]
    fn a_conjure_fills_the_casters_bar_only() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", area, Vec3::new(1.0, 0.0, 0.0));
        sub_action_begin(&mut w, a, crate::game::commands::SUBACTION_CONJURE, 0);
        sub_action_end(&mut w, a, crate::game::commands::SUBACTION_CONJURE, 500, 1000, 0);
        assert_eq!(w.progress(a).unwrap().value, 0.5);
        assert_eq!(*w.progress(b).unwrap(), SubActionProgress::default());
    }

    /// A creature that has never had a bar has the constructor's record (`GetOrCreateSubActionProgress` 0x006AB440 makes it
    /// with `SubActionProgress::SubActionProgress` 0x006A9640): kind 0, value 0, not held; so it wants no action bar.
    #[test]
    fn a_new_creatures_progress_is_the_constructors_zeroed_record() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        let progress = *w.progress(c).unwrap();
        assert_eq!(
            progress,
            SubActionProgress {
                kind: 0,
                value: 0.0,
                held: false
            }
        );
        assert!(!wants_action_bar(&progress));
        // A record of kind 0 is "none": any sub-action takes it, even one that keeps no bar.
        sub_action_begin(&mut w, c, crate::game::commands::SUBACTION_ANIMATION, 0);
        let taken = *w.progress(c).unwrap();
        assert_eq!(taken.kind, crate::game::commands::SUBACTION_ANIMATION);
        assert!(!taken.held);
    }

    /// Once made, the record is the one every later use reads (0x006AB46B: +0xB64 set, no new one): what a step left on it,
    /// kind, value and held byte, stays from one sub-action to the next.
    #[test]
    fn a_creatures_progress_record_persists_between_uses() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        sub_action_begin(&mut w, c, crate::game::commands::SUBACTION_CONJURE, 0);
        sub_action_end(&mut w, c, crate::game::commands::SUBACTION_CONJURE, 300, 1000, 0);
        let left = *w.progress(c).unwrap();
        assert_eq!(left.kind, crate::game::commands::SUBACTION_CONJURE);
        assert!((left.value - 0.3).abs() < 1e-6);
        // A step that has spent time leaves it alone; the next sub-action finds the same partway bar and holds it.
        sub_action_begin(&mut w, c, crate::game::commands::SUBACTION_ANIMATION, 5);
        assert_eq!(*w.progress(c).unwrap(), left);
        sub_action_begin(&mut w, c, crate::game::commands::SUBACTION_ANIMATION, 0);
        let held = *w.progress(c).unwrap();
        assert_eq!((held.kind, held.value, held.held), (left.kind, left.value, true));
    }

    /// A conjure going on stores its own progress, time spent over its length (`SubAction::GetProgress` 0x00742160).
    #[test]
    fn a_timed_sub_actions_progress_is_time_spent_over_its_length() {
        let conjure = crate::game::commands::SUBACTION_CONJURE;
        let mut bar = SubActionProgress::default();
        bar.end(conjure, 500, 1000, 0);
        assert_eq!(bar.value, 0.5);
        bar.end(conjure, 250, 1000, 0);
        assert_eq!(bar.value, 0.25);
        bar.end(conjure, 0, 1000, 0);
        assert_eq!(bar.value, 0.0);
    }

    /// A sub-action of no length, or a negative one, is wholly done: 1.0 whatever it has spent (0x00742171's JLE). A full
    /// value leaves the held byte as it was (`ClampedUnitFloat::SetValue`).
    #[test]
    fn an_untimed_sub_actions_progress_is_one() {
        let conjure = crate::game::commands::SUBACTION_CONJURE;
        for length in [0, -1, -1000] {
            let mut bar = SubActionProgress {
                kind: conjure,
                value: 0.5,
                held: true,
            };
            bar.end(conjure, 300, length, 0);
            assert_eq!(bar.value, 1.0, "length {length}");
            assert!(bar.held, "length {length}");
        }
    }

    /// The quotient is not clamped: a sub-action past its length answers more than 1, which `SetValue` clamps to full but,
    /// being neither 0 nor 1, clears the held byte first (`GetProgress` 0x00742160 into `StoreProgress` 0x007A3130).
    #[test]
    fn progress_past_the_length_is_unclamped_until_stored() {
        let conjure = crate::game::commands::SUBACTION_CONJURE;
        let mut bar = SubActionProgress {
            kind: conjure,
            value: 0.5,
            held: true,
        };
        bar.end(conjure, 1500, 1000, 0);
        assert_eq!(bar.value, 1.0);
        assert!(!bar.held, "1.5 is not 1, so the held byte is cleared");
        // Exactly the length is 1 itself and leaves the byte.
        let mut exact = SubActionProgress {
            kind: conjure,
            value: 0.5,
            held: true,
        };
        exact.end(conjure, 1000, 1000, 0);
        assert_eq!(exact.value, 1.0);
        assert!(exact.held);
    }

    /// `Execute` (0x007A7300) begins a sub-action only on its first step: a step that has spent time (record +0xC non-zero,
    /// 0x007A7346) leaves the record alone, whatever it holds.
    #[test]
    fn execute_leaves_the_record_on_a_step_that_has_spent_time() {
        let records = [
            SubActionProgress::default(),
            SubActionProgress {
                kind: crate::game::commands::SUBACTION_CONJURE,
                value: 0.4,
                held: false,
            },
            SubActionProgress {
                kind: crate::game::commands::SUBACTION_ANIMATION,
                value: 1.0,
                held: true,
            },
        ];
        for record in records {
            for kind in [
                crate::game::commands::SUBACTION_CONJURE,
                crate::game::commands::SUBACTION_ANIMATION,
            ] {
                for spent in [1, 5, -3] {
                    let mut bar = record;
                    bar.begin(kind, spent);
                    assert_eq!(bar, record, "kind {kind} spent {spent}");
                }
            }
        }
    }

    /// A record of no kind (0) is taken by any sub-action, and set empty though its value stood partway (0x007A734C).
    #[test]
    fn execute_gives_a_record_of_no_kind_to_the_new_sub_action() {
        let mut bar = SubActionProgress {
            kind: 0,
            value: 0.5,
            held: false,
        };
        bar.begin(crate::game::commands::SUBACTION_ANIMATION, 0);
        assert_eq!(bar.kind, crate::game::commands::SUBACTION_ANIMATION);
        assert_eq!(bar.value, 0.0);
        assert!(!bar.held);
    }

    /// A record exactly empty (0.0, 0x00B190A4) or full (1.0, 0x00ADDC94) is taken by any kind and set empty, whoever held it.
    #[test]
    fn execute_gives_an_empty_or_full_record_to_any_kind() {
        for value in [0.0, 1.0] {
            let mut bar = SubActionProgress {
                kind: crate::game::commands::SUBACTION_CONJURE,
                value,
                held: false,
            };
            bar.begin(crate::game::commands::SUBACTION_ANIMATION, 0);
            assert_eq!(bar.kind, crate::game::commands::SUBACTION_ANIMATION, "value {value}");
            assert_eq!(bar.value, 0.0, "value {value}");
            assert!(!bar.held, "value {value}");
        }
    }

    /// The conjure, the one kind in the handler's list at +0x50, takes a record another kind holds partway and resets it
    /// (0x007A7387's `VectorContains` true).
    #[test]
    fn execute_lets_the_conjure_take_a_partway_record() {
        let mut bar = SubActionProgress {
            kind: crate::game::commands::SUBACTION_ANIMATION,
            value: 0.6,
            held: false,
        };
        bar.begin(crate::game::commands::SUBACTION_CONJURE, 0);
        assert_eq!(bar.kind, crate::game::commands::SUBACTION_CONJURE);
        assert_eq!(bar.value, 0.0);
        // Its own partway bar too: a second conjure starts it again from empty.
        let mut own = SubActionProgress {
            kind: crate::game::commands::SUBACTION_CONJURE,
            value: 0.3,
            held: false,
        };
        own.begin(crate::game::commands::SUBACTION_CONJURE, 0);
        assert_eq!((own.kind, own.value), (crate::game::commands::SUBACTION_CONJURE, 0.0));
    }

    /// A kind that keeps no bar, finding a partway record, only sets the held byte (0x007A7390): kind and value stand. That
    /// is so even when the record is its own kind's, as the test is the list, not the kind it holds.
    #[test]
    fn execute_holds_a_partway_record_for_a_kind_that_keeps_no_bar() {
        for holder in [
            crate::game::commands::SUBACTION_CONJURE,
            crate::game::commands::SUBACTION_ANIMATION,
        ] {
            for kind in [
                crate::game::commands::SUBACTION_ANIMATION,
                crate::game::commands::SUBACTION_CAST,
                crate::game::commands::SUBACTION_PENDING,
            ] {
                let mut bar = SubActionProgress {
                    kind: holder,
                    value: 0.25,
                    held: false,
                };
                bar.begin(kind, 0);
                assert_eq!(
                    bar,
                    SubActionProgress {
                        kind: holder,
                        value: 0.25,
                        held: true
                    },
                    "holder {holder} kind {kind}"
                );
            }
        }
    }

    /// Taking the record sets it with `SetValue(0.0)` (0x007A73A0), and 0 is a value `SetValue` (0x0069F8D0) leaves the held
    /// byte for: a held byte stands through the take.
    #[test]
    fn execute_taking_a_record_keeps_its_held_byte() {
        let mut empty = SubActionProgress {
            kind: crate::game::commands::SUBACTION_CONJURE,
            value: 0.0,
            held: true,
        };
        empty.begin(crate::game::commands::SUBACTION_ANIMATION, 0);
        assert_eq!(
            (empty.kind, empty.value, empty.held),
            (crate::game::commands::SUBACTION_ANIMATION, 0.0, true)
        );
        let mut partway = SubActionProgress {
            kind: crate::game::commands::SUBACTION_ANIMATION,
            value: 0.5,
            held: true,
        };
        partway.begin(crate::game::commands::SUBACTION_CONJURE, 0);
        assert_eq!(
            (partway.kind, partway.value, partway.held),
            (crate::game::commands::SUBACTION_CONJURE, 0.0, true)
        );
    }

    /// After the step a conjure stores its answer (`StoreProgress` 0x007A3130): its own progress going on (0), full done (1),
    /// empty for any other answer.
    #[test]
    fn execute_stores_a_conjures_answer_after_its_step() {
        let conjure = crate::game::commands::SUBACTION_CONJURE;
        for (result, want) in [(0, 0.4), (1, 1.0), (-1, 0.0), (2, 0.0), (-7, 0.0)] {
            let mut bar = SubActionProgress::default();
            bar.begin(conjure, 0);
            bar.end(conjure, 400, 1000, result);
            assert_eq!(bar.kind, conjure);
            assert!((bar.value - want).abs() < 1e-6, "result {result}");
        }
    }

    /// A kind that keeps no bar stores nothing after its step (0x007A73CE): the record is as its begin left it.
    #[test]
    fn execute_stores_nothing_for_a_kind_that_keeps_no_bar() {
        for kind in [
            crate::game::commands::SUBACTION_ANIMATION,
            crate::game::commands::SUBACTION_CAST,
            crate::game::commands::SUBACTION_PENDING,
        ] {
            for result in [0, 1, -1] {
                let record = SubActionProgress {
                    kind: crate::game::commands::SUBACTION_CONJURE,
                    value: 0.25,
                    held: true,
                };
                let mut bar = record;
                bar.end(kind, 500, 1000, result);
                assert_eq!(bar, record, "kind {kind} result {result}");
            }
        }
    }

    /// The stored value clears the held byte only when it is neither 0 nor 1 (`SetValue` 0x0069F8D0): partway clears it, a
    /// value past the length clamps to full but still clears it, and done or failed leaves it.
    #[test]
    fn execute_store_clears_the_held_byte_only_for_a_value_strictly_between() {
        let conjure = crate::game::commands::SUBACTION_CONJURE;
        let held = SubActionProgress {
            kind: conjure,
            value: 0.5,
            held: true,
        };
        for (spent, result, cleared) in [
            (500, 0, true),
            (2000, 0, true),
            (500, 1, false),
            (500, -1, false),
            (0, 0, false),
        ] {
            let mut bar = held;
            bar.end(conjure, spent, 1000, result);
            assert_eq!(bar.held, !cleared, "spent {spent} result {result}");
        }
    }

    /// A conjure begun after a held animation step takes the bar, and its first stored partway value releases the hold:
    /// begin and store together over a creature's record (0x007A7300 around 0x007A3130).
    #[test]
    fn execute_a_conjure_after_a_held_step_takes_and_releases_the_bar() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        let conjure = crate::game::commands::SUBACTION_CONJURE;
        sub_action_begin(&mut w, c, conjure, 0);
        sub_action_end(&mut w, c, conjure, 700, 1000, 0);
        sub_action_begin(&mut w, c, crate::game::commands::SUBACTION_ANIMATION, 0);
        sub_action_end(&mut w, c, crate::game::commands::SUBACTION_ANIMATION, 100, 1000, 0);
        assert!(w.progress(c).unwrap().held);
        sub_action_begin(&mut w, c, conjure, 0);
        assert_eq!(
            *w.progress(c).unwrap(),
            SubActionProgress {
                kind: conjure,
                value: 0.0,
                held: true
            }
        );
        sub_action_end(&mut w, c, conjure, 200, 1000, 0);
        let p = *w.progress(c).unwrap();
        assert!((p.value - 0.2).abs() < 1e-6);
        assert!(!p.held);
    }

    /// A world with one creature standing at (4, 5, 0), its model posed with the nodes given.
    fn target_with_nodes(nodes: Vec<(i32, Vec3)>) -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let t = w.add(ObjectType::Creature, "t", "", area, Vec3::new(4.0, 5.0, 0.0));
        w.model_state_mut(t).unwrap().posed.crust_nodes = nodes;
        (w, t)
    }

    /// With no target (+0x4C0 -1) the projectile flies to the point it keeps, though objects stand about (0x007E7151).
    #[test]
    fn get_destination_with_no_target_is_the_kept_point() {
        let (w, _) = target_with_nodes(vec![(1, Vec3::new(4.0, 5.0, 1.2))]);
        let point = Vec3::new(7.0, 8.0, 0.5);
        let mut hook = 3;
        assert_eq!(
            get_destination(&w, crate::scripting::value::OBJECT_INVALID, &mut hook, point),
            point
        );
        assert_eq!(hook, 3);
    }

    /// A target whose model has the projectile's own hook is aimed at that node, not its feet nor hook 1 (0x007E6F38).
    #[test]
    fn get_destination_aims_at_the_projectiles_own_hook_node() {
        let own = Vec3::new(4.0, 5.0, 1.6);
        let (w, t) = target_with_nodes(vec![(FALLBACK_TARGET_HOOK as i32, Vec3::new(4.0, 5.0, 1.2)), (3, own)]);
        let mut hook = 3;
        assert_eq!(get_destination(&w, t, &mut hook, Vec3::ZERO), own);
        assert_eq!(hook, 3);
    }

    /// A model without the projectile's hook is aimed at its CrustHook1, and the projectile keeps hook 1 from then on
    /// (0x007E6F4A): a later read asks for hook 1 first, though the model now has the old hook.
    #[test]
    fn get_destination_falls_back_to_hook_one_for_good() {
        let one = Vec3::new(4.0, 5.0, 1.2);
        let (mut w, t) = target_with_nodes(vec![(FALLBACK_TARGET_HOOK as i32, one)]);
        let mut hook = 3;
        assert_eq!(get_destination(&w, t, &mut hook, Vec3::ZERO), one);
        assert_eq!(hook, FALLBACK_TARGET_HOOK);
        w.model_state_mut(t)
            .unwrap()
            .posed
            .crust_nodes
            .push((3, Vec3::new(4.0, 5.0, 1.6)));
        assert_eq!(get_destination(&w, t, &mut hook, Vec3::ZERO), one);
        // A script's projectile is made with hook 0 (0x007E8522), which no model has: it too falls to hook 1.
        let mut zero = 0;
        assert_eq!(get_destination(&w, t, &mut zero, Vec3::ZERO), one);
        assert_eq!(zero, FALLBACK_TARGET_HOOK);
    }

    /// A target with no hook node found is aimed at its position (0x007E71AA): no model posed, or a model with neither the
    /// projectile's hook nor hook 1. Not the kept point.
    #[test]
    fn get_destination_without_a_hook_node_is_the_targets_position() {
        let feet = Vec3::new(4.0, 5.0, 0.0);
        let kept = Vec3::new(9.0, 9.0, 9.0);
        let (w, t) = target_with_nodes(Vec::new());
        let mut hook = 3;
        assert_eq!(get_destination(&w, t, &mut hook, kept), feet);
        assert_eq!(hook, 3, "no model: the hook is left (0x007E6F29, 0x007E6F34)");
        let (w, t) = target_with_nodes(vec![(7, Vec3::new(4.0, 5.0, 2.0))]);
        assert_eq!(get_destination(&w, t, &mut hook, kept), feet);
        assert_eq!(
            hook, FALLBACK_TARGET_HOOK,
            "the store is made before hook 1 is looked for (0x007E6F4A)"
        );
    }

    /// A target that has gone leaves the projectile flying to the point it keeps (0x007E71A8).
    #[test]
    fn get_destination_of_a_gone_target_is_the_kept_point() {
        let (mut w, t) = target_with_nodes(vec![(FALLBACK_TARGET_HOOK as i32, Vec3::new(4.0, 5.0, 1.2))]);
        w.destroy(t);
        let kept = Vec3::new(9.0, 8.0, 0.0);
        let mut hook = 3;
        assert_eq!(get_destination(&w, t, &mut hook, kept), kept);
        assert_eq!(hook, 3);
    }

    /// Each read finds the target where it is now: a target that moves is followed, by its node and by its feet.
    #[test]
    fn get_destination_follows_a_moving_target() {
        let (mut w, t) = target_with_nodes(Vec::new());
        let mut hook = FALLBACK_TARGET_HOOK;
        assert_eq!(get_destination(&w, t, &mut hook, Vec3::ZERO), Vec3::new(4.0, 5.0, 0.0));
        w.place_mut(t).unwrap().position = Vec3::new(6.0, 5.0, 0.0);
        assert_eq!(get_destination(&w, t, &mut hook, Vec3::ZERO), Vec3::new(6.0, 5.0, 0.0));
        w.model_state_mut(t).unwrap().posed.crust_nodes = vec![(FALLBACK_TARGET_HOOK as i32, Vec3::new(6.0, 5.0, 1.2))];
        assert_eq!(get_destination(&w, t, &mut hook, Vec3::ZERO), Vec3::new(6.0, 5.0, 1.2));
    }

    /// Fixture: a straight flight far faster than any step here needs.
    const FAST: crate::game::combat::ability::Flight = crate::game::combat::ability::Flight {
        initial: 100.0,
        acceleration: 0.0,
        min: 100.0,
        top: 100.0,
        simulation: false,
        mass: 0.0,
        static_collisions: false,
        dynamic_collisions: false,
        length: 0.0,
        width: 0.0,
    };

    /// A homing script projectile flies at its target's hook node, and keeps the hook its read fell back to
    /// (`fly_projectiles`, `UpdateFlying` 0x007E9170 reading `GetDestination` each frame).
    #[test]
    fn a_script_projectile_keeps_the_hook_its_destination_fell_back_to() {
        let (mut w, t) = target_with_nodes(vec![(FALLBACK_TARGET_HOOK as i32, Vec3::new(4.0, 5.0, 1.2))]);
        let area = w.place(t).unwrap().area;
        let p = w.add(ObjectType::Projectile, "", "", area, Vec3::ZERO);
        w.insert_part(
            p,
            crate::game::effects::projectiles::Projectile {
                kind: 1,
                point: Vec3::ZERO,
                target: t,
                crust: 0,
                hook: 0,
                wide_angle: false,
                event_target: crate::scripting::value::OBJECT_INVALID,
                owner: crate::scripting::value::OBJECT_INVALID,
                base_item: 0,
                phase: crate::game::effects::projectiles::Phase::Flying,
                impact: None,
                flight: Some(FAST),
                flying: crate::game::combat::projectile::Flying::new(Vec3::ZERO),
                hits: Vec::new(),
                last: 0.0,
                ..Default::default()
            },
        );
        // Its launch reads the destination and keeps the hook it fell back to; nothing moves.
        w.clock_mut().now = 1.0;
        crate::game::effects::projectiles::fly_projectiles(&mut w, &mut |_, _, _| None, &mut |_, _, _, _| Vec::new());
        assert_eq!(w.projectile(p).unwrap().hook, FALLBACK_TARGET_HOOK);
        // Its next step reaches the node, where it arrives.
        w.clock_mut().now = 2.0;
        let ended =
            crate::game::effects::projectiles::fly_projectiles(&mut w, &mut |_, _, _| None, &mut |_, _, _, _| {
                Vec::new()
            });
        let [(_, Some(arrived))] = &ended[..] else {
            panic!("one arrival: {ended:?}");
        };
        assert!(
            arrived.at.distance(Vec3::new(4.0, 5.0, 1.2)) < 0.011,
            "{:?}",
            arrived.at
        );
    }

    /// A step that is done fills the bar whatever time it spent (`StoreProgress` 0x007A3130: result 1, `SetValue(1.0)`), and a
    /// full value leaves the held byte as it was.
    #[test]
    fn a_done_step_stores_a_full_bar() {
        let conjure = crate::game::commands::SUBACTION_CONJURE;
        for (spent, length) in [(100, 1000), (0, 1000), (5000, 1000), (0, 0)] {
            let mut bar = SubActionProgress {
                kind: conjure,
                value: 0.3,
                held: true,
            };
            bar.end(conjure, spent, length, 1);
            assert_eq!(bar.value, 1.0, "spent {spent} of {length}");
            assert!(bar.held, "spent {spent} of {length}");
        }
    }

    /// Any result but 0 and 1 is a failure and empties the bar, its time spent ignored (`SetValue(0.0)`); an empty value leaves
    /// the held byte as it was.
    #[test]
    fn a_failed_step_stores_an_empty_bar() {
        let conjure = crate::game::commands::SUBACTION_CONJURE;
        for result in [-1, 2, 3, i32::MIN] {
            let mut bar = SubActionProgress {
                kind: conjure,
                value: 0.7,
                held: true,
            };
            bar.end(conjure, 700, 1000, result);
            assert_eq!(bar.value, 0.0, "result {result}");
            assert!(bar.held, "result {result}");
        }
    }

    /// Storing the progress touches only the value and the held byte: the kind the bar shows is left as it was, though the
    /// step that stores is a conjure's and the bar is another's.
    #[test]
    fn storing_progress_keeps_the_bars_kind() {
        let conjure = crate::game::commands::SUBACTION_CONJURE;
        let other = crate::game::commands::SUBACTION_ANIMATION;
        for result in [0, 1, -1] {
            let mut bar = SubActionProgress {
                kind: other,
                value: 0.5,
                held: false,
            };
            bar.end(conjure, 200, 1000, result);
            assert_eq!(bar.kind, other, "result {result}");
        }
    }

    /// Fixture: the progress an object is given.
    const GIVEN: f32 = 0.5;

    /// When an object is made its sub-action progress shall be zeroed; a value it is given shall be found by the
    /// object's id, on the object's own entity and in a world the object is moved into; once the object is destroyed
    /// its id shall find none.
    #[test]
    fn an_objects_sub_action_progress_is_found_by_its_id_until_it_is_gone() {
        let mut made = World::default();
        let p = made.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "",
            crate::scripting::value::OBJECT_INVALID,
            crate::math::Vec3::ZERO,
        );
        assert!(
            made.progress(p).is_some_and(|x| *x == SubActionProgress::default()),
            "made without it"
        );
        made.progress_mut(p).unwrap().set(GIVEN);
        let entity = made.entity_of(p).unwrap();
        assert!(
            made.ecs()
                .get::<SubActionProgress>(entity)
                .is_some_and(|x| x.value == GIVEN),
            "on its entity"
        );
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let w = made.move_into(&mut ecs);
        assert!(
            w.progress(p).is_some_and(|x| x.value == GIVEN),
            "moved in with the object"
        );
        w.destroy(p);
        assert!(w.progress(p).is_none(), "gone with the object");
    }
}
