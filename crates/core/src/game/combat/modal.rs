//! The sustained modes a creature has on (its modal list), and the engine's requests to switch one off.
//!
//! A sustained ability (a mage's shield, a warrior's stance) is on while its id is in the creature's modal list, in the
//! order the modes were switched on. Only the scripts change the list: the upkeep effect's apply and removal call
//! Engine_SetModalAbilityGUI, and a save's load switches its saved modes on again ([`Functions::set_modal_ability`],
//! `ForScript_Engine_SetModalAbilityGUI` 0x0071DA90, the list's one writer). A real change queues the mode's blend tree
//! for the body (its play-animation command, [`queue_blend_tree`]) and tells the interface; a repeat changes nothing. No
//! script event is raised either way.
//!
//! The engine never switches a mode off itself. It asks the creature's script, as a player's second use does
//! ([`Functions::switch_modal_off`], `CCCreature::SwitchModalAbilityOff` 0x006B9970: EVENT_TYPE_COMMAND_PENDING run at
//! once, int 0 the use-ability command type, int 1 the mode; the script's answer unlists it). It asks
//! ([`Functions::check_modal_abilities`], `CheckModalAbilities` 0x0071DEE0), walking the list by index so that a mode a
//! script unlists inside the walk lets the next one slide past:
//! - when a use of an ability is queued: the modes of its `Condition_Group` (`CCObject::QueueCommand` 0x0073CEF3);
//! - when a move or an approach begins: the modes whose `AutoCancel` has bit 0 (0x007A8E06, 0x007A9B96, 0x007AA4AB,
//!   0x007AA786, [`Functions::cancel_auto_modals`]);
//! - when the appearance changes: every mode but the ability of the creature's shapechange effect
//!   (`CCCreature::SetAppearance` 0x006C1591).
//!
//! The player's order on a mode that is on queues no command and asks the switch-off at once ([`order_modal_off`],
//! `Orders::UseAbility` 0x007F6690).

use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::world::state::object::ObjectType;

/// script.ldf's `EFFECT_TYPE_SHAPECHANGE`.
pub const TYPE_SHAPECHANGE: i32 = 1004;

use crate::TABLE_ABILITIES;

/// script.ldf's `EFFECT_DURATION_TYPE_INSTANT`.
const DURATION_INSTANT: i32 = 1;

/// abi_base's `BlendTree` column (0x70F463FA): the animation tree a sustained mode puts on its creature.
const BLEND_TREE: &str = "BlendTree";
/// bitm_base is table 6; its column 0x074DC804 (default 1) says whether a held item lets the mode's tree play.
const TABLE_ITEMS: i32 = 6;
const ITEM_ALLOWS_TREE: i32 = 0x074D_C804;

/// The play-animation rows a mode's blend tree is queued under (`Engine_SetModalAbilityGUI` 0x0071DA90: on at 0x0071DC6C, off at
/// 0x0071DBFB), `modalenter` and `modalexit` in the animations table.
pub const ANIM_MODAL_ENTER: i32 = 0x88;
pub const ANIM_MODAL_EXIT: i32 = 0x89; // 0x0071DBFB
/// The kind (`ApplyAnimationTree`'s, the command's data int 1) of the off change (0x0071DC07).
const TREE_KIND_OFF: i32 = crate::animation::trees::REMOVE;

/// The index of the tree kind in a mode's play-animation command's ints: after the six `PlayingAnimation::new` reads
/// ([`crate::game::commands::animation::COMMAND_INTS`]); the exe's data int 1 (`QueuePlayAnimation` 0x0073D150) is the seventh here.
pub const TREE_KIND_INT: usize = crate::game::commands::animation::COMMAND_INTS;

/// A blend tree taken off a creature at once (`ApplyAnimationTree(creature, 2, tree, 0)`, the switch-off of a creature under a
/// command, 0x006B9970); the host applies it. A tree put on or off through the queue is the play-animation command of
/// [`queue_blend_tree`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlendTreeChange {
    /// abi_base's `BlendTree` of the ability.
    pub tree: String,
}

/// A mode's blend tree queued as `Engine_SetModalAbilityGUI` (0x0071DA90) queues it: a PlayAnimation command (type 14) of row
/// 0x88 (on) or 0x89 (off) carrying the tree's name and the `ApplyAnimationTree` kind, at the front of the creature's queue and
/// static (`QueuePlayAnimation` 0x0073D150 with front 1 and static 1, 0x0071DC81 and 0x0071DC16), with the add behaviour
/// commands.gda gives its type for the on change (-1, 0x0071DC81) and none for the off (0). The kind is 2 for off (0x0071DC07)
/// and `quiet == 0` for on (0x0071DC78: 1, the tree put first in the creature's list, for a script's call, 0, last, for a
/// save load's). `PlayAnimationStart` (0x00744870) queues sub-action 37 for the row and then sub-action 5 (0x007A2110) for
/// the tree, which the host applies when the animation is done.
pub(crate) fn queue_blend_tree(f: &mut Functions<'_>, creature: u32, tree: String, on: bool, quiet: bool) {
    let (row, kind, behaviour) = if on {
        (
            ANIM_MODAL_ENTER,
            if quiet {
                crate::animation::trees::APPLY
            } else {
                crate::animation::trees::APPLY_FIRST
            },
            -1,
        )
    } else {
        (ANIM_MODAL_EXIT, TREE_KIND_OFF, 0)
    };
    // Blend in: the block's int 7 is 0 (0x0071DC74), which the constructor reads as TRUE.
    let ints = crate::game::commands::animation::command_ints(row, kind);
    let command = crate::game::commands::CommandData {
        kind: crate::game::commands::PLAY_ANIMATION,
        ints,
        strings: vec![tree],
        is_static: true,
        ..Default::default()
    };
    crate::game::commands::queue::queue_new_command(f, creature, command, behaviour, true);
}

/// What the interface is told of a modal ability (`CCCreatureStats::SetAbilityGuiAttribute` 0x00719A40(ability, value):
/// `CreatureAbilities::FindInstance(ability, 0)` and the instance's Status attribute (+0x68, vtable slot +0x54 is its Set)):
/// 1 a mode switched on, 0 off. The quickbar's slot reads it as `...QuickSlots.<n>.Status`, 1 showing the slot's
/// ActiveHighlight (DAOLib dev/GUI.md gui4a; AbilityIcon.as:131, 144-155). The record is the Status itself and is kept, not
/// drained; the HUD reads it through [`CreatureData::ability_status`](crate::game::combat::CreatureData).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityGuiAttribute {
    pub ability: i32,
    pub value: i32,
}

impl crate::game::combat::CreatureData {
    /// An ability's Status as its AbilityInstance holds it: what `SetAbilityGuiAttribute` last put there
    /// (`Engine_SetModalAbilityGUI` 0x0071DA90), else 1 for a mode in the stats' list, which the creature's model load
    /// puts there for each of them (`CCCreature::OnModelLoaded` 0x006C0560, a loaded save's modes), else 0.
    pub fn ability_status(&self, ability: i32) -> i32 {
        self.ability_gui
            .iter()
            .find(|g| g.ability == ability)
            .map_or_else(|| i32::from(self.modal.contains(&ability)), |g| g.value)
    }
}

impl crate::world::state::object::Object {
    /// `CCCreatureStats::SetAbilityGuiAttribute` (0x00719A40): where the stats have their `CreatureAbilities` (`partyData`,
    /// `has_party_data`, [`crate::interface::quickbar::has_party_data`]) and `FindInstance` found an instance of the ability
    /// (`found`, [`crate::game::combat::ability::find_instance`]), the instance's Status (`Attribute<int>::Set`) is the value, which the
    /// interface reads ([`CreatureData::ability_gui`](crate::game::combat::CreatureData)); else nothing is written. Whether it wrote.
    /// Called with 0 by the use's pending step (`UseAbilityPending` 0x007A858A).
    pub fn set_ability_gui_attribute(&mut self, has_party_data: bool, found: bool, ability: i32, value: i32) -> bool {
        if !has_party_data || !found {
            return false;
        }
        let gui = &mut self.creature.ability_gui;
        match gui.iter_mut().find(|g| g.ability == ability) {
            Some(g) => g.value = value,
            None => gui.push(AbilityGuiAttribute { ability, value }),
        }
        true
    }
}

/// What [`is_mode_on`] answers for stats with no `CreatureAbilities` or no instance of the ability (`OR EAX, 0xFFFFFFFF` at
/// 0x0071A1C5): neither on (1) nor off (0).
pub const MODE_NO_INSTANCE: i32 = -1;

/// `CCCreatureStats::IsModeOn` (0x0071A1A0): the Status of the ability's instance (`Attribute<int>::Get` of its +0x68,
/// [`CreatureData::ability_status`](crate::game::combat::CreatureData)), which `FindInstance(ability, 0)` (0x0062AF90,
/// [`crate::game::combat::ability::find_instance`]) finds in the stats' `CreatureAbilities` (+0x1B4,
/// [`crate::interface::quickbar::has_party_data`]); [`MODE_NO_INSTANCE`] without them or without the instance. The order
/// (`PerformAbilityMessage` 0x00711B50) takes a mode as on where this is 1 (0x00711CD3).
pub fn is_mode_on(
    world: &crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    who: u32,
    ability: i32,
) -> i32 {
    if !crate::gui::quickbar::has_party_data(world, who)
        || !crate::game::combat::ability::find_instance(world, data, who, ability)
    {
        return MODE_NO_INSTANCE;
    }
    world
        .get(who)
        .map_or(MODE_NO_INSTANCE, |o| o.creature.ability_status(ability))
}

/// The Status of a mode switched on, which `Engine_SetModalAbilityGUI` (0x0071DA90) stores and the order compares
/// [`is_mode_on`]'s answer with (`PerformAbilityMessage`, 0x00711CD3).
pub const MODE_ON: i32 = 1;

/// Whether the order to use an ability (`PerformAbilityMessage` 0x00711B50) takes it as a mode the caster has on:
/// [`is_mode_on`] is [`MODE_ON`] (0x00711CD3), so neither an off Status, INT_MIN, nor [`MODE_NO_INSTANCE`] is.
pub fn order_sees_mode_on(
    world: &crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    who: u32,
    ability: i32,
) -> bool {
    is_mode_on(world, data, who, ability) == MODE_ON
}

