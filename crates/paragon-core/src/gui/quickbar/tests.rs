use super::*;
use crate::game::abilities::gate::{REASON_MELEE, REASON_NO_ITEM};
use crate::game::commands::CommandData;
use crate::game::commands::USE_ABILITY;
use crate::game::items::ItemData;
use crate::game::items::ItemTemplate;
use crate::game::party::item_abilities::ItemInstance;
use crate::gui::PHYSICS_DISABLED;
use crate::gui::quickbar::QuickSlot;
use crate::gui::quickbar::Quickbar;
use crate::gui::tests::{action, int, run, s};
use crate::math::Vec3;
use crate::scripting::commands::names::SET_QUICKSLOT;
use crate::scripting::commands::names::{GET_CURRENT_EVENT, GET_EVENT_TYPE, SET_LOCAL_INT};
use crate::scripting::commands::names::{GET_QUICKSLOT, LOCK_QUICKSLOT_BAR, SET_PHYSICS_CONTROLLER, SET_QUICKSLOT_BAR};
use crate::scripting::machine::Op;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Object as O, String as S};
use crate::test_support::{ScriptTable, call_with_functions, world};
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// A slot of `ability` holding `tag`.
fn tagged(ability: i32, tag: &str) -> QuickSlot {
    let mut s = QuickSlot::ability(ability);
    s.tag = tag.into();
    s
}

/// `HasQuickslotFor` 0x0062ACA0 looks in the current bar's map only (+0x14C + 20 x +0x1B0): a slot of the ability
/// on another bar is not found, and switching to that bar finds it.
#[test]
fn has_quickslot_for_0x0062aca0_looks_in_the_current_bar_only() {
    let mut bar = Quickbar::default();
    bar.slots.insert((1, 0), QuickSlot::ability(9));
    bar.slots.insert((2, 4), tagged(9, "gen_im_potion"));
    assert!(!bar.has_quickslot_for(9, ""), "bar 1 is not the current bar 0");
    assert!(!bar.has_quickslot_for(9, "gen_im_potion"));
    bar.current = 1;
    assert!(bar.has_quickslot_for(9, ""));
    assert!(
        !bar.has_quickslot_for(9, "gen_im_potion"),
        "bar 2's slot is not the current bar 1's"
    );
    bar.current = 2;
    assert!(bar.has_quickslot_for(9, "gen_im_potion"));
}

/// HasQuickslotFor (0x0062ACA0) needs the requested ability. An empty
/// query tag accepts either kind of slot, otherwise the entire tag must match.
#[test]
fn quickslot_lookup_by_ability_and_tag() {
    let potion = "gen_im_potion";
    for (slots, ability, tag, found) in [
        (&[][..], 7, "", false),
        (&[], 7, potion, false),
        (&[], 0, "", false),
        (&["", potion], 7, "", false),
        (&["", potion], 7, potion, false),
        (&["", potion], 8, potion, true),
        (&[potion], 8, "", true),
        (&[""], 8, "", true),
        (&[potion, ""], 8, potion, true),
        (&[potion, ""], 8, "GEN_IM_POTION", false),
        (&[potion, ""], 8, "gen_im_other", false),
        (&[potion, ""], 8, "gen_im_potio", false),
        (&[potion, ""], 8, "gen_im_potion2", false),
    ] {
        let mut bar = Quickbar::default();
        for (index, item) in slots.iter().enumerate() {
            bar.slots.insert((0, index as i32), tagged(8, item));
        }
        assert_eq!(bar.has_quickslot_for(ability, tag), found, "{slots:?} {ability} {tag}");
    }
}

/// 0x0062AD36..0x0062AD5C: every slot of the current bar is tried, so a match among many non-matching slots, in any
/// slot number, is found; with none matching the answer is false.
#[test]
fn has_quickslot_for_0x0062aca0_walks_every_slot_of_the_bar() {
    let mut bar = Quickbar::default();
    for s in 0..QUICKSLOTS - 1 {
        bar.slots.insert((0, s), tagged(7, &format!("tag{s}")));
    }
    assert!(!bar.has_quickslot_for(7, "wanted"));
    bar.slots.insert((0, QUICKSLOTS - 1), tagged(7, "wanted"));
    assert!(bar.has_quickslot_for(7, "wanted"), "the last slot");
    assert!(bar.has_quickslot_for(7, "tag0"), "the first slot");
    assert!(bar.has_quickslot_for(7, "tag25"));
}

/// A creature with party data whose current bar is `current`, holding `slots`.
fn bar_holding(current: i32, slots: &[((i32, i32), QuickSlot)]) -> (World, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let bar = w.interface_mut().quickbars.entry(c).or_default();
    bar.current = current;
    for (k, s) in slots {
        bar.slots.insert(*k, s.clone());
    }
    (w, c)
}

/// The creature's slots left, sorted, as (key, ability, tag).
fn held(w: &World, c: u32) -> Vec<((i32, i32), i32, String)> {
    let mut v: Vec<_> = w.interface().quickbars[&c]
        .slots
        .iter()
        .map(|(k, s)| (*k, s.ability, s.tag.clone()))
        .collect();
    v.sort();
    v
}

/// 0x0062BFAE: only the current bar's map (+0x14C + 20 x +0x1B0) is walked: slots of the ability on other bars
/// stay.
#[test]
fn remove_quickslots_for_0x0062bfa0_clears_the_current_bar_only() {
    let (mut w, c) = bar_holding(
        2,
        &[
            ((0, 1), QuickSlot::ability(7)),
            ((2, 1), QuickSlot::ability(7)),
            ((3, 1), tagged(7, "p")),
        ],
    );
    remove_quickslots_for(&mut w, c, 7, None);
    assert_eq!(held(&w, c), [((0, 1), 7, String::new()), ((3, 1), 7, "p".to_string())]);
}

/// 0x0062C018: a slot is emptied only when its ability is the one given; another ability's slot stays, even of the
/// tag.
#[test]
fn remove_quickslots_for_0x0062bfa0_keeps_other_abilities_slots() {
    let (mut w, c) = bar_holding(
        0,
        &[
            ((0, 0), tagged(7, "p")),
            ((0, 1), tagged(8, "p")),
            ((0, 2), QuickSlot::ability(8)),
        ],
    );
    remove_quickslots_for(&mut w, c, 7, Some("p"));
    assert_eq!(held(&w, c), [((0, 1), 8, "p".to_string()), ((0, 2), 8, String::new())]);
}

/// `std::operator==` 0x004C0DE0 (0x0062C02C): given a tag, only the ability's slots of exactly that tag go; one of
/// another tag, of the tag in another case, or of no item stays.
#[test]
fn remove_quickslots_for_0x0062bfa0_a_given_tag_must_equal_the_slots() {
    let (mut w, c) = bar_holding(
        0,
        &[
            ((0, 0), tagged(7, "p")),
            ((0, 1), tagged(7, "q")),
            ((0, 2), tagged(7, "P")),
            ((0, 3), QuickSlot::ability(7)),
        ],
    );
    remove_quickslots_for(&mut w, c, 7, Some("p"));
    assert_eq!(
        held(&w, c),
        [
            ((0, 1), 7, "q".to_string()),
            ((0, 2), 7, "P".to_string()),
            ((0, 3), 7, String::new())
        ]
    );
}

/// 0x0062C026: with no tag, every slot of the ability goes, an item's of any tag and one of no item alike.
#[test]
fn remove_quickslots_for_0x0062bfa0_no_tag_clears_every_slot_of_the_ability() {
    let (mut w, c) = bar_holding(
        0,
        &[
            ((0, 0), tagged(7, "p")),
            ((0, 1), tagged(7, "q")),
            ((0, 2), QuickSlot::ability(7)),
            ((0, 3), QuickSlot::ability(9)),
        ],
    );
    remove_quickslots_for(&mut w, c, 7, None);
    assert_eq!(held(&w, c), [((0, 3), 9, String::new())]);
}

/// 0x0062C090..0x0062C0A2: after each erase the walk starts again from the bar's first slot, so every matching slot
/// goes, not just the first, whether the matches lie together, apart, or fill the bar.
#[test]
fn remove_quickslots_for_0x0062bfa0_clears_every_match_not_just_the_first() {
    let mut slots: Vec<_> = (0..QUICKSLOTS).map(|s| ((0, s), QuickSlot::ability(7))).collect();
    let (mut w, c) = bar_holding(0, &slots);
    remove_quickslots_for(&mut w, c, 7, None);
    assert!(held(&w, c).is_empty(), "a bar of nothing but matches is emptied");
    for s in [1, 4, 9] {
        slots[s as usize].1 = QuickSlot::ability(8);
    }
    let (mut w, c) = bar_holding(0, &slots);
    remove_quickslots_for(&mut w, c, 7, None);
    assert_eq!(
        held(&w, c),
        [
            ((0, 1), 8, String::new()),
            ((0, 4), 8, String::new()),
            ((0, 9), 8, String::new())
        ]
    );
}

/// `CCCreatureStats::EnsurePartyData` 0x0071CCD0: a creature joining the pool has party data made (0x0071CD0C: none
/// yet), one that has it keeps what it holds; a creature outside the pool has none, so `IsAbilityAvailable` and
/// `SetAutoLevelUp` see none; a thing that is no creature gets none.
#[test]
fn ensure_party_data_0x0071ccd0_makes_it_once_and_only_at_the_join() {
    let mut w = crate::world::World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert!(!has_party_data(&w, c), "in no pool: none");
    ensure_party_data(&mut w, chest);
    assert!(!has_party_data(&w, chest));
    ensure_party_data(&mut w, c);
    assert!(has_party_data(&w, c));
    w.interface_mut().quickbars.get_mut(&c).unwrap().current = 3;
    ensure_party_data(&mut w, c);
    assert_eq!(w.interface().quickbars[&c].current, 3, "present already: left as it is");
    assert!(has_party_data(&w, w.hero()), "the hero's join made its data");
}

/// An item ability (abi_base AbilityType 4), an ability of the creature's own, and a passive (UseType 3).
const POTION: i32 = 500;

const SPELL: i32 = 501;

const PASSIVE: i32 = 502;

/// A skill (abi_base AbilityType 3), put from slot 9 by a first-free set.
const SKILL: i32 = 505;

/// abi_base's rows (table 1): the types of the abilities above, every other cell 0.
const ROWS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (1, "AbilityType", TOME, 4),
        (1, "AbilityType", POTION, 4),
        (1, "AbilityType", SKILL, 3),
        (1, "UseType", PASSIVE, 3),
        (1, crate::test_support::ANY_COLUMN, crate::test_support::ANY, 0),
    ],
    ..crate::test_support::Tables::NONE
};

/// A world with the hero (a pool member with a quickbar) and the tutorial script, which keeps the event's type on
/// the module.
struct Rig {
    w: World,
    scripts: ScriptTable,
    hero: u32,
}

impl Rig {
    fn new() -> Self {
        let (mut w, _) = world();
        let hero = w.hero();
        crate::game::party::selection::set_selection(&mut w, hero, false);
        w.interface_mut().quickbars.insert(hero, Quickbar::default());
        let module = w.module();
        // The module's "kind", declared as the campaign declares the module's variables.
        crate::test_support::declare_ints(&mut w, module, &["kind"]);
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
        let scripts = ScriptTable::default().with_ops("genev_tutorial", ops);
        Self { w, scripts, hero }
    }

    /// SetQuickslot on the hero's current bar.
    fn set(&mut self, slot: i32, ability: i32, tag: &str, template: &str) {
        let mut f = crate::scripting::delivery::functions(&mut self.w);
        f.game.tables = &ROWS;
        f.game.scripts = Some(&mut self.scripts);
        crate::gui::quickbar::set_quickslot(&mut f.game, self.hero, slot, ability, tag, template);
    }

    /// The SetQuickslotMessage's handler for creature `o`.
    fn handle(&mut self, o: u32, slot: i32, ability: i32, tag: &str, template: &str) {
        let mut f = crate::scripting::delivery::functions(&mut self.w);
        f.game.tables = &ROWS;
        f.game.scripts = Some(&mut self.scripts);
        crate::gui::quickbar::handle_message_set_quickslot_message(&mut f.game, o, slot, ability, tag, template);
    }

    /// The explore mode's SetQuickslotMessage for id `o`, with its answer (handled).
    fn explore(&mut self, o: u32, slot: i32, ability: i32, tag: &str, template: &str) -> bool {
        let mut f = crate::scripting::delivery::functions(&mut self.w);
        f.game.tables = &ROWS;
        f.game.scripts = Some(&mut self.scripts);
        crate::gui::quickbar::game_mode_explore_handle_message_set_quickslot_message(
            &mut f.game,
            o,
            slot,
            ability,
            tag,
            template,
        )
    }

    /// The hero's SwitchWeaponSetMessage, to its handler.
    fn switch(&mut self) {
        let mut f = crate::scripting::delivery::functions(&mut self.w);
        f.game.tables = &ROWS;
        f.game.scripts = Some(&mut self.scripts);
        crate::gui::quickbar::handle_message_switch_weapon_set_message(&mut f.game, self.hero);
    }

    /// The hero's active weapon set (`ForScript_SwitchWeaponSet`'s, 0 until switched).
    fn weapon_set(&self) -> i32 {
        self.w.creature_data(self.hero).gear.active_weapon_set
    }

