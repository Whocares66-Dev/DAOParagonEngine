//! Script functions of a creature in a fight (dev/plan.md, workstream 3): its health, mana and
//! stamina and its other properties, its threat table, what it perceives, its cooldowns and
//! abilities, its tactics, its weapons and its body. The fight itself is played by the host (attack.rs, ability.rs,
//! melee_ring.rs, aoe.rs, decay.rs and body_bag.rs are its rules); the functions here answer from that state.

use crate::math::{Quat, Vec3};
pub mod abilities;
pub mod ability;
pub mod aoe;
pub mod attack;
pub(crate) mod body_bag;
pub mod deathblow;
pub mod decay;
pub mod melee_ring;
pub mod modal;
pub mod perception;
pub mod projectile_manager;
pub(crate) mod script_commands;
pub mod tactics;
pub(crate) mod threat;

pub mod projectile;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::{BTreeMap, HashMap};
use tactics::Tactic;

use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

pub(crate) use crate::world::properties::{BASE, CURRENT, TOTAL};

/// script.ldf's `PROPERTY_DEPLETABLE_HEALTH` and `PROPERTY_DEPLETABLE_MANA_STAMINA` (a creature
/// has mana or stamina by its class, one property for both).
pub const HEALTH: i32 = 7;
pub const MANA_STAMINA: i32 = 8;
/// script.ldf's `EVENT_TYPE_MANA_STAM_DEPLETED`.
const MANA_STAM_DEPLETED: i32 = 64;

/// The int[] and object[] type bytes.
pub(crate) const INTS: u8 = 0x40;
pub(crate) const OBJECTS: u8 = 0x43;

/// A creature's cast record as `SetAbilityResult` fills it (the exe's 0x50-byte record behind
/// creature+0xB54: DAOLib dev/script_commands/spells_combat.md).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CastRecord {
    /// Its current command's int 0, the ability (+0).
    pub ability: i32,
    /// The target (+4): the current command's object 0 by `SetAbilityResult`, the effect's object 1 by an effect shown
    /// (`0x006A3B90`); ABILITY_CAST_IMPACT's object 2 and target field.
    pub target: u32,
    /// nResistanceCheckResult (+8), ABILITY_CAST_IMPACT's int 1.
    pub resistance: i32,
    /// The impacts' counter (+0xC): an animation's impact (`0x006AF430`) gives it as int 2 and then adds 1.
    pub hits: i32,
    /// The current command's vector 0 (+0x10), by `SetAbilityResult`: an animation's impact's location 0.
    pub point: Vec3,
    /// The current command's object 1, the item (+0x3C), by `SetAbilityResult`: an animation's impact's object 1 for an
    /// item ability.
    pub item: u32,
    /// nProjectileTarget (+0x40); what reads it is not read.
    pub projectile_target: i32,
}

impl CastRecord {
    /// The record as its constructor 0x00696690 and its reset 0x00695420 leave it: +0 0, +4 -1, +8 0x80000000, +0xC 1,
    /// +0x40 0 (the vector 0, the event string empty, the item +0x3C -1; spells_combat.md, "The record's defaults").
    pub const RESET: CastRecord = CastRecord {
        ability: 0,
        target: OBJECT_INVALID,
        resistance: i32::MIN,
        hits: 1,
        point: Vec3::ZERO,
        item: OBJECT_INVALID,
        projectile_target: 0,
    };
}

impl Default for CastRecord {
    fn default() -> Self {
        Self::RESET
    }
}

/// A cooldown under way, the cooldown manager's entry for an ability and its item's tag (`CooldownEntry`, written by
/// `CooldownManager::SetCooldown` 0x0071D630 and taken down by `CooldownManager::Tick` 0x0071C840).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cooldown {
    /// When it ends on the world's clock: the entry's remaining time (+0x24), which the tick takes the time off, kept as
    /// its end so a creature's clock moves it on ([`crate::world::properties::tick_cooldowns`]).
    pub end: f64,
    /// The time it was set to (+0x20, 0x0071D67F), which the fraction left is measured against.
    pub duration: f32,
}

impl Cooldown {
    /// Its remaining seconds at `now`, none below 0 (the tick's floor, 0x0071C88A).
    pub fn remaining(&self, now: f64) -> f64 {
        (self.end - now).max(0.0)
    }

    /// The fraction of it left at `now` (+0x34): 1.0 as it is set (0x0071D691), then each tick's remaining time over the
    /// duration where that is above 0, else 0 (`CooldownManager::Tick` 0x0071C8B0-0x0071C8DA).
    pub fn fraction(&self, now: f64) -> f32 {
        if 0.0 < self.duration {
            self.remaining(now) as f32 / self.duration
        } else {
            0.0
        }
    }
}

/// `CooldownManager::SetCooldown` (0x0071D630, reached from `CCCreatureStats::SetCooldown` 0x0071DCE0): the entry for the
/// ability and `tag` (`CooldownManager::Find` 0x0071C250, the tag without case) that is still on the creature's abilities'
/// list (`Contains` at 0x0071D656) is set cooling for `duration` seconds, a time under 0 taken as 0 (0x0071D66E: a NaN is
/// kept), its fraction left starting at 1.0; nothing without one. The list holds the ability's own entry, under an empty tag,
/// for a creature that has the ability, and the item ability's instance for its item's tag (`AddOrUpdateInstance` 0x0062D760,
/// [`crate::game::party::item_abilities`]); an ability taken away leaves its entry cooling but off that list (`Remove` 0x0071C7E0),
/// so it is not set again. An entry already cooling is set anew, not added twice (0x0071D6A9).
pub fn set_cooldown(world: &mut World, creature: u32, ability: i32, tag: &str, duration: f32) {
    let tag = tag.to_ascii_lowercase();
    let entry = match world.get(creature).filter(|c| c.kind == ObjectType::Creature) {
        Some(c) if tag.is_empty() => c.abilities.contains(&ability),
        Some(_) => world.party_state.item_abilities.get(&creature).is_some_and(|list| {
            list.iter()
                .any(|i| i.ability == ability && i.tag.eq_ignore_ascii_case(&tag))
        }),
        None => false,
    };
    if !entry {
        return;
    }
    let duration = if duration < 0.0 { 0.0 } else { duration };
    let end = world.now + f64::from(duration);
    if let Some(c) = world.get_mut(creature) {
        c.creature.cooldowns.insert((ability, tag), Cooldown { end, duration });
    }
}

/// `ScriptBackend::ForScript_GetRemainingCooldown(ability, tag)` (0x0071CE60): the creature's cooldown manager
/// (`CCCreatureStats::Cooldowns` 0x0071CA00, made on first asking, so never null) is searched for the entry under the
/// ability and `tag` (`CooldownManager::Find` 0x0071C250: the ability exactly, the tag without case, the active list and
/// then the cooling one), and its remaining time (+0x24, 0x0071CE7A) is the answer; 0 where there is none (0x0071CE85).
/// The script command (0x0066A280), `CanUseAbility` (0x0071D126) and `GetAbilityList`'s cooldown filter (0x0071DA35) ask it.
pub fn for_script_get_remaining_cooldown(creature: &CreatureData, ability: i32, tag: &str, now: f64) -> f64 {
    creature
        .cooldowns
        .get(&(ability, tag.to_ascii_lowercase()))
        .map_or(0.0, |c| c.remaining(now))
}