impl Functions<'_> {
    /// `0x006B9970`: the creature's scripts asked to switch a modal ability off (the module's head).
    pub(crate) fn switch_modal_off(&mut self, creature: u32, ability: i32) {
        if self.game.world.get(creature).is_none() {
            return;
        }
        let mut e = EventData::new(crate::game::combat::attack::COMMAND_PENDING);
        e.creator = creature;
        e.ints = vec![crate::game::commands::USE_ABILITY, ability];
        e.objects = vec![creature, creature];
        if let Err(error) = self.run_on_object(creature, e) {
            self.game
                .print(format!("COMMAND_PENDING (modal {ability} off) of {creature}: {error}"));
        }
        // After the event: the blend tree off, queued when the creature has no command under way (0x0073C600 answering 0,
        // 0x006B9A75: a command queued and not begun is not counted), else applied at once.
        let queued = crate::game::commands::current_command_type(self.game.world, creature) == 0;
        if let Some(tree) = self.blend_tree(ability) {
            if queued {
                queue_blend_tree(self, creature, tree, false, false);
            } else if let Some(o) = self.game.world.get_mut(creature) {
                o.creature.blend_tree_changes.push(BlendTreeChange { tree });
            }
        }
    }

    /// An ability's abi_base `BlendTree`, none where empty.
    fn blend_tree(&self, ability: i32) -> Option<String> {
        self.game
            .tables
            .and_then(|d| d.m2da_string(TABLE_ABILITIES, BLEND_TREE, ability, ""))
            .filter(|t| !t.is_empty())
    }

    /// `Engine_SetModalAbilityGUI` (0x0071DA90, `ForScript_Engine_SetModalAbilityGUI`; the creature's stats' owner is the
    /// creature, which must exist): a mode on is added to the stats' list unless it is there, off is taken out if it is
    /// there. Only a real change of the list asks for its blend tree (an on already on, an off already off, ask nothing),
    /// and only when the ability has one and [`Self::held_items_allow_tree`] says the hands allow it, off as on: sub-action
    /// 0x88 (on, its value `quiet == 0`: the command passes `quiet` 0, a save's load of its modal list 1, 0x0071DC47) or 0x89 (off). Then the interface is told of
    /// the ability (`SetAbilityGuiAttribute` 0x00719A40 with 1 on, 0 off, INT_MIN for no change), recorded in
    /// [`CreatureData::ability_gui`](crate::game::combat::CreatureData). `SwitchModalAbilityOff` ([`Self::switch_modal_off`]) is
    /// another path with no hand test.
    pub fn set_modal_ability(&mut self, creature: u32, ability: i32, on: bool, quiet: bool) {
        if self.game.world.get(creature).is_none() {
            return;
        }
        let tree = self.blend_tree(ability);
        let hands_allow = self.held_items_allow_tree(creature);
        // SetAbilityGuiAttribute's gates (0x00719A48, 0x00719A58): the stats' CreatureAbilities and the ability's instance.
        let has_party_data = crate::gui::quickbar::has_party_data(self.game.world, creature);
        let found = crate::game::combat::ability::find_instance(self.game.world, self.game.tables, creature, ability);
        let Some(o) = self.game.world.get_mut(creature) else {
            return;
        };
        let listed = o.creature.modal.contains(&ability);
        let changed = on != listed;
        if on && changed {
            o.creature.modal.push(ability);
        } else if changed {
            o.creature.modal.retain(|&a| a != ability);
        }
        // A call that changed nothing still tells the interface, with INT_MIN (the jumps at 0x0071DBBD and 0x0071DC2C past the
        // tree to the call, 0x0071DAD2): SetAbilityGuiAttribute
        // (0x00719A40) stores what it is given in the instance's Status (Attribute<int>::Set), so a repeat of
        // the state it is in leaves INT_MIN there.
        let value = if changed { i32::from(on) } else { i32::MIN };
        if !changed {
            o.set_ability_gui_attribute(has_party_data, found, ability, value); // CALL 0x0071DCA8
            return;
        }
        if let Some(tree) = tree.filter(|_| hands_allow) {
            queue_blend_tree(self, creature, tree, on, quiet);
        }
        let Some(o) = self.game.world.get_mut(creature) else {
            return;
        };
        o.set_ability_gui_attribute(has_party_data, found, ability, value); // CALL 0x0071DCA8
    }

    /// Whether the hands let a mode's blend tree play (0x0071DA90's `ok`): each hand counts as 1, an empty one too, and a
    /// held item's base item (+0x464) gives its bitm_base column 0x074DC804 where the row has one; the tree plays when
    /// either hand reads 1. Only two items whose values are both other than 1 forbid it.
    fn held_items_allow_tree(&self, creature: u32) -> bool {
        let Some(o) = self.game.world.get(creature) else {
            return true;
        };
        let hand = |slot: &i32| {
            o.equipped
                .get(slot)
                .and_then(|&i| self.game.world.get(i).and_then(|i| i.item.as_ref()))
                .and_then(|i| {
                    self.game
                        .tables
                        .and_then(|d| d.m2da_int_hashed(TABLE_ITEMS, ITEM_ALLOWS_TREE, i.base_item))
                })
                .unwrap_or(1)
        };
        hand(&crate::game::items::SLOT_MAIN) == 1 || hand(&crate::game::items::SLOT_OFFHAND) == 1
    }

    /// The four movement sub-actions' check, after their `SetWeaponState` (`Drive` 0x007A8C20 at 0x007A8E06,
    /// `MoveToLocation` 0x007A99B0 at 0x007A9B96, `ApproachRanged` 0x007AA200 at 0x007AA4AB, `ApproachMelee` 0x007AA560 at
    /// 0x007AA786): every mode whose abi_base `AutoCancel` (0x56625C69) has bit 0 is switched off as the creature sets off.
    pub fn cancel_auto_modals(&mut self, creature: u32) {
        self.check_modal_abilities(creature, true, 0, false);
    }

    /// The ability of the shapechange effect `0x0071DEE0` finds on the creature: 0 for none.
    fn shapechange_ability(&self, creature: u32) -> i32 {
        self.game.world.get(creature).map_or(0, |o| {
            o.effects
                .valid()
                .filter(|e| {
                    e.ability != 0
                        && !matches!(
                            e.duration_type,
                            DURATION_INSTANT
                                | crate::game::effects::DURATION_INNATE
                                | crate::game::effects::DURATION_DEATH
                        )
                        && !matches!(e.kind, 4 | 6 | 10)
                })
                .find(|e| e.kind == TYPE_SHAPECHANGE)
                .map_or(0, |e| e.ability)
        })
    }

    /// The creature's `i`th mode switched on now, in the order the check walks them.
    fn nth_mode(&self, creature: u32, i: usize) -> Option<i32> {
        self.game
            .world
            .get(creature)
            .and_then(|o| o.creature.modal.get(i).copied())
    }

    /// `0x0071DEE0`: the creature's modal abilities switched off by the rules of the module's head.
    ///
    /// The modal abilities are walked in the order they were switched on, the list read again at each step (a switch-off
    /// during the walk moves the later ones up and the next is passed over, as the exe's index walk does).
    pub(crate) fn check_modal_abilities(&mut self, creature: u32, auto_cancel: bool, ability: i32, shapechange: bool) {
        if !self
            .game
            .world
            .get(creature)
            .is_some_and(|o| o.kind == ObjectType::Creature)
        {
            return;
        }
        let data = self.game.tables;
        let int = |column: &str, id: i32| data.and_then(|d| d.m2da_int(TABLE_ABILITIES, column, id, ""));
        let group = if ability != 0 {
            int("Condition_Group", ability).unwrap_or(0)
        } else {
            0
        };
        let shape = if shapechange {
            self.shapechange_ability(creature)
        } else {
            0
        };
        // The column values the exe keeps across the walk (param_3 and local_24, 0 at first).
        let (mut auto, mut other_group) = (0, 0);
        let mut i = 0;
        while let Some(modal) = self.nth_mode(creature, i) {
            let by_auto = auto_cancel && {
                if let Some(v) = int("AutoCancel", modal) {
                    auto = v;
                }
                auto & 1 != 0
            };
            let by_group = !by_auto && group != 0 && {
                if let Some(v) = int("Condition_Group", modal) {
                    other_group = v;
                }
                other_group == group
            };
            let by_shape = !by_auto && !by_group && shapechange && shape != 0 && modal != shape;
            if by_auto || by_group || by_shape {
                self.switch_modal_off(creature, modal);
            }
            i += 1;
        }
    }

    /// `CCObject::QueueCommand`'s modal check (0x0073CD10: `CCCreatureStats::CheckModalAbilities(0, ability, 0)`, the
    /// CALL at 0x0073CEF3, for a creature given a command of type 0x19), made inside the queueing, once the command is
    /// on the list; the function asks neither the pause nor the stopped clocks. With no tables and no scripts in this
    /// call's hands, the world's installed machine makes it ([`crate::world::World::with_script_host`]).
    pub(crate) fn queued_ability_check(&mut self, creature: u32, ability: i32) {
        if self.game.scripts.is_some() || self.game.tables.is_some() {
            self.check_modal_abilities(creature, false, ability, false);
        } else {
            self.game
                .world
                .with_script_host(|f| f.check_modal_abilities(creature, false, ability, false));
        }
    }
}

/// The host's player order queued as `queue_player_command` does, with QueueCommand's modal check run at once inside the
/// queueing (0x0073CEF3), where the exe runs it: a mode of the ability's condition group is off, its DEACTIVATE event
/// delivered, before the call returns. False where there is no such object; the scripts' log with it.
pub fn queue_player_command_now(
    world: &mut crate::world::World,
    scripts: &mut dyn crate::scripting::events::Scripts,
    data: Option<&dyn crate::world::game::Data>,
    object: u32,
    command: crate::game::commands::CommandData,
) -> (bool, Vec<String>) {
    let mut f = crate::scripting::delivery::functions(world);
    f.game.scripts = Some(scripts);
    f.game.tables = data;
    let queued = crate::game::commands::queue::queue_player_command(&mut f, object, command, false);
    (queued, f.game.take_printed())
}