    /// The hero doing a command of `kind`, with `queued` behind it.
    fn doing(&mut self, kind: i32, queued: Vec<CommandData>) {
        let o = self.w.orders_mut(self.hero).unwrap();
        o.current = Some(CommandData {
            kind,
            ..CommandData::default()
        });
        o.commands = queued.into();
    }

    fn slot(&self, slot: i32) -> Option<&QuickSlot> {
        self.w.interface().quickbars[&self.hero].slots.get(&(0, slot))
    }

    /// The hero's slot holding the item ability of `tag`, as a loaded bar has one.
    fn put_item_slot(&mut self, slot: i32, tag: &str) {
        let mut s = QuickSlot::ability(POTION);
        s.tag = tag.into();
        s.template = "potion_resref".into();
        self.w
            .interface_mut()
            .quickbars
            .get_mut(&self.hero)
            .unwrap()
            .slots
            .insert((0, slot), s);
    }

    /// The hero's instance of the potion ability (`item` its source item, OBJECT_INVALID for none), the ability in
    /// its type-4 vector as `AddAbility` (0x0071EAC0) left it, and a queued use of it.
    fn hold_instance(&mut self, tag: &str, item: u32) {
        self.w
            .abilities_mut(self.hero)
            .unwrap()
            .give(crate::game::abilities::held::AbilityType::Item, POTION);
        self.w.party_state_mut().item_abilities.insert(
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
            .party_state()
            .item_abilities
            .get(&self.hero)
            .map_or_default(|l| l.iter().map(|i| (i.tag.clone(), i.item)).collect())
    }

    fn queued_uses(&self) -> usize {
        self.w.orders(self.hero).unwrap().commands.len()
    }

    /// The type of the event genev_tutorial ran for: none where "kind" holds the declared 0, as no event's type is.
    fn heard(&self) -> Option<i32> {
        self.w
            .script_state(self.w.module())
            .unwrap()
            .locals
            .ints
            .get("kind")
            .copied()
            .filter(|kind| *kind != 0)
    }

    fn training(&mut self) {
        self.w.interface_mut().training_mode = 2;
        self.w.interface_mut().tutorials.waiting = crate::gui::tutorials::Waiting {
            step: 1,
            kind: 0x428,
            event: 0,
        };
    }
}

/// SetQuickslot (0x0071F230) tells the training mode (event 0x428, 0x0071F3A6) when an item's slot is set, once the
/// slot is accepted, and not for an ability of the creature's own (the send is gated by the tag, 0x0071F369) nor
/// for a refused set.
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

/// A given template is the slot's, lower-cased, without an item being held (0x0071F296: only a missing template
/// sends the search for the item); no template and no item to give one means nothing is set (0x0071F2E5).
#[test]
fn set_quickslot_0x0071f230_takes_a_given_template_and_needs_an_item_for_none() {
    let mut r = Rig::new();
    r.set(4, POTION, "Potion", "Potion_Resref");
    let s = r.slot(4).expect("set from the template given");
    assert_eq!((s.tag.as_str(), s.template.as_str()), ("Potion", "potion_resref"));
    assert_eq!(s.item(&r.w, r.hero), OBJECT_INVALID);
    r.set(5, POTION, "Potion", "");
    assert!(r.slot(5).is_none(), "no template, no item in the backpack");
    // An item of the tag in the backpack gives its template.
    let item =
        r.w.add(ObjectType::Item, "potion", "gen_im_potion", OBJECT_INVALID, Vec3::ZERO);
    let mut data = ItemData::of(&ItemTemplate {
        stack: 1,
        ..Default::default()
    });
    data.ability = POTION;
    data.owner = r.w.pack_of(r.hero);
    r.w.insert_part(item, data);
    let pack = r.w.pack_of(r.hero);
    r.w.holdings_mut(pack).unwrap().inventory.push(item);
    r.set(5, POTION, "Potion", "");
    assert_eq!(r.slot(5).map(|s| s.template.as_str()), Some("gen_im_potion"));
}

/// The ability a slot held, an item ability the creature has no source for (0x0071F4A5: `RemoveAbility(ability, 4,
/// tag, 2)`): its instance is destroyed with the slot's bar entries (`CreatureAbilities::RemoveAbility`
/// 0x0062CF60), and its queued uses are dropped (`RemoveQueuedAbilityCommands` 0x0071E0D0). Kind 2 skips the
/// vector's erase (the jump at 0x0071EF66 past the erase at 0x0071EFD5), so the creature still has the ability.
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
        r.w.abilities(r.hero).unwrap().holds(POTION),
        "the type-4 vector keeps the ability"
    );
    assert!(
        r.w.interface().quickbars[&r.hero].dirty,
        "the bar is to be rebuilt (0x0071F47C)"
    );
}

/// `RemoveAbility` (0x0071EF00) lets go of an item ability a slot held only where it should, a row each: the
/// instance is only reset (no source item) while another slot of the current bar still shows the ability for the
/// tag (`CreatureAbilities::RemoveAbility` 0x0062CF60: `HasQuickslotFor` then `ResetAttributes` 0x00759FA0), the
/// queued uses going all the same; it does nothing at all for an ability the creature's type-4 vector lacks
/// (`HasAbility` 0x0071BEC0, its answer tested at 0x0071EF5B), so an instance kept for a slot after its ability was
/// taken as a whole stays when the slot is replaced, and the queued uses stay too; an item ability that still has a
/// source is not let go of (0x0071F4A1: `HasAbilitySource` true skips the removal).
#[test]
fn set_quickslot_0x0071f230_keeps_or_resets_a_replaced_item_abilitys_instance() {
    // (case, the slots holding the item ability, it has a source, the creature lost the ability, queued uses left)
    for (case, slots, source, lost, queued) in [
        ("another slot shows it", &[7, 8][..], false, false, 0),
        ("the creature lost the ability", &[7][..], false, true, 1),
        ("the ability has a source", &[7][..], true, false, 1),
    ] {
        let mut r = Rig::new();
        let item = if source {
            r.w.add(ObjectType::Item, "p", "p", OBJECT_INVALID, Vec3::ZERO)
        } else {
            OBJECT_INVALID
        };
        for slot in slots {
            r.put_item_slot(*slot, "p");
        }
        r.hold_instance("p", item);
        if lost {
            r.w.abilities_mut(r.hero)
                .unwrap()
                .take(crate::game::abilities::held::AbilityType::Item, POTION);
        }
        r.set(7, SPELL, "", "");
        assert_eq!(r.instances(), [("p".to_string(), item)], "{case}");
        assert_eq!(r.queued_uses(), queued, "{case}");
    }
}

/// An ability that is not an item's is not let go of (0x0071F490: `GetAbilityType` is not 4): a slot of the
/// creature's own ability replaced leaves an instance without a source and the queue alone.
#[test]
fn set_quickslot_0x0071f230_keeps_a_replaced_ability_that_is_not_an_items() {
    let mut r = Rig::new();
    r.hold_instance("p", OBJECT_INVALID);
    r.set(9, SPELL, "", "");
    r.set(9, 504, "", "");
    assert_eq!(r.instances(), [("p".to_string(), OBJECT_INVALID)]);
    assert_eq!(r.queued_uses(), 1);
}

/// `NextFreeQuickslot` 0x0062AD80: SetQuickslot with slot -1 answers, for the current bar's keys, (0x0062ADDE) on
/// an empty bar slot 1 (max(from, 1)), 0 only being reached where the bar holds keys above it; (0x0062ADD3) `from`
/// itself below the bar's smallest key (a skill's `from` is 9); (0x0062AE97, 0x0062AEAE, 0x0062AEE6) the walk
/// passes neighbouring keys and gaps at or below `from`, and answers max(from, lower key + 1) at the first gap
/// above it; (0x0062AF34..0x0062AF43) with no gap above `from`, max(from, largest key + 1), keys at or below a
/// skill's 9 with nothing above leaving it 9.
#[test]
fn next_free_quickslot_0x0062ad80_answers_the_first_free_key_from_from() {
    // (case, the bar's keys, the ability set at slot -1, the slot it lands in)
    for (case, keys, ability, expected) in [
        ("an empty bar", &[][..], SPELL, 1),
        ("the smallest key above from: from itself", &[1, 5][..], SPELL + 20, 0),
        ("from below the smallest key", &[3][..], SPELL + 10, 0),
        ("a skill's from, 9, below the smallest key", &[12][..], SKILL, 9),
        ("the gap after 0, 1, 2", &[0, 1, 2, 5][..], SPELL + 100, 3),
        ("a skill, the gap after 9, 10", &[0, 2, 9, 10, 13][..], SKILL, 11),
        ("a skill inside the gap of 0 and 20", &[0, 20][..], SKILL, 9),
        ("past the last key", &[0, 1, 2, 3][..], SPELL + 100, 4),
        ("a skill past its keys, 9", &[0, 3][..], SKILL, 9),
    ] {
        let mut r = Rig::new();
        for s in keys {
            r.bar().slots.insert((0, *s), QuickSlot::ability(SPELL + s));
        }
        r.set(-1, ability, "", "");
        assert_eq!(r.slot(expected).map(|s| s.ability), Some(ability), "{case}");
        assert_eq!(r.bar().slots.len(), keys.len() + 1, "{case}");
    }
}

/// `NextFreeQuickslot` 0x0062AD80 (0x0062AD83..0x0062AD91): only the current bar's keys count; another bar's slots
/// leave the current one empty, so it answers max(from, 1).
#[test]
fn next_free_quickslot_0x0062ad80_reads_the_current_bar_only() {
    let mut r = Rig::new();
    r.bar().slots.insert((0, 1), QuickSlot::ability(SPELL));
    r.bar().slots.insert((0, 2), QuickSlot::ability(SPELL + 1));
    r.bar().current = 2;
    r.set(-1, SPELL + 100, "", "");
    assert_eq!(r.bar().slots.get(&(2, 1)).map(|s| s.ability), Some(SPELL + 100));
    assert!(!r.bar().slots.contains_key(&(2, 0)));
    r.set(-1, SPELL + 101, "", "");
    assert_eq!(
        r.bar().slots.get(&(2, 0)).map(|s| s.ability),
        Some(SPELL + 101),
        "bar 2 holds 1: 0 is below it"
    );
}

impl Rig {
    /// An item of `ability` in the hero's backpack, tagged `tag`, of the template `resref`.
    fn pack_item(&mut self, ability: i32, tag: &str, resref: &str) -> u32 {
        let item = self.w.add(ObjectType::Item, tag, resref, OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            stack: 1,
            ..Default::default()
        });
        data.ability = ability;
        data.owner = self.w.pack_of(self.hero);
        self.w.insert_part(item, data);
        let pack = self.w.pack_of(self.hero);
        self.w.holdings_mut(pack).unwrap().inventory.push(item);
        item
    }

    fn bar(&mut self) -> &mut Quickbar {
        self.w.interface_mut().quickbars.get_mut(&self.hero).unwrap()
    }
}

/// 0x0071F278: a creature without party data (+0x1B4 null) is left as it is: no bar made, no slot set or cleared.
#[test]
fn set_quickslot_0x0071f230_leaves_a_creature_without_party_data() {
    let mut r = Rig::new();
    let area = r.w.place(r.hero).unwrap().area;
    let c = r.w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    {
        let mut f = crate::scripting::delivery::functions(&mut r.w);
        f.game.tables = &ROWS;
        crate::gui::quickbar::set_quickslot(&mut f.game, c, 3, SPELL, "", "");
        crate::gui::quickbar::set_quickslot(&mut f.game, c, 3, 0, "", "");
    }
    assert!(!r.w.interface().quickbars.contains_key(&c));
}

/// 0x0071F287 (`ClearQuickslot` 0x0062C0F0): ability 0 empties the current bar's slot and nothing more: another
/// bar's slot of that number stays, the bar is not marked dirty, and a slot above 49 or -1 clears nothing
/// (0x0062C0F8).
#[test]
fn set_quickslot_0x0071f230_ability_0_clears_the_current_bars_slot_only() {
    let mut r = Rig::new();
    r.bar().slots.insert((0, 3), QuickSlot::ability(SPELL));
    r.bar().slots.insert((1, 3), QuickSlot::ability(SPELL));
    r.bar().slots.insert((0, 4), QuickSlot::ability(SPELL));
    r.bar().dirty = false;
    r.set(3, 0, "", "");
    assert!(r.slot(3).is_none());
    assert!(r.bar().slots.contains_key(&(1, 3)), "bar 1 is not the current bar");
    assert!(!r.bar().dirty, "a clear marks nothing to rebuild");
    r.set(-1, 0, "", "");
    r.set(QUICKSLOTS, 0, "", "");
    assert_eq!(r.bar().slots.len(), 2);
}

/// 0x0071F296..0x0071F2E5: given a tag and no template, the template is the resref of the item `FindAbilityItem`
/// (0x006A6400) finds for the ability and tag (the tag matched without case), stored lower-cased; with no item of
/// the ability nothing is set: no slot, no training event, the bar not marked dirty.
#[test]
fn set_quickslot_0x0071f230_without_a_template_takes_the_found_items() {
    let mut r = Rig::new();
    r.training();
    r.bar().dirty = false;
    r.set(5, POTION, "Potion", "");
    assert!(r.slot(5).is_none(), "no item in the pack");
    assert_eq!(r.heard(), None);
    assert!(!r.bar().dirty);
    r.pack_item(POTION, "potion", "Gen_Im_Potion");
    r.set(5, POTION, "Potion", "");
    let s = r.slot(5).expect("set from the item's template");
    assert_eq!((s.tag.as_str(), s.template.as_str()), ("Potion", "gen_im_potion"));
    assert_eq!(r.heard(), Some(0x428));
}