/// What a creature keeps of a fight and of its party life besides its properties.
#[derive(Clone, Debug, Default)]
pub struct CreatureData {
    /// Its attack target (the combat data's +4, what `GetAttackTarget` reads, 0x00655000): written when an attack command
    /// begins (the start, 0x00742FD0: the command's target, once it names an object; DAOLib
    /// dev/script_commands/commands.md) and put back to none on leaving combat (`CCCreature::SetCombatState`'s leave,
    /// 0x006ABBF0: DAOLib dev/ANIMATION.md). `GetAttackTarget` reads it at 0x00655063 (`[[creature+0xC60]+4]`). Written
    /// at UseAbility's start (0x00744204: `World::ability_target_written`); cleared by the combat record's method
    /// (0x007C3490, called from the creature's update; `[this+4] = -1` at 0x007C34B2 when the target is gone or dead:
    /// `World::validate_attack_targets`) and at UseAbility's end (0x00746D32: `World::ability_target_ended`). Nothing
    /// clears it at an attack's end: it stays through it, so an enemy between two swings still has its target (the AI's
    /// "being attacked by a melee attack" condition reads it).
    pub attack_target: Option<u32>,
    /// Its root motion's no-clip byte (+0x6A, `IsRootMotionLunging` 0x006A3CB0): set by a swing's lunge
    /// (`StartRootMotionLunge` 0x006A3C50, `crate::game::combat::attack::swing::swing_lunge`) and by the controller turned off
    /// (`DisableControllerCollision` 0x006A0DF0 at 0x006A0DFB, `crate::ai::movement::disable_controller_collision`), cleared by every command's end (`EndShared`,
    /// the animation's +0xE8..+0xEA). The host eases the place (creature/root_motion.rs).
    pub lunging: bool,
    /// The projectiles it made at "Projectile Load" and has not launched, and the look-at's loaded-shot byte (+0x0E): the
    /// object's queue at +0x158 (end_shared.rs).
    pub loaded: crate::game::end_shared::LoadedShots,
    /// Its threat table: each enemy, its stored threat (the entry's +4, the scripts') and its proximity term (+8, the
    /// engine's, `decay_threat`), the most hated (stored plus proximity) first (the AI's
    /// `GetThreatEnemy(oCreature, 0)`: "0 is the most hated"). The one home of both; readers add them.
    pub threat: Vec<(u32, f32, f32)>,
    /// Each ability's cooldown under way, by ability and its item's tag (lowercase).
    pub cooldowns: HashMap<(i32, String), Cooldown>,
    /// Its perception set (+0xC18, a `std::set<uint>`): ascending object ids, no duplicate (perception.rs, `TriggerPerception`).
    pub perceived: Vec<u32>,
    /// Where its model's crust nodes are, by `MMHNodeCrustHookID`, in the order the model has them (the first of an
    /// id is the node the engine finds, `0x00547D20`), in the game's space: the animated nodes' world positions as
    /// the host last placed them. The host writes them as it writes the creature's place; the melee rings 1 to 9
    /// are centred on them (melee_ring.rs, DAOLib dev/TURN_BASED.md).
    pub crust_nodes: Vec<(i32, Vec3)>,
    /// A placeable's use points (+0x698): where its model's use-point nodes stood, in the game's space, when the model was
    /// made (`CCPlaceable::CollectNodePoints` 0x00751EA0, [`crate::world::objects::placeables::collect_node_points`]),
    /// in the model's order. Nothing moves them after: a placeable moved since keeps the points of where it was made.
    pub use_points: Vec<Vec3>,
    /// What its rings' centres were last made from (`CCCreature::UpdateMeleeRingCentre` 0x006A3060 stores each ring's centre at
    /// the ring's +0..+0xC): the place, orientation and crust nodes as they stood then. The rings are placed from this, not the
    /// creature's place now ([`crate::game::combat::melee_ring`]); none until it is first made.
    pub ring_anchor: Option<crate::game::combat::melee_ring::RingAnchor>,
    /// The world rotation of each of [`Self::crust_nodes`] (x, y, z, w; the node's slot 0xC, as `GetModelEyePlacement` 0x006CA450
    /// reads the hook's), in the same order; empty where the host gave none (each is then no turn).
    pub crust_turns: Vec<Quat>,
    /// The model's own world rotation (the object's slot 0x10, which `GetModelEyePlacement` hands out as the eyes' orientation); none
    /// where the host gave none (no turn).
    pub model_turn: Option<Quat>,
    /// Where its model's node `Prop01` (the right hand) is and its world rotation (x, y, z, w), in the game's space, as the
    /// host last posed it: where a plain ranged attack's arrow is held, and the place and turn it leaves with (0x007E80E0,
    /// DAOLib dev/COMBAT.md:149, [`crate::game::combat::projectile::Flying::held_in`]); none where it has no such node.
    pub prop01: Option<(Vec3, Quat)>,
    /// How far its model's node `head` is above the model's own z, as the host last posed it (slot 0x1B0, 0x006A1A30 with 1;
    /// the attack's sight test raises each end by it, 0x0067C750); none with no model or no such node (then 1.75 m).
    pub head: Option<f32>,
    /// Where its model's node named "root" is, in the game's space (the node's slots 8 and 0xC asked with the identity: its world
    /// place and rotation (x, y, z, w) as the host last posed it), none with no model or no such node. The sync-align's record keeps
    /// the node (`UpdateRecord` 0x007C17C0's `FindRootNodeByName`) and `AdjustRootMotion` (0x007C1B70) reads its place.
    pub root_node: Option<(Vec3, Quat)>,
    /// The byte at creature +0xB80: seen by the party. Set when an active party member's `AddPerceived` (0x006B3240, the
    /// APPEAR path, 0x006B3291) takes this creature into its list; cleared when the controlled creature's update loses it
    /// (`UpdatePerception` 0x006B89B0, 0x006B8C2F), and at the creature's making (`InitMembers` 0x006B4070, 0x006B4163). The
    /// selection ring of a creature not in the party waits for it (`UpdateSelectionRing` 0x006AAC50).
    pub seen_by_party: bool,
    /// The byte at creature +0xA10, the cursor-targeted flag (`CCCreature::SetCursorTargeted` 0x006AAE00): set on the party's
    /// common attack target and cleared on the one before by `UpdateSelectedTargetMarker` (0x00712700,
    /// [`crate::gui::explore_target_marker::update_selected_target_marker`]); it holds between the explore updates. Its stats floaty
    /// (0x006A52CA) and its selection ring (0x006AAD8A) read it.
    pub cursor_targeted: bool,
    /// Those perceived whose hostility a change of group or of group hostility may have changed,
    /// to be announced again at the next perception update (the exe's pending list, +0xC28:
    /// DAOLib dev/script_commands/reaction.md).
    pub pending: Vec<u32>,
    /// How far it perceives newcomers, in metres; 0 for perception.rs's default (the engine's
    /// source of the value is not read). The host sets it.
    pub perception_range: f32,
    /// Its stealth countdown in milliseconds (+0xC38): armed to `STEALTH_CHECK_INTERVAL_MS` when it sees a stealthed
    /// hostile, counted down by each perception update (perception.rs). The stealth flag itself is the creature's
    /// state "stealth" and nothing else.
    pub stealth_countdown_ms: f32,
    /// Its tactics by index, how many it may have, its preset and the presets added it.
    pub tactics: BTreeMap<i32, Tactic>,
    pub num_tactics: i32,
    /// The preset in use as the exe keeps it: its type (0 none, 1 custom, 2 predefined), its index in the list of
    /// presets added, whether the rows were changed since (which makes GetTacticPresetID answer 0), and the custom
    /// presets' rows.
    pub tactic_preset_type: u8,
    pub tactic_preset_index: u8,
    pub tactic_dirty: bool,
    pub tactic_custom: Vec<Vec<Tactic>>,
    pub tactic_presets: Vec<i32>,
    /// #34: its party AI switched off (the tactics' `Enabled` false, +0x5C; party.rs's
    /// `party_ai`).
    pub party_ai_off: bool,
    /// The heraldry and material its appearance's slots hold, as its items wrote them (equip, unequip, `SetItemHeraldry`,
    /// `SetItemMaterialType`): [`SlotLooks`](crate::animation::character::SlotLooks). The model is drawn from them again
    /// when they change (`SetAppearance` 0x006C1400); a save keeps the heraldry list (GFF4 0x3FC6).
    pub slot_looks: crate::animation::character::SlotLooks,
    /// The appearance's decapitated byte (+0x5D): set by the animation event 0x1C (`CCCreature::OnDecapitateEvent` 0x006AAC20),
    /// kept by a save (0x3FC5: `SaveToStruct` 0x00748E90, `LoadFromStruct` 0x0074A890).
    pub decapitated: bool,
    /// The appearance's head-morph name (+0x1C8), as [`set_morph_name`](crate::animation::character::set_morph_name)
    /// cuts it: its template's HeadMorph (`CAppearance::ReadFromGff3` 0x00748AE0), a save's where that has one
    /// (`LoadFromStruct` 0x0074A890, 0x3FC8), "" once character creation resets the head (`ResetHead` 0x0074BA60). A
    /// save keeps it (`SaveToStruct` 0x00748E90).
    pub morph_name: String,
    /// Its portrait record's backdrop (`PortraitProperties` +0x6C, the float attribute `PortraitTint` of the record
    /// `CCCreature::InitMembers` 0x006B4070 makes for every creature) where `GUIPaperdoll::SetPortraitBackground`
    /// (0x007FF450, [`crate::game_modes::chargen::gui_paperdoll::set_portrait_background`]) has written it; none: as its portrait renderer's making
    /// left it (`PortraitRenderer::ReadPortraitRow` 0x007F3740: its portraits row's, 1 for the hero).
    pub portrait_background: Option<f32>,
    /// Its appearance before `SetAppearanceType` changed it.
    pub original_appearance: Option<i32>,
    /// The appearance row its animation base was built for: the row it had when `SetAppearanceType` first met it, kept
    /// through every later change (the base is made once, and its kind byte +0x10 only by the constructors, so a hero keeps
    /// the kinds of a humanoid after it becomes a bear; DAOLib dev/CHARACTERS.md "A creature's kind mask"). It is not
    /// `original_appearance`, which `bSetAsOriginal` moves.
    pub first_appearance: Option<i32>,
    /// Its heartbeat's interval in seconds, while it beats (`InitHeartbeat`, +0xC98); the update raises
    /// EVENT_TYPE_HEARTBEAT2 ([`crate::game::creature_update::raise_update_events`]).
    pub heartbeat: Option<f32>,
    /// The update's own timers: the heartbeat's and the roam check's.
    pub timers: crate::game::creature_update::UpdateTimers,
    /// Its class list (+0x544, `ClassRank`s: the class at +0x58, the rank at +0x68), in its order: a save's
    /// (SavegameCreatureClassRankList) as loaded, then as `SetClassRank` changes it (creature.rs). The first entry of a class
    /// answers for it.
    pub class_ranks: Vec<(i32, i32)>,
    /// Its attack's record: the swing's results, times and damage effects (attack.rs).
    pub attack: crate::game::combat::attack::combat_data::AttackRecord,
    /// Its weapons' trails as `EnableWeaponTrail` last set them (0x006A01B0 keeps the flag at +0xB6D and switches the
    /// trails of its main and off hand weapons, 0x00A676F0); the host draws them (trails.rs).
    pub weapon_trail: bool,
    /// The milliseconds counted toward its next regeneration step (properties.rs).
    pub regenerate_ms: f32,
    /// Its cast record, as `SetAbilityResult` last filled it: the record exists from the creature's construction
    /// (0x00696690), in its reset state until something fills it ([`CastRecord::RESET`]).
    pub cast: CastRecord,
    /// Its modal (sustained) abilities switched on, as `Engine_SetModalAbilityGUI` set them
    /// (effect_upkeep_h's upkeep effect does on its apply and its removal); read by
    /// `IsModalAbilityActive`. In the order they were switched on, which the modal checks walk (0x0071DEE0).
    pub modal: Vec<i32>,
    /// The blend-tree changes its modal abilities asked for and the host has not played (`Engine_SetModalAbilityGUI`
    /// 0x0071DA90 and `SwitchModalAbilityOff` 0x006B9970): the host drains it.
    pub blend_tree_changes: Vec<crate::game::combat::modal::BlendTreeChange>,
    /// What the interface is to be told of its modal abilities (`SetAbilityGuiAttribute` from 0x0071DA90): the last value
    /// per ability, kept as the instance's Status is (the HUD's quickbar reads it, `ability_status`): [`AbilityGuiAttribute`](crate::game::combat::modal::AbilityGuiAttribute).
    pub ability_gui: Vec<crate::game::combat::modal::AbilityGuiAttribute>,
    /// `AbilityUpkeepCost` (creature+0x754, value +0x760): the sum of float 0 of the held upkeep effects (0x3F8), which the
    /// effects manager hands holder slot 0x80 (0x0069EB40) after an apply or removal of one (0x007A11BD, 0x007A0A57). The
    /// scripts pass each cost negative. Not saved; 0 after a load.
    pub ability_upkeep_cost: f32,
    /// Its movement controller's speed multiplier (`MovementController` +0xD4, creature +0xB04), the product of its movement
    /// rate effects: written through the effects holder's slot 0x58 (`CCCreature::SetMovementSpeedMultiplier` 0x006A3700:
    /// `FSTP [ECX + 0xA94]` with ECX the holder's base at creature +0x70) and multiplied into the speed the controller
    /// wants (`MovementController::GetSpeed` 0x00A63120, at 0x00A6319D; `crate::ai::movement::get_speed`). None until an
    /// effect writes it: the controller's own 1.0 ([`crate::ai::movement::SPEED_MULTIPLIER_INITIAL`]).
    pub speed_multiplier: Option<f32>,
    /// The passives applied to its property modifiers, by ability, what each added
    /// (properties.rs, `sync_passives`).
    pub passives: BTreeMap<i32, Vec<(i32, f32)>>,
    /// How many of its abilities want each animation tree (the stats' `animationTrees` map, name to count, kept for every
    /// ability it holds, an empty name too): the first to come asks the tree applied, the last to go asks it removed.
    pub tree_counts: HashMap<String, i32>,
    /// The `ApplyAnimationTree` calls that asked for, in order, which the host has not played (`AddAbility` 0x0071EAC0 kind 0,
    /// `RemoveAbility` 0x0071EF00 kind 2); the host drains it. Nothing in Paragon plays them yet.
    pub tree_orders: Vec<crate::world::properties::TreeOrder>,
    /// The trees applied as temporary (the creature's list at +0xCA0, which `ApplyAnimationTree` 0x006B5B30 adds a name to where
    /// its flag is set, `FUN_0054b380` for kinds 0 and 1): what `RemoveTemporaryAnimationTrees` (0x006B5D00) takes off again
    /// ([`World::remove_temporary_animation_trees`](crate::world::World::remove_temporary_animation_trees)). A deathblow's lent tree is one.
    pub temporary_trees: Vec<String>,
    /// `ApplyWieldModelTrees` (0x006B78D0) asked the body overlay's slot 0 (`SetBodyOverlayWeightSlot0(0.05)`, for an item whose
    /// EquippableSlots has bit 0x10) and the host has not yet asked it; the host takes it.
    pub wield_overlay_ask: bool,
    /// Of those, the abilities whose passive is applied only for a weapon condition (a conditional row of passive_abilities,
    /// which gives nothing for 0xFF): a save writes the modifiers without them (properties.rs, `save_to_struct`).
    pub conditional_passives: std::collections::BTreeSet<i32>,
    /// The weapon condition its conditional passives were last applied for (the stats' +0x1B8:
    /// 1 one weapon, 2 weapon and shield, 4 two-handed, 8 dual melee, 16 ranged or staff, 0xFF
    /// none; properties.rs, `passive_condition`); `None` before the first equip or unequip stands
    /// for the 0xFF the stats' constructor stores (0x0071E940, `mov [esi+0x1b8],0xff` at 0x0071EA8F).
    pub passive_condition: Option<i32>,
    /// Whether `ScaleEquippedItems` has scaled its items (the exe's ItemsScaled, +0xCC4, saved as
    /// SavegameCreatureItemsScaled): a later call with level 0 does nothing (items.rs).
    pub items_scaled: bool,
    /// The corpse decay's state (decay.rs): the milliseconds since death (+0xC88), whether a delay was
    /// set (+0xC8C), whether the decay step has run (+0x794), and the fade's alpha (+0x190) while it runs.
    pub decay: crate::game::combat::decay::CorpseDecay,
    /// Its pool reference (`CCCreature` +0xB60, `CreaturePoolRef`): the area pool it belongs to and whether it may be taken
    /// (world/pool.rs).
    pub pool: Option<crate::world::pool::PoolRef>,
    /// The areas of effect and triggers it stands in (+0xBA8, a `std::vector<unsigned int>`, one record for both): set by
    /// its own crossings (0x006AE100) and by an area of effect's scan (0x007E5950) (aoe.rs); what `IsInAOE` (0x006AE2B0)
    /// and `GetCreaturesInAOE` (0x007E5E60) read.
    pub regions: Vec<u32>,
    /// The ability headers collapsed in its skills' list (`MinimizedAbilityHeaderList` +0x70C, the save's
    /// SavegameCreatureMinimizedSkillHeaderList 16471, read at 0x006BF309 and written at 0x006B2C72), each header a
    /// `short` cell: `HandleMessage_HideAbilityHeaderMessage` (0x006B75B0) adds one, and
    /// `HandleMessage_ShowAbilityHeaderMessage` (0x006B0980) takes it out.
    pub minimized_skill_headers: Vec<i16>,
    /// The same for every other ability type (`MinimizedAbilityHeaderList` +0x728, the save's 16472).
    pub minimized_talent_headers: Vec<i16>,
}

