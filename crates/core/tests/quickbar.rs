//! The quickbar's contracts as the scripts and the interface see them: `CCCreatureStats::SetQuickslot` (0x0071F230), reached by
//! the script command (0x0066B690) and by the SetQuickslot message (0x006A74B0).

mod common;

use paragon_core::script_commands::{GET_CURRENT_EVENT, GET_EVENT_TYPE, SET_LOCAL_INT};
use std::collections::HashMap;
use std::sync::Arc;

use common::world;
use paragon_core::Value::{Object as O, String as S};
use paragon_core::{
    CommandData, Data, Functions, ItemData, ItemInstance, ItemTemplate, OBJECT_INVALID, ObjectType, Op, QuickSlot,
    Quickbar, Script, Scripts, USE_ABILITY, World,
};

/// An item ability (abi_base AbilityType 4), an ability of the creature's own, and a passive (UseType 3).
const POTION: i32 = 500;
const SPELL: i32 = 501;
const PASSIVE: i32 = 502;

struct Rows;

impl Data for Rows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table != 1 {
            return None;
        }
        let v = match (column, row) {
            ("AbilityType", POTION) => 4,
            ("UseType", PASSIVE) => 3,
            _ => 0,
        };
        Some(v)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

#[derive(Default)]
struct Table(HashMap<String, Arc<Script>>);

impl Scripts for Table {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

/// A world with the hero (a pool member with a quickbar) and the tutorial script, which keeps the event's type on the module.
struct Rig {
    w: World,
    scripts: Table,
    hero: u32,
}

impl Rig {
    fn new() -> Self {
        let (mut w, _) = world();
        let hero = w.hero();
        paragon_core::set_selection(&mut w, hero, false);
        w.interface.quickbars.insert(hero, Quickbar::default());
        let module = w.module();
        let ops = vec![
            // SetLocalInt(module, "kind", GetEventType(GetCurrentEvent()))
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
            Op::Const(S(Arc::from("kind"))),
            Op::Const(O(module)),
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
            Op::Retn,
        ];
        let mut scripts = Table::default();
        scripts.0.insert(
            "genev_tutorial".into(),
            Arc::new(Script::assemble("genev_tutorial", ops)),
        );
        Rig { w, scripts, hero }
    }

    /// SetQuickslot on the hero's current bar.
    fn set(&mut self, slot: i32, ability: i32, tag: &str, template: &str) {
        let mut f = Functions::new(&mut self.w);
        f.data = Some(&Rows);
        f.scripts = Some(&mut self.scripts);
        paragon_core::set_quickslot(&mut f, self.hero, slot, ability, tag, template);
    }

    fn slot(&self, slot: i32) -> Option<&QuickSlot> {
        self.w.interface.quickbars[&self.hero].slots.get(&(0, slot))
    }

    /// The hero's slot holding the item ability of `tag`, as a loaded bar has one.
    fn put_item_slot(&mut self, slot: i32, tag: &str) {
        let mut s = QuickSlot::ability(POTION);
        s.tag = tag.into();
        s.template = "potion_resref".into();
        self.w
            .interface
            .quickbars
            .get_mut(&self.hero)
            .unwrap()
            .slots
            .insert((0, slot), s);
    }

    /// The hero's instance of the potion ability (`item` its source item, OBJECT_INVALID for none), the ability in its type-4
    /// vector as `AddAbility` (0x0071EAC0) left it, and a queued use of it.
    fn hold_instance(&mut self, tag: &str, item: u32) {
        self.w.get_mut(self.hero).unwrap().abilities.add_ability(POTION);
        self.w.party_state.item_abilities.insert(
            self.hero,
            vec![ItemInstance {
                ability: POTION,
                tag: tag.into(),
                item,
            }],
        );
        let queued = CommandData {
            kind: USE_ABILITY,
            ints: vec![POTION],
            ..CommandData::default()
        };
        self.w.add_command(self.hero, queued);
    }