/// 0x0071F30C: a passive ability (abi_base UseType 3) is refused before anything changes: the slot's record, the
/// bar's dirty flag and the training are left as they are.
#[test]
fn set_quickslot_0x0071f230_refuses_a_passive_ability() {
    let mut r = Rig::new();
    r.training();
    r.bar().slots.insert((0, 2), QuickSlot::ability(SPELL));
    r.bar().dirty = false;
    r.set(2, PASSIVE, "p", "potion_resref");
    r.set(-1, PASSIVE, "", "");
    assert_eq!(r.slot(2).map(|s| s.ability), Some(SPELL));
    assert_eq!(r.bar().slots.len(), 1);
    assert!(!r.bar().dirty);
    assert_eq!(r.heard(), None);
}

/// 0x0071F334 (`HasQuickslotFor` 0x0062ACA0): slot -1 sets nothing where the current bar holds the ability for the
/// tag, an empty tag matching any slot of it; a tag in another case is another slot's, so it is set.
#[test]
fn set_quickslot_0x0071f230_first_free_sets_nothing_for_an_ability_held() {
    let mut r = Rig::new();
    r.training();
    r.put_item_slot(2, "p");
    r.bar().dirty = false;
    r.set(-1, POTION, "p", "potion_resref");
    r.set(-1, POTION, "", "");
    assert_eq!(r.bar().slots.len(), 1);
    assert_eq!(r.heard(), None, "nothing set, nothing heard");
    assert!(!r.bar().dirty);
    r.set(-1, POTION, "P", "potion_resref");
    assert_eq!(
        r.slot(0).map(|s| (s.ability, s.tag.clone())),
        Some((POTION, "P".to_string())),
        "the first free slot of a bar holding slot 2"
    );
}

/// 0x0071F33C..0x0071F354: slot -1 takes `NextFreeQuickslot` from 9 for a skill (AbilityType 3) and from 0 for any
/// other: an empty bar's skill goes to 9, the next skill past a held 9 to 10, and another ability to 0 below them.
#[test]
fn set_quickslot_0x0071f230_first_free_starts_a_skill_at_9() {
    let mut r = Rig::new();
    r.set(-1, SKILL, "", "");
    assert_eq!(r.slot(9).map(|s| s.ability), Some(SKILL));
    r.set(-1, SKILL + 10, "", "");
    assert_eq!(r.slot(0).map(|s| s.ability), Some(SKILL + 10), "AbilityType 0: from 0");
    let mut r = Rig::new();
    r.bar().slots.insert((0, 9), QuickSlot::ability(SPELL));
    r.set(-1, SKILL, "", "");
    assert_eq!(r.slot(10).map(|s| s.ability), Some(SKILL), "9 held: the next free");
    r.set(-1, SPELL + 10, "", "");
    assert_eq!(r.slot(0).map(|s| s.ability), Some(SPELL + 10));
}

/// 0x0071F363 (`JA`, unsigned): a slot above 49, given (50, or a negative one other than -1) or found on a full
/// bar, is refused, before the training event.
#[test]
fn set_quickslot_0x0071f230_refuses_a_slot_above_49() {
    let mut r = Rig::new();
    r.training();
    r.set(QUICKSLOTS, POTION, "p", "potion_resref");
    r.set(-2, POTION, "p", "potion_resref");
    assert!(r.bar().slots.is_empty());
    for s in 0..QUICKSLOTS {
        r.bar().slots.insert((0, s), QuickSlot::ability(SPELL + 100 + s));
    }
    r.bar().dirty = false;
    r.set(-1, POTION, "p", "potion_resref");
    assert_eq!(r.bar().slots.len(), QUICKSLOTS as usize);
    assert!(!r.bar().slots.values().any(|s| s.ability == POTION));
    assert!(!r.bar().dirty);
    assert_eq!(r.heard(), None);
}

/// SetQuickslot (0x0071F230) writes the slot's record, each a section: 0x0071F458..0x0071F46F: it holds the
/// ability, the tag as given (case kept) and the template lower-cased, with a tag or without one;
/// 0x0071F3EC..0x0071F3FD: a record already in the slot is reused, so its kept reason (+0x64) and changed mark
/// (+0x68) stay as they were; 0x0071F3FF..0x0071F441 (`QuickslotEntry::QuickslotEntry` 0x00629FD0): a slot with no
/// record gets a new one, its reason -1 (0x0062A01B) and marked changed (0x0062A022); 0x0071F47C: a set slot marks
/// the party data dirty (+0x2C), so the bar is rebuilt.
#[test]
fn set_quickslot_0x0071f230_writes_the_slots_record() {
    let mut r = Rig::new();
    r.set(4, SPELL, "", "Some_Template");
    let s = r.slot(4).unwrap();
    assert_eq!(
        (s.ability, s.tag.as_str(), s.template.as_str()),
        (SPELL, "", "some_template")
    );
    r.set(4, POTION, "PoTion", "Potion_Resref");
    let s = r.slot(4).unwrap();
    assert_eq!(
        (s.ability, s.tag.as_str(), s.template.as_str()),
        (POTION, "PoTion", "potion_resref")
    );
    r.set(4, SPELL, "", "");
    let s = r.slot(4).unwrap();
    assert_eq!(
        (s.tag.as_str(), s.template.as_str()),
        ("", ""),
        "the old copies overwritten"
    );

    let mut r = Rig::new();
    let mut s = QuickSlot::ability(SPELL);
    s.reason = 7;
    s.changed = false;
    r.bar().slots.insert((0, 4), s);
    r.set(4, SPELL + 10, "", "");
    let s = r.slot(4).unwrap();
    assert_eq!(
        (s.ability, s.reason, s.changed),
        (SPELL + 10, 7, false),
        "a reused record"
    );

    let mut r = Rig::new();
    r.bar().dirty = false;
    r.set(5, SPELL, "", "");
    let s = r.slot(5).unwrap();
    assert_eq!((s.reason, s.changed), (-1, true), "a new record");
    assert!(r.bar().dirty, "the set marks the bar dirty");
}

/// `HandleMessage_SetQuickslotMessage` 0x006A74B0 (0x006A74F3): the message's slot, ability, tag and template go to
/// SetQuickslot's rule; the slot holds them, and ability 0 empties it; a given template (+0x2C) is the slot's,
/// lower-cased, with no item held (SetQuickslot 0x0071F296).
#[test]
fn handle_message_set_quickslot_message_0x006a74b0_sets_the_slot_by_set_quickslots_rule() {
    let mut r = Rig::new();
    let hero = r.hero;
    r.handle(hero, 3, SPELL, "", "");
    assert_eq!(r.slot(3).map(|s| s.ability), Some(SPELL));
    r.handle(hero, 3, 0, "", "");
    assert!(r.slot(3).is_none(), "ability 0 empties the slot");
    r.handle(hero, 4, POTION, "Potion", "Potion_Resref");
    let s = r.slot(4).expect("set from the message's template");
    assert_eq!(
        (s.ability, s.tag.as_str(), s.template.as_str(), s.item(&r.w, hero)),
        (POTION, "Potion", "potion_resref", OBJECT_INVALID)
    );
}

/// 0x006A7501 (`RebuildQuickbar` 0x00719AB0): after the set the bar is rebuilt, so the item slot set has its
/// (ability, tag) instance and the bar is clean; SetQuickslot alone leaves it dirty with no instance.
#[test]
fn handle_message_set_quickslot_message_0x006a74b0_rebuilds_the_bar_after_the_set() {
    let mut r = Rig::new();
    let hero = r.hero;
    r.set(4, POTION, "Potion", "potion_resref");
    assert!(
        r.w.interface().quickbars[&hero].dirty
            && crate::game::party::item_abilities::instance_of(&r.w, hero, POTION, "Potion").is_none(),
        "SetQuickslot alone rebuilds nothing"
    );
    let mut r = Rig::new();
    let hero = r.hero;
    r.handle(hero, 4, POTION, "Potion", "potion_resref");
    assert!(!r.w.interface().quickbars[&hero].dirty, "the rebuild cleared it");
    assert!(crate::game::party::item_abilities::instance_of(&r.w, hero, POTION, "Potion").is_some());
}

/// 0x006A750F (`UpdateQuickbarUsable` 0x0071D4A0): one step of the usable marks for the controlled creature, its
/// cursor moving on from 0 while below the bar's slot count less one, then back to 0.
#[test]
fn handle_message_set_quickslot_message_0x006a74b0_steps_the_usable_marks() {
    let mut r = Rig::new();
    let hero = r.hero;
    r.set(2, SPELL, "", "");
    assert!(!r.w.interface().quickbar_cursor.contains_key(&hero));
    r.handle(hero, 3, SPELL, "", "");
    assert_eq!(
        r.w.interface().quickbar_cursor.get(&hero),
        Some(&1),
        "two slots: 0 to 1"
    );
    r.handle(hero, 5, SPELL, "", "");
    assert_eq!(
        r.w.interface().quickbar_cursor.get(&hero),
        Some(&2),
        "three slots: 1 to 2"
    );
    r.handle(hero, 6, SPELL, "", "");
    assert_eq!(r.w.interface().quickbar_cursor.get(&hero), Some(&3));
    r.handle(hero, 6, SPELL, "", "");
    assert_eq!(
        r.w.interface().quickbar_cursor.get(&hero),
        Some(&0),
        "at the count less one: back to 0"
    );
}

/// 0x006A74F8..0x006A750F follow the set unconditionally: a slot SetQuickslot refuses (above 49, 0x0071F363) still
/// has the dirty bar rebuilt and the cursor stepped.
#[test]
fn handle_message_set_quickslot_message_0x006a74b0_rebuilds_and_steps_after_a_refused_set() {
    let mut r = Rig::new();
    let hero = r.hero;
    assert!(r.w.interface().quickbars[&hero].dirty, "fixture: a new bar is dirty");
    r.handle(hero, QUICKSLOTS, SPELL, "", "");
    assert!(r.w.interface().quickbars[&hero].slots.is_empty(), "the slot is refused");
    assert!(!r.w.interface().quickbars[&hero].dirty, "the bar was rebuilt");
    assert_eq!(
        r.w.interface().quickbar_cursor.get(&hero),
        Some(&1),
        "an empty bar's cursor counts on"
    );
}

/// 0x0071F278, 0x00719AB6, 0x0071D4B4: a creature without party data is left as it is: no slot, no bar, no cursor.
#[test]
fn handle_message_set_quickslot_message_0x006a74b0_leaves_a_creature_without_party_data() {
    let mut r = Rig::new();
    let area = r.w.place(r.hero).unwrap().area;
    let c = r.w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    r.handle(c, 3, SPELL, "", "");
    assert!(!r.w.interface().quickbars.contains_key(&c));
    assert!(!r.w.interface().quickbar_cursor.contains_key(&c));
}

/// `GameModeExplore::HandleMessage_SetQuickslotMessage` 0x0070BE30 (0x0070BE3F, 0x0070BE4B): an id that is a
/// creature has the message handed to its handler (0x006A74B0) as it is: the slot holds the message's ability, tag
/// and lower-cased template, the bar is rebuilt (clean, the item ability's instance made) and the usable cursor
/// stepped.
#[test]
fn game_mode_explore_handle_message_set_quickslot_message_0x0070be30_hands_a_creature_the_message() {
    let mut r = Rig::new();
    let hero = r.hero;
    r.set(2, SPELL, "", "");
    r.explore(hero, 4, POTION, "Potion", "Potion_Resref");
    let s = r.slot(4).expect("the creature's handler set it");
    assert_eq!(
        (s.ability, s.tag.as_str(), s.template.as_str()),
        (POTION, "Potion", "potion_resref")
    );
    assert!(
        !r.w.interface().quickbars[&hero].dirty,
        "the creature's handler rebuilt the bar"
    );
    assert!(crate::game::party::item_abilities::instance_of(&r.w, hero, POTION, "Potion").is_some());
    assert_eq!(
        r.w.interface().quickbar_cursor.get(&hero),
        Some(&1),
        "one step of the usable marks"
    );
}

/// `GameModeExplore::HandleMessage_SetQuickslotMessage` 0x0070BE30, 0x0070BE46 (`GetCreatureById` 0x005D58C0 null):
/// an object that is no creature is not handed the message, nor is an id no object has (a creature gone, its bar
/// still kept): a bar kept under its id is neither set, rebuilt nor stepped, though dirty, and the hero's own bar
/// is untouched.
#[test]
fn game_mode_explore_handle_message_set_quickslot_message_0x0070be30_ignores_what_is_no_creature() {
    for case in ["an object that is no creature", "an id no object has"] {
        let mut r = Rig::new();
        let hero = r.hero;
        let id = if case == "an id no object has" {
            0x7FFF_FFF0
        } else {
            let area = r.w.place(hero).unwrap().area;
            r.w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO)
        };
        r.w.interface_mut().quickbars.entry(id).or_default().dirty = true;
        r.explore(id, 3, SPELL, "", "");
        let bar = &r.w.interface().quickbars[&id];
        assert!(bar.slots.is_empty(), "{case}: no slot set");
        assert!(bar.dirty, "{case}: not rebuilt");
        assert!(
            !r.w.interface().quickbar_cursor.contains_key(&id),
            "{case}: not stepped"
        );
        assert!(r.slot(3).is_none(), "{case}: the hero's bar is not set");
        assert!(r.w.interface().quickbars[&hero].dirty, "{case}: nor rebuilt");
    }
}