/// The state key of a creature whose current command is conjuring an ability (the first sub-action of type 7, which
/// `ForScript_IsConjuring` 0x0073C7B0 reports to IsConjuring 0x00659CC0). The host files it as a cast enters and leaves
/// its conjure ([`set_conjuring`]); the cast itself is the host's (`Casting`), out of the script world's reach.
pub(crate) const CONJURING: &str = "conjuring";

/// `CCCreature::SetHealth` (0x006AB5B0, the creature's slot +0x12C, which `SetMaxHealth` 0x0065A330 calls): the health
/// property's own `SetCurrent` (virtual slot +0x2C, called at 0x006AB612, `CreaturePropertyDepletable::SetCurrent` 0x0079C8D0: the
/// value clamped to the property's minimum and its total), not `CCCreatureStats::SetCurrent`, so `NotifyPropertyChanged` is not
/// called and `OnHealthChanged` does not run: a health set to 0 this way is not a death. `SetMaxHealth` calls the slot at 0x0065A388.
pub(crate) fn set_health(world: &mut World, rows: &crate::world::properties::Rows, o: u32, value: i32) {
    if let Some(x) = world.get_mut(o) {
        crate::world::properties::set(rows, x, HEALTH, crate::world::properties::CURRENT, value as f32);
    }
}

