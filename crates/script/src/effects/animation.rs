//! An effect's animation: its priority, the one a creature shows on top, and the execute-effect command that plays it.

use super::{DURATION_DEATH, DURATION_INSTANT, DURATION_TEMPORARY, EffectData, LAST_NATIVE, TABLE_EFFECTS};
use crate::commands::EXECUTE_EFFECT;
use crate::vm::functions::Functions;
use crate::vm::value::OBJECT_INVALID;
use crate::world::{ObjectType, World};

/// EFFECT_TYPE_PARALYZE, a native type: its handler (0x007A05B0) sets the effect's priority (+0x38) to 998 and its flags
/// (+0x3C) to 0xFF (DAOLib dev/ANIMATION.md, "Paralysis plays no clip").
pub(super) const TYPE_PARALYZE: i32 = 8;
const PARALYZE_PRIORITY: i32 = 998;
/// `CGameEffect::GetAnimationPriority` (0x00A65380) for duration type 6.
const DEATH_PRIORITY: i32 = 999;
/// commands.gda's AddBehavior 2 (a hard clear), ExecuteEffect's row (AddBehavior and AddBehaviorSelf both 2).
const ADD_HARD_CLEAR: i32 = 2;

/// An effect's animation priority, `CGameEffect::GetAnimationPriority` (0x00A65380): 999 for duration type 6 (DEATH); 0 for
/// a type of 12 and up with no animation (+0x34); else its +0x38, which the constructor (0x00A650C0) copies from effects.gda's
/// `Priority` and the native types' handlers may set: paralysis 998 (0x007A05B0), the death 999. The other handlers (types 1, 2,
/// 4, 5, 6, 9, 10, 11) write none (read: 0x007A1820's table and each handler), so a native type has its row's, which is 0
/// but for the death's and the paralysis's.
pub fn animation_priority(data: Option<&dyn crate::world::game::Data>, e: &EffectData) -> i32 {
    if e.duration_type == DURATION_DEATH {
        return DEATH_PRIORITY;
    }
    if e.kind == TYPE_PARALYZE {
        return PARALYZE_PRIORITY;
    }
    if e.kind > LAST_NATIVE && e.animation == 0 {
        return 0;
    }
    data.and_then(|d| d.m2da_int(TABLE_EFFECTS, "Priority", e.kind, ""))
        .unwrap_or(0)
}

/// The creature's top effect as its `EffectList` keeps it (at creature +0x158, 0x004621C0): the effect of the highest
/// animation priority above 0, the latest of equals (`EffectList::FindTopAnimationEffect` 0xA64640 scans from the back and
/// keeps the first it met; a new effect takes the top at a priority no lower). Which effects that list holds is not read inferred.
pub fn top_animation_effect<'a>(
    data: Option<&dyn crate::world::game::Data>,
    o: &'a crate::world::Object,
) -> Option<&'a EffectData> {
    let mut top: Option<(&EffectData, i32)> = None;
    for e in o.effects.iter().filter(|e| !e.invalid) {
        let p = animation_priority(data, e);
        if p > 0 && top.is_none_or(|(_, q)| p >= q) {
            top = Some((e, p));
        }
    }
    top.map(|(e, _)| e)
}

/// Whether the object has an ExecuteEffect current or queued (0x0073C650(0x20)).
fn has_execute_effect(o: &crate::world::Object) -> bool {
    o.current
        .iter()
        .chain(o.commands.iter())
        .any(|c| c.kind == EXECUTE_EFFECT)
}

/// `CCObject::QueueExecuteEffect` (0x00695F20), which tests nothing itself: the data filled only for an INSTANT effect
/// (0x00695F71: int 1 the animation, int 2 the priority, object 1 the creator), then `QueueNewCommand(0x20, data, 1, 1, 0, -1,
/// 1)` (0x0073D000): in front, static, by commands.gda's add behaviour 2 (`ClearAllCommands(1, 0)` first). Its callers are
/// slot 0x1C (`Functions::execute_effect`), `CCCreature::Update` ([`update_execute_effect`]) and 0x006978F0 (ID 14155),
/// whose own callers are not traced.
fn queue_execute_effect(world: &mut World, data: Option<&dyn crate::world::game::Data>, target: u32, e: &EffectData) {
    let mut command = crate::commands::CommandData {
        kind: EXECUTE_EFFECT,
        is_static: true,
        ..crate::commands::CommandData::default()
    };
    if e.duration_type == DURATION_INSTANT {
        command.ints = vec![0, e.animation, animation_priority(data, e)];
        command.objects = vec![OBJECT_INVALID, e.creator];
    }
    crate::commands::queue::queue_command_front(world, target, command, ADD_HARD_CLEAR);
}

/// `CCCreature::Update`'s own queuing (0x006BE6FF-0x006BE720; read by lib-agent-2, DAOLib 3d0afd0): a creature whose top
/// effect is valid (+0x48 == 0) and that has no ExecuteEffect current or queued gets one for it (0x00695F20). So a 32 ended
/// while its effect still stands (SetActive(FALSE)'s ClearAllCommands(1, 1)) comes back on the next update. The host calls
/// it each frame for each creature it updates. Whether queued.
pub fn update_execute_effect(world: &mut World, data: Option<&dyn crate::world::game::Data>, creature: u32) -> bool {
    let Some(o) = world.get(creature).filter(|o| o.kind == ObjectType::Creature) else {
        return false;
    };
    if has_execute_effect(o) {
        return false;
    }
    let Some(top) = top_animation_effect(data, o).cloned() else {
        return false;
    };
    queue_execute_effect(world, data, creature, &top);
    true
}