/// 0x0070BE50 `MOV AL,1`: the message is handled whether or not a creature was found.
#[test]
fn game_mode_explore_handle_message_set_quickslot_message_0x0070be30_always_handles_the_message() {
    let mut r = Rig::new();
    let hero = r.hero;
    let area = r.w.place(hero).unwrap().area;
    let p = r.w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert!(r.explore(hero, 3, SPELL, "", ""), "a creature");
    assert!(
        r.explore(hero, QUICKSLOTS, SPELL, "", ""),
        "a creature whose set is refused"
    );
    assert!(r.explore(p, 3, SPELL, "", ""), "no creature");
    assert!(r.explore(0x7FFF_FFF0, 3, SPELL, "", ""), "no object");
}

/// `HandleMessage_SwitchWeaponSetMessage` 0x006AB380 (0x006AB388, 0x006AB398): a creature attacking has its
/// commands cleared the hard way, the queued ones and the one under way, before the switch.
#[test]
fn handle_message_switch_weapon_set_message_0x006ab380_clears_an_attack() {
    let mut r = Rig::new();
    r.doing(crate::game::commands::ATTACK, vec![CommandData::default()]);
    r.switch();
    let o = r.w.orders(r.hero).unwrap();
    assert!(o.current.is_none(), "the attack ended");
    assert!(o.commands.is_empty(), "the queue cleared");
    assert_eq!(r.weapon_set(), 1);
}

/// 0x006AB38D: an ability's use (USE_ABILITY, 0x19) is cleared as an attack is.
#[test]
fn handle_message_switch_weapon_set_message_0x006ab380_clears_an_ability_use() {
    let mut r = Rig::new();
    r.doing(USE_ABILITY, vec![CommandData::default()]);
    r.switch();
    let o = r.w.orders(r.hero).unwrap();
    assert!(o.current.is_none());
    assert!(o.commands.is_empty());
}

/// 0x006AB390: any other command, or none, is left as it is, the one under way and the queue; the type asked is the
/// command under way's alone (`GetCurrentCommandType` 0x0073C600), so an attack queued and not begun clears
/// nothing.
#[test]
fn handle_message_switch_weapon_set_message_0x006ab380_leaves_other_commands() {
    let mut r = Rig::new();
    r.doing(3, vec![CommandData::default()]);
    r.switch();
    assert_eq!(
        r.w.orders(r.hero).unwrap().current.as_ref().map(|c| c.kind),
        Some(3),
        "another command stays"
    );
    assert_eq!(r.w.orders(r.hero).unwrap().commands.len(), 1, "its queue stays");
    r.w.orders_mut(r.hero).unwrap().current = None;
    r.w.orders_mut(r.hero).unwrap().commands.clear();
    r.switch();
    assert_eq!(r.weapon_set(), 0, "with nothing to do the set still switches");
    let o = r.w.orders_mut(r.hero).unwrap();
    o.commands = vec![
        CommandData {
            kind: crate::game::commands::ATTACK,
            ..CommandData::default()
        },
        CommandData::default(),
    ]
    .into();
    r.switch();
    assert_eq!(
        r.w.orders(r.hero).unwrap().commands.len(),
        2,
        "an attack queued and not begun is not the command under way"
    );
}

/// `ClearAllCommands(1, 0)` 0x0073C930 (0x0073C985): the hard clear keeps a static queued command.
#[test]
fn handle_message_switch_weapon_set_message_0x006ab380_keeps_a_static_queued_command() {
    let mut r = Rig::new();
    let kept = CommandData {
        kind: 7,
        is_static: true,
        ..CommandData::default()
    };
    r.doing(crate::game::commands::ATTACK, vec![CommandData::default(), kept]);
    r.switch();
    let o = r.w.orders(r.hero).unwrap();
    assert!(o.current.is_none());
    let left: Vec<(i32, bool)> = o.commands.iter().map(|c| (c.kind, c.is_static)).collect();
    assert_eq!(left, [(7, true)]);
}

/// 0x006AB3A1 (`ForScript_SwitchWeaponSet(-1)`): each message switches to the next set, wrapping, cleared or not.
#[test]
fn handle_message_switch_weapon_set_message_0x006ab380_switches_to_the_next_set() {
    let mut r = Rig::new();
    assert_eq!(r.weapon_set(), 0);
    r.switch();
    assert_eq!(r.weapon_set(), 1);
    r.doing(crate::game::commands::ATTACK, vec![]);
    r.switch();
    assert_eq!(r.weapon_set(), 0, "after the clear, back to the first");
}

/// 0x006AB3B3 (`UpdateQuickbarUsable` 0x0071D4A0): the controlled creature's quickbar takes one step of its usable
/// marks each message.
#[test]
fn handle_message_switch_weapon_set_message_0x006ab380_steps_the_usable_marks() {
    let mut r = Rig::new();
    assert!(!r.w.interface().quickbar_cursor.contains_key(&r.hero));
    r.switch();
    assert_eq!(
        r.w.interface().quickbar_cursor.get(&r.hero),
        Some(&1),
        "an empty bar's cursor counts on"
    );
    r.switch();
    assert_eq!(r.w.interface().quickbar_cursor.get(&r.hero), Some(&2));
}

/// An ability whose use conditions are melee and shield (abi_base `Conditions` 0x1 | 0x2, combat.rs's weapon bits).
const MELEE_AND_SHIELD: i32 = 503;

/// bitm_base rows: a staff (its `Type` 5, no melee weapon) and a shield (its `Type` 3).
const STAFF_BASE: i32 = 5;

const SHIELD_BASE: i32 = 3;

/// The rows the refresh's `CanUseAbility` reads: the potion an item ability (AbilityType 4), the melee-and-shield
/// ability's conditions, and the hands' bitm_base `Type`s.
const REFRESH_ROWS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (1, "AbilityType", POTION, 4),
        (1, "Conditions", MELEE_AND_SHIELD, 0x1 | 0x2),
        (6, "Type", STAFF_BASE, 5),
        (6, "Type", SHIELD_BASE, 3),
    ],
    ..crate::test_support::Tables::NONE
};

/// The hero, controlled, with a quickbar whose current bar is `current`, holding `slots`.
fn refresh_bar(current: i32, slots: &[((i32, i32), QuickSlot)]) -> (World, u32) {
    let (mut w, _) = world();
    let hero = w.hero();
    crate::game::party::selection::set_selection(&mut w, hero, false);
    let bar = Quickbar {
        current,
        slots: slots.iter().cloned().collect(),
        ..Quickbar::default()
    };
    w.interface_mut().quickbars.insert(hero, bar);
    (w, hero)
}

/// A slot of `ability` (tagged `tag`) whose record keeps `reason`, marked `changed`.
fn kept(ability: i32, tag: &str, reason: i32, changed: bool) -> QuickSlot {
    let mut s = tagged(ability, tag);
    s.reason = reason;
    s.changed = changed;
    s
}

/// One step of the usable marks (`UpdateQuickbarUsable` 0x0071D4A0), which refreshes the cursor's record.
fn refresh_step(w: &mut World, o: u32) {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = &REFRESH_ROWS;
    update_quickbar_usable(&mut f.game, o);
}

/// The record's kept reason (+0x64) and changed mark (+0x68).
fn marks(w: &World, o: u32, key: (i32, i32)) -> (i32, bool) {
    let s = &w.interface().quickbars[&o].slots[&key];
    (s.reason, s.changed)
}

/// 0x0071D1CA: the map walked is the current bar's (+0x14C + 20 x +0x1B0), whether one record is asked or all; a
/// record of another bar keeps its reason and its mark.
#[test]
fn refresh_quickslot_usable_0x0071d1b0_walks_the_current_bar_only() {
    let (mut w, hero) = refresh_bar(
        1,
        &[
            ((0, 0), kept(POTION, "p", 7, true)),
            ((1, 0), kept(POTION, "p", -1, false)),
            ((1, 1), kept(POTION, "p", -1, false)),
            ((1, 2), kept(POTION, "p", -1, false)),
        ],
    );
    refresh_step(&mut w, hero);
    assert_eq!(marks(&w, hero, (1, 0)), (REASON_NO_ITEM, true));
    assert_eq!(marks(&w, hero, (0, 0)), (7, true), "bar 0 is not asked");
    // At the bar's last position the reasons are published, a changed record refreshing all (all = 1).
    w.interface_mut().quickbar_cursor.insert(hero, 2);
    refresh_step(&mut w, hero);
    assert_eq!(marks(&w, hero, (1, 1)), (REASON_NO_ITEM, true));
    assert_eq!(marks(&w, hero, (0, 0)), (7, true), "nor when all are");
}

/// 0x0071D21B..0x0071D22E: with all = 0 only the record whose rank in the bar's slot order is the cursor (+0x1BC)
/// is asked, not the record of that slot number; the others keep their reason and their mark.
#[test]
fn refresh_quickslot_usable_0x0071d1b0_asks_only_the_record_at_the_cursor() {
    let (mut w, hero) = refresh_bar(
        0,
        &[
            ((0, 3), kept(POTION, "p", -1, false)),
            ((0, 7), kept(POTION, "p", -1, false)),
            ((0, 9), kept(POTION, "p", -1, false)),
        ],
    );
    w.interface_mut().quickbar_cursor.insert(hero, 1);
    refresh_step(&mut w, hero);
    assert_eq!(marks(&w, hero, (0, 7)), (REASON_NO_ITEM, true), "the second record");
    assert_eq!(marks(&w, hero, (0, 3)), (-1, false));
    assert_eq!(marks(&w, hero, (0, 9)), (-1, false));
}

/// 0x0071D214: with all = 1 (the publish's call, 0x0071D369, where a record is marked changed) every record of the
/// bar is asked; the cursor's, asked again, now keeps the same reason, so its mark is cleared.
#[test]
fn refresh_quickslot_usable_0x0071d1b0_with_all_asks_every_record() {
    let slots = [
        ((0, 0), kept(POTION, "p", -1, false)),
        ((0, 1), kept(POTION, "p", -1, false)),
        ((0, 2), kept(POTION, "p", -1, false)),
    ];
    let (mut w, hero) = refresh_bar(0, &slots);
    w.interface_mut().quickbar_cursor.insert(hero, 2);
    refresh_step(&mut w, hero);
    assert_eq!(marks(&w, hero, (0, 0)), (REASON_NO_ITEM, true));
    assert_eq!(marks(&w, hero, (0, 1)), (REASON_NO_ITEM, true));
    assert_eq!(marks(&w, hero, (0, 2)), (REASON_NO_ITEM, false));
    // No record changed by the cursor's ask: the publish asks no other.
    let mut slots = slots;
    slots[2].1.reason = REASON_NO_ITEM;
    let (mut w, hero) = refresh_bar(0, &slots);
    w.interface_mut().quickbar_cursor.insert(hero, 2);
    refresh_step(&mut w, hero);
    assert_eq!(marks(&w, hero, (0, 0)), (-1, false));
    assert_eq!(marks(&w, hero, (0, 1)), (-1, false));
}

/// 0x0071D258..0x0071D26C: the reason is -1 before the ask and is kept as `CanUseAbility` leaves it: its refusal's
/// reason (no item, 0x0071CF28); -1 where it writes nothing (ability 0, 0x0071CED6; a cooldown with no stray
/// reason, 0x0071D126; a usable ability), replacing the reason kept before.
#[test]
fn refresh_quickslot_usable_0x0071d1b0_keeps_the_reason_written_or_minus_1() {
    const COOLING: i32 = 504;
    let (mut w, hero) = refresh_bar(
        0,
        &[
            ((0, 0), kept(POTION, "p", 7, false)),
            ((0, 1), kept(0, "", 7, false)),
            ((0, 2), kept(COOLING, "", 7, false)),
            ((0, 3), kept(SPELL, "", 7, false)),
            ((0, 4), kept(SPELL, "", 7, false)),
        ],
    );
    w.clock_mut().now = 1.0;
    w.abilities_mut(hero)
        .unwrap()
        .cooldowns_mut()
        .running(COOLING, "", 5.0, 4.0);
    for _ in 0..4 {
        refresh_step(&mut w, hero);
    }
    assert_eq!(marks(&w, hero, (0, 0)), (REASON_NO_ITEM, true));
    assert_eq!(marks(&w, hero, (0, 1)), (-1, true), "ability 0");
    assert_eq!(marks(&w, hero, (0, 2)), (-1, true), "on cooldown");
    assert_eq!(marks(&w, hero, (0, 3)), (-1, true), "usable");
    assert_eq!(marks(&w, hero, (0, 4)), (7, false), "not yet asked");
}