/// Files the ability a creature's use is conjuring (none where it is not), for IsConjuring (731) and for the quickbar's
/// `CanUseAbility` (its last test, 0x0071D15D: the ability being conjured is refused).
pub fn set_conjuring(world: &mut World, o: u32, conjuring: Option<i32>) {
    if let Some(c) = world.get_mut(o).filter(|c| c.kind == ObjectType::Creature) {
        match conjuring {
            Some(ability) => c.state.insert(CONJURING, ability),
            None => c.state.remove(CONJURING),
        };
    }
}

/// The ability a creature's use is conjuring, as the host filed it ([`set_conjuring`]).
pub(crate) fn conjuring(world: &World, o: u32) -> Option<i32> {
    world.get(o)?.state.get(CONJURING).copied().filter(|a| *a != 0)
}

/// An object's property of a value type, as `GetCreatureProperty` answers it, without
/// properties.gda's rows at hand (properties.rs's stand-ins), for tests; the script functions
/// have the rows (`Functions::property`).
#[cfg(test)]
pub(crate) fn property(o: &crate::world::state::object::Object, property: i32, kind: i32) -> f32 {
    crate::world::properties::get(&crate::world::properties::Rows::new(), o, property, kind)
}

/// The use conditions' talk-table reasons as 0x0071C310 writes them through its third argument (DAOLib
/// dev/script_commands/abilities.md, CanUseConditionedAbility; dev/ABILITIES.md, "Why an ability is greyed").
pub const REASON_RANGED: i32 = 222_425;
pub const REASON_MELEE: i32 = 222_426;
pub const REASON_SHIELD: i32 = 222_427;
pub const REASON_DUAL: i32 = 315_522;
pub const REASON_TWO_HANDED: i32 = 378_484;
pub const REASON_APPEARANCE_GROUP: i32 = 383_166;
pub const REASON_MODE: i32 = 311_941;

/// Why a creature fails an ability's use conditions, as `ScriptBackend::ForScript_CanUseConditionedAbility` 0x0071C310
/// tests them, for CanUseConditionedAbility (819) and for `CanUseAbility` (`kCCCreatureStats_CanUseAbility`, its fourth
/// test; DAOLib dev/ABILITIES.md, "Why an ability is greyed"): those of abi_base's Conditions also in `asked`; none,
/// passed. The answer is whether they pass and the talk-table reason 0x0071C310 leaves written through its third argument
/// (abilities.md: 0x364D9 ranged 222425, 0x364DA melee, 0x364DB shield, 0x4D082 dual, 0x5C674 two-handed, 0x5D8BE group,
/// 0x5D8BF to 0x5D8C1 class, 0x4BE85 mode): a failure's own, and on a pass the reason of a weapon test that failed before a
/// later one passed (melee then shield with a shield and no weapon: 0x364DA; the exe writes each failure at once, 0x0071C41B,
/// 0x0071C43A, 0x0071C458, and nothing clears it), which `CanUseAbility` 0x0071CE90 keeps when its cooldown refuses.
///
/// The weapon bits (melee 0x1, shield 0x2, ranged 0x4, dual weapons 0x40, two-handed 0x80) by the active set's main and
/// off hand items' class (bitm_base `Type`, +0x6E0, ITEMS.md:517: 2 melee, 3 shield, 6 ranged; two-handed is
/// `EquippableSlots == 1`, 0x00A664C0): ranged a ranged main hand, deciding alone; melee a melee weapon in either hand or
/// an empty main hand; shield one in the off hand; dual a melee weapon in each; two-handed a two-handed melee weapon,
/// failing at once. The bits each overwrite one flag, so the last tested decides, with its reason (melee and shield give
/// shield's answer, as read; the order is the bits', abilities.md:8). So Pinning Shot (803, Conditions 4) without a bow
/// is refused by its own row, 222425. The appearance-group bit (0x100): Condition_AppGroup & the appearance row's group
/// (`CCCreatureAppearance::GetRestrictionGroup` 0x0071A210, row +0x9C) must be non-zero (the columns are apr_base's
/// AppearanceRestrictionGroup, which `AppearanceEntry::Load` reads by its hash 0x9274062D into +0x9C, and
/// abi_base's Condition_AppGroup by name [I: hash 0xC7E5BB24 is not matched to it]). The class bits (warrior 0x800, mage 0x200, rogue 0x400), when any is asked, need CurrentClass's
/// (property 27) bit, another class passing: a warrior (1) 0x800 (0x0071C536, 0x0071C540, else 0x5D8BF), a mage (2) 0x200
/// (0x0071C566, 0x0071C570, else 0x5D8C0), a rogue (3) 0x400 (0x0071C596, 0x0071C5A0, else 0x5D8C1). The mode bit (0x10): Condition_Mode, when non-zero,
/// must be in the creature's active modal abilities (the +0xF8 vector, `CCCreatureStats::HasActiveModalAbility`
/// 0x0066DD60 called at 0x0071C5F2). The tests in abilities.md's order: weapons, group (0x0071C4BA), class, mode
/// (0x0071C5BC). Behind the target (0x8) the exe does not test (the scripts do).
pub(crate) fn use_conditions(
    world: &World,
    data: Option<&dyn crate::world::game::Data>,
    rows: &crate::world::properties::Rows,
    o: u32,
    ability: i32,
    asked: i32,
) -> (bool, Option<i32>) {
    let column = |c: &str| data.and_then(|d| d.m2da_int(1, c, ability, "")).unwrap_or(0);
    let mask = column("Conditions") & asked;
    // The reason as the exe writes it through its third argument: each failed weapon test writes its own at once
    // (0x0071C41B, 0x0071C43A, 0x0071C458), and a later test that passes does not take it back.
    let mut written = None;
    if mask == 0 {
        return (true, written);
    }
    if mask & 0xC7 != 0 {
        let (main, off, two_handed) = crate::game::items::hand_types(world, data, o);
        let melee = |t: i32| t == 2;
        if mask & 0x4 != 0 {
            // Ranged decides alone (0x0071C3E0).
            if main != 6 {
                return (false, Some(REASON_RANGED));
            }
        } else {
            let mut passed = true;
            if mask & 0x1 != 0 {
                passed = melee(main) || melee(off) || main == 0;
                if !passed {
                    written = Some(REASON_MELEE);
                }
            }
            if mask & 0x2 != 0 {
                passed = off == 3;
                if !passed {
                    written = Some(REASON_SHIELD);
                }
            }
            if mask & 0x40 != 0 {
                // 0x0071C44A: the off hand a melee weapon; 0x0071C44E: the main hand of the off hand's type.
                passed = melee(off) && main == off;
                if !passed {
                    written = Some(REASON_DUAL);
                }
            }
            if mask & 0x80 != 0 {
                // 0x0071C467, 0x0071C47A: a two-handed melee main hand passes the weapons whatever the flag before it.
                if !(melee(main) && two_handed) {
                    return (false, Some(REASON_TWO_HANDED));
                }
                passed = true;
            }
            // 0x0071C4A4: the last flag decides.
            if !passed {
                return (false, written);
            }
        }
    }
    if mask & 0x100 != 0 {
        let group = world
            .get(o)
            .and_then(|c| data.and_then(|d| d.m2da_int(2, "AppearanceRestrictionGroup", c.appearance, "")))
            .unwrap_or(0);
        if column("Condition_AppGroup") & group == 0 {
            return (false, Some(REASON_APPEARANCE_GROUP));
        }
    }
    // The class bits (0x0071C310's 0xE00 block): the class is property 27's BASE (0x0071B010, slot 5); a warrior
    // (1) without 0x800 is refused 383167 (0x5D8BF), a mage (2) without 0x200 383168 (0x5D8C0), a rogue (3) without
    // 0x400 383169 (0x5D8C1); any other class passes.
    if mask & 0xE00 != 0 {
        let class = world
            .get(o)
            .map_or(0.0, |c| crate::world::properties::get(rows, c, 27, BASE)) as i32;
        if let Some(reason) = class_refusal(class, mask) {
            return (false, Some(reason));
        }
    }
    if mask & 0x10 != 0 {
        let mode = column("Condition_Mode");
        if mode != 0 && !world.get(o).is_some_and(|c| c.creature.modal.contains(&mode)) {
            return (false, Some(REASON_MODE));
        }
    }
    (true, written)
}