impl Functions<'_> {
    /// Whether the clip an animation row plays on a creature loops (`CCObject::IsAnimationLooping` 0x00695390): the clip node's own
    /// flag in the creature's tree where the host can say (`AnimBase::IsAnimationLooping`), else the table's `Type` bit 0
    /// (anim_combat's, then anim_base's: the exe's no-tree and clip-not-in-the-tree fallback, `AnimTypeHasFlag(row, 1)`).
    fn animation_loops(&self, creature: u32, row: i32) -> bool {
        const ANIM_BASE: i32 = 0;
        const ANIM_COMBAT: i32 = 104;
        let Some(data) = self.data else { return false };
        let node = self.world.get(creature).and_then(|o| {
            let gender = o.state.get("gender").copied().unwrap_or(1);
            data.clip_loops(o.appearance, gender, row)
        });
        node.unwrap_or_else(|| {
            data.m2da_int(ANIM_COMBAT, "Type", row, "")
                .or_else(|| data.m2da_int(ANIM_BASE, "Type", row, ""))
                .is_some_and(|t| t & 1 != 0)
        })
    }

    /// The holder's slot 0x1C, `CCObject::QueueEffectAnimation` (0x006977C0): an effect whose animation priority
    /// ([`animation_priority`]) is above 0 queues ExecuteEffect (`CCObject::QueueExecuteEffect` 0x00695F20) where the creature
    /// has none current or queued (0x0073C650(0x20)), or where the effect is INSTANT (+0x28 == 1) and ranks with or above the
    /// creature's top effect (creature +0x158 through 0x004621C0, compared at 0x006977E9-0x006977FA). An object with no
    /// effects list at +0xE8 queues nothing; that only a creature has one is taken inferred. QueueExecuteEffect fills the
    /// command's data only for an INSTANT effect (0x00695F71): int 1 its animation (0x00A53690), int 2 its priority, object 1
    /// its creator (+0x40). It queues by `QueueNewCommand(0x20, data, 1, 1, 0, -1, 1)` (0x0073D000): at the front, static,
    /// not the player's, by commands.gda's add behaviour (2), so `ClearAllCommands(1, 0)` first: the queued commands not
    /// static dropped silently, the one under way ended CLEARED unless static (DAOLib dev/COMBAT.md, "Queuing it clears the
    /// queue"). So an Overwhelm's caster, whose impact applies EFFECT_TYPE_OVERWHELMING to itself, ends its UseAbility
    /// COMMAND_FAILED_COMMAND_CLEARED, as vanilla's does.
    pub(super) fn execute_effect(&mut self, target: u32, e: &EffectData) {
        let priority = animation_priority(self.data, e);
        if priority <= 0 {
            return;
        }
        let Some(o) = self.world.get(target) else { return };
        if o.kind != ObjectType::Creature {
            return;
        }
        let outranks = e.duration_type == DURATION_INSTANT
            && top_animation_effect(self.data, o).is_some_and(|top| priority >= animation_priority(self.data, top));
        if has_execute_effect(o) && !outranks {
            return;
        }
        queue_execute_effect(self.world, self.data, target, e);
    }

    /// What the apply (0x007A0E30, at 0x007A11DC..0x007A1225, after the APPLY_EFFECT script has run; DAOLib dev/COMBAT.md, "An
    /// instant effect with an animation becomes temporary") does to an effect of a creature that shows an animation (its row's
    /// priority above 0): an INSTANT one becomes TEMPORARY, its duration the animation's clip in the target's own tree (the
    /// script's is ignored), and is dropped as invalid when the target already holds an effect of its type. Returns false for
    /// the dropped. A TEMPORARY effect is lengthened by its clip too, unless the clip loops (the script's 0.5 s knockdown played
    /// its get-up at 1.85 s in Eluvian: 0.5 + the human's 1.37; the test is [`Self::animation_loops`], 0x00695390; DAOLib
    /// ANIMATION.md, #132). Where the host gives no clip lengths the clip is 0.
    pub(super) fn animate_effect(&mut self, target: u32, e: &mut EffectData) -> bool {
        let Some(o) = self.world.get(target) else { return true };
        if o.kind != ObjectType::Creature || e.animation <= 0 {
            return true;
        }
        let priority = self
            .data
            .and_then(|d| d.m2da_int(TABLE_EFFECTS, "Priority", e.kind, ""))
            .unwrap_or(0);
        if priority <= 0 {
            return true;
        }
        let instant = e.duration_type == DURATION_INSTANT;
        let lengthened = e.duration_type == DURATION_TEMPORARY && !self.animation_loops(target, e.animation);
        if !instant && !lengthened {
            return true;
        }
        if instant && o.effects.iter().any(|x| x.kind == e.kind && !x.invalid) {
            return false;
        }
        let gender = o.state.get("gender").copied().unwrap_or(1);
        let clip = self
            .data
            .and_then(|d| d.animation_length(o.appearance, gender, e.animation))
            .unwrap_or(0.0);
        if instant {
            e.duration_type = DURATION_TEMPORARY;
            e.duration = clip;
        } else {
            e.duration += clip;
        }
        e.ends = Some(self.world.now + f64::from(e.duration));
        true
    }
}