/// 0x0071D265..0x0071D26C: the reason is kept whatever `CanUseAbility` answers, so a usable ability keeps the stray
/// reason its use conditions wrote (melee failing at 0x0071C41D before shield passes): a staff and a shield in
/// hand.
#[test]
fn refresh_quickslot_usable_0x0071d1b0_a_usable_ability_keeps_its_stray_reason() {
    let (mut w, hero) = refresh_bar(
        0,
        &[
            ((0, 0), kept(MELEE_AND_SHIELD, "", -1, false)),
            ((0, 1), kept(SPELL, "", -1, false)),
        ],
    );
    for (base, slot) in [
        (STAFF_BASE, crate::game::items::SLOT_MAIN),
        (SHIELD_BASE, crate::game::items::SLOT_OFFHAND),
    ] {
        let i = w.add(ObjectType::Item, "hand", "hand", OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            base_item: base,
            stack: 1,
            ..Default::default()
        });
        data.owner = hero;
        w.insert_part(i, data);
        w.holdings_mut(hero).unwrap().equipped.insert(slot, i);
    }
    {
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = &REFRESH_ROWS;
        assert_eq!(
            quickslot_usable(&mut f.game, hero, 0),
            Ok(()),
            "fixture: the ability is usable"
        );
    }
    refresh_step(&mut w, hero);
    assert_eq!(marks(&w, hero, (0, 0)), (REASON_MELEE, true));
}

/// 0x0071D269..0x0071D272: the mark is whether the new reason differs from the one kept before, so a record asked
/// again to the same reason is unmarked, and one whose reason changes is marked.
#[test]
fn refresh_quickslot_usable_0x0071d1b0_marks_a_record_whose_reason_changed() {
    let (mut w, hero) = refresh_bar(
        0,
        &[
            ((0, 0), kept(POTION, "p", REASON_NO_ITEM, true)),
            ((0, 1), kept(POTION, "p", -1, false)),
            ((0, 2), kept(SPELL, "", -1, true)),
            ((0, 3), kept(SPELL, "", -1, false)),
        ],
    );
    for _ in 0..3 {
        refresh_step(&mut w, hero);
    }
    assert_eq!(marks(&w, hero, (0, 0)), (REASON_NO_ITEM, false), "the same reason");
    assert_eq!(marks(&w, hero, (0, 1)), (REASON_NO_ITEM, true), "-1 to no item");
    assert_eq!(marks(&w, hero, (0, 2)), (-1, false), "-1 again");
}

/// 0x0071D24C: the record's own tag (+4) is the tag asked, so of two slots of one item ability only the one whose
/// tag the creature has a source for escapes the no-item reason.
#[test]
fn refresh_quickslot_usable_0x0071d1b0_asks_with_the_records_tag() {
    let (mut w, hero) = refresh_bar(
        0,
        &[
            ((0, 0), kept(POTION, "p", -1, false)),
            ((0, 1), kept(POTION, "q", -1, false)),
            ((0, 2), kept(SPELL, "", -1, false)),
        ],
    );
    let item = w.add(ObjectType::Item, "p", "p", OBJECT_INVALID, Vec3::ZERO);
    w.party_state_mut().item_abilities.insert(
        hero,
        vec![ItemInstance {
            ability: POTION,
            tag: "p".into(),
            item,
        }],
    );
    refresh_step(&mut w, hero);
    refresh_step(&mut w, hero);
    assert_ne!(marks(&w, hero, (0, 0)).0, REASON_NO_ITEM, "a source for p");
    assert_eq!(marks(&w, hero, (0, 1)), (REASON_NO_ITEM, true), "none for q");
}

/// The hero controlled, with an empty bar, and another creature `c` beside it with a bar holding `slots` (dirty, as
/// made); no selected character.
fn selectable(slots: &[((i32, i32), QuickSlot)]) -> (World, u32, u32) {
    let (mut w, hero) = refresh_bar(0, &[]);
    let area = w.place(hero).unwrap().area;
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let bar = Quickbar {
        slots: slots.iter().cloned().collect(),
        ..Quickbar::default()
    };
    w.interface_mut().quickbars.insert(c, bar);
    w.interface_mut().selected_char = None;
    (w, hero, c)
}

/// `SetSelectedChar` (0x0060C830) with `o`, the abilities' rows at hand.
fn select(w: &mut World, o: u32) {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = &REFRESH_ROWS;
    set_selected_char(&mut f.game, o);
}

/// `o`'s item-ability instances, as (ability, tag, source item).
fn instances(w: &World, o: u32) -> Vec<(i32, String, u32)> {
    w.party_state().item_abilities.get(&o).map_or_else(Vec::new, |l| {
        l.iter().map(|i| (i.ability, i.tag.clone(), i.item)).collect()
    })
}

/// 0x0060C847: the GUI system's `SelectedChar` (+0x15C) is set to the id passed before `GetCreatureById`
/// (0x0060C857) is asked, so an id the app does not have is the selection too.
#[test]
fn set_selected_char_0x0060c830_sets_the_selected_character() {
    let (mut w, _, c) = selectable(&[]);
    select(&mut w, c);
    assert_eq!(w.interface().selected_char, Some(c));
    let unknown = c + 1000;
    select(&mut w, unknown);
    assert_eq!(w.interface().selected_char, Some(unknown));
}

/// 0x0060C873: one step of the usable marks for the creature, which the new selection lets through
/// `UpdateQuickbarUsable` (0x0071D50F): the record at the cursor refreshed and the cursor moved on. The same step
/// asked before the selection, of a creature neither controlled nor selected, does nothing.
#[test]
fn set_selected_char_0x0060c830_steps_the_new_selections_usable_marks() {
    let (mut w, _, c) = selectable(&[
        ((0, 0), kept(POTION, "p", -1, false)),
        ((0, 1), kept(POTION, "p", -1, false)),
    ]);
    refresh_step(&mut w, c);
    assert_eq!(w.interface().quickbar_cursor.get(&c), None, "not yet selected");
    assert_eq!(marks(&w, c, (0, 0)), (-1, false));
    select(&mut w, c);
    assert_eq!(w.interface().quickbar_cursor.get(&c), Some(&1));
    assert_eq!(marks(&w, c, (0, 0)), (REASON_NO_ITEM, true));
    assert_eq!(marks(&w, c, (0, 1)), (-1, false), "one record a step");
}

/// 0x0060C87A: the creature's dirty bar is rebuilt (`RebuildQuickbar` 0x00719AB0 → 0x0062E680): its item slot with
/// a template gets its instance, with no source item, and the bar is clean.
#[test]
fn set_selected_char_0x0060c830_rebuilds_a_dirty_bar() {
    let (mut w, _, c) = selectable(&[((0, 0), item_slot(POTION, "p", "p_resref"))]);
    assert!(w.interface().quickbars[&c].dirty);
    select(&mut w, c);
    assert!(!w.interface().quickbars[&c].dirty);
    assert_eq!(instances(&w, c), [(POTION, "p".to_string(), OBJECT_INVALID)]);
}

/// 0x0060C873 then 0x0060C87A: one call takes both, the usable step and then the rebuild; a second selection of the
/// same creature steps again and leaves the clean bar alone (0x0062E686), its one instance kept.
#[test]
fn set_selected_char_0x0060c830_steps_then_rebuilds() {
    let (mut w, _, c) = selectable(&[
        ((0, 0), item_slot(POTION, "p", "p_resref")),
        ((0, 1), item_slot(POTION, "p", "p_resref")),
        ((0, 2), item_slot(POTION, "p", "p_resref")),
    ]);
    select(&mut w, c);
    assert_eq!(w.interface().quickbar_cursor.get(&c), Some(&1));
    assert_eq!(marks(&w, c, (0, 0)).0, REASON_NO_ITEM, "an instance with no source");
    assert!(!w.interface().quickbars[&c].dirty);
    select(&mut w, c);
    assert_eq!(w.interface().quickbar_cursor.get(&c), Some(&2));
    assert_eq!(instances(&w, c).len(), 1);
}

/// 0x0060C85E (no creature by the id) and the party data's null tests (0x0071D4B4, 0x00719AB6): an unknown id or a
/// creature without the party's data gets no quickbar work, no cursor and no bar; the controlled creature's bar is
/// not touched for it.
#[test]
fn set_selected_char_0x0060c830_does_no_quickbar_work_without_party_data() {
    let (mut w, hero, c) = selectable(&[]);
    w.interface_mut().quickbars.remove(&c);
    select(&mut w, c);
    assert_eq!(w.interface().selected_char, Some(c));
    assert!(!w.interface().quickbars.contains_key(&c));
    assert_eq!(w.interface().quickbar_cursor.get(&c), None);
    let unknown = c + 1000;
    select(&mut w, unknown);
    assert!(!w.interface().quickbars.contains_key(&unknown));
    assert_eq!(w.interface().quickbar_cursor.get(&unknown), None);
    assert_eq!(w.interface().quickbar_cursor.get(&hero), None);
    assert!(
        w.interface().quickbars[&hero].dirty,
        "the controlled creature's bar is not rebuilt"
    );
}

/// The hero and one member active, and one member AVAILABLE (in the pool, out of the active party), all in one
/// area.
fn gui_party() -> (World, u32, u32, u32) {
    let (mut w, area) = world();
    let hero = w.hero();
    w.activity_mut(hero).unwrap().active = true;
    crate::game::party::membership::set_follower_state(&mut w, hero, crate::game::party::membership::ACTIVE);
    let member = w.add(ObjectType::Creature, "m", "m", area, Vec3::ZERO);
    crate::game::party::membership::set_follower_state(&mut w, member, crate::game::party::membership::ACTIVE);
    let benched = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
    crate::game::party::membership::set_follower_state(&mut w, benched, crate::game::party::membership::AVAILABLE);
    (w, hero, member, benched)
}

/// Whether the creature's effects-dirty byte (+0xC3D) is still set: the pool member's state not yet refreshed.
fn dirty(w: &World, o: u32) -> bool {
    w.creature_data(o).timers.effects_dirty
}

/// The money events queued, as (target, creator, ints).
fn money_events(w: &mut World) -> Vec<(u32, u32, Vec<i32>)> {
    std::iter::from_fn(|| w.next_due_to())
        .filter(|(_, q)| q.event.kind == crate::game::party::member_gui_stats::PARTY_MONEY_CHANGED)
        .map(|(to, q)| (to, q.event.creator, q.event.data.ints().to_vec()))
        .collect()
}

/// `CCCreature::RefreshIsInParty` (0x006BD4D0), its Combatant = 0 block: the creature's quickbar takes one step of
/// its usable marks (CALL 0x006BD6B0) and its dirty bar is rebuilt (CALL 0x006BD6BE), each client update that runs;
/// a creature without the party's data gets neither.
#[test]
fn refresh_is_in_party_0x006bd4d0_steps_and_rebuilds_the_quickbar() {
    let (mut w, hero, member, _) = gui_party();
    w.interface_mut().quickbars.insert(hero, Quickbar::default());
    w.interface_mut().quickbars.remove(&member);
    w.interface_mut().selected_char = None;
    assert!(w.interface().quickbars[&hero].dirty, "fixture: a new bar is dirty");
    w.slice_mut().set_client_pass([(hero, Some(0.1)), (member, Some(0.1))]);
    update_quickbars_in_client_update(&mut crate::scripting::delivery::functions(&mut w).game, 0.1);
    assert_eq!(w.interface().quickbar_cursor.get(&hero), Some(&1));
    assert!(!w.interface().quickbars[&hero].dirty, "the rebuild ran");
    assert!(!w.interface().quickbar_cursor.contains_key(&member));
    assert!(!w.interface().quickbars.contains_key(&member));
    update_quickbars_in_client_update(&mut crate::scripting::delivery::functions(&mut w).game, 0.1);
    assert_eq!(
        w.interface().quickbar_cursor.get(&hero),
        Some(&2),
        "one step each update"
    );
}

/// 0x006BD4DF: a frame `ThrottleUpdate` holds back returns before the block, so the quickbar takes no step and
/// stays dirty; the next update that passes takes one step, not the frames it missed.
#[test]
fn refresh_is_in_party_0x006bd4d0_a_throttled_frame_leaves_the_quickbar() {
    let (mut w, hero, _, _) = gui_party();
    w.interface_mut().quickbars.insert(hero, Quickbar::default());
    for _ in 0..3 {
        w.slice_mut().set_client_pass([(hero, None)]);
        update_quickbars_in_client_update(&mut crate::scripting::delivery::functions(&mut w).game, 0.1);
    }
    assert!(!w.interface().quickbar_cursor.contains_key(&hero));
    assert!(w.interface().quickbars[&hero].dirty);
    w.slice_mut().set_client_pass([(hero, Some(0.4))]);
    update_quickbars_in_client_update(&mut crate::scripting::delivery::functions(&mut w).game, 0.1);
    assert_eq!(w.interface().quickbar_cursor.get(&hero), Some(&1));
    assert!(!w.interface().quickbars[&hero].dirty);
}

/// 0x006BD600 `JNZ 0x006BD6E8`: a creature whose Combatant (+0xBD4) is set skips the block, the quickbar's step
/// (0x006BD6B0) and rebuild (0x006BD6BE) with it.
#[test]
fn refresh_is_in_party_0x006bd4d0_a_combatant_takes_no_quickbar_step() {
    let (mut w, hero, _, _) = gui_party();
    w.interface_mut().quickbars.insert(hero, Quickbar::default());
    w.creature_data_mut(hero).profile.combatant = 1;
    w.slice_mut().set_client_pass([(hero, Some(0.1))]);
    update_quickbars_in_client_update(&mut crate::scripting::delivery::functions(&mut w).game, 0.1);
    assert!(!w.interface().quickbar_cursor.contains_key(&hero));
    assert!(w.interface().quickbars[&hero].dirty);
}