/// The class condition's refusal (`ForScript_CanUseConditionedAbility` 0x0071C310): the warrior's bit is 0x800, the
/// mage's 0x200, the rogue's 0x400, each refused with its own string; another class is never refused.
fn class_refusal(class: i32, mask: i32) -> Option<i32> {
    match class {
        1 if mask & 0x800 == 0 => Some(383_167),
        2 if mask & 0x200 == 0 => Some(383_168),
        3 if mask & 0x400 == 0 => Some(383_169),
        _ => None,
    }
}

/// The effect type `RemoveInnateType2Effects` (0x0069B830) removes on a revive (its matcher 0x00651810's value).
pub(crate) const INTERACTIVE_EFFECT_TYPE: i32 = 2;

/// `CCObject::RemoveInnateType2Effects` (0x0069B830): the object's valid innate effects of type 2 removed (matchers 0x00651810
/// = 2, 0x00695400 = 5, 0x006953E0 = 0).
pub(crate) fn remove_innate_type_2_effects(f: &mut Functions<'_>, o: u32) {
    let innate: Vec<i32> = f.world.get(o).map_or(Vec::new(), |x| {
        x.effects
            .valid()
            .filter(|e| e.kind == INTERACTIVE_EFFECT_TYPE && e.duration_type == crate::game::effects::DURATION_INNATE)
            .map(|e| e.id)
            .collect()
    });
    for id in innate {
        f.remove_effect(o, id);
    }
}

/// Whether `a` and `b` are hostile, as the exe's IsObjectHostile (0x0064B900, DAOLib
/// dev/script_commands/reaction.md) answers it: never unless both are creatures; of different
/// groups, where either has a reaction override (SetReactionOverride), hostile if either's is 1
/// exactly; else, and always within one group, their groups' hostility.
pub fn hostile_to(world: &World, a: u32, b: u32) -> bool {
    let (Some(x), Some(y)) = (world.get(a), world.get(b)) else {
        return false;
    };
    if x.kind != ObjectType::Creature || y.kind != ObjectType::Creature {
        return false;
    }
    let group = |o: &crate::world::state::object::Object| o.state.get("group").copied().unwrap_or(-1);
    let over = |o: &crate::world::state::object::Object| o.state.get("reaction_override").copied();
    let (gx, gy) = (group(x), group(y));
    if gx != gy && (over(x).is_some() || over(y).is_some()) {
        return over(x) == Some(1) || over(y) == Some(1);
    }
    world.hostile(gx, gy)
}

/// Whether a creature is hostile to a group, as `AIMaster::IsCreatureHostileToGroup` (0x0064B9E0) answers it: never to its
/// own group; else the matrix, and then, where the creature has a reaction override (SetReactionOverride), its value alone
/// (hostile only for 1). Unlike [`hostile_to`], the override beats the matrix whichever the other side. Its one caller,
/// `CCCreature::QueuePerceivedOfGroup` (0x006B8470's tail), writes the creature's cached IsHostile with it.
pub fn hostile_to_group(world: &World, group: i32, creature: u32) -> bool {
    let Some(c) = world.get(creature) else { return false };
    let own = c.state.get("group").copied().unwrap_or(-1);
    if group == own {
        return false;
    }
    match c.state.get("reaction_override") {
        Some(&v) => v == 1,
        None => world.hostile(group, own),
    }
}