    fn instances(&self) -> Vec<(String, u32)> {
        self.w
            .party_state
            .item_abilities
            .get(&self.hero)
            .map(|l| l.iter().map(|i| (i.tag.clone(), i.item)).collect())
            .unwrap_or_default()
    }

    fn queued_uses(&self) -> usize {
        self.w.get(self.hero).unwrap().commands.len()
    }

    fn heard(&self) -> Option<i32> {
        self.w.get(self.w.module()).unwrap().locals.ints.get("kind").copied()
    }

    fn training(&mut self) {
        self.w.interface.training_mode = 2;
        self.w.interface.tutorials.waiting = Some(paragon_core::tutorials::Waiting {
            step: 1,
            kind: 0x428,
            event: None,
        });
    }
}

/// SetQuickslot (0x0071F230) tells the training mode (event 0x428, 0x0071F3A6) when an item's slot is set, once the slot is
/// accepted, and not for an ability of the creature's own (the send is gated by the tag, 0x0071F369) nor for a refused set.
#[test]
fn set_quickslot_0x0071f230_tells_the_training_of_an_item_slot_only() {
    let mut r = Rig::new();
    r.training();
    r.set(1, SPELL, "", "");
    assert_eq!(r.heard(), None, "an ability of its own");
    r.set(50, POTION, "p", "potion_resref");
    assert_eq!(
        r.heard(),
        None,
        "a slot above 49 is refused before the send (0x0071F363)"
    );
    r.set(2, PASSIVE, "p", "potion_resref");
    assert_eq!(r.heard(), None, "a passive is refused before the send (0x0071F30C)");
    r.set(3, POTION, "p", "potion_resref");
    assert_eq!(r.heard(), Some(0x428));
    assert_eq!(r.slot(3).map(|s| s.ability), Some(POTION));
}

/// A given template is the slot's, lower-cased, without an item being held (0x0071F296: only a missing template sends the
/// search for the item); no template and no item to give one means nothing is set (0x0071F2E5).
#[test]
fn set_quickslot_0x0071f230_takes_a_given_template_and_needs_an_item_for_none() {
    let mut r = Rig::new();
    r.set(4, POTION, "Potion", "Potion_Resref");
    let s = r.slot(4).expect("set from the template given");
    assert_eq!((s.tag.as_str(), s.template.as_str()), ("Potion", "potion_resref"));
    assert_eq!(s.item, OBJECT_INVALID);
    r.set(5, POTION, "Potion", "");
    assert!(r.slot(5).is_none(), "no template, no item in the backpack");
    // An item of the tag in the backpack gives its template.
    let item =
        r.w.add(ObjectType::Item, "potion", "gen_im_potion", OBJECT_INVALID, [0.0; 3]);
    let mut data = ItemData::of(&ItemTemplate {
        stack: 1,
        ..Default::default()
    });
    data.ability = POTION;
    data.owner = r.w.pack_of(r.hero);
    r.w.get_mut(item).unwrap().item = Some(data);
    let pack = r.w.pack_of(r.hero);
    r.w.get_mut(pack).unwrap().inventory.push(item);
    r.set(5, POTION, "Potion", "");
    assert_eq!(r.slot(5).map(|s| s.template.as_str()), Some("gen_im_potion"));
}

/// The ability a slot held, an item ability the creature has no source for (0x0071F4A5: `RemoveAbility(ability, 4, tag, 2)`):
/// its instance is destroyed with the slot's bar entries (`CreatureAbilities::RemoveAbility` 0x0062CF60), and its queued uses are
/// dropped (`RemoveQueuedAbilityCommands` 0x0071E0D0). Kind 2 skips the vector's erase (the jump at 0x0071EF66 past the erase at 0x0071EFD5),
/// so the creature still has the ability.
#[test]
fn set_quickslot_0x0071f230_lets_go_of_a_replaced_item_ability_with_no_source() {
    let mut r = Rig::new();
    r.put_item_slot(7, "p");
    r.hold_instance("p", OBJECT_INVALID);
    assert_eq!(r.queued_uses(), 1);
    r.set(7, SPELL, "", "");
    assert_eq!(r.slot(7).map(|s| s.ability), Some(SPELL));
    assert!(r.instances().is_empty(), "the instance is destroyed");
    assert_eq!(r.queued_uses(), 0, "its queued use is dropped");
    assert!(
        r.w.get(r.hero).unwrap().abilities.contains(&POTION),
        "the type-4 vector keeps the ability"
    );
    assert!(
        r.w.interface.quickbars[&r.hero].dirty,
        "the bar is to be rebuilt (0x0071F47C)"
    );
}

/// The instance is only reset (no source item) while another slot of the current bar still shows the ability for the tag
/// (`CreatureAbilities::RemoveAbility` 0x0062CF60: `HasQuickslotFor` then `ResetAttributes` 0x00759FA0); the queued uses go all the same.
#[test]
fn set_quickslot_0x0071f230_keeps_the_instance_while_another_slot_shows_it() {
    let mut r = Rig::new();
    r.put_item_slot(7, "p");
    r.put_item_slot(8, "p");
    r.hold_instance("p", OBJECT_INVALID);
    r.set(7, SPELL, "", "");
    assert_eq!(r.instances(), [("p".to_string(), OBJECT_INVALID)]);
    assert_eq!(r.queued_uses(), 0);
}

/// `RemoveAbility` (0x0071EF00) does nothing at all for an ability the creature's type-4 vector lacks (`HasAbility` 0x0071BEC0,
/// its answer tested at 0x0071EF5B): an instance kept for a slot after its ability was taken as a whole stays when the slot is replaced,
/// and the queued uses stay too.
#[test]
fn set_quickslot_0x0071f230_leaves_an_instance_whose_ability_the_creature_lost() {
    let mut r = Rig::new();
    r.put_item_slot(7, "p");
    r.hold_instance("p", OBJECT_INVALID);
    r.w.get_mut(r.hero).unwrap().abilities.remove(&POTION);
    r.set(7, SPELL, "", "");
    assert_eq!(r.instances(), [("p".to_string(), OBJECT_INVALID)]);
    assert_eq!(r.queued_uses(), 1);
}

/// An item ability that still has a source is not let go of (0x0071F4A1: `HasAbilitySource` true skips the removal), nor is an
/// ability that is not an item's (0x0071F490: `GetAbilityType` is not 4).
#[test]
fn set_quickslot_0x0071f230_keeps_a_replaced_ability_that_has_a_source_or_is_not_an_items() {
    let mut r = Rig::new();
    let item = r.w.add(ObjectType::Item, "p", "p", OBJECT_INVALID, [0.0; 3]);
    r.put_item_slot(7, "p");
    r.hold_instance("p", item);
    r.set(7, SPELL, "", "");
    assert_eq!(r.instances(), [("p".to_string(), item)]);
    assert_eq!(r.queued_uses(), 1);
    // A slot of the creature's own ability replaced leaves an instance without a source and the queue alone.
    r.hold_instance("p", OBJECT_INVALID);
    r.set(9, SPELL, "", "");
    r.set(9, 504, "", "");
    assert_eq!(r.instances(), [("p".to_string(), OBJECT_INVALID)]);
    assert_eq!(r.queued_uses(), 2);
}

/// `NextFreeQuickslot` 0x0062AD80 (0x0062ADDE): SetQuickslot with slot -1 on an empty bar takes slot 1 (max(from, 1)), and
/// the next free one after it, 0 only being reached where the bar holds keys above it.
#[test]
fn next_free_quickslot_0x0062ad80_starts_an_empty_bar_at_slot_1() {
    let mut r = Rig::new();
    r.set(-1, SPELL, "", "");
    assert_eq!(r.slot(0).map(|s| s.ability), None);
    assert_eq!(r.slot(1).map(|s| s.ability), Some(SPELL));
    r.set(5, SPELL + 10, "", "");
    r.set(-1, SPELL + 20, "", "");
    assert_eq!(
        r.slot(0).map(|s| s.ability),
        Some(SPELL + 20),
        "the smallest key above from: from itself"
    );
}