/// The step of the client update (0x006BD6B0) and the step of the party's GUI pass (`UpdateMemberGuiStats`, CALL
/// 0x0062FE23) are two calls of `UpdateQuickbarUsable` on the same cursor (+0x1BC): the controlled creature's moves
/// twice in a frame that runs both.
#[test]
fn refresh_is_in_party_0x006bd4d0_and_the_gui_pass_step_the_same_cursor() {
    let (mut w, hero, _, _) = gui_party();
    w.interface_mut().quickbars.insert(hero, Quickbar::default());
    w.slice_mut().set_client_pass([(hero, Some(0.1))]);
    update_quickbars_in_client_update(&mut crate::scripting::delivery::functions(&mut w).game, 0.1);
    update_quickbars(&mut crate::scripting::delivery::functions(&mut w).game);
    assert_eq!(w.interface().quickbar_cursor.get(&hero), Some(&2));
}

/// `CCParty::UpdateMemberGuiStats` (0x0062FD60, 0x0062FD8F-0x0062FDA7): outside camp the pass walks the active
/// party (+0x234), so a pool member out of it is not refreshed; in camp (+0x2E0) it walks the pool (+0x244), that
/// member too.
#[test]
fn update_member_gui_stats_0x0062fd60_walks_the_active_party_or_in_camp_the_pool() {
    let (mut w, hero, member, benched) = gui_party();
    for o in [hero, member, benched] {
        w.creature_data_mut(o).timers.effects_dirty = true;
    }
    update_quickbars(&mut crate::scripting::delivery::functions(&mut w).game);
    assert!(
        !dirty(&w, hero) && !dirty(&w, member),
        "the active party's members are walked"
    );
    assert!(
        dirty(&w, benched),
        "a pool member out of the active party is not walked outside camp"
    );
    let area = w.place(hero).unwrap().area;
    w.script_state_mut(area)
        .unwrap()
        .locals
        .ints
        .insert("AREA_PARTY_CAMP".into(), 1);
    update_quickbars(&mut crate::scripting::delivery::functions(&mut w).game);
    assert!(!dirty(&w, benched), "in camp the pool is walked");
}

/// `CCParty::UpdateMemberGuiStats` (0x0062FDF3-0x0062FE00): an id that `GetCreatureById` does not find is skipped,
/// and the members after it are still walked.
#[test]
fn update_member_gui_stats_0x0062fd60_skips_an_id_that_is_no_creature() {
    let (mut w, hero, member, _) = gui_party();
    let gone = w.add(ObjectType::Creature, "g", "g", w.place(hero).unwrap().area, Vec3::ZERO);
    crate::game::party::membership::set_follower_state(&mut w, gone, crate::game::party::membership::ACTIVE);
    let late = w.add(ObjectType::Creature, "l", "l", w.place(hero).unwrap().area, Vec3::ZERO);
    crate::game::party::membership::set_follower_state(&mut w, late, crate::game::party::membership::ACTIVE);
    w.destroy(gone);
    w.set_money(hero, 3);
    update_quickbars(&mut crate::scripting::delivery::functions(&mut w).game);
    assert!(w.get(gone).is_none());
    assert!(!w.interface().quickbar_cursor.contains_key(&gone));
    assert!(
        !dirty(&w, member) && !dirty(&w, late),
        "the members around it are walked"
    );
    assert_eq!(money_events(&mut w).len(), 1);
}

/// `CCParty::UpdateMemberGuiStats` (CALL 0x0062FE23): each member's quickbar takes one step of its usable marks
/// (`UpdateQuickbarUsable` 0x0071D4A0), which moves the controlled creature's cursor and leaves a member that is
/// neither controlled nor the selected character alone.
#[test]
fn update_member_gui_stats_0x0062fd60_steps_each_members_quickbar() {
    let (mut w, hero, member, _) = gui_party();
    w.interface_mut().quickbars.insert(hero, Quickbar::default());
    w.interface_mut().quickbars.insert(member, Quickbar::default());
    w.interface_mut().selected_char = None;
    assert!(!w.interface().quickbar_cursor.contains_key(&hero));
    update_quickbars(&mut crate::scripting::delivery::functions(&mut w).game);
    assert_eq!(
        w.interface().quickbar_cursor.get(&hero),
        Some(&1),
        "an empty bar's cursor counts on"
    );
    assert!(!w.interface().quickbar_cursor.contains_key(&member));
    update_quickbars(&mut crate::scripting::delivery::functions(&mut w).game);
    assert_eq!(w.interface().quickbar_cursor.get(&hero), Some(&2));
}

/// While a party member has a use of an ability queued or under way, and that ability's cooldown has no time left,
/// it is not switched on and the quickbar holds no reason against it, the party's interface pass shall mark the
/// ability pending; while its cooldown runs it shall not; and when the use has left the queue the next pass shall
/// clear the mark. [CCParty::UpdateMemberGuiStats 0x0062FD60: 0x0062FF80; RefreshQueuedAbilities 0x0071E1D0;
/// RefreshReadyFlags 0x0062E7D0; CollectEntriesNotIn 0x0062E2C0]
#[test]
fn a_queued_use_marks_its_ability_pending_until_it_leaves_the_queue() {
    let (mut w, hero, _, _) = gui_party();
    w.interface_mut().quickbars.insert(hero, Quickbar::default());
    w.abilities_mut(hero)
        .unwrap()
        .give(crate::game::abilities::held::AbilityType::Skill, SKILL);
    let pass = |w: &mut World| {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = &ROWS;
        update_quickbars(&mut f.game);
    };
    let pending = |w: &World| w.interface().quickbars[&hero].pending(SKILL, "");
    let a_use = || CommandData {
        kind: USE_ABILITY,
        ints: vec![SKILL],
        ..Default::default()
    };
    pass(&mut w);
    assert!(!pending(&w), "no use queued");
    w.orders_mut(hero).unwrap().commands.push_back(a_use());
    pass(&mut w);
    assert!(pending(&w), "a use waiting in the queue");
    let under_way = w.orders_mut(hero).unwrap().commands.pop_front();
    w.orders_mut(hero).unwrap().current = under_way;
    pass(&mut w);
    assert!(pending(&w), "the use under way");
    w.orders_mut(hero).unwrap().current = None;
    pass(&mut w);
    assert!(!pending(&w), "the use gone: cleared at the next pass");
    w.orders_mut(hero).unwrap().commands.push_back(a_use());
    assert!(w.abilities_mut(hero).unwrap().cooldowns_mut().set(SKILL, "", 5.0));
    pass(&mut w);
    assert!(!pending(&w), "queued, but its cooldown has time left");
}

/// `CCParty::UpdateMemberGuiStats` (CALL 0x0062FE2A): each member's pool state is refreshed
/// (`RefreshPoolMemberState` 0x006BBCB0), with no test of the creature's own update: a member with `Combatant`
/// (+0xBD4) set, whose update skips the refresh, takes its changed effects here (the dirty byte cleared,
/// `CanChangeEquipment` written).
#[test]
fn update_member_gui_stats_0x0062fd60_refreshes_the_pool_state_whatever_the_creatures_update() {
    let (mut w, _, member, _) = gui_party();
    w.creature_data_mut(member).profile.combatant = 1;
    w.creature_data_mut(member).timers.effects_dirty = true;
    w.creature_data_mut(member).gear.can_change_equipment = true;
    crate::game::creature_update::client_update(&mut w, &crate::game::NO_TABLES, member, None);
    assert!(dirty(&w, member), "the creature's own update does not get to it");
    update_quickbars(&mut crate::scripting::delivery::functions(&mut w).game);
    assert!(!dirty(&w, member));
    assert!(w.creature_data(member).gear.can_change_equipment);
}

/// `CCParty::UpdateMemberGuiStats` (0x0062FE94, 0x0062FF26-0x0062FF57): a written purse raises
/// EVENT_TYPE_PARTY_MONEY_CHANGED to the module, created by it, with the money (the Money record's +0x90) as its
/// integer 0.
#[test]
fn update_member_gui_stats_0x0062fd60_tells_the_module_the_written_purse() {
    let (mut w, _, member, _) = gui_party();
    let module = w.module();
    w.set_money(member, 7);
    update_quickbars(&mut crate::scripting::delivery::functions(&mut w).game);
    assert_eq!(money_events(&mut w), [(module, module, vec![7])]);
}

/// `CCParty::UpdateMemberGuiStats` (0x0062FE98): with no purse written since the last pass, no money event,
/// whatever the purse holds.
#[test]
fn update_member_gui_stats_0x0062fd60_raises_no_money_event_without_a_write() {
    let (mut w, _, member, _) = gui_party();
    w.set_money(member, 7);
    update_quickbars(&mut crate::scripting::delivery::functions(&mut w).game);
    money_events(&mut w);
    update_quickbars(&mut crate::scripting::delivery::functions(&mut w).game);
    assert!(money_events(&mut w).is_empty());
    assert_eq!(w.money(member), 7);
}

impl Rig {
    /// SetQuickslot (748) run as a script with `args` in the script's order, `below` pushed first under them:
    /// whether the run succeeded and the stack it leaves.
    fn set_quickslot_command(
        &mut self,
        args: &[crate::scripting::value::Value],
        below: &[crate::scripting::value::Value],
    ) -> (bool, Vec<crate::scripting::value::Value>) {
        let mut cells = args.to_vec();
        cells.extend(below.iter().rev().cloned());
        let mut f = crate::scripting::delivery::functions(&mut self.w);
        f.game.tables = &ROWS;
        f.game.scripts = Some(&mut self.scripts);
        let (ran, stack) = call_with_functions(&mut f, OBJECT_INVALID, SET_QUICKSLOT, &cells, args.len() as u8);
        (ran.is_ok(), stack)
    }
}

/// `ScriptCommand::SETQUICKSLOT` 0x0066B690 pops the object, the slot, the ability and the tag in that order
/// (0x0066B6E1..0x0066B737) and gives SetQuickslot the slot and the ability (0x0066B7B6..0x0066B7B7): the
/// creature's current bar's slot holds the ability.
#[test]
fn set_quickslot_0x0066b690_sets_the_creatures_slot_from_its_arguments() {
    let mut r = Rig::new();
    let hero = r.hero;
    r.bar().current = 2;
    let (run, stack) = r.set_quickslot_command(
        &[
            O(hero),
            crate::scripting::value::Value::Int(6),
            crate::scripting::value::Value::Int(SPELL),
            S("".into()),
        ],
        &[],
    );
    assert!(run, "the command runs");
    assert!(stack.is_empty(), "nothing pushed (0x0066B7CF)");
    let slots = &r.w.interface().quickbars[&hero].slots;
    assert_eq!(slots.get(&(2, 6)).map(|s| s.ability), Some(SPELL));
    assert_eq!(slots.len(), 1, "only the current bar's slot 6");
}

/// 0x0066B771: SetQuickslot is given an empty resref, so a tag's slot takes the template of the pack's item of that
/// ability and tag (0x0071F2C0), and with no such item it is not set (0x0071F2E5).
#[test]
fn set_quickslot_0x0066b690_passes_no_template_so_the_items_is_taken() {
    let mut r = Rig::new();
    let hero = r.hero;
    let args = |slot: i32, tag: &str| {
        [
            O(hero),
            crate::scripting::value::Value::Int(slot),
            crate::scripting::value::Value::Int(POTION),
            S(tag.into()),
        ]
    };
    let (run, _) = r.set_quickslot_command(&args(4, "potion"), &[]);
    assert!(run, "the command runs");
    assert!(r.slot(4).is_none(), "no item of the tag: not set");
    let item = r.pack_item(POTION, "potion", "gen_im_potion");
    let (run, _) = r.set_quickslot_command(&args(4, "potion"), &[]);
    assert!(run, "the command runs");
    let s = r.slot(4).expect("set from the item");
    assert_eq!(
        (s.ability, s.tag.as_str(), s.template.as_str(), s.item(&r.w, hero)),
        (POTION, "potion", "gen_im_potion", item)
    );
}

/// 0x0066B72A (`CMP argc,3 / JLE`): a call of three arguments pops no tag; the slot holds the ability with no item,
/// and the stack under the arguments is left as it was.
#[test]
fn set_quickslot_0x0066b690_three_arguments_give_an_empty_tag() {
    let mut r = Rig::new();
    let hero = r.hero;
    r.pack_item(POTION, "potion", "gen_im_potion");
    let below = [crate::scripting::value::Value::Int(99)];
    let (run, stack) = r.set_quickslot_command(
        &[
            O(hero),
            crate::scripting::value::Value::Int(3),
            crate::scripting::value::Value::Int(POTION),
        ],
        &below,
    );
    assert!(run, "the command runs");
    assert_eq!(stack, below, "what was under the arguments stays");
    let s = r.slot(3).expect("set with no tag");
    assert_eq!(
        (s.ability, s.tag.as_str(), s.template.as_str(), s.item(&r.w, hero)),
        (POTION, "", "", OBJECT_INVALID)
    );
}

/// 0x0066B76B: an object that is no creature (`GetCreatureById` null) sets nothing.
#[test]
fn set_quickslot_0x0066b690_sets_nothing_for_a_non_creature() {
    let mut r = Rig::new();
    let area = r.w.place(r.hero).unwrap().area;
    let chest = r.w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    r.w.interface_mut().quickbars.insert(chest, Quickbar::default());
    let (run, stack) = r.set_quickslot_command(
        &[
            O(chest),
            crate::scripting::value::Value::Int(1),
            crate::scripting::value::Value::Int(SPELL),
            S("".into()),
        ],
        &[],
    );
    assert!(run, "the command runs");
    assert!(stack.is_empty());
    assert!(r.w.interface().quickbars[&chest].slots.is_empty());
    assert!(r.w.interface().quickbars[&r.hero].slots.is_empty());
}