impl Functions<'_> {
    /// An object's property as the engine answers it (properties.rs); 0 for no object.
    pub(crate) fn property(&mut self, o: u32, p: i32, kind: i32) -> Option<f32> {
        let rows = self.property_rows();
        if p >= crate::world::properties::PARTY_FIRST {
            return self
                .world
                .get(o)
                .map(|_| crate::world::properties::party_get(&rows, &self.world.party_properties, p, kind));
        }
        self.world
            .get(o)
            .map(|o| crate::world::properties::get(&rows, o, p, kind))
    }

    /// Sets an object's property as `SetCreatureProperty` does: its flag 1 (`PUSH 1` before `SetBase` 0x0071B230 at
    /// 0x0066994A, `SetCurrent` 0x0071B320 at 0x00669970 and `SetModifier` 0x0071B280 at 0x00669982), so a health that
    /// reaches 0 kills. The three `CCCreatureStats` setters work the same way. Each reads the property's own current
    /// before it writes (`CreatureProperties::GetCurrent`, 0x0071B292 in `SetModifier`), writes, and then hands that old
    /// value to `NotifyPropertyChanged` (0x0071B2BB) for the same property.
    pub(crate) fn set_property(&mut self, o: u32, p: i32, kind: i32, value: f32) {
        let rows = self.property_rows();
        if p >= crate::world::properties::PARTY_FIRST {
            if self.world.get(o).is_some() {
                crate::world::properties::party_set(&rows, &mut self.world.party_properties, p, kind, value);
            }
            return;
        }
        let old = self.property(o, p, crate::world::properties::CURRENT).unwrap_or(0.0);
        if let Some(x) = self.world.get_mut(o) {
            crate::world::properties::set(&rows, x, p, kind, value);
        }
        self.notify_property_changed(o, p, old, true);
    }

    /// `CCCreatureStats::NotifyPropertyChanged` (0x00719A00): `old` is property `p`'s current from before the write. Only a
    /// creature's stats notify (stats+0x5C, `TEST ECX, ECX; JZ` at 0x00719A03). Health (7) goes to `OnHealthChanged`
    /// (0x006BC4B0) and mana or stamina (8) to `OnManaStaminaChanged`; no other property notifies.
    ///
    /// `OnHealthChanged` compares the old float itself. The creature counts as alive before the write when `old` is
    /// strictly above 0 (FCOM, `TEST AH, 0x41; JNZ` at 0x006BC4DD), and as dead before it when `old` is at or below 0. A
    /// NaN goes down neither branch (0x006BC573, `JP` past both).
    pub(crate) fn notify_property_changed(&mut self, o: u32, p: i32, old: f32, flag: bool) {
        use std::cmp::Ordering::Greater;
        if !self.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature) {
            return;
        }
        match p {
            HEALTH => match old.partial_cmp(&0.0) {
                Some(Greater) => self.health_changed(o, false, flag),
                Some(_) => self.health_changed(o, true, flag),
                None => {}
            },
            MANA_STAMINA => self.mana_changed(o, p, old),
            _ => {}
        }
    }

    /// `CCCreature::OnManaStaminaChanged` (0x006AFB90, by `NotifyPropertyChanged` 0x00719A00 for property 8 only): the
    /// current was above 0 and is now at or below it, and the creature has EVENT_TYPE_MANA_STAM_DEPLETED (64, 0x40) enabled
    /// (`IsEventEnabled`): that event is queued through `AIMaster::AddEventDeltaTime` (0x0064ACE0), no delay, the creature its
    /// creator and target. Nothing else; a total that falls through the engine link does not notify. Only a creature's
    /// stats notify: `NotifyPropertyChanged` returns at once with no creature behind them (stats+0x5C, `TEST ECX, ECX; JZ`
    /// at 0x00719A03), so another object's property 8 raises nothing (the health's side is `creature_dead`'s own check).
    pub(crate) fn mana_changed(&mut self, o: u32, p: i32, old: f32) {
        use std::cmp::Ordering::Greater;
        // The old value strictly above 0 (FCOM, TEST AH,5 / JP at 0x006AFC21): a NaN compares unordered and goes no further.
        if p != MANA_STAMINA || old.partial_cmp(&0.0) != Some(Greater) {
            return;
        }
        if !self.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature) {
            return;
        }
        let Some(now) = self.property(o, MANA_STAMINA, crate::world::properties::CURRENT) else {
            return;
        };
        // The current at or below 0 (FCOMP, TEST AH,1 / JNZ at 0x006AFC30): above it, or a NaN (unordered sets C0), is not.
        if matches!(now.partial_cmp(&0.0), Some(Greater) | None)
            || crate::scripting::events::gated(&*self.world, o, MANA_STAM_DEPLETED)
        {
            return;
        }
        crate::game::creature_update::raise(self.world, o, MANA_STAM_DEPLETED, Vec::new());
    }

    /// Adds to an object's property as the engine's own callers do (the effects'): the health handler's flag 0. The
    /// passives' modifiers pass 1 (`apply_passive`), as an item's stats do (`ApplyItemStats` 0x0071B3C0, `add_stat_modifiers`).
    pub(crate) fn update_property(&mut self, o: u32, p: i32, kind: i32, delta: f32) {
        self.update_property_flagged(o, p, kind, delta, false);
    }

    /// `UpdateCreatureProperty` (0x006699C0): the same with the flag 1 (`PUSH 1` at 0x00669A61 before `AddModifier`
    /// 0x0071B2D0 for kind 4, at 0x00669A87 before `AddToCurrent` 0x0071B370 for kind 3; any other kind returns at
    /// 0x00669A57).
    ///
    /// `CCCreatureStats::AddModifier` (0x0071B2D0) and `AddToCurrent` (0x0071B370) work the same way. Each reads property
    /// `p`'s current (`CreatureProperties::GetCurrent`, 0x0071B2E2), adds to it (`CreatureProperties::AddModifier`
    /// 0x0071A800 or `AddCurrent` 0x0071A710), then hands the old current to `NotifyPropertyChanged(p, old, flag)`
    /// (0x0071B30B). Another kind reaches neither setter, so it neither writes nor notifies.
    pub(crate) fn update_property_flagged(&mut self, o: u32, p: i32, kind: i32, delta: f32, flag: bool) {
        use crate::world::properties::{CURRENT, MODIFIER};
        let rows = self.property_rows();
        if p >= crate::world::properties::PARTY_FIRST || !matches!(kind, CURRENT | MODIFIER) {
            // A simple property takes no update of a base or total, as the creature's own (properties::update).
            return;
        }
        let old = self.property(o, p, CURRENT).unwrap_or(0.0);
        if let Some(x) = self.world.get_mut(o) {
            crate::world::properties::update(&rows, x, p, kind, delta);
        }
        self.notify_property_changed(o, p, old, flag);
    }

    /// `CCCreature::OnHealthChanged` (0x006BC4B0), run by every write of a health's current (`NotifyPropertyChanged`
    /// 0x00719A00, from `SetCurrent` at 0x00719A25): `flag` is the writer's, `was_dead` the old float's side of 0 as the
    /// caller compared it. The new health is `GetHealth` (slot 0x120, 0x006BC4BE), the current truncated: `creature_dead`.
    /// - Old health above 0 and new at or below (0x006BC4EC): [`Self::creature_died`].
    /// - Old at or below 0 and new above (0x006BC586): [`Self::creature_revived`].
    /// - Neither (both alive, both dead): nothing (0x006BC662).
    ///
    /// A CCCreature method: anything else is not handled. `SetMaxHealth` (0x0065A330) is not a writer that arrives here: its
    /// slot's own `SetCurrent` does not notify ([`Self::set_health`]).
    pub(crate) fn health_changed(&mut self, o: u32, was_dead: bool, flag: bool) {
        if !self.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature) {
            return;
        }
        match (was_dead, self.world.creature_dead(o)) {
            (false, true) => self.creature_died(o, flag),
            (true, false) => self.creature_revived(o, flag),
            _ => {}
        }
    }

    /// The death branch of `OnHealthChanged` (0x006BC4EC to 0x006BC567), in the exe's order: with the flag and not immortal
    /// (slot 0x168, `IsImmortal` 0x006A3750, at 0x006BC503), `ApplyDeathEffect` (slot 0x50, 0x007A1A40, at 0x006BC512: a
    /// death effect of duration type 6, the creature its own creator, int 0 = 1); `ClearPerceptionList` (0x006B8D20, at
    /// 0x006BC516); for a party member (+0x4F8, 0x006BC521) the party's tracking again (`UpdateSurvival` 0x00631F30, at
    /// 0x006BC533); slot 0x1B8 with 0 (`SetGlow` 0x006A1B80 at 0x006BC544, black: the host's glow, drawn from state); and,
    /// unless a SimulateDeath effect is held (`HasSimulateDeath(0)` 0x0079FD80 at 0x006BC54D), slot 0x78
    /// (`SEffectsHolder_OnDeath` 0x006B3620, [`crate::game::effects::death::on_death`]).
    fn creature_died(&mut self, o: u32, flag: bool) {
        if flag && crate::world::creature::immortal::is_immortal(self.world, o) == 0 {
            self.apply_death_effect(o); // slot 0x50 at 0x006BC512
        }
        self.clear_perception_list(o); // CALL 0x006B8D20 at 0x006BC516
        if crate::game::party::membership::in_party(self.world, o) {
            self.refresh_survival(); // CALL 0x00631F30 at 0x006BC533
        }
        if !self
            .world
            .get(o)
            .is_some_and(crate::game::effects::death::has_simulate_death)
        {
            crate::game::effects::death::on_death(self.world, o); // slot 0x78 at 0x006BC561
        }
    }

    /// The revive branch of `OnHealthChanged` (0x006BC586 to 0x006BC65B), in the exe's order: the hard `ClearAllCommands(1, 0)`
    /// (0x0073C930 at 0x006BC58C: static commands survive, so the death's ExecuteEffect stays current); with the flag the death
    /// effects removed (slot 0x54, `RemoveDeathEffects` 0x007A0D30, at 0x006BC5A1: each effect of duration type 6, with its
    /// REMOVE_EFFECT); the dead time (+0xC88, decay.rs) back to 0 (0x006BC5A9); for a party member the party's tracking again
    /// (0x006BC5C5); with an area (slot 0xA0 at 0x006BC5D4) `RefreshTriggerMembership` (0x006B2F70 at 0x006BC5E4: the revived
    /// creature's regions found in the call; [`crate::game::combat::aoe::refresh_trigger_membership`] returns itself for no area);
    /// `CREATURE_SPAWN_DEAD` 1 made 0 (0x006BC60B, 0x006BC631); `CCObject::RemoveInnateType2Effects` (0x0069B830 at 0x006BC638,
    /// ID 14237: the valid innate effects of type 2, matchers 0x00651810 = 2, 0x00695400 = 5, 0x006953E0 = 0); and, unless a
    /// SimulateDeath effect is held (`HasSimulateDeath(0)` 0x0079FD80 at 0x006BC644), slot 0x7C (`OnRevive` 0x006B3690,
    /// [`crate::game::effects::death::on_revive`]: the look-at enabled and the AI level chosen again).
    fn creature_revived(&mut self, o: u32, flag: bool) {
        self.world.clear_all_commands_hard(o); // CALL 0x0073C930 at 0x006BC58C
        if flag {
            self.remove_death_effects(o); // slot 0x54 at 0x006BC5A1
        }
        if let Some(x) = self.world.get_mut(o) {
            x.creature.decay.dead_ms = 0.0; // +0xC88 at 0x006BC5A9
        }
        if crate::game::party::membership::in_party(self.world, o) {
            self.refresh_survival(); // CALL 0x00631F30 at 0x006BC5C5
        }
        crate::game::combat::aoe::refresh_trigger_membership(self.world, o); // CALL 0x006B2F70 at 0x006BC5E4
        if let Some(x) = self.world.get_mut(o)
            && x.locals.ints.get(crate::game::effects::death::SPAWN_DEAD) == Some(&1)
        {
            x.locals.set_int(crate::game::effects::death::SPAWN_DEAD, 0); // CALL 0x00703DB0 at 0x006BC631
        }
        remove_innate_type_2_effects(self, o); // CALL 0x0069B830 at 0x006BC638
        if !self
            .world
            .get(o)
            .is_some_and(crate::game::effects::death::has_simulate_death)
        {
            crate::game::effects::death::on_revive(self.world, o); // slot 0x7C at 0x006BC655
        }
    }

    /// `ClearPerceptionList` (0x006B8D20): the perception list (+0xC18) and the pending list (+0xC28) emptied.
    pub(crate) fn clear_perception_list(&mut self, o: u32) {
        if let Some(c) = self.creature_data_mut(o) {
            c.perceived.clear();
            c.pending.clear();
        }
    }

    /// The effects holder's slot 0x54 (`SEffectsHolder::RemoveDeathEffects` 0x007A0D30, through `RemoveMatchingEffects` with the
    /// protection off): every effect of duration type DEATH (matcher 0x00695400,
    /// 6) removed, each with its REMOVE_EFFECT (read in Ghidra, 2026-10-19). Without it a resurrected creature stayed `IsDying`
    /// and its COMMAND_COMPLETE was discarded.
    pub(crate) fn remove_death_effects(&mut self, o: u32) {
        let ids: Vec<i32> = self
            .world
            .get(o)
            .map(|x| {
                x.effects
                    .valid()
                    .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH)
                    .map(|e| e.id)
                    .collect()
            })
            .unwrap_or_default();
        for id in ids {
            self.remove_effect(o, id);
        }
    }

    pub(crate) fn creature_data(&self, o: u32) -> Option<&CreatureData> {
        self.world.get(o).map(|o| &o.creature)
    }

    fn creature_data_mut(&mut self, o: u32) -> Option<&mut CreatureData> {
        self.world.get_mut(o).map(|o| &mut o.creature)
    }

    /// A creature's own data; none for any other object (the exe's handlers find the creature
    /// with `GetCreatureById`, null for anything else).
    pub(crate) fn creature_only_mut(&mut self, o: u32) -> Option<&mut CreatureData> {
        self.world
            .get_mut(o)
            .filter(|o| o.kind == ObjectType::Creature)
            .map(|o| &mut o.creature)
    }

    pub(crate) fn is_creature(&self, o: u32) -> bool {
        self.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature)
    }

    /// `CCCreatureStats::CountAbilities` (0x0071A2F0): how many abilities a creature holds in the type vector
    /// `GetAbilityVector` (0x007199D0) gives for `kind` (1 to 4 their own, any other the talents'), or in all four
    /// (+0x150 to +0x180, 0x0071A30B..0x0071A3A7) for a `kind` of 0. With a `gui` of 0 that is each vector's size;
    /// with another, only the abilities `GuiAbilityRecords::Find` (0x0062C730) finds a record for
    /// ([`gui_ability_record_exists`]) whose GUIType (the record's +0x1B8) is `gui` (0x0071A371..0x0071A38C). Anything
    /// not a creature holds none: 0.
    ///
    /// Not ported: the read of the shared default element (`ECDynArray<unsigned_int>::s_default` 0x00C313C0, at
    /// 0x0071A369 and 0x0071A411) for an index outside the vector. The walk's bound is the vector's own size
    /// (0x0067D390, asked again each turn), so the index is always inside it and the game never takes that branch.
    pub(crate) fn count_abilities(&self, o: u32, kind: i32, gui: i32) -> i32 {
        let Some(c) = self.world.get(o).filter(|c| c.kind == ObjectType::Creature) else {
            return 0;
        };
        let data = self.data;
        let type_of = |a: i32| data.and_then(|d| d.m2da_int(1, "AbilityType", a, ""));
        let held: Vec<i32> = match kind {
            0 => [abilities::TALENT, abilities::SPELL, abilities::SKILL, abilities::ITEM]
                .into_iter()
                .flat_map(|k| c.abilities.of_type(k, type_of))
                .collect(),
            abilities::TALENT..=abilities::ITEM => c.abilities.of_type(kind, type_of),
            _ => c.abilities.of_type(abilities::TALENT, type_of),
        };
        let counted = |a: i32| {
            gui == 0
                || data.is_some_and(|d| gui_ability_record_exists(d, a) && d.m2da_int(1, "GUIType", a, "") == Some(gui))
        };
        held.into_iter().filter(|&a| counted(a)).count() as i32
    }

    /// Whether a creature could take an ability, as `CCCreatureStats` 0x0071BEF0 answers IsAbilityAvailable (DAOLib
    /// dev/script_commands/stats.md, "What 0x0071BEF0 reads"). It reads the GUI ability record found by `GuiAbilityRecords::Find` 0x0062C730 (null:
    /// FALSE), not an abi_base row: +0x168 PrereqAbility (non-zero: the creature has it), +0x178 PrereqLevel (the level,
    /// property 15, at least), +0x188 PrereqAttribute (non-zero: its base, 0x0071A230's +0x58 of the creature's mirror, at
    /// least +0x198 PrereqAttValue, so equipment and effects do not count; the mirror's staleness is not modelled): 0x0062C730
    /// reads the columns (hashes 0x04D6C80A, 0xE17EF364, 0xB15C2B51, 0x7CFE85D1) into locals and stores them through
    /// each attribute's slot +0x54 at 0x0062CAFE-0x0062CB54, in that order. And the combat-training test
    /// (0x0071BFA9-0x0071C057): when AbilityType (hash 0xE1A8F4EA) is 1 and the GUIType's guitypes row (table 111) has
    /// CombatTraining, the record's +0x1F8 must be at most the rank (skill 100103 gives 4, 100102 3, 100101 2, 100100 1, else
    /// 0). +0x1F8 is the PrereqAbility tree's depth [C] (DAOLib dev/CHARGEN.md "The trees": 0x0062DB40 writes it at
    /// 0x0062DC4D..54; the depth adds 1 unless the row's GUIType (+0x1B8) is 12, 0x0062DC64, recursing into the children at
    /// 0x0062DCAC; 0x0062E050 starts each AbilityType tree at depth 1, so a root is 1 and the next 2). Whether it has the
    /// ability already is
    /// not asked. The exe's 0 for a creature with no stats+0x1B4 (the creature's ability interface, made lazily by `CCCreatureStats::EnsureCreatureAbilities` 0x0071CCD0 and tested by
    /// the command's stats getter `CCCreature::GetStats` 0x0069FE20, not by 0x0071BEF0) is not kept: Paragon makes no such record. With no tables
    /// at hand there is no row, so FALSE.
    pub(crate) fn ability_available(&mut self, o: u32, ability: i32) -> bool {
        let Some(d) = self.data else { return false };
        let level = self.property(o, 15, TOTAL).unwrap_or(0.0);
        let mut bases = std::collections::HashMap::new();
        if let Some(attribute) = d.m2da_int(1, "PrereqAttribute", ability, "").filter(|a| *a != 0) {
            let base = self.property(o, attribute, crate::world::properties::BASE);
            bases.insert(attribute, base.unwrap_or(0.0));
        }
        let world = &*self.world;
        ability_open(
            d,
            level,
            |id| world.get(o).is_some_and(|c| c.abilities.contains(&id)),
            |p| bases.get(&p).copied().unwrap_or(0.0),
            ability,
        )
    }

    /// `GuiFSCommand::HasAbilityPreRequisites` 0x00715E10, the interface's "<creature> <ability>": whether the creature could
    /// take the ability, the boolean the movie gets back (type 2, 0x00715F12..0x00715F1A). Both come in turn from one wide
    /// stringstream's `operator>>` ([`read_unsigned`], 0x00715EBD and 0x00715ECF), which leaves a value as preset when it
    /// finds no number: the creature then stays 0xFFFFFFFF (0x00715EB1..0x00715EB9), which is no object, and the ability its
    /// 0 (0x00715ECB). The creature is any creature of the world, in the party or not (`CClientExoApp::GetCreatureById`
    /// 0x005D58C0 at 0x00715EDF: the object of that id whose type is creature); none, no answer (0x00715EE6). Its stats
    /// (+0x7C4) are asked `CCCreatureStats::IsAbilityAvailable` 0x0071BEF0 directly (0x00715F02, [`Self::ability_available`]).
    pub fn has_ability_pre_requisites(&mut self, args: &str) -> Option<bool> {
        let mut rest = args;
        let creature = read_unsigned(&mut rest)?;
        let ability = read_unsigned(&mut rest).unwrap_or(0);
        self.is_creature(creature)
            .then(|| self.ability_available(creature, ability as i32))
    }

    /// Whether a creature meets an ability's use conditions, as `ScriptBackend::ForScript_CanUseConditionedAbility`
    /// 0x0071C310 tests them for CanUseConditionedAbility (DAOLib dev/script_commands/abilities.md): [`use_conditions`]
    /// passed.
    pub(crate) fn conditions_met(&mut self, o: u32, ability: i32, asked: i32) -> bool {
        let rows = self.property_rows();
        use_conditions(self.world, self.data, &rows, o, ability, asked).0
    }
}