/// `Orders::UseAbility` (0x007F6690)'s branch for an ability the creature has switched on as a mode (stats +0x7C4's
/// modal list): the order queues no command and goes to `0x006B9970`, the switch-off, at once. The host's quickbar
/// order asks this first; true when the ability was a mode switched on, and the switch-off has run.
pub fn order_modal_off(
    world: &mut crate::world::World,
    scripts: &mut dyn crate::scripting::events::Scripts,
    data: Option<&dyn crate::world::game::Data>,
    creature: u32,
    ability: i32,
) -> (bool, Vec<String>) {
    if !world.get(creature).is_some_and(|o| o.creature.modal.contains(&ability)) {
        return (false, Vec::new());
    }
    let mut f = crate::scripting::delivery::functions(world);
    f.game.scripts = Some(scripts);
    f.game.tables = data;
    f.switch_modal_off(creature, ability);
    (true, f.game.take_printed())
}

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        ENABLE_WEAPON_TRAIL, ENGINE_SET_MODAL_ABILITY_GUI, GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER,
        GET_EVENT_OBJECT, SET_APPEARANCE_TYPE, SET_LOCAL_INT, SET_LOCAL_OBJECT,
    };
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::*;
    use crate::game::commands::{CommandData, USE_ABILITY};
    use crate::game::effects::EffectData;
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use crate::world::World;

    /// shapechange.gda's Black Bear and Spider (17010, 17008), both in Condition_Group 17007 as every form's ability is
    /// (abi_base), and two modes of no group.
    const BEAR: i32 = 17010;
    const SPIDER: i32 = 17008;
    const PLAIN: i32 = 100;
    const OTHER: i32 = 300;
    const FORMS: i32 = 17007;
    /// Base items: the ones whose bitm_base ModalabilityBlendTree is 0 (so they do not let a tree play) and 1.
    const SHIELD: i32 = 1;
    const SWORD: i32 = 2;

    struct Rows;

    impl crate::world::game::Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_ABILITIES, "Condition_Group", BEAR | SPIDER) => Some(FORMS),
                (TABLE_ABILITIES, "Condition_Group", PLAIN | OTHER) => Some(0),
                (TABLE_ABILITIES, "AutoCancel", PLAIN) => Some(1),
                (TABLE_ABILITIES, "AutoCancel", _) => Some(0),
                (TABLE_ABILITIES, "AbilityType", _) => Some(TALENT_KIND),
                _ => None,
            }
        }
        fn m2da_int_hashed(&self, table: i32, column: i32, row: i32) -> Option<i32> {
            // bitm_base's ModalabilityBlendTree: a shield's base item says 0, a sword's 1, a base item with no row none.
            match (table == TABLE_ITEMS && column == ITEM_ALLOWS_TREE, row) {
                (true, SHIELD) => Some(0),
                (true, SWORD) => Some(1),
                _ => None,
            }
        }
        fn model_takes_appearance(&self, _: i32, new: i32) -> Option<bool> {
            Some(new != UNFIT_ROW)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == TABLE_ABILITIES && column == BLEND_TREE && row == BEAR).then(|| "bear_tree".to_owned())
        }
    }

    /// An appearance row the test's creature model cannot take.
    const UNFIT_ROW: i32 = 77;

    struct Table(HashMap<String, Arc<Script>>);

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    /// The creature's script as ability_core answers a COMMAND_PENDING for an active mode, cut down: the event's int 1
    /// switched off (Engine_SetModalAbilityGUI 725 over GetEventInteger 113 of GetCurrentEvent 108), and the event's
    /// ints 0 and 1, objects 0 and 1 (GetEventObject 117) and creator (GetEventCreator 109) kept as locals.
    fn deactivator() -> Arc<Script> {
        let mut ops = Vec::new();
        for i in 0..2 {
            ops.extend([
                Op::Const(Value::Int(i)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
                Op::Const(Value::String(format!("i{i}").into())),
                Op::SelfObject,
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
                Op::Const(Value::Int(i)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_OBJECT,
                    args: 2,
                },
                Op::Const(Value::String(format!("o{i}").into())),
                Op::SelfObject,
                Op::Action {
                    command: SET_LOCAL_OBJECT,
                    args: 3,
                },
            ]);
        }
        ops.extend([
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_CREATOR,
                args: 1,
            },
            Op::Const(Value::String("creator".into())),
            Op::SelfObject,
            Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            },
            // Engine_SetModalAbilityGUI(OBJECT_SELF, GetEventInteger(GetCurrentEvent(), 1), FALSE).
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(1)),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_INTEGER,
                args: 2,
            },
            Op::SelfObject,
            Op::Action {
                command: ENGINE_SET_MODAL_ABILITY_GUI,
                args: 3,
            },
            Op::Retn,
        ]);
        Arc::new(Script::assemble("form_core", ops))
    }

    fn scene(modes: &[i32]) -> (World, Table, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "morrigan", "morrigan", area, Vec3::ZERO);
        let o = world.get_mut(c).unwrap();
        o.script = "form_core".into();
        o.appearance = 3;
        o.creature.modal.extend(modes.iter().copied());
        let scripts = Table(HashMap::from([("form_core".to_owned(), deactivator())]));
        (world, scripts, c)
    }

    fn modes(world: &World, c: u32) -> Vec<i32> {
        let mut v: Vec<i32> = world.get(c).unwrap().creature.modal.to_vec();
        v.sort_unstable();
        v
    }

    fn use_ability(ability: i32, target: u32) -> CommandData {
        CommandData {
            kind: USE_ABILITY,
            ints: vec![ability],
            floats: vec![-1.0],
            objects: vec![target],
            ..CommandData::default()
        }
    }

    /// SetModalAbility (0x00669E80) passes quiet 0 (`PUSH 0x0` at 0x00669EF9) to `Engine_SetModalAbilityGUI` (0x0071DA90): a
    /// script's switch-on queues its blend tree's PlayAnimation (row 0x88) as a loud one, the tree applied first as the
    /// command starts, not a save load's quiet kind.
    #[test]
    fn set_modal_ability_0x00669e80_switches_on_loud() {
        use crate::animation::trees::APPLY_FIRST;
        use crate::scripting::machine::Machine;
        use crate::world::properties::TreeOrder;
        let (mut world, _, c) = scene(&[]);
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(1)),
                Op::Const(Value::Int(BEAR)),
                Op::Const(Value::Object(c)),
                Op::Action {
                    command: ENGINE_SET_MODAL_ABILITY_GUI,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.caller = c;
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Rows);
        machine.run(&script, &mut f).unwrap();
        assert_eq!(modes(&world, c), [BEAR]);
        let queued: Vec<_> = world.get(c).unwrap().commands.iter().cloned().collect();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].ints[0], 0x88);
        assert_eq!(
            crate::game::performing::animation_tree_order(&queued[0]),
            Some((
                TreeOrder::Apply {
                    kind: APPLY_FIRST,
                    name: "bear_tree".into()
                },
                true
            ))
        );
    }

    #[test]
    fn a_switch_off_asks_the_creatures_script_with_a_use_abilitys_pending() {
        // 0x006B9970: COMMAND_PENDING, int 0 the command type 25 and int 1 the ability, objects 0 and 1 and the
        // creator the creature.
        let (mut world, mut scripts, c) = scene(&[BEAR]);
        let (asked, log) = order_modal_off(&mut world, &mut scripts, Some(&Rows), c, BEAR);
        assert!(asked, "{log:?}");
        assert!(log.is_empty(), "{log:?}");
        let o = world.get(c).unwrap();
        assert_eq!(o.locals.ints.get("i0"), Some(&USE_ABILITY));
        assert_eq!(o.locals.ints.get("i1"), Some(&BEAR));
        assert_eq!(o.locals.objects.get("o0"), Some(&c));
        assert_eq!(o.locals.objects.get("o1"), Some(&c));
        assert_eq!(o.locals.objects.get("creator"), Some(&c));
        assert!(modes(&world, c).is_empty());
        // An ability not switched on as a mode is not the order's switch-off: the order queues it instead.
        let (asked, _) = order_modal_off(&mut world, &mut scripts, Some(&Rows), c, BEAR);
        assert!(!asked);
    }

    #[test]
    fn a_queued_use_switches_off_the_modes_of_its_condition_group() {
        // QueueCommand's check 0x0071DEE0(0, ability, 0): the bear's group (17007) is the spider's, so the spider goes
        // off; the mode of no group stays. The check is made inside the queueing (the CALL at 0x0073CEF3), by the
        // world's own script machine where the add is handed none.
        let (mut world, scripts, c) = scene(&[SPIDER, OTHER]);
        crate::test_support::install_scripts(&mut world, scripts, Some(&Rows));
        world.add_command(c, use_ability(BEAR, c));
        assert_eq!(modes(&world, c), [OTHER]);
        // An ability of no group switches nothing off.
        world.add_command(c, use_ability(PLAIN, c));
        assert_eq!(modes(&world, c), [OTHER]);
    }

    #[test]
    fn a_changed_appearance_while_shapechanged_switches_off_every_mode_but_the_shapes() {
        // SetAppearanceType (178) to another row: SetAppearance's check 0x0071DEE0(0, 0, 1) finds the creature's valid
        // shapechange effect (the bear's) and switches off the other modes.
        let (mut world, mut scripts, c) = scene(&[BEAR, OTHER]);
        world.get_mut(c).unwrap().effects.push(EffectData {
            id: 1,
            kind: TYPE_SHAPECHANGE,
            ability: BEAR,
            duration_type: 3,
            ..EffectData::default()
        });
        let set = |row: i32| {
            Arc::new(Script::assemble(
                "set",
                vec![
                    Op::Const(Value::Int(0)),
                    Op::Const(Value::Int(row)),
                    Op::SelfObject,
                    Op::Action {
                        command: SET_APPEARANCE_TYPE,
                        args: 3,
                    },
                    Op::Retn,
                ],
            ))
        };
        let run = |world: &mut World, scripts: &mut Table, row: i32| {
            let mut f = crate::scripting::delivery::functions(world);
            f.game.scripts = Some(scripts);
            f.game.tables = Some(&Rows);
            crate::scripting::events::run_event(&mut f, &set(row), c, EventData::new(0)).unwrap();
        };
        // The same row changes nothing, so no check.
        run(&mut world, &mut scripts, 3);
        assert_eq!(modes(&world, c), [OTHER, BEAR]);
        run(&mut world, &mut scripts, 9);
        assert_eq!(world.get(c).unwrap().appearance, 9);
        assert_eq!(modes(&world, c), [BEAR]);
        // Back to itself (-1) with the effect invalid, as during its removal: no shape is found, nothing goes off.
        world.get_mut(c).unwrap().creature.modal.push(OTHER);
        world.get_mut(c).unwrap().effects[0].invalid = true;
        run(&mut world, &mut scripts, -1);
        assert_eq!(world.get(c).unwrap().appearance, 3);
        assert_eq!(modes(&world, c), [OTHER, BEAR]);
    }

    #[test]
    fn set_appearance_0x006c1400_a_new_gender_while_shapechanged_switches_off_every_mode_but_the_shapes() {
        // SetCreatureGender (264) to another gender: SetAppearance (CALL at 0x0065A562) takes the new gender (+0x50) as a
        // changed appearance (0x006C1475), so its check 0x0071DEE0(0, 0, 1) at 0x006C1591 runs. The gender it has changes nothing.
        let (mut world, mut scripts, c) = scene(&[BEAR, OTHER]);
        world.get_mut(c).unwrap().effects.push(EffectData {
            id: 1,
            kind: TYPE_SHAPECHANGE,
            ability: BEAR,
            duration_type: 3,
            ..EffectData::default()
        });
        let set = |gender: i32| {
            Arc::new(Script::assemble(
                "gender",
                vec![
                    Op::Const(Value::Int(gender)),
                    Op::SelfObject,
                    Op::Action {
                        command: crate::scripting::commands::names::SET_CREATURE_GENDER,
                        args: 2,
                    },
                    Op::Retn,
                ],
            ))
        };
        let run = |world: &mut World, scripts: &mut Table, gender: i32| {
            let mut f = crate::scripting::delivery::functions(world);
            f.game.scripts = Some(scripts);
            f.game.tables = Some(&Rows);
            crate::scripting::events::run_event(&mut f, &set(gender), c, EventData::new(0)).unwrap();
        };
        run(&mut world, &mut scripts, 1);
        assert_eq!(modes(&world, c), [OTHER, BEAR]);
        run(&mut world, &mut scripts, 2);
        assert_eq!(modes(&world, c), [BEAR]);
    }

    #[test]
    fn modes_are_walked_in_switch_on_order_and_a_removal_passes_over_the_next() {
        // 0x0071DEE0 walks the stats' vector by index: a mode switched off moves the later ones up and the next is
        // passed over. SPIDER (first on) goes, BEAR (same group) is then at index 0 and the walk is at 1: it stays.
        let (mut world, mut scripts, c) = scene(&[SPIDER, BEAR]);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.scripts = Some(&mut scripts);
        f.game.tables = Some(&Rows);
        f.check_modal_abilities(c, false, BEAR, false);
        assert_eq!(world.get(c).unwrap().creature.modal, [BEAR]);
        // Switched on again later, the mode takes the end of the order, not its id's place.
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.set_modal_ability(c, OTHER, true, false);
        f.set_modal_ability(c, PLAIN, true, false);
        f.set_modal_ability(c, OTHER, true, false);
        assert_eq!(world.get(c).unwrap().creature.modal, [BEAR, OTHER, PLAIN]);
    }

    /// abi_base's integer columns as `(column, row, value)`, every row's BlendTree `t<row>`; a row or column not listed is
    /// a miss.
    struct Columns(&'static [(&'static str, i32, i32)]);

    impl crate::world::game::Data for Columns {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == TABLE_ABILITIES)
                .then(|| {
                    self.0
                        .iter()
                        .find(|&&(c, r, _)| c == column && r == row)
                        .map(|&(_, _, v)| v)
                })
                .flatten()
        }
        fn model_takes_appearance(&self, _: i32, _: i32) -> Option<bool> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == TABLE_ABILITIES && column == BLEND_TREE).then(|| format!("t{row}"))
        }
    }

    /// A creature switched on in `modes`, whose script answers nothing (the modes stay on), with a command under way so
    /// that each switch-off (0x006B9970) takes its mode's tree `t<mode>` off at once.
    fn idle_scene(modes: &[i32]) -> (World, Table, u32) {
        let (mut world, mut scripts, c) = scene(modes);
        script_of(&mut scripts, Vec::new());
        world.add_command(c, waiting());
        world.start_next(c, None);
        (world, scripts, c)
    }

    /// `0x0071DEE0(auto_cancel, ability, shapechange)` on `c`: the modes it switched off, in order, read from their trees.
    fn asked_off(
        world: &mut World,
        scripts: &mut Table,
        data: &Columns,
        c: u32,
        auto_cancel: bool,
        ability: i32,
        shapechange: bool,
    ) -> Vec<i32> {
        let mut f = crate::scripting::delivery::functions(world);
        f.game.scripts = Some(scripts);
        f.game.tables = Some(data);
        f.check_modal_abilities(c, auto_cancel, ability, shapechange);
        std::mem::take(&mut world.get_mut(c).unwrap().creature.blend_tree_changes)
            .into_iter()
            .map(|t| t.tree[1..].parse().unwrap())
            .collect()
    }

    fn shapechange(ability: i32) -> EffectData {
        EffectData {
            kind: TYPE_SHAPECHANGE,
            ability,
            duration_type: 3,
            ..EffectData::default()
        }
    }

    #[test]
    fn check_modal_abilities_0x0071dee0_auto_cancel_switches_off_the_modes_with_bit_0() {
        // 0x0071E026..0x0071E049: AutoCancel (0x56625C69) & 1, read only with auto_cancel set.
        static ROWS: Columns = Columns(&[("AutoCancel", 1, 1), ("AutoCancel", 2, 2), ("AutoCancel", 3, 3)]);
        let (mut world, mut scripts, c) = idle_scene(&[1, 2, 3]);
        assert_eq!(asked_off(&mut world, &mut scripts, &ROWS, c, true, 0, false), [1, 3]);
        assert!(asked_off(&mut world, &mut scripts, &ROWS, c, false, 0, false).is_empty());
    }

    #[test]
    fn check_modal_abilities_0x0071dee0_switches_off_the_modes_of_the_abilitys_condition_group() {
        // 0x0071DF15 and 0x0071E054..0x0071E07B: the ability's Condition_Group (0xE443ACF6), when not 0, against each mode's.
        static ROWS: Columns = Columns(&[
            ("Condition_Group", 10, 7),
            ("Condition_Group", 11, 8),
            ("Condition_Group", 12, 7),
            ("Condition_Group", 13, 0),
            ("Condition_Group", 14, 7),
        ]);
        let (mut world, mut scripts, c) = idle_scene(&[10, 11, 12, 13]);
        // The asked ability goes too where it is on.
        assert_eq!(
            asked_off(&mut world, &mut scripts, &ROWS, c, false, 10, false),
            [10, 12]
        );
        assert_eq!(
            asked_off(&mut world, &mut scripts, &ROWS, c, false, 14, false),
            [10, 12]
        );
        // No ability, an ability of group 0, an ability with no row: no group, nothing off.
        for ability in [0, 13, 99] {
            assert!(
                asked_off(&mut world, &mut scripts, &ROWS, c, false, ability, false).is_empty(),
                "{ability}"
            );
        }
    }

    #[test]
    fn check_modal_abilities_0x0071dee0_a_held_shapechange_switches_off_every_mode_but_its_own() {
        // 0x0071E086..0x0071E097: shapechange set, a shape found and the mode not its ability.
        static ROWS: Columns = Columns(&[]);
        let (mut world, mut scripts, c) = idle_scene(&[21, 20, 22]);
        assert!(
            asked_off(&mut world, &mut scripts, &ROWS, c, false, 0, true).is_empty(),
            "no shape held"
        );
        world.get_mut(c).unwrap().effects.push(shapechange(20));
        assert_eq!(asked_off(&mut world, &mut scripts, &ROWS, c, false, 0, true), [21, 22]);
        assert!(
            asked_off(&mut world, &mut scripts, &ROWS, c, false, 0, false).is_empty(),
            "shapechange clear"
        );
    }

    #[test]
    fn check_modal_abilities_0x0071dee0_spares_the_first_shapechange_get_ability_effects_keeps() {
        // GetAbilityEffects (0x00A64FA0, CollectEffects 0x00A64D80) passes over an ability of 0, a duration type of 1, 5 or 6
        // and an invalid effect; the first type 1004 left is the shape (the break at 0x0071DFA9).
        static ROWS: Columns = Columns(&[]);
        let (mut world, mut scripts, c) = idle_scene(&[30, 31, 32, 33, 34, 35]);
        let o = world.get_mut(c).unwrap();
        o.effects.push(shapechange(0));
        for (ability, duration) in [
            (30, DURATION_INSTANT),
            (31, crate::game::effects::DURATION_INNATE),
            (32, crate::game::effects::DURATION_DEATH),
        ] {
            o.effects.push(EffectData {
                duration_type: duration,
                ..shapechange(ability)
            });
        }
        o.effects.push(EffectData {
            invalid: true,
            ..shapechange(33)
        });
        o.effects.push(shapechange(34));
        o.effects.push(shapechange(35));
        assert_eq!(
            asked_off(&mut world, &mut scripts, &ROWS, c, false, 0, true),
            [30, 31, 32, 33, 35]
        );
    }

    #[test]
    fn check_modal_abilities_0x0071dee0_switches_off_through_the_creatures_script() {
        // The call is SwitchModalAbilityOff (0x0071E0A1): the creature's script deactivates the mode, or it stays on.
        let (mut world, mut scripts, c) = scene(&[PLAIN]);
        script_of(&mut scripts, Vec::new());
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.scripts = Some(&mut scripts);
        f.game.tables = Some(&Rows);
        f.check_modal_abilities(c, true, 0, false);
        assert_eq!(modes(&world, c), [PLAIN]);
        let (mut world, mut scripts, c) = scene(&[PLAIN]);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.scripts = Some(&mut scripts);
        f.game.tables = Some(&Rows);
        f.check_modal_abilities(c, true, 0, false);
        assert!(modes(&world, c).is_empty());
        assert_eq!(world.get(c).unwrap().locals.ints.get("i1"), Some(&PLAIN));
    }

    #[test]
    fn check_modal_abilities_0x0071dee0_walks_by_index_so_a_removal_passes_over_the_next() {
        // The size read again each step (0x0071E0AB): 1 goes, 2 moves to index 0 and the walk is at 1.
        static ROWS: Columns = Columns(&[("AutoCancel", 1, 1), ("AutoCancel", 2, 1), ("AutoCancel", 3, 0)]);
        let (mut world, mut scripts, c) = scene(&[1, 2, 3]);
        let run = |world: &mut World, scripts: &mut Table| {
            let mut f = crate::scripting::delivery::functions(world);
            f.game.scripts = Some(scripts);
            f.game.tables = Some(&ROWS);
            f.check_modal_abilities(c, true, 0, false);
        };
        run(&mut world, &mut scripts);
        assert_eq!(world.get(c).unwrap().creature.modal, [2, 3]);
        run(&mut world, &mut scripts);
        assert_eq!(world.get(c).unwrap().creature.modal, [3]);
    }

    #[test]
    fn check_modal_abilities_0x0071dee0_switches_a_mode_off_once_whichever_tests_hold() {
        // The first test that holds jumps to the call (0x0071E052, 0x0071E084): one switch-off for a mode all three would take.
        static ROWS: Columns = Columns(&[
            ("AutoCancel", 40, 1),
            ("Condition_Group", 40, 7),
            ("Condition_Group", 41, 7),
        ]);
        let (mut world, mut scripts, c) = idle_scene(&[40]);
        world.get_mut(c).unwrap().effects.push(shapechange(42));
        assert_eq!(asked_off(&mut world, &mut scripts, &ROWS, c, true, 41, true), [40]);
    }

    #[test]
    fn check_modal_abilities_0x0071dee0_keeps_the_last_column_value_for_a_row_the_table_lacks() {
        // AutoCancel and the mode's Condition_Group start at 0 (0x0071DFEC, 0x0071DFF0) and a miss writes nothing: a row
        // missing takes the previous mode's value.
        static ROWS: Columns = Columns(&[
            ("AutoCancel", 51, 1),
            ("AutoCancel", 53, 0),
            ("Condition_Group", 60, 7),
            ("Condition_Group", 61, 7),
            ("Condition_Group", 63, 8),
        ]);
        let (mut world, mut scripts, c) = idle_scene(&[50, 51, 52, 53, 54]);
        assert_eq!(asked_off(&mut world, &mut scripts, &ROWS, c, true, 0, false), [51, 52]);
        let (mut world, mut scripts, c) = idle_scene(&[62, 61, 64, 63, 65]);
        assert_eq!(
            asked_off(&mut world, &mut scripts, &ROWS, c, false, 60, false),
            [61, 64]
        );
    }

    #[test]
    fn check_modal_abilities_0x0071dee0_checks_nothing_but_a_creature() {
        // The stats are a creature's: an object of another kind with modes listed is not walked.
        static ROWS: Columns = Columns(&[("AutoCancel", 1, 1)]);
        let (mut world, mut scripts, _) = scene(&[]);
        let p = world.add(ObjectType::Placeable, "p", "p", world.module(), Vec3::ZERO);
        let o = world.get_mut(p).unwrap();
        o.script = "form_core".into();
        o.creature.modal.push(1);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.scripts = Some(&mut scripts);
        f.game.tables = Some(&ROWS);
        f.check_modal_abilities(p, true, 0, false);
        let o = world.get(p).unwrap();
        assert_eq!(o.creature.modal, [1]);
        assert!(o.locals.ints.is_empty());
        assert!(o.commands.is_empty() && o.creature.blend_tree_changes.is_empty());
    }

    #[test]
    fn a_players_ability_order_switches_off_its_group_before_the_order_call_returns() {
        // QueueCommand 0x0073CD10 runs the check inside the queueing (0x0073CEF3): no dispatch between.
        let (mut world, mut scripts, c) = scene(&[SPIDER, OTHER]);
        let (queued, log) = queue_player_command_now(&mut world, &mut scripts, Some(&Rows), c, use_ability(BEAR, c));
        assert!(queued && log.is_empty(), "{log:?}");
        assert_eq!(modes(&world, c), [OTHER]);
    }

    #[test]
    fn setting_off_to_move_cancels_the_modes_that_ask_for_it() {
        // The movement sub-actions' (1, 0, 0) check: only a mode whose AutoCancel has bit 0 goes (0x007A8E06).
        let (mut world, mut scripts, c) = scene(&[PLAIN, OTHER]);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.scripts = Some(&mut scripts);
        f.game.tables = Some(&Rows);
        f.cancel_auto_modals(c);
        assert_eq!(modes(&world, c), [OTHER]);
    }

    #[test]
    fn a_sustained_modes_blend_tree_goes_on_and_off_with_it() {
        // 0x0071DA90 queues the tree on (0x88) and off (0x89) as a PlayAnimation command; the switch-off by the engine (0x006B9970)
        // queues one for a creature with no command under way and applies the tree at once for one with a command under way.
        let (mut world, mut scripts, c) = scene(&[]);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Rows);
        f.set_modal_ability(c, BEAR, true, false);
        f.set_modal_ability(c, OTHER, true, false);
        let tree = |kind| (kind, "bear_tree".to_owned());
        // A script's switch-on is kind 1 (the tree first), the off kind 2.
        assert_eq!(asked_trees(&mut world, c), [tree(1)]);
        // The script's own switch-off queues its command first; the engine's, asked after the event, still finds none under
        // way (0x0073C600 reads the command begun, not the queue) and queues its own behind it.
        order_modal_off(&mut world, &mut scripts, Some(&Rows), c, BEAR);
        assert_eq!(asked_trees(&mut world, c), [tree(2), tree(2)]);
        let direct = [BlendTreeChange {
            tree: "bear_tree".into(),
        }];
        assert!(world.get(c).unwrap().creature.blend_tree_changes.is_empty());
        world.get_mut(c).unwrap().creature.modal.push(BEAR);
        world.add_command(c, use_ability(PLAIN, c));
        world.start_next(c, None);
        order_modal_off(&mut world, &mut scripts, Some(&Rows), c, BEAR);
        assert_eq!(asked_trees(&mut world, c), [tree(2)]);
        assert_eq!(world.get(c).unwrap().creature.blend_tree_changes, direct);
    }

    /// The creature's script replaced by one of `ops`, then a return.
    fn script_of(scripts: &mut Table, mut ops: Vec<Op>) {
        ops.push(Op::Retn);
        scripts
            .0
            .insert("form_core".to_owned(), Arc::new(Script::assemble("form_core", ops)));
    }

    /// A command that is not a mode's: a wait.
    fn waiting() -> CommandData {
        CommandData {
            kind: crate::game::commands::WAIT,
            floats: vec![1.0],
            ..CommandData::default()
        }
    }

    fn bear_off() -> Vec<BlendTreeChange> {
        vec![BlendTreeChange {
            tree: "bear_tree".into(),
        }]
    }

    #[test]
    fn switch_modal_ability_off_0x006b9970_leaves_the_modal_list_to_the_script() {
        // Nothing in 0x006B9970 writes the stats' +0xF8 list: a script that does nothing leaves the mode on.
        let (mut world, mut scripts, c) = scene(&[BEAR, OTHER]);
        script_of(&mut scripts, Vec::new());
        let (asked, log) = order_modal_off(&mut world, &mut scripts, Some(&Rows), c, BEAR);
        assert!(asked && log.is_empty(), "{log:?}");
        assert_eq!(modes(&world, c), [OTHER, BEAR]);
    }

    #[test]
    fn switch_modal_ability_off_0x006b9970_changes_no_tree_for_an_ability_without_one() {
        // An empty BlendTree (0x70F463FA) jumps past the tree step (0x006B9A6D), with or without a command.
        let (mut world, mut scripts, c) = scene(&[OTHER]);
        script_of(&mut scripts, Vec::new());
        order_modal_off(&mut world, &mut scripts, Some(&Rows), c, OTHER);
        let o = world.get(c).unwrap();
        assert!(o.commands.is_empty() && o.current.is_none());
        assert!(o.creature.blend_tree_changes.is_empty());
        world.add_command(c, waiting());
        order_modal_off(&mut world, &mut scripts, Some(&Rows), c, OTHER);
        let o = world.get(c).unwrap();
        assert_eq!(o.commands.len(), 1);
        assert!(o.creature.blend_tree_changes.is_empty());
    }

    #[test]
    fn switch_modal_ability_off_0x006b9970_queues_the_tree_off_for_a_creature_with_no_command() {
        // GetCurrentCommandType 0 (an empty list): QueuePlayAnimation(block, front 1, static 1, 0) of row 0x89, kind 2 at block+8,
        // the tree's name as string 0 (0x006B9A83 to 0x006B9AC4); nothing applied at once.
        let (mut world, mut scripts, c) = scene(&[BEAR]);
        script_of(&mut scripts, Vec::new());
        order_modal_off(&mut world, &mut scripts, Some(&Rows), c, BEAR);
        let o = world.get(c).unwrap();
        assert!(o.creature.blend_tree_changes.is_empty());
        assert!(o.current.is_none());
        assert_eq!(o.commands.len(), 1);
        let command = &o.commands[0];
        assert_eq!(command.kind, crate::game::commands::PLAY_ANIMATION);
        assert!(command.is_static);
        assert_eq!(command.ints[0], ANIM_MODAL_EXIT);
        assert_eq!(command.ints[TREE_KIND_INT], crate::animation::trees::REMOVE);
        assert_eq!(command.strings, ["bear_tree"]);
    }

    #[test]
    fn switch_modal_ability_off_0x006b9970_applies_the_tree_off_at_once_under_a_command() {
        // A command under way (0x0073C600 not 0): ApplyAnimationTree(2, tree, 0) at once (0x006B9AF0), no command queued.
        let (mut world, mut scripts, c) = scene(&[BEAR]);
        script_of(&mut scripts, Vec::new());
        world.add_command(c, waiting());
        world.start_next(c, None);
        order_modal_off(&mut world, &mut scripts, Some(&Rows), c, BEAR);
        let o = world.get(c).unwrap();
        assert_eq!(o.creature.blend_tree_changes, bear_off());
        assert!(o.commands.is_empty());
        assert_eq!(o.current.as_ref().map(|k| k.kind), Some(crate::game::commands::WAIT));
    }

    #[test]
    fn switch_modal_ability_off_0x006b9970_queues_the_tree_off_with_a_command_queued_and_not_begun() {
        // 0x006B9A75: the test is of the command under way; one queued and not begun leaves the answer 0, so the tree's 0x89
        // command is queued (static, in front of what waits).
        let (mut world, mut scripts, c) = scene(&[BEAR]);
        script_of(&mut scripts, Vec::new());
        world.add_command(c, waiting());
        order_modal_off(&mut world, &mut scripts, Some(&Rows), c, BEAR);
        let o = world.get(c).unwrap();
        assert!(o.creature.blend_tree_changes.is_empty());
        assert!(o.current.is_none());
        let kinds: Vec<i32> = o.commands.iter().map(|k| k.kind).collect();
        assert_eq!(
            kinds,
            [crate::game::commands::PLAY_ANIMATION, crate::game::commands::WAIT]
        );
        assert_eq!(
            asked_trees(&mut world, c),
            [(crate::animation::trees::REMOVE, "bear_tree".to_owned())]
        );
    }

    #[test]
    fn switch_modal_ability_off_0x006b9970_reads_the_current_command_after_the_script_has_run() {
        // The event runs (0x006B9A3C) before GetCurrentCommandType (0x006B9A75), which reads the command under way: a script
        // that queues a command (the mode's own 0x89 from SetModalAbilityGUI) starts none, so the engine's is queued too...
        let (mut world, mut scripts, c) = scene(&[BEAR]);
        order_modal_off(&mut world, &mut scripts, Some(&Rows), c, BEAR);
        assert!(world.get(c).unwrap().creature.blend_tree_changes.is_empty());
        let remove = (crate::animation::trees::REMOVE, "bear_tree".to_owned());
        assert_eq!(asked_trees(&mut world, c), [remove.clone(), remove]);
        // ...and one that clears the creature's commands (ClearAllCommands(OBJECT_SELF, 1)) leaves the engine's alone.
        let (mut world, mut scripts, c) = scene(&[BEAR]);
        script_of(
            &mut scripts,
            vec![
                Op::Const(Value::Int(1)),
                Op::SelfObject,
                Op::Action {
                    command: crate::scripting::commands::names::CLEAR_ALL_COMMANDS,
                    args: 2,
                },
                Op::MovSp(-4),
            ],
        );
        world.add_command(c, waiting());
        let (_, log) = order_modal_off(&mut world, &mut scripts, Some(&Rows), c, BEAR);
        assert!(log.is_empty(), "{log:?}");
        assert!(world.get(c).unwrap().creature.blend_tree_changes.is_empty());
        assert_eq!(
            asked_trees(&mut world, c),
            [(crate::animation::trees::REMOVE, "bear_tree".to_owned())]
        );
    }

    /// The trees the PlayAnimation commands queued on `c` carry, as `(kind, name)`, the queue emptied.
    fn asked_trees(world: &mut World, c: u32) -> Vec<(i32, String)> {
        std::mem::take(&mut world.get_mut(c).unwrap().commands)
            .into_iter()
            .filter_map(
                |command| match crate::game::performing::animation_tree_order(&command) {
                    Some((crate::world::properties::TreeOrder::Apply { kind, name }, _)) => Some((kind, name)),
                    _ => None,
                },
            )
            .collect()
    }

    fn hold(world: &mut World, c: u32, slot: i32, base_item: i32) {
        let item = world.add(
            ObjectType::Item,
            "i",
            "i",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        world.get_mut(item).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
            base_item,
            stack: 1,
            ..Default::default()
        }));
        world.get_mut(c).unwrap().equipped.insert(slot, item);
    }

    #[test]
    fn a_quiet_modal_toggle_still_queues_the_blend_tree_with_its_value_zero() {
        // 0x0071DC47: a save load's SetModalAbilityGUI(id, 1, quiet 1) queues the 0x88 animation all the same; quiet is only the
        // sub-action's value (quiet == 0), 0 here, 1 for a script's call.
        let (mut world, _, c) = scene(&[]);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Rows);
        f.set_modal_ability(c, BEAR, true, true);
        // The kind is 0 (the tree last in the list) for a quiet call, not the script's 1.
        assert_eq!(asked_trees(&mut world, c), [(0, "bear_tree".to_owned())]);
    }

    /// 0x0071DBB6 to 0x0071DBCA: off takes a listed mode out (VectorRemoveValue 0x004E9640), the others kept in their order; a
    /// mode not listed leaves the list as it is.
    #[test]
    fn set_modal_ability_gui_0x0071da90_off_takes_out_only_a_listed_mode() {
        let (mut world, _, c) = scene(&[SPIDER, OTHER, PLAIN]);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Rows);
        f.set_modal_ability(c, OTHER, false, false);
        assert_eq!(f.game.world.get(c).unwrap().creature.modal, [SPIDER, PLAIN]);
        f.set_modal_ability(c, BEAR, false, false);
        assert_eq!(world.get(c).unwrap().creature.modal, [SPIDER, PLAIN]);
    }

    /// The jumps at 0x0071DBBD and 0x0071DC2C go past the tree to SetAbilityGuiAttribute with EBP still 0x80000000: a call that
    /// changes nothing queues no tree and tells the interface INT_MIN.
    #[test]
    fn set_modal_ability_gui_0x0071da90_an_unchanged_call_queues_nothing_and_tells_int_min() {
        let (mut world, _, c) = scene(&[BEAR]);
        world.interface.quickbars.insert(c, Default::default());
        world
            .get_mut(c)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, BEAR);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Rows);
        f.set_modal_ability(c, BEAR, true, false);
        assert!(f.game.world.get(c).unwrap().commands.is_empty());
        assert_eq!(
            f.game.world.get(c).unwrap().creature.ability_gui,
            [AbilityGuiAttribute {
                ability: BEAR,
                value: i32::MIN
            }]
        );
        f.set_modal_ability(c, BEAR, false, false);
        f.set_modal_ability(c, BEAR, false, true);
        let o = world.get(c).unwrap();
        assert_eq!(o.commands.len(), 1, "the one change's 0x89 alone");
        assert_eq!(o.creature.ability_status(BEAR), i32::MIN);
    }

    /// 0x0071DC6C to 0x0071DC89: on queues a static PlayAnimation of row 0x88 at the front of the queue (QueuePlayAnimation
    /// 0x0073D150, front 1), ahead of a command already queued; its kind is 1 for a script's call.
    #[test]
    fn set_modal_ability_gui_0x0071da90_on_queues_0x88_at_the_front() {
        let (mut world, _, c) = scene(&[]);
        world.add_command(c, waiting());
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Rows);
        f.set_modal_ability(c, BEAR, true, false);
        let o = world.get(c).unwrap();
        assert_eq!(o.commands.len(), 2);
        let command = &o.commands[0];
        assert_eq!(command.kind, crate::game::commands::PLAY_ANIMATION);
        assert!(command.is_static);
        assert_eq!(command.ints[0], ANIM_MODAL_ENTER);
        assert_eq!(command.ints[TREE_KIND_INT], crate::animation::trees::APPLY_FIRST);
        assert_eq!(command.strings, ["bear_tree"]);
        assert_eq!(o.commands[1].kind, crate::game::commands::WAIT);
    }

    /// 0x0071DBFB to 0x0071DC16: off queues a static PlayAnimation of row 0x89 at the front, its kind 2 whatever quiet is.
    #[test]
    fn set_modal_ability_gui_0x0071da90_off_queues_0x89_of_kind_2_at_the_front_quiet_or_not() {
        for quiet in [false, true] {
            let (mut world, _, c) = scene(&[BEAR]);
            world.add_command(c, waiting());
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = Some(&Rows);
            f.set_modal_ability(c, BEAR, false, quiet);
            let o = world.get(c).unwrap();
            assert_eq!(o.commands.len(), 2, "{quiet}");
            let command = &o.commands[0];
            assert_eq!(command.kind, crate::game::commands::PLAY_ANIMATION, "{quiet}");
            assert!(command.is_static, "{quiet}");
            assert_eq!(command.ints[0], ANIM_MODAL_EXIT, "{quiet}");
            assert_eq!(command.ints[TREE_KIND_INT], crate::animation::trees::REMOVE, "{quiet}");
            assert_eq!(command.strings, ["bear_tree"], "{quiet}");
        }
    }

    /// 0x0071DAC8: stats with no creature jump to the end: nothing is listed, queued or told.
    #[test]
    fn set_modal_ability_gui_0x0071da90_does_nothing_without_a_creature() {
        let (mut world, _, c) = scene(&[]);
        let missing = c + 1000;
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Rows);
        f.set_modal_ability(missing, BEAR, true, false);
        assert!(world.get(missing).is_none());
        let o = world.get(c).unwrap();
        assert!(o.creature.modal.is_empty() && o.commands.is_empty() && o.creature.ability_gui.is_empty());
    }

    #[test]
    fn a_modal_toggle_asks_for_its_animation_only_on_a_change_and_the_hands_allow_it_either_way() {
        // 0x0071DA90: the blend tree is queued inside the branch that changed the list, on and off alike, when the ability
        // has a tree and `ok` (either hand reading 1, an empty hand counting as 1); an unchanged call asks nothing.
        use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND};
        let (mut world, _, c) = scene(&[]);
        let toggle = |world: &mut World, ability, on| {
            let mut f = crate::scripting::delivery::functions(world);
            f.game.tables = Some(&Rows);
            f.set_modal_ability(c, ability, on, false);
            asked_trees(world, c).len()
        };
        // Twice on is one request, twice off is one.
        assert_eq!([toggle(&mut world, BEAR, true), toggle(&mut world, BEAR, true)], [1, 0]);
        assert_eq!(
            [toggle(&mut world, BEAR, false), toggle(&mut world, BEAR, false)],
            [1, 0]
        );
        // Two shields (value 0 in both hands): neither on nor off asks, the list still changes.
        hold(&mut world, c, SLOT_MAIN, SHIELD);
        hold(&mut world, c, SLOT_OFFHAND, SHIELD);
        assert_eq!(toggle(&mut world, BEAR, true), 0);
        assert_eq!(modes(&world, c), [BEAR]);
        assert_eq!(toggle(&mut world, BEAR, false), 0);
        assert!(modes(&world, c).is_empty());
        // A shield and an empty hand: the empty hand counts as 1, so both ask.
        world.get_mut(c).unwrap().equipped.remove(&SLOT_OFFHAND);
        assert_eq!(
            [toggle(&mut world, BEAR, true), toggle(&mut world, BEAR, false)],
            [1, 1]
        );
        // A base item with no row reads 1 as well.
        hold(&mut world, c, SLOT_OFFHAND, 99);
        assert_eq!(toggle(&mut world, BEAR, true), 1);
        // An ability without a tree asks nothing, and its list changes.
        assert_eq!(toggle(&mut world, OTHER, true), 0);
        assert_eq!(modes(&world, c), [OTHER, BEAR]);
    }

    /// Fixture: an ability kind that is neither none (0) nor an item's, so `FindInstance` looks in the creature's own list.
    const TALENT_KIND: i32 = 1;

    #[test]
    fn the_interface_is_told_of_every_call_and_a_repeat_leaves_int_min() {
        // 0x0071DA90's last call, SetAbilityGuiAttribute 0x00719A40 (stores its value): 1 on, 0 off, INT_MIN for a call that
        // changed nothing.
        let (mut world, _, c) = scene(&[]);
        let gui = |w: &World| w.get(c).unwrap().creature.ability_gui.clone();
        let told = |value| [AbilityGuiAttribute { ability: OTHER, value }];
        // The stats' CreatureAbilities and the ability's instance, which SetAbilityGuiAttribute needs (0x00719A48, 0x00719A58).
        world.interface.quickbars.insert(c, Default::default());
        world
            .get_mut(c)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, OTHER);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Rows);
        f.set_modal_ability(c, OTHER, false, false);
        assert_eq!(gui(&world), told(i32::MIN));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Rows);
        f.set_modal_ability(c, OTHER, true, false);
        assert_eq!(f.game.world.get(c).unwrap().creature.ability_gui, told(1));
        f.set_modal_ability(c, OTHER, true, false);
        assert_eq!(gui(&world), told(i32::MIN));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Rows);
        f.set_modal_ability(c, OTHER, false, false);
        assert_eq!(gui(&world), told(0));
    }

    /// `SetAbilityGuiAttribute` (0x00719A40) writes nothing for a creature whose stats have no `CreatureAbilities`
    /// (0x00719A48) or no instance of the ability (0x00719A58), so a mode switched for it tells the interface nothing.
    #[test]
    fn set_ability_gui_attribute_0x00719a40_tells_nothing_without_the_abilities_or_the_instance() {
        let (mut world, _, c) = scene(&[]);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Rows);
        f.set_modal_ability(c, OTHER, true, false);
        assert!(
            world.get(c).unwrap().creature.ability_gui.is_empty(),
            "no CreatureAbilities"
        );
        world.interface.quickbars.insert(c, Default::default());
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Rows);
        f.set_modal_ability(c, OTHER, false, false);
        assert!(
            world.get(c).unwrap().creature.ability_gui.is_empty(),
            "no instance of the ability"
        );
        assert!(
            world.get(c).unwrap().creature.modal.is_empty(),
            "the mode itself still switched"
        );
    }

    /// An item's ability (AbilityType 4) for `KINDED_ROWS`.
    const ITEM_POWER: i32 = 500;
    /// An ability with no AbilityType for `KINDED_ROWS`.
    const UNTYPED: i32 = 600;

    /// abi_base's AbilityType alone: PLAIN and OTHER a talent's, ITEM_POWER an item's, UNTYPED none.
    const KINDED_ROWS: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[
            (TABLE_ABILITIES, "AbilityType", PLAIN, TALENT_KIND),
            (TABLE_ABILITIES, "AbilityType", OTHER, TALENT_KIND),
            (
                TABLE_ABILITIES,
                "AbilityType",
                ITEM_POWER,
                crate::game::combat::ability::ITEM_TYPE,
            ),
        ],
        ..crate::test_support::Tables::NONE
    };

    /// A mode switched on for `c` through `Engine_SetModalAbilityGUI`, whose last call is SetAbilityGuiAttribute(ability, 1).
    fn switch_on(world: &mut World, c: u32, ability: i32) {
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = Some(&KINDED_ROWS);
        f.set_modal_ability(c, ability, true, false);
    }

    #[test]
    fn set_ability_gui_attribute_0x00719a40_writes_nothing_for_stats_without_their_creature_abilities() {
        // partyData (+0x1B4) null: the JZ at 0x00719A48, whatever the value.
        let (mut world, _, c) = scene(&[]);
        let o = world.get_mut(c).unwrap();
        o.abilities
            .give(crate::game::abilities::held::AbilityType::Talent, OTHER);
        for value in [0, 1, i32::MIN] {
            assert!(!o.set_ability_gui_attribute(false, true, OTHER, value), "{value}");
        }
        assert!(o.creature.ability_gui.is_empty());
        // Through its caller: a creature with the ability but no quickbars is told nothing.
        switch_on(&mut world, c, OTHER);
        assert!(world.get(c).unwrap().creature.ability_gui.is_empty());
    }

    #[test]
    fn set_ability_gui_attribute_0x00719a40_writes_nothing_for_an_ability_find_instance_misses() {
        // FindInstance(ability, 0) none: the JZ at 0x00719A58. No AbilityType, a talent the creature lacks, an item's with no
        // item instance.
        let (mut world, _, c) = scene(&[]);
        world.interface.quickbars.insert(c, Default::default());
        world
            .get_mut(c)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, UNTYPED);
        world
            .get_mut(c)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, ITEM_POWER);
        let data: Option<&dyn crate::world::game::Data> = Some(&KINDED_ROWS);
        for ability in [UNTYPED, OTHER, ITEM_POWER] {
            assert!(
                !crate::game::combat::ability::find_instance(&world, data, c, ability),
                "{ability}"
            );
            switch_on(&mut world, c, ability);
        }
        let o = world.get_mut(c).unwrap();
        assert!(o.creature.ability_gui.is_empty());
        assert!(!o.set_ability_gui_attribute(true, false, OTHER, 1));
        assert!(o.creature.ability_gui.is_empty());
    }

    #[test]
    fn set_ability_gui_attribute_0x00719a40_stores_the_value_as_given_over_the_last() {
        // Attribute<int>::Set (slot +0x54 of +0x68, 0x00719A68) with the value pushed at 0x00719A67: whatever it is, it replaces.
        let (mut world, _, c) = scene(&[OTHER]);
        let o = world.get_mut(c).unwrap();
        for value in [0, 1, i32::MIN, 5, 1] {
            assert!(o.set_ability_gui_attribute(true, true, OTHER, value), "{value}");
            assert_eq!(o.creature.ability_status(OTHER), value);
            assert_eq!(o.creature.ability_gui, [AbilityGuiAttribute { ability: OTHER, value }]);
        }
    }

    #[test]
    fn set_ability_gui_attribute_0x00719a40_finds_an_items_ability_among_the_item_instances() {
        // FindInstance (0x0062AF90) walks GetInstanceList(4) (0x00629F90) for an item's ability: the party's item instances, not
        // the creature's own abilities.
        let (mut world, _, c) = scene(&[]);
        world.interface.quickbars.insert(c, Default::default());
        world.party_state.item_abilities.insert(
            c,
            vec![crate::game::party::item_abilities::ItemInstance {
                ability: ITEM_POWER,
                tag: "ring".into(),
                item: 5,
            }],
        );
        let data: Option<&dyn crate::world::game::Data> = Some(&KINDED_ROWS);
        assert!(crate::game::combat::ability::find_instance(&world, data, c, ITEM_POWER));
        switch_on(&mut world, c, ITEM_POWER);
        assert_eq!(
            world.get(c).unwrap().creature.ability_gui,
            [AbilityGuiAttribute {
                ability: ITEM_POWER,
                value: 1
            }]
        );
    }

    #[test]
    fn set_ability_gui_attribute_0x00719a40_writes_one_abilitys_status_alone() {
        // The write goes to the instance found for the ability given: another ability's Status is left as it was.
        let (mut world, _, c) = scene(&[]);
        let o = world.get_mut(c).unwrap();
        assert!(o.set_ability_gui_attribute(true, true, OTHER, 1));
        assert!(o.set_ability_gui_attribute(true, true, PLAIN, 0));
        assert_eq!(o.creature.ability_status(OTHER), 1);
        assert!(o.set_ability_gui_attribute(true, true, OTHER, 0));
        assert_eq!(o.creature.ability_status(PLAIN), 0);
        assert_eq!(
            o.creature.ability_gui,
            [
                AbilityGuiAttribute {
                    ability: OTHER,
                    value: 0
                },
                AbilityGuiAttribute {
                    ability: PLAIN,
                    value: 0
                }
            ]
        );
    }

    #[test]
    fn a_modes_status_is_what_the_interface_was_last_told_else_its_listing() {
        let (mut world, _, c) = scene(&[]);
        assert_eq!(world.get(c).unwrap().creature.ability_status(OTHER), 0);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Rows);
        f.set_modal_ability(c, OTHER, true, false);
        assert_eq!(world.get(c).unwrap().creature.ability_status(OTHER), 1);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Rows);
        f.set_modal_ability(c, OTHER, false, false);
        assert_eq!(world.get(c).unwrap().creature.ability_status(OTHER), 0);
        // A mode listed by a save's load, never told: the model load's 1 (0x006C0560).
        world.get_mut(c).unwrap().creature.modal.push(BEAR);
        assert_eq!(world.get(c).unwrap().creature.ability_status(BEAR), 1);
    }

    /// The kinds a creature's animation base is made with, by the row it was made for (apr_base's ModelType: a humanoid's
    /// P is 15, a bear's S is 1); the kind a row asks, as core's `ModelKind` gives it.
    struct Kinds;

    const HUMANOID: i32 = 3;
    const OTHER_HUMANOID: i32 = 4;

    impl crate::world::game::Data for Kinds {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn model_takes_appearance(&self, first: i32, new: i32) -> Option<bool> {
            // A first row of no kind (0) has no animation base, so no test (AnimBase::Create 0x00A61770).
            let mask = |row| match row {
                0 => 0,
                BEAR => 1,
                _ => 15,
            };
            let kind = |row| if row == BEAR { 1 } else { 8 };
            (mask(first) != 0).then(|| kind(new) & mask(first) != 0)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    #[test]
    fn a_humanoid_that_became_a_bear_keeps_the_kinds_of_its_first_model_and_returns() {
        // The kind mask is the first appearance's (+0x10, written by the constructors alone), so a hero that took a bear's
        // row can take a humanoid's again, by SetAppearanceType(-1) or by a row (0x00674C80, DAOLib dev/CHARACTERS.md).
        let (mut world, _, c) = scene(&[]);
        assert_eq!(world.get(c).unwrap().appearance, HUMANOID);
        let set = |world: &mut World, row| {
            let mut f = crate::scripting::delivery::functions(world);
            f.game.tables = Some(&Kinds);
            let script = Arc::new(Script::assemble(
                "set",
                vec![
                    Op::Const(Value::Int(0)),
                    Op::Const(Value::Int(row)),
                    Op::SelfObject,
                    Op::Action {
                        command: SET_APPEARANCE_TYPE,
                        args: 3,
                    },
                    Op::Retn,
                ],
            ));
            crate::scripting::events::run_event(&mut f, &script, c, EventData::new(0)).unwrap();
        };
        set(&mut world, BEAR);
        assert_eq!(world.get(c).unwrap().appearance, BEAR);
        set(&mut world, OTHER_HUMANOID);
        assert_eq!(world.get(c).unwrap().appearance, OTHER_HUMANOID);
        set(&mut world, BEAR);
        set(&mut world, -1);
        assert_eq!(world.get(c).unwrap().appearance, HUMANOID);
    }

    #[test]
    fn a_creature_made_with_no_kind_has_no_base_and_takes_any_row() {
        // Character creation's hero is made with the template's row 0, a kind of none: no animation base is made for it
        // (AnimBase::Create 0x00A61770), so SETAPPEARANCETYPE (0x00674C80) tests nothing and the script's row is taken.
        let (mut world, _, c) = scene(&[]);
        world.get_mut(c).unwrap().appearance = 0;
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Kinds);
        let script = Arc::new(Script::assemble(
            "set",
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(BEAR)),
                Op::SelfObject,
                Op::Action {
                    command: SET_APPEARANCE_TYPE,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        crate::scripting::events::run_event(&mut f, &script, c, EventData::new(0)).unwrap();
        assert_eq!(world.get(c).unwrap().appearance, BEAR);
    }

    /// `ForScript_EnableWeaponTrail` (0x006A01B0): the flag is stored only for a creature with an animation base (0x006A01C0), which a
    /// first row of no kind never has (`AnimBase::Create` 0x00A61770).
    #[test]
    fn enable_weapon_trail_is_kept_only_by_a_creature_with_a_base() {
        let (mut world, _, c) = scene(&[]);
        let trail = |world: &mut World, appearance: i32| {
            world.get_mut(c).unwrap().appearance = appearance;
            world.get_mut(c).unwrap().creature.first_appearance = None;
            world.get_mut(c).unwrap().creature.weapon_trail = false;
            let mut f = crate::scripting::delivery::functions(world);
            f.game.tables = Some(&Kinds);
            let script = Arc::new(Script::assemble(
                "trail",
                vec![
                    Op::Const(Value::Int(1)),
                    Op::SelfObject,
                    Op::Action {
                        command: ENABLE_WEAPON_TRAIL,
                        args: 2,
                    },
                    Op::Retn,
                ],
            ));
            crate::scripting::events::run_event(&mut f, &script, c, EventData::new(0)).unwrap();
            world.get(c).unwrap().creature.weapon_trail
        };
        assert!(!trail(&mut world, 0), "no kind, no base: unchanged");
        assert!(trail(&mut world, HUMANOID), "a base: set");
    }

    #[test]
    fn a_row_the_loaded_model_cannot_take_leaves_the_creature_as_it_is() {
        // SETAPPEARANCETYPE 0x00674C80 applies the copy only where the model's kind bits overlap the new row's.
        let (mut world, mut scripts, c) = scene(&[BEAR]);
        let script = Arc::new(Script::assemble(
            "set",
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(UNFIT_ROW)),
                Op::SelfObject,
                Op::Action {
                    command: SET_APPEARANCE_TYPE,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.scripts = Some(&mut scripts);
        f.game.tables = Some(&Rows);
        crate::scripting::events::run_event(&mut f, &script, c, EventData::new(0)).unwrap();
        assert_eq!(world.get(c).unwrap().appearance, 3);
    }

    /// The stats' CreatureAbilities, as the quickbars give them (`has_party_data`), and the ability as one the creature has.
    fn with_instance(world: &mut World, c: u32, ability: i32) {
        world.interface.quickbars.insert(c, Default::default());
        world
            .get_mut(c)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, ability);
    }

    const KINDED: Option<&dyn crate::world::game::Data> = Some(&KINDED_ROWS);

    #[test]
    fn is_mode_on_0x0071a1a0_answers_minus_one_for_stats_without_their_creature_abilities() {
        // +0x1B4 null: the JZ at 0x0071A1A8 to OR EAX, -1, though the mode is in the stats' list and the creature has it.
        let (mut world, _, c) = scene(&[OTHER]);
        world
            .get_mut(c)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, OTHER);
        assert_eq!(is_mode_on(&world, KINDED, c, OTHER), MODE_NO_INSTANCE);
        assert!(!order_sees_mode_on(&world, KINDED, c, OTHER));
        // Nor for an object that is not there.
        assert_eq!(is_mode_on(&world, KINDED, 9999, OTHER), MODE_NO_INSTANCE);
    }

    #[test]
    fn is_mode_on_0x0071a1a0_answers_minus_one_for_an_ability_find_instance_misses() {
        // FindInstance(ability, 0) none: the JZ at 0x0071A1B8. No AbilityType, a talent the creature lacks, an item's ability
        // with no item instance; each in the stats' modal list all the same.
        let (mut world, _, c) = scene(&[UNTYPED, OTHER, ITEM_POWER]);
        world.interface.quickbars.insert(c, Default::default());
        world
            .get_mut(c)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, UNTYPED);
        world
            .get_mut(c)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, ITEM_POWER);
        for ability in [UNTYPED, OTHER, ITEM_POWER] {
            assert_eq!(is_mode_on(&world, KINDED, c, ability), MODE_NO_INSTANCE, "{ability}");
        }
        // Without the abilities' table, no AbilityType either.
        world
            .get_mut(c)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, OTHER);
        assert_eq!(is_mode_on(&world, None, c, OTHER), MODE_NO_INSTANCE);
    }

    #[test]
    fn is_mode_on_0x0071a1a0_answers_the_instances_status_on_and_off() {
        // Attribute::Get of the instance's +0x68 (0x0071A1BD): 1 once Engine_SetModalAbilityGUI switched it on, 0 once off.
        let (mut world, _, c) = scene(&[]);
        with_instance(&mut world, c, OTHER);
        assert_eq!(is_mode_on(&world, KINDED, c, OTHER), 0, "never switched on");
        switch_on(&mut world, c, OTHER);
        assert_eq!(is_mode_on(&world, KINDED, c, OTHER), MODE_ON);
        assert!(order_sees_mode_on(&world, KINDED, c, OTHER));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&KINDED_ROWS);
        f.set_modal_ability(c, OTHER, false, false);
        assert_eq!(is_mode_on(&world, KINDED, c, OTHER), 0);
        assert!(!order_sees_mode_on(&world, KINDED, c, OTHER));
    }

    #[test]
    fn is_mode_on_0x0071a1a0_answers_the_status_as_last_stored_not_the_modal_list() {
        // The Status is what SetAbilityGuiAttribute last stored: the use's pending step's 0 (0x007A858A) leaves the mode in
        // the stats' list but not on for the order; a repeated switch's INT_MIN is not on either.
        let (mut world, _, c) = scene(&[]);
        with_instance(&mut world, c, OTHER);
        switch_on(&mut world, c, OTHER);
        let has = true;
        assert!(world.get_mut(c).unwrap().set_ability_gui_attribute(has, true, OTHER, 0));
        assert!(world.get(c).unwrap().creature.modal.contains(&OTHER));
        assert_eq!(is_mode_on(&world, KINDED, c, OTHER), 0);
        assert!(!order_sees_mode_on(&world, KINDED, c, OTHER));
        switch_on(&mut world, c, OTHER);
        assert_eq!(
            is_mode_on(&world, KINDED, c, OTHER),
            i32::MIN,
            "a switch that changed nothing"
        );
        assert!(!order_sees_mode_on(&world, KINDED, c, OTHER));
        // Any other value stored is answered as it is.
        assert!(world.get_mut(c).unwrap().set_ability_gui_attribute(has, true, OTHER, 5));
        assert_eq!(is_mode_on(&world, KINDED, c, OTHER), 5);
        assert!(!order_sees_mode_on(&world, KINDED, c, OTHER));
    }

    #[test]
    fn is_mode_on_0x0071a1a0_finds_an_items_ability_among_the_item_instances() {
        // FindInstance walks GetInstanceList(4) for an item's ability: the party's item instances, not the creature's own.
        let (mut world, _, c) = scene(&[]);
        world.interface.quickbars.insert(c, Default::default());
        world.party_state.item_abilities.insert(
            c,
            vec![crate::game::party::item_abilities::ItemInstance {
                ability: ITEM_POWER,
                tag: "ring".into(),
                item: 5,
            }],
        );
        assert_eq!(is_mode_on(&world, KINDED, c, ITEM_POWER), 0);
        switch_on(&mut world, c, ITEM_POWER);
        assert_eq!(is_mode_on(&world, KINDED, c, ITEM_POWER), MODE_ON);
        assert!(order_sees_mode_on(&world, KINDED, c, ITEM_POWER));
    }

    #[test]
    fn is_mode_on_0x0071a1a0_reads_one_abilitys_status_alone() {
        // The instance found is the ability's own: another mode switched on leaves this one's answer.
        let (mut world, _, c) = scene(&[]);
        with_instance(&mut world, c, OTHER);
        with_instance(&mut world, c, PLAIN);
        switch_on(&mut world, c, PLAIN);
        assert_eq!(is_mode_on(&world, KINDED, c, OTHER), 0);
        assert_eq!(is_mode_on(&world, KINDED, c, PLAIN), MODE_ON);
    }

    #[test]
    fn perform_ability_0x00711b50_uses_a_mode_on_the_caster_only_where_is_mode_on_is_one() {
        // CMP [ESP+0x1C], 1 at 0x00711CD3: a mode (UseType 2) goes to the caster with IsModeOn's 1, not with -1 or 0.
        use crate::gui::explore_targeting::on_caster;
        const ENEMY: i32 = 0x04;
        let (mut world, _, c) = scene(&[OTHER]);
        assert!(
            !on_caster(ENEMY, false, order_sees_mode_on(&world, KINDED, c, OTHER)),
            "-1"
        );
        with_instance(&mut world, c, OTHER);
        let has = true;
        world.get_mut(c).unwrap().set_ability_gui_attribute(has, true, OTHER, 0);
        assert!(
            !on_caster(ENEMY, false, order_sees_mode_on(&world, KINDED, c, OTHER)),
            "0"
        );
        world.get_mut(c).unwrap().set_ability_gui_attribute(has, true, OTHER, 1);
        assert!(
            on_caster(ENEMY, false, order_sees_mode_on(&world, KINDED, c, OTHER)),
            "1"
        );
    }
}