/// 0x0066B73E: a tag that is not a string fails its pop, and the command ends (-639, 0x0066B750) before any slot is
/// set.
#[test]
fn set_quickslot_0x0066b690_a_failed_pop_sets_nothing() {
    let mut r = Rig::new();
    let hero = r.hero;
    let (run, _) = r.set_quickslot_command(
        &[
            O(hero),
            crate::scripting::value::Value::Int(1),
            crate::scripting::value::Value::Int(SPELL),
            crate::scripting::value::Value::Int(5),
        ],
        &[],
    );
    assert!(!run, "the pop fails the run");
    assert!(r.slot(1).is_none());
}

/// A record of `ability` used from the item of `tag`, its template (resref +0x20) `template`.
fn item_slot(ability: i32, tag: &str, template: &str) -> QuickSlot {
    let mut s = QuickSlot::ability(ability);
    s.tag = tag.into();
    s.template = template.into();
    s
}

impl Rig {
    /// `RebuildMovieQuickSlots` on the hero, the abilities' rows at hand.
    fn rebuild(&mut self) {
        let mut f = crate::scripting::delivery::functions(&mut self.w);
        f.game.tables = &ROWS;
        rebuild_movie_quick_slots(&mut f.game, self.hero);
    }

    /// The hero's item-ability instances, as (ability, tag, source item).
    fn item_instances(&self) -> Vec<(i32, String, u32)> {
        self.w
            .party_state()
            .item_abilities
            .get(&self.hero)
            .map_or_else(Vec::new, |l| {
                l.iter().map(|i| (i.ability, i.tag.clone(), i.item)).collect()
            })
    }
}

/// `RebuildMovieQuickSlots` 0x0062E680 makes no instance for: (0x0062E686) a bar that is not dirty, not rebuilt;
/// (0x0062E750) a slot whose resref is empty; (0x0062E731..0x0062E735) a record with ability 0, whatever its tag
/// and template. The bar is clean after it.
#[test]
fn rebuild_movie_quick_slots_0x0062e680_makes_no_instance_where_it_has_none_to_make() {
    // (case, the slot, whether the bar is dirty before)
    for (case, slot, dirty) in [
        ("a clean bar", item_slot(POTION, "potion", "potion_resref"), false),
        ("an empty resref", item_slot(POTION, "potion", ""), true),
        ("no ability", item_slot(0, "potion", "potion_resref"), true),
    ] {
        let mut r = Rig::new();
        r.bar().slots.insert((0, 0), slot);
        r.bar().dirty = dirty;
        r.rebuild();
        assert!(r.item_instances().is_empty(), "{case}");
        assert!(!r.bar().dirty, "{case}");
    }
}

/// 0x0062E7B9: a dirty bar is clean after the rebuild, whether it made an instance or not.
#[test]
fn rebuild_movie_quick_slots_0x0062e680_clears_the_dirty_byte() {
    let mut r = Rig::new();
    assert!(r.bar().dirty, "the constructor's (0x0062E4D0)");
    r.rebuild();
    assert!(!r.bar().dirty, "an empty bar");
    r.bar()
        .slots
        .insert((0, 0), item_slot(POTION, "potion", "potion_resref"));
    r.bar().dirty = true;
    r.rebuild();
    assert!(!r.bar().dirty, "a bar that made an instance");
}

/// 0x0062E763: an item ability's slot with a template and no instance gets one, of the slot's tag, with no source
/// item (the constructor's SourceItem -1, 0x0075A230).
#[test]
fn rebuild_movie_quick_slots_0x0062e680_makes_the_slots_item_instance_with_no_source() {
    let mut r = Rig::new();
    r.bar()
        .slots
        .insert((0, 3), item_slot(POTION, "Potion", "potion_resref"));
    r.rebuild();
    assert_eq!(r.item_instances(), [(POTION, "Potion".to_string(), OBJECT_INVALID)]);
}

/// 0x0062E749: an instance `FindInstance` finds (the tag equal without case) is kept as it is, its source item with
/// it, and no second one is made.
#[test]
fn rebuild_movie_quick_slots_0x0062e680_keeps_an_instance_found() {
    let mut r = Rig::new();
    let hero = r.hero;
    r.w.party_state_mut().item_abilities.insert(
        hero,
        vec![ItemInstance {
            ability: POTION,
            tag: "potion".into(),
            item: 7,
        }],
    );
    r.bar()
        .slots
        .insert((0, 0), item_slot(POTION, "POTION", "potion_resref"));
    r.rebuild();
    assert_eq!(r.item_instances(), [(POTION, "potion".to_string(), 7)]);
}

/// 0x0062E69D..0x0062E6A6: only the current bar (+0x1B0) is walked; another bar's slot gets no instance until its
/// bar is the current one.
#[test]
fn rebuild_movie_quick_slots_0x0062e680_walks_the_current_bar_only() {
    let mut r = Rig::new();
    r.bar()
        .slots
        .insert((1, 0), item_slot(POTION, "potion", "potion_resref"));
    r.rebuild();
    assert!(r.item_instances().is_empty());
    r.bar().current = 1;
    r.bar().dirty = true;
    r.rebuild();
    assert_eq!(r.item_instances(), [(POTION, "potion".to_string(), OBJECT_INVALID)]);
}

/// Two slots of one ability and tag: the second's `FindInstance` (0x0062E740) finds what the first's
/// `CreateAbilityInstance` appended (0x0062DA54), so one instance is made.
#[test]
fn rebuild_movie_quick_slots_0x0062e680_makes_one_instance_for_two_slots_of_it() {
    let mut r = Rig::new();
    r.bar()
        .slots
        .insert((0, 0), item_slot(POTION, "potion", "potion_resref"));
    r.bar()
        .slots
        .insert((0, 1), item_slot(POTION, "potion", "potion_resref"));
    r.bar()
        .slots
        .insert((0, 2), item_slot(POTION, "elixir", "elixir_resref"));
    r.rebuild();
    assert_eq!(
        r.item_instances(),
        [
            (POTION, "potion".to_string(), OBJECT_INVALID),
            (POTION, "elixir".to_string(), OBJECT_INVALID)
        ]
    );
}

/// The instance the rebuild makes has no source item (SourceItem -1): `HasAbilitySource` (0x0071C0A0 through
/// `HasItemAbilitySource` 0x0062AA20) finds no source in it, so the slot's item ability is not made usable by it.
#[test]
fn rebuild_movie_quick_slots_0x0062e680_instance_is_no_ability_source() {
    let mut r = Rig::new();
    r.bar()
        .slots
        .insert((0, 0), item_slot(POTION, "potion", "potion_resref"));
    r.rebuild();
    assert_eq!(r.item_instances().len(), 1);
    assert!(!crate::game::party::item_abilities::has_ability_source(
        &r.w, r.hero, POTION, "potion", None
    ));
}

/// abi_base's row 500 as an item ability (AbilityType 4).
const POTION_ROW: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[(1, "AbilityType", 500, 4), (1, crate::test_support::ANY_COLUMN, 500, 0)],
    ..crate::test_support::Tables::NONE
};

/// SetQuickslot on a creature, as the script command makes it (no template).
fn put_slot(world: &mut World, o: u32, slot: i32, ability: i32, tag: &str) {
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = &POTION_ROW;
    set_quickslot(&mut f.game, o, slot, ability, tag, "");
}

/// Both tome templates grant 200260. The shipped merchant inventories include both tags.
const TOME: i32 = 200260;
const FIRST_TOME: &str = "gen_im_qck_book_attribute";
const SECOND_TOME: &str = "gen_im_qck_book_attribute2";

fn pack_tome(r: &mut Rig, tag: &str) -> u32 {
    let item = r.pack_item(TOME, tag, tag);
    crate::game::party::item_abilities::on_item_added(&mut r.w, item);
    item
}

fn spent_tome_slot() -> (Rig, u32) {
    let mut r = Rig::new();
    crate::test_support::install_item_ability_types(&mut r.w);
    let first = pack_tome(&mut r, FIRST_TOME);
    let second = pack_tome(&mut r, SECOND_TOME);
    r.handle(r.hero, 7, TOME, FIRST_TOME, FIRST_TOME);
    assert_eq!(r.slot(7).unwrap().item(&r.w, r.hero), first);
    {
        let mut f = crate::scripting::delivery::functions(&mut r.w);
        f.game.tables = &ROWS;
        assert_eq!(crate::game::items::inventory::remove_item(&mut f.game, first, 1), 1);
        assert_eq!(quickslot_usable(&mut f.game, r.hero, 7), Err(Some(REASON_NO_ITEM)));
    }
    assert_eq!(r.slot(7).unwrap().tag, FIRST_TOME);
    assert_eq!(r.slot(7).unwrap().template, FIRST_TOME);
    (r, second)
}

/// The movie uses the instance for the slot's own tag (0x0062E680). UseAbilityStart
/// (0x007440B4) can still resolve a command with no explicit item by ability alone.
#[test]
fn a_depleted_slot_has_no_source_even_when_a_command_can_use_the_other_tome() {
    use crate::game::combat::ability::{find_instance, item_for_use};

    let (r, second) = spent_tome_slot();
    assert_eq!(
        find_instance(&r.w, &ROWS, r.hero, TOME, FIRST_TOME),
        Some(OBJECT_INVALID)
    );
    assert_eq!(find_instance(&r.w, &ROWS, r.hero, TOME, SECOND_TOME), Some(second));
    assert_eq!(
        item_for_use(&r.w, r.hero, TOME, FIRST_TOME, OBJECT_INVALID),
        Some(second)
    );
    assert_eq!(r.slot(7).unwrap().item(&r.w, r.hero), OBJECT_INVALID);
}

/// SaveQuickbars (0x0062B1E0) writes the entry's own tag and template even after its source is gone.
/// The load reads slots before the pack, then the movie rebuilds them (0x0062C3D0, 0x0062E680).
#[test]
fn saving_after_using_the_last_tome_does_not_rebind_its_slot_to_a_different_tag() {
    let (before, _) = spent_tome_slot();
    let saved = save_quickbars(&before.w, before.hero);
    let mut after = Rig::new();
    crate::test_support::install_item_ability_types(&mut after.w);
    load_quickbars(&mut after.w, after.hero, &saved, 0, false, 0);
    pack_tome(&mut after, SECOND_TOME);
    after.rebuild();
    let slot = after.slot(7).unwrap();
    assert_eq!((slot.tag.as_str(), slot.template.as_str()), (FIRST_TOME, FIRST_TOME));
    {
        let mut f = crate::scripting::delivery::functions(&mut after.w);
        f.game.tables = &ROWS;
        assert_eq!(quickslot_usable(&mut f.game, after.hero, 7), Err(Some(REASON_NO_ITEM)));
    }
    let replacement = pack_tome(&mut after, FIRST_TOME);
    assert_eq!(after.slot(7).unwrap().item(&after.w, after.hero), replacement);
}

/// An item slot names its item by tag and template alone (`QuickslotEntry` +0x4, +0x20; DAOLib dev/GUI.md, "The
/// quickbar: ... a slot's item"): the item gone, the slot stays with its copies, greyed with CanUseAbility's 244342;
/// another item of the same tag is the slot's item then (`FindAbilityItem` 0x006A6400); ability 0 empties the slot
/// and its copies.
#[test]
fn an_item_slot_keeps_its_copies_when_the_item_is_gone() {
    let mut world = World::default();
    let hero = world.hero();
    let potion = |w: &mut World| {
        let item = w.add(
            ObjectType::Item,
            "gen_im_potion",
            "gen_im_cns_pot",
            OBJECT_INVALID,
            Vec3::ZERO,
        );
        let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
            stack: 1,
            ..Default::default()
        });
        data.ability = 500;
        data.owner = w.pack_of(hero);
        w.insert_part(item, data);
        let pack = w.pack_of(hero);
        w.holdings_mut(pack).unwrap().inventory.push(item);
        // The party's OnItemAdded gives the pool the item's ability (a quickbar slot is usable only with it).
        crate::test_support::install_item_ability_types(w);
        crate::game::party::item_abilities::on_item_added(w, item);
        item
    };
    let item = potion(&mut world);
    put_slot(&mut world, hero, 7, 500, "GEN_IM_POTION");
    let bar = &world.interface().quickbars[&hero];
    assert_eq!(
        bar.slots[&(0, 7)],
        QuickSlot {
            ability: 500,
            tag: "GEN_IM_POTION".into(),
            template: "gen_im_cns_pot".into(),
            reason: -1,
            // A new record is the constructor's, marked changed (`QuickslotEntry` 0x00629FD0, 0x0062A022).
            changed: true,
        }
    );
    let usable = |w: &mut World, slot: i32| {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = &POTION_ROW;
        quickslot_usable(&mut f.game, hero, slot)
    };
    assert_eq!(usable(&mut world, 7), Ok(()));
    world.destroy(item);
    let bar = &world.interface().quickbars[&hero];
    assert_eq!(
        (bar.slots[&(0, 7)].ability, bar.slots[&(0, 7)].item(&world, hero)),
        (500, OBJECT_INVALID),
        "the slot stays, its item gone"
    );
    assert_eq!(bar.slots[&(0, 7)].tag, "GEN_IM_POTION", "the copies stay");
    // The item gone, its instance with it: no source of the ability for the slot's tag (`HasAbilitySource`
    // 0x0071C0A0).
    assert_eq!(
        usable(&mut world, 7),
        Err(Some(crate::game::abilities::gate::REASON_NO_ITEM))
    );
    // Another of the tag in the pack gives the pool its instance again; the slot is asked by its tag (the record's,
    // pushed by 0x0071D1B0), not its item id, so it is usable.
    let again = potion(&mut world);
    assert_eq!(
        world.interface().quickbars[&hero].slots[&(0, 7)].item(&world, hero),
        again
    );
    assert_eq!(usable(&mut world, 7), Ok(()));
    assert_eq!(usable(&mut world, 8), Err(None), "an empty slot");
    put_slot(&mut world, hero, 7, 0, "");
    let bar = &world.interface().quickbars[&hero];
    assert!(!bar.slots.contains_key(&(0, 7)));
}