/// The next unsigned int a wide string stream reads, `basic_istream<wchar_t>::operator>>(unsigned int&)` 0x00454190 as the
/// fscommands' argument streams use it: blanks skipped, a sign and decimal digits up to the first other character (a
/// minus negating, as `_Stoulx` does), `rest` left after them. No digits or a number past an unsigned int fails, the
/// value left as it was; the caller's stream reads nothing more after a failure.
pub fn read_unsigned(rest: &mut &str) -> Option<u32> {
    let s = rest.trim_start();
    let (negative, s) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let value: u32 = s[..end].parse().ok()?;
    *rest = &s[end..];
    Some(if negative { value.wrapping_neg() } else { value })
}

/// The next int a wide string stream reads, `basic_istream<wchar_t>::operator>>(int&)` 0x004110F0 as the fscommands'
/// argument streams use it: blanks skipped, a sign and decimal digits up to the first other character, `rest` left after
/// them. No digits or a number past an int (`_Stolx`'s range) fails, the value left as it was; the caller's stream reads
/// nothing more after a failure.
pub fn read_int(rest: &mut &str) -> Option<i32> {
    let s = rest.trim_start();
    let (negative, s) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let magnitude: u64 = s[..end].parse().ok()?;
    let value = i32::try_from(if negative {
        -(magnitude as i128)
    } else {
        magnitude as i128
    })
    .ok()?;
    *rest = &s[end..];
    Some(value)
}

