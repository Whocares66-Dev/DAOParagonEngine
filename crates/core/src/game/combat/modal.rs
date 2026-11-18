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
    /// `has_party_data`, [`crate::interface::quickbar::has_party_data`](crate::gui::quickbar::has_party_data)) and `FindInstance` found an instance of the ability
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
/// [`crate::interface::quickbar::has_party_data`](crate::gui::quickbar::has_party_data)); [`MODE_NO_INSTANCE`] without them or without the instance. The order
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
    //! The creature's appearance as SetAppearanceType and EnableWeaponTrail read the first model's kinds: the creature's
    //! (left here by the abilities' rollout, beside game/combat/tests.rs's set_appearance_type tests).
    use crate::math::Vec3;
    use crate::scripting::commands::names::{ENABLE_WEAPON_TRAIL, SET_APPEARANCE_TYPE};
    use crate::scripting::events::EventData;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// shapechange.gda's Black Bear's appearance row; humanoid rows.
    const BEAR: i32 = 17010;
    const HUMANOID: i32 = 3;
    const OTHER_HUMANOID: i32 = 4;
    /// An appearance row the test's creature model cannot take.
    const UNFIT_ROW: i32 = 77;

    /// A creature made as [`HUMANOID`] in an area.
    fn scene() -> (World, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "morrigan", "morrigan", area, Vec3::ZERO);
        world.get_mut(c).unwrap().appearance = HUMANOID;
        (world, c)
    }

    /// A model that takes every row but [`UNFIT_ROW`].
    struct Unfit;

    impl crate::world::game::Data for Unfit {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn model_takes_appearance(&self, _: i32, new: i32) -> Option<bool> {
            Some(new != UNFIT_ROW)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// The kinds a creature's animation base is made with, by the row it was made for (apr_base's ModelType: a humanoid's
    /// P is 15, a bear's S is 1); the kind a row asks, as core's `ModelKind` gives it.
    struct Kinds;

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
        let (mut world, c) = scene();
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
        let (mut world, c) = scene();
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
        let (mut world, c) = scene();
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
        let (mut world, c) = scene();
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
        f.game.tables = Some(&Unfit);
        crate::scripting::events::run_event(&mut f, &script, c, EventData::new(0)).unwrap();
        assert_eq!(world.get(c).unwrap().appearance, 3);
    }
}