/// The quickbars (inventory.md, 748 / 330 / 328 / 329): only a pool member has them; slot -1 takes the first free
/// slot and nothing for an ability already there, a slot above 49 is refused, ability 0 empties, the getter reads
/// the current bar, a bar of 5 is not taken, a negative lock unlocks; SetPhysicsController writes PHYSICS_DISABLED.
#[test]
fn quickbars_are_the_party_datas() {
    let mut world = World::default();
    let hero = world.hero();
    let stranger = world.add(ObjectType::Creature, "x", "x", world.module(), Vec3::ZERO);
    let o = |o: u32| Op::Const(Value::Object(o));
    let set = |c: u32, slot: i32, ability: i32| vec![s(""), int(ability), int(slot), o(c), action(SET_QUICKSLOT, 4)];
    let get = |c: u32, slot: i32| vec![int(slot), o(c), action(GET_QUICKSLOT, 2)];
    let two = |command: u16, c: u32, n: i32| vec![int(n), o(c), action(command, 2)];
    let ops: Vec<Op> = [
        set(hero, -1, 200),
        set(hero, -1, 201),
        set(hero, -1, 200),
        set(hero, 50, 300),
        get(hero, 0),
        get(hero, 1),
        get(hero, 2),
        two(SET_QUICKSLOT_BAR, hero, 5),
        get(hero, 0),
        two(SET_QUICKSLOT_BAR, hero, 2),
        get(hero, 0),
        two(SET_QUICKSLOT_BAR, hero, 0),
        set(hero, 0, 0),
        get(hero, 0),
        get(hero, 1),
        set(stranger, 0, 7),
        get(stranger, 0),
        two(LOCK_QUICKSLOT_BAR, hero, 1),
        two(SET_PHYSICS_CONTROLLER, hero, 0),
        two(SET_PHYSICS_CONTROLLER, stranger, 0),
        vec![Op::Retn],
    ]
    .concat();
    // The hero has PHYSICS_DISABLED (as a template's load makes it); 839 writes it, and never makes it where there
    // is none (create 0, effect_access.md "The create flag").
    world
        .script_state_mut(hero)
        .unwrap()
        .locals
        .ints
        .insert(PHYSICS_DISABLED.to_owned(), 0);
    let (_, stack) = run(&mut world, ops);
    let ints: Vec<i32> = stack
        .iter()
        .map(|v| if let Value::Int(i) = v { *i } else { -99 })
        .collect();
    // An empty bar's first free slot is 1 (0x0062AD80), then 0 below the key 1.
    assert_eq!(ints, [201, 200, 0, 201, 0, 0, 200, 0]);
    assert!(world.interface().quickbars[&hero].locked);
    assert!(!world.interface().quickbars.contains_key(&stranger));
    assert_eq!(
        world.script_state(hero).unwrap().locals.ints.get(PHYSICS_DISABLED),
        Some(&1)
    );
    assert_eq!(
        world.script_state(stranger).unwrap().locals.ints.get(PHYSICS_DISABLED),
        None
    );
    let _ = run(&mut world, [two(LOCK_QUICKSLOT_BAR, hero, -1), vec![Op::Retn]].concat());
    assert!(!world.interface().quickbars[&hero].locked);
}

/// A lost ability leaves the CURRENT bar only (`RemoveQuickslotsFor` 0x0062BFA0 walks the bar +0x1B0 names), and no
/// other ability's slot.
#[test]
fn a_lost_ability_is_emptied_from_the_current_quickbar_only() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let hero = world.add(ObjectType::Creature, "h", "h", area, Vec3::ZERO);
    let bar = world.interface_mut().quickbars.entry(hero).or_default();
    bar.current = 1;
    for key in [(1, 0), (1, 5), (0, 3)] {
        bar.slots.insert(key, QuickSlot::ability(300));
    }
    bar.slots.insert((1, 9), QuickSlot::ability(301));
    remove_quickslots_for(&mut world, hero, 300, None);
    let held: Vec<_> = {
        let mut k: Vec<_> = world.interface().quickbars[&hero].slots.keys().copied().collect();
        k.sort_unstable();
        k
    };
    assert_eq!(held, [(0, 3), (1, 9)]);
}

/// SetQuickslot (0x0071F230) cannot get a template from a plot item.
/// FindAbilityItem (0x006A6400) searches the Backpack location alone.
#[test]
fn plot_only_item_cannot_supply_a_quickslot_template() {
    let mut r = Rig::new();
    let item = r.pack_item(POTION, "potion", "gen_im_potion");
    r.w.item_mut(item).unwrap().plot = true;
    r.set(5, POTION, "Potion", "");
    assert!(r.slot(5).is_none());
    assert_eq!(
        crate::game::combat::ability::item_for_use(&r.w, r.hero, POTION, "Potion", OBJECT_INVALID),
        None
    );
}

/// `CreatureAbilities::FindInList` (0x0062A300): quickbar `errors` and `pending` lookups match item tags
/// case-insensitively and let an empty tag match the ability's first item instance.
#[test]
fn quickbar_errors_and_pending_match_tags_case_insensitively_and_empty_tag_first_instance() {
    let mut slot = tagged(POTION, "gen_im_potion");
    slot.template = "gen_im_potion".into();
    let (mut w, hero) = refresh_bar(0, &[((0, 0), slot)]);
    // Instance stores mixed-case tag while slot uses lowercase; publish resolves to the canonical instance tag.
    w.party_state_mut().item_abilities.insert(
        hero,
        vec![ItemInstance {
            ability: POTION,
            tag: "Gen_Im_Potion".into(),
            item: OBJECT_INVALID,
        }],
    );
    refresh_step(&mut w, hero);

    let bar = &w.interface().quickbars[&hero];
    assert_eq!(bar.error(POTION, "Gen_Im_Potion"), REASON_NO_ITEM);
    assert_eq!(bar.error(POTION, "gen_im_potion"), REASON_NO_ITEM);
    assert_eq!(bar.error(POTION, "GEN_IM_POTION"), REASON_NO_ITEM);
    assert_eq!(bar.error(POTION, ""), REASON_NO_ITEM);
    assert_eq!(bar.error(POTION, "other_potion"), -1);

    let mut bar = Quickbar::default();
    bar.pending.push((POTION, "Gen_Im_Potion".into()));
    assert!(bar.pending(POTION, "Gen_Im_Potion"));
    assert!(bar.pending(POTION, "gen_im_potion"));
    assert!(bar.pending(POTION, "GEN_IM_POTION"));
    assert!(bar.pending(POTION, ""));
    assert!(!bar.pending(POTION, "other_potion"));
}

/// Consuming the final item in a stack destroys the item object before the next `refresh_queued_abilities` pass;
/// `pending` must still clear instead of sticking on the depleted consumable forever.
#[test]
fn refresh_queued_abilities_clears_pending_when_consumed_item_is_destroyed() {
    let mut r = Rig::new();
    let balm = r.pack_item(POTION, "gen_im_qck_warmth_greater", "gen_im_qck_warmth_greater");
    r.hold_instance("gen_im_qck_warmth_greater", balm);
    let pass = |w: &mut World| {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = &ROWS;
        update_quickbars(&mut f.game);
    };
    r.w.orders_mut(r.hero).unwrap().current = Some(CommandData {
        kind: USE_ABILITY,
        ints: vec![POTION],
        objects: vec![r.hero, balm],
        ..Default::default()
    });
    pass(&mut r.w);
    assert!(
        r.w.interface().quickbars[&r.hero].pending(POTION, "gen_im_qck_warmth_greater"),
        "active balm command should show pending"
    );

    // Command finishes and destroys the final balm item in the stack.
    r.w.orders_mut(r.hero).unwrap().current = None;
    r.w.destroy(balm);
    pass(&mut r.w);
    assert!(
        !r.w.interface().quickbars[&r.hero].pending(POTION, "gen_im_qck_warmth_greater"),
        "destroyed final consumable must not leave PendingActivation stuck"
    );
}

/// Switching weapon sets via the quickbar (`HandleMessage_SwitchWeaponSetMessage` 0x006AB380) when in combat or with
/// weapons already drawn immediately queues a silent 0-delay `SHEATHING` draw (or an upper-body `OVERLAY_DRAW` while
/// moving), clears a combat `WAIT`, and resets the controlled-tactics poke throttle; when out of combat and sheathed
/// it leaves the new weapons sheathed.
#[test]
fn switch_weapon_set_draws_immediately_in_combat_or_when_drawn_and_overlays_while_moving() {
    use crate::game::combat::combat_data::{CombatState, DrawnHand};
    use crate::game::combat::combat_state::{BodyChange, OVERLAY_DRAW, PendingCombatBody};
    use crate::game::commands::{CommandData, SHEATHING, WAIT};
    use crate::game::items::SLOT_MAIN;

    let arm_sets = |r: &mut Rig| {
        let hero = r.hero;
        let area = r.w.place(hero).unwrap().area;
        for (set, tag) in [(0, "bow"), (1, "sword")] {
            let item = r.w.add(ObjectType::Item, tag, tag, area, Vec3::ZERO);
            let mut data = ItemData::of(&ItemTemplate {
                base_item: 1,
                stack: 1,
                ..Default::default()
            });
            data.owner = hero;
            r.w.insert_part(item, data);
            if set == 0 {
                r.w.holdings_mut(hero).unwrap().equipped.insert(SLOT_MAIN, item);
            } else {
                r.w.holdings_mut(hero).unwrap().weapon_sets.insert((1, SLOT_MAIN), item);
            }
        }
    };

    // 1. Out of combat & sheathed: stays sheathed, no SHEATHING command queued.
    {
        let mut r = Rig::new();
        arm_sets(&mut r);
        let hero = r.hero;
        let mut f = crate::scripting::delivery::functions(&mut r.w);
        f.game.tables = &ROWS;
        crate::gui::quickbar::handle_message_switch_weapon_set_message(&mut f.game, hero);
        let orders = r.w.orders(hero).unwrap();
        assert!(orders.commands.is_empty(), "sheathed out of combat must not auto-draw");
    }

    // 2. In combat with an active combat WAIT and drawn weapons: clears WAIT and immediately queues silent draw.
    {
        let mut r = Rig::new();
        arm_sets(&mut r);
        let hero = r.hero;
        r.w.creature_mut(hero).unwrap().combat.set_state(CombatState::InCombat);
        r.w.creature_mut(hero)
            .unwrap()
            .combat
            .set_weapons_drawn(true, DrawnHand::Both);
        r.w.orders_mut(hero).unwrap().current = Some(CommandData {
            kind: WAIT,
            ..Default::default()
        });
        let mut f = crate::scripting::delivery::functions(&mut r.w);
        f.game.tables = &ROWS;
        crate::gui::quickbar::handle_message_switch_weapon_set_message(&mut f.game, hero);
        let orders = r.w.orders(hero).unwrap();
        assert!(orders.current.is_none(), "combat WAIT must be cleared on weapon swap");
        let queued = orders.commands.front().expect("immediate SHEATHING draw queued");
        assert_eq!(queued.kind, SHEATHING);
        assert_eq!(queued.ints, vec![1, 0]);
        assert!(queued.silent);
    }

    // 3. Moving while in combat: pushes upper-body OVERLAY_DRAW instead of stopping movement with full SHEATHING.
    {
        let mut r = Rig::new();
        arm_sets(&mut r);
        let hero = r.hero;
        r.w.creature_mut(hero).unwrap().combat.set_state(CombatState::InCombat);
        r.w.creature_mut(hero)
            .unwrap()
            .combat
            .set_weapons_drawn(true, DrawnHand::Both);
        r.w.set_moving(hero, true);
        let mut f = crate::scripting::delivery::functions(&mut r.w);
        f.game.tables = &ROWS;
        crate::gui::quickbar::handle_message_switch_weapon_set_message(&mut f.game, hero);
        let orders = r.w.orders(hero).unwrap();
        assert!(
            orders.commands.is_empty(),
            "moving creature must use upper-body overlay instead of full-body SHEATHING"
        );
        let holder = r.w.entity_of(hero).unwrap();
        let pending = r.w.ecs().get::<PendingCombatBody>(holder).expect("overlay queued");
        assert!(
            pending
                .0
                .iter()
                .any(|c| matches!(c, BodyChange::Overlay { row, .. } if *row == OVERLAY_DRAW)),
            "expected OVERLAY_DRAW in PendingCombatBody, got {:?}",
            pending.0
        );
    }
}