/// `IsAbilityAvailable`'s tests (0x0071BEF0, [`Functions::ability_available`]) over a creature's level, what it has and its
/// attributes' bases. No GUI record (`GuiAbilityRecords::Find` 0x0062C730 null, `JZ` at 0x0071BF09,
/// [`gui_ability_record_exists`]: no abi_base row, or its GUIType without a guitypes row) is FALSE. The type is
/// `ScriptBackend::GetAbilityType(ability, 0)` (0x00719990 at 0x0071BFB1): the row's AbilityType, 0 when it reads none.
pub fn ability_open(
    d: &dyn crate::world::game::Data,
    level: f32,
    has: impl Fn(i32) -> bool,
    base: impl Fn(i32) -> f32,
    ability: i32,
) -> bool {
    let column = |c: &str| d.m2da_int(1, c, ability, "");
    if !gui_ability_record_exists(d, ability) {
        return false;
    }
    let kind = column("AbilityType").unwrap_or(0);
    if level < column("PrereqLevel").unwrap_or(0) as f32 {
        return false;
    }
    let needs = column("PrereqAbility").unwrap_or(0);
    if needs != 0 && !has(needs) {
        return false;
    }
    let attribute = column("PrereqAttribute").unwrap_or(0);
    if attribute != 0 && base(attribute) < column("PrereqAttValue").unwrap_or(0) as f32 {
        return false;
    }
    if kind == 1 {
        let gui = column("GUIType").unwrap_or(0);
        if d.m2da_int(111, "CombatTraining", gui, "").unwrap_or(0) != 0 {
            let rank = (0..4).find(|i| has(100_103 - i)).map_or(0, |i| 4 - i);
            if ability_depth(d, ability) > rank {
                return false;
            }
        }
    }
    true
}

/// `GuiAbilityRecords::FindPrereqRoot` (0x0062CD20, `__cdecl`; `GuiFSCommand::FirstPrereqOf` 0x00715F70 calls it with 20 steps): the base
/// of an ability's line. While the ability has a record ([`gui_ability_record_exists`], `Find` 0x0062C730) and steps remain, it
/// follows the record's +0x168 PrereqAbility; it answers the id where that is 0, or the last id reached when the steps or the
/// records run out (a prerequisite with no record is answered itself). The steps are counted down by one a prerequisite
/// (`SUB EBX, 1` at 0x0062CD4F) and only tested for 0 (0x0062CD38). The one caller passes 20 (`PUSH 0x14` in 0x00715F70), so
/// a count below 0, which the exe would wrap, does not come and is not ported.
pub fn prereq_root(d: &dyn crate::world::game::Data, mut ability: u32, mut steps: i32) -> u32 {
    while steps != 0 && gui_ability_record_exists(d, ability as i32) {
        let parent = d.m2da_int(1, "PrereqAbility", ability as i32, "").unwrap_or(0);
        if parent == 0 {
            break;
        }
        ability = parent as u32;
        steps -= 1;
    }
    ability
}

/// Whether `GuiAbilityRecords::Find` (0x0062C730) finds a record for an ability: its map's, else one it makes when each cell it
/// reads reads, the abi_base row's (table 1) and its GUIType's guitypes CombatTraining (`CRules::GetBool(0x6f, GUIType,
/// 0x9c01305e)`). A row of a table has a cell in each of its columns, so `Find`'s other reads of the row (AbilityType first,
/// 0x0062C84B) read whenever its GUIType does: the row and its GUIType's guitypes row decide it, and a row short of a column
/// is not ported.
pub fn gui_ability_record_exists(d: &dyn crate::world::game::Data, ability: i32) -> bool {
    d.m2da_int(1, "GUIType", ability, "")
        .is_some_and(|gui| d.m2da_int(GUI_TYPES_TABLE, "CombatTraining", gui, "").is_some())
}

/// The UseType a found record keeps (+0x78) for an ability, as `GuiAbilityRecords::Find` (0x0062C730) makes it: the abi_base
/// row's (hash 0xACEFC4C2, read at 0x0062C86A and stored at 0x0062CC1F), then 1 in its place where that is outside 1 to 4
/// (`ADD EAX, -0x1; CMP EAX, 0x3; JBE` at 0x0062CC25..0x0062CC2B, the second store at 0x0062CC35). None where `Find` finds
/// no record ([`gui_ability_record_exists`]). What reads the record's UseType reads this one: `GetAbilityAttributes`
/// (0x00714570, the record's +0x78) and the quickbar's `AbilityTemplate.UseType`.
pub fn gui_ability_record_use_type(d: &dyn crate::world::game::Data, ability: i32) -> Option<i32> {
    if !gui_ability_record_exists(d, ability) {
        return None;
    }
    // `CRules::GetInt` answering false for UseType makes no record (`JZ` at 0x0062C871).
    let use_type = d.m2da_int(1, "UseType", ability, "")?;
    Some(if RECORD_USE_TYPES.contains(&use_type) {
        use_type
    } else {
        USE_TYPE_KEPT_IN_PLACE
    })
}

/// The UseTypes a GUI ability record keeps as its row gives them (`ADD EAX, -0x1; CMP EAX, 0x3; JBE` at 0x0062CC25, in
/// `GuiAbilityRecords::Find`).
const RECORD_USE_TYPES: std::ops::RangeInclusive<i32> = 1..=4;

/// The UseType a GUI ability record keeps in place of one outside [`RECORD_USE_TYPES`] (`PUSH EBX`, EBX 1, at 0x0062CC32).
const USE_TYPE_KEPT_IN_PLACE: i32 = 1;

/// guitypes, the table (0x6F) whose CombatTraining `GuiAbilityRecords::Find` reads for an ability's GUIType (`PUSH 0x6f` before
/// its `CRules::GetBool`, 0x0062C730).
const GUI_TYPES_TABLE: i32 = 0x6F;

/// The GUIType of a hidden class ability, which `AbilityChains::AddNodeRecursive` does not count in the depth (`CMP EAX, 0xc`
/// on the record's +0x1B8 at 0x0062DC64).
const GUI_TYPE_HIDDEN: i32 = 12;

/// The ability tree's depth of an ability, the record's +0x1F8 as `AbilityChains::AddNodeRecursive` (0x0062DB40) writes it
/// once `AbilityChains::Build` (0x0062E050) has called it on each type's root with depth 1 and that type's records. A node
/// takes as children (`CreateNode` 0x0062DAB0) the records left in the list whose PrereqAbility (+0x168) is its record's id
/// (+0x58), or 0 for the root, which has no record (0x0062DB65..0x0062DBE0), and erases them from the list (0x0062DC16); it
/// writes the depth into its record (slot +0x54 of +0x1F8, 0x0062DC4D..0x0062DC54), adds one unless the record's GUIType
/// (+0x1B8) is 12 (0x0062DC64), and walks its children with that (0x0062DCAC). So a record under the root is 1, and a
/// record's depth is its PrereqAbility's plus one unless that parent is a GUIType 12 row.
///
/// A record the walk never reaches keeps the 0 `Ability::Ability` (0x0075AD40) gives +0x1F8 (`XOR EBX, EBX` at 0x0075AD76,
/// stored at 0x0075AF9B): one not in a tree ([`crate::interface::chains::build`]), or whose line of prerequisites leaves
/// its type's tree (a PrereqAbility not in it, or of another AbilityType) or comes back on itself before reaching a
/// PrereqAbility of 0.
fn ability_depth(d: &dyn crate::world::game::Data, ability: i32) -> i32 {
    let trees = crate::gui::chains::build(d);
    let Some(tree) = trees.iter().find(|t| t.contains(&ability)) else {
        return 0;
    };
    let mut depth = 1;
    let mut line = vec![ability];
    let mut at = ability;
    loop {
        let parent = d.m2da_int(1, "PrereqAbility", at, "").unwrap_or(0);
        if parent == 0 {
            return depth;
        }
        if !tree.contains(&parent) || line.contains(&parent) {
            return 0;
        }
        if d.m2da_int(1, "GUIType", parent, "").unwrap_or(0) != GUI_TYPE_HIDDEN {
            depth += 1;
        }
        line.push(parent);
        at = parent;
    }
}
