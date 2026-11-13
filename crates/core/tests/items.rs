//! An item's contracts as the scripts see them: its area (`CCItem::GetArea` 0x00753030); equipping and unequipping
//! (`CCCreature::Equip` 0x006BC7F0, `CCCreature::Unequip` 0x006B7690), the ammunition they make and destroy
//! (`MakeAmmunition` 0x006A0750, `DestroyMadeAmmo` 0x006A5CD0), the items a template makes
//! (`CCItem::CreateItemsFromTemplate` 0x007595A0), the training events they send (`TutorialControl::SendEvent`
//! 0x00693290), the quickbar's usable marks (`CCCreatureStats::UpdateQuickbarUsable` 0x0071D4A0) and the projectiles a
//! changed appearance lets go (`CCCreature::SetAppearance` 0x006C1400).

mod common;

use paragon_core::script_commands::{
    CREATE_ITEM_ON_OBJECT, EQUIP_ITEM, GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_TARGET,
    GET_EVENT_TYPE, GET_ITEMS_IN_INVENTORY, REMOVE_ITEM_PROPERTY, REMOVE_ITEMS_BY_TAG, SET_APPEARANCE_TYPE,
    SET_ITEM_ABILITY_ID, SET_ITEM_INDESTRUCTIBLE, SET_ITEM_IRREMOVABLE, SET_ITEM_MATERIAL_TYPE, SET_ITEM_STACK_SIZE,
    SET_LOCAL_INT, SET_LOCAL_OBJECT, SET_MAX_INVENTORY_SIZE, SET_QUICKSLOT_BAR, UNEQUIP_ITEM,
};
use std::collections::HashMap;
use std::sync::Arc;

use common::{call, creature, events, world};
use paragon_core::Value::{Int as I, Object as O, String as S};
use paragon_core::{
    Data, Functions, ItemData, ItemTemplate, Machine, OBJECT_INVALID, ObjectType, Op, QuickSlot, Script, Scripts,
    Value, World,
};

/// An item held by `holder` (its location's owner), its own area left at `stale`.
fn held_item(w: &mut World, holder: u32, stale: u32) -> u32 {
    let item = w.add(ObjectType::Item, "i", "i", stale, [0.0; 3]);
    let mut data = ItemData::of(&ItemTemplate {
        base_item: 1,
        stack: 1,
        ..Default::default()
    });
    data.owner = holder;
    w.get_mut(item).unwrap().item = Some(data);
    item
}

/// GetArea (223, `ScriptCommand::GetAreaOrAttackTarget` 0x00655000) reads the object's own area dword (`MOV ESI, [EAX+0x254]`,
/// 0x00655048) and makes no call to the holder: a held item answers the area it holds, whatever its holder's, and an item
/// with no holder or one in the party's pool answers its own too.
#[test]
fn get_area_0x00655000_reads_a_held_items_own_area() {
    let (mut w, area) = world();
    let other = w.add(ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
    let holder = creature(&mut w, area, 0, [0.0; 3]);
    let item = held_item(&mut w, holder, area);
    w.get_mut(holder).unwrap().area = other;
    assert_eq!(call(&mut w, holder, 223, &[O(item)]), [O(area)]);
    let party = w.party();
    let pooled = held_item(&mut w, party, area);
    assert_eq!(call(&mut w, holder, 223, &[O(pooled)]), [O(area)]);
    let loose = held_item(&mut w, OBJECT_INVALID, area);
    assert_eq!(call(&mut w, holder, 223, &[O(loose)]), [O(area)]);
    assert_eq!(
        call(&mut w, holder, 223, &[O(area)]),
        [O(OBJECT_INVALID)],
        "an area is no object"
    );
}

/// bitm_base (table 6) as the game's rows have it, cut down: a shortbow (19) shooting arrows (27), crossbow bolts (28), a
/// longsword (2); the templates by resref; and the abilities' AbilityType (table 1).
#[derive(Default)]
struct Rows {
    ints: HashMap<(i32, &'static str, i32), i32>,
    strings: HashMap<(i32, &'static str, i32), String>,
    templates: HashMap<String, ItemTemplate>,
}

const BOW: i32 = 19;
const ARROWS: i32 = 27;
const BOLTS: i32 = 28;
const SWORD: i32 = 2;
const SHIELD: i32 = 6;
const STAFF: i32 = 9;
const STAFF_BOLT: i32 = 101;
/// An item ability (abi_base AbilityType 4).
const POTION_ABILITY: i32 = 500;

impl Rows {
    fn new() -> Self {
        let mut r = Rows::default();
        // (base item, Type, EquippableSlots, StackSize, Ammo)
        for (base, kind, slots, stack, ammo) in [
            (BOW, 6, 1, 1, ARROWS),
            (ARROWS, 7, 4, 99, 0),
            (BOLTS, 7, 4, 99, 0),
            (SWORD, 2, 3, 1, 0),
            (SHIELD, 3, 2, 1, 0),
            (STAFF, 5, 3, 1, STAFF_BOLT),
            (STAFF_BOLT, 7, 4, 1, 0),
        ] {
            r.ints.insert((6, "Type", base), kind);
            r.ints.insert((6, "EquippableSlots", base), slots);
            r.ints.insert((6, "StackSize", base), stack);
            r.ints.insert((6, "Ammo", base), ammo);
        }
        // The bolt is spent by a shot (`Projectile`, column 0x15032bb).
        r.ints.insert((6, "Projectile", STAFF_BOLT), 1);
        r.ints.insert((1, "AbilityType", POTION_ABILITY), 4);
        r
    }
}

impl Data for Rows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        self.ints
            .iter()
            .find(|((t, c, r), _)| *t == table && c.eq_ignore_ascii_case(column) && *r == row)
            .map(|(_, v)| *v)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        self.strings
            .iter()
            .find(|((t, c, r), _)| *t == table && c.eq_ignore_ascii_case(column) && *r == row)
            .map(|(_, v)| v.clone())
    }
    fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
        self.templates.get(resref).cloned()
    }
}

/// Scripts by name.
#[derive(Default)]
struct Table(HashMap<String, Arc<Script>>);

impl Table {
    fn with(mut self, name: &str, mut ops: Vec<Op>) -> Self {
        ops.push(Op::Retn);
        self.0.insert(name.into(), Arc::new(Script::assemble(name, ops)));
        self
    }
}

impl Scripts for Table {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

fn text(t: &str) -> Value {
    S(Arc::from(t))
}

/// A resource cell, what the exe's `StackPopResource` (0x00A2F5F0) takes where a command wants a resource.
fn resource(t: &str) -> Value {
    Value::Resource(Arc::from(t))
}

/// `SetLocalInt(on, name, GetEventType(GetCurrentEvent()))` (64, 111, 108).
fn keep_kind(on: u32, name: &str) -> Vec<Op> {
    vec![
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_TYPE,
            args: 1,
        },
        Op::Const(text(name)),
        Op::Const(O(on)),
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
    ]
}

/// The tutorial script: on the module, the event's type, its int 0, its target and its creator (64, 73, 108, 109, 111, 113,
/// 126), and its OBJECT_SELF's mark (a local int set on the event's target).
fn genev_tutorial(module: u32) -> Vec<Op> {
    let mut ops = keep_kind(module, "kind");
    ops.extend([
        Op::Const(I(0)),
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_INTEGER,
            args: 2,
        },
        Op::Const(text("int0")),
        Op::Const(O(module)),
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_TARGET,
            args: 1,
        },
        Op::Const(text("target")),
        Op::Const(O(module)),
        Op::Action {
            command: SET_LOCAL_OBJECT,
            args: 3,
        },
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_CREATOR,
            args: 1,
        },
        Op::Const(text("creator")),
        Op::Const(O(module)),
        Op::Action {
            command: SET_LOCAL_OBJECT,
            args: 3,
        },
    ]);
    ops
}

/// A world with its tables and scripts, run as a script runs a command.
struct Rig {
    w: World,
    area: u32,
    rows: Rows,
    scripts: Table,
}

impl Rig {
    fn new() -> Self {
        let (w, area) = world();
        let module = w.module();
        Rig {
            w,
            area,
            rows: Rows::new(),
            scripts: Table::default().with("genev_tutorial", genev_tutorial(module)),
        }
    }

    fn with<T>(&mut self, call: impl FnOnce(&mut Functions<'_>) -> T) -> T {
        let mut f = Functions::new(&mut self.w);
        f.data = Some(&self.rows);
        f.scripts = Some(&mut self.scripts);
        call(&mut f)
    }

    /// A script command run by `caller` with `args`, the tables and scripts at hand: what it leaves on the stack.
    fn call(&mut self, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        self.with(|f| machine.run(&script, f).unwrap());
        machine.stack().to_vec()
    }

    /// An item of `base` with no holder.
    fn item(&mut self, base: i32) -> u32 {
        let item = self.w.add(ObjectType::Item, "i", "i", self.area, [0.0; 3]);
        let data = ItemData::of(&ItemTemplate {
            base_item: base,
            stack: 1,
            ability: -1,
            ..Default::default()
        });
        self.w.get_mut(item).unwrap().item = Some(data);
        item
    }

    /// EquipItem (392) into `slot` of the active set: its answer.
    fn equip(&mut self, creature: u32, item: u32, slot: i32) -> bool {
        self.call(creature, EQUIP_ITEM, &[O(creature), O(item), I(slot), I(-1)]) == [I(1)]
    }

    /// UnequipItem (393): its answer.
    fn unequip(&mut self, creature: u32, item: u32) -> bool {
        self.call(creature, UNEQUIP_ITEM, &[O(creature), O(item)]) == [I(1)]
    }

    fn slot(&self, creature: u32, slot: i32) -> Option<u32> {
        self.w.get(creature).unwrap().equipped.get(&slot).copied()
    }

    fn made(&self, item: u32) -> bool {
        self.w.get(item).and_then(|o| o.item.as_ref()).is_some_and(|i| i.made)
    }

    /// The hero, the controlled creature, in a training mode whose step waits for `kind` (and the one event `event`).
    fn training(&mut self, kind: i32, event: Option<u64>) -> u32 {
        let hero = self.w.hero();
        paragon_core::set_selection(&mut self.w, hero, false);
        self.w.interface.training_mode = 2;
        self.w.interface.tutorials.waiting = Some(paragon_core::tutorials::Waiting { step: 1, kind, event });
        hero
    }

    fn module_int(&self, name: &str) -> Option<i32> {
        self.w.get(self.w.module()).unwrap().locals.ints.get(name).copied()
    }

    fn module_object(&self, name: &str) -> Option<u32> {
        self.w.get(self.w.module()).unwrap().locals.objects.get(name).copied()
    }
}

/// `TutorialControl::SendEvent` (0x00693290), from the player's unpause (`SetPaused` 0x005D67CF): past its gates it asks for
/// the controlled creature and, there being one (0x006932F8), runs genev_tutorial on it at once, before the call returns:
/// the script's event targets the creature (DeliverEventScript gives an untargeted event its object) and has no creator
/// (`CScriptEvent::CScriptEvent` 0x0069BAC0), its int 0 the training mode. Nothing is left queued. With no controlled
/// creature nothing is sent, and the unpause still goes on (0x005D67CF goes on to the unpause whatever SendEvent did). The gates: the
/// player's unpause passes no event (0x006932BE); no training mode (0x006932D3) or another awaited type (0x006932E3) sends
/// nothing.
#[test]
fn send_event_0x00693290_runs_genev_tutorial_on_the_controlled_creature_at_once() {
    let mut r = Rig::new();
    let hero = r.training(1069, None);
    r.w.set_paused(true);
    let queued = r.w.queue_len();
    assert!(r.with(|f| f.user_set_paused(false)));
    assert!(!r.w.paused());
    assert_eq!(r.module_int("kind"), Some(1069));
    assert_eq!(r.module_int("int0"), Some(2), "the mode is the event's int 0");
    assert_eq!(r.module_object("target"), Some(hero));
    assert_eq!(r.module_object("creator"), Some(OBJECT_INVALID));
    assert_eq!(r.w.queue_len(), queued, "delivered inside the call, not queued");

    let mut r = Rig::new();
    r.training(1069, None);
    r.w.party_state.selection.clear();
    r.w.set_paused(true);
    assert!(r.with(|f| f.user_set_paused(false)));
    assert_eq!(
        r.module_int("kind"),
        None,
        "no controlled creature: nothing sent (0x006932F8)"
    );

    // No training mode: the unpause is not the training's, and nothing is sent.
    let mut r = Rig::new();
    r.training(1069, None);
    r.w.interface.training_mode = 0;
    r.w.set_paused(true);
    assert!(r.with(|f| f.user_set_paused(false)));
    assert_eq!(r.module_int("kind"), None);
    // A step awaiting another type hears nothing of an equip.
    let mut r = Rig::new();
    let hero = r.training(1070, None);
    let sword = r.item(SWORD);
    assert!(r.equip(hero, sword, 0));
    assert_eq!(r.module_int("kind"), None);
}

/// `CCCreature::Equip` (0x006BC7F0) sends the training event 1071 with the slot the item went to (0x006BCBA4), after a move
/// done by a member of the active party (0x006BCB60): a step waiting for an equip into that slot hears it, one waiting for
/// another slot does not (SendEvent's identity test, 0x006932C6), nor one of a creature outside the party.
#[test]
fn equip_0x006bc7f0_sends_training_event_1071_with_the_slot() {
    let mut r = Rig::new();
    let hero = r.training(1071, Some(0));
    let sword = r.item(SWORD);
    assert!(r.equip(hero, sword, 0));
    assert_eq!(r.module_int("kind"), Some(1071));

    let mut r = Rig::new();
    let hero = r.training(1071, Some(1));
    let sword = r.item(SWORD);
    assert!(r.equip(hero, sword, 0));
    assert_eq!(r.module_int("kind"), None, "the step waits for the off hand");

    let mut r = Rig::new();
    r.training(1071, None);
    let stranger = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let sword = r.item(SWORD);
    assert!(r.equip(stranger, sword, 0));
    assert_eq!(r.module_int("kind"), None, "not a party member");
}

/// `CCCreature::Equip`'s ammunition step runs before the move asks whether the slot takes the item (0x006BC87F, ahead of
/// 0x006BC995): equipping crossbow bolts where they cannot go, with a bow that shoots arrows in the main hand, still takes
/// the bow off into the backpack and destroys the bow's made arrows; the equip itself fails (0x006BCA49). The step's
/// branches: not ammunition (0x006BC863: the bow), made ammunition (0x006BC876: the bow's own, equipped by MakeAmmunition,
/// takes nothing off), a launcher of another base item (0x006BC939), an empty off hand (0x006BC957), and a main hand that
/// shoots nothing (0x006BC927: a sword, taken off by real arrows); with no main hand (0x006BC8F9) nothing is taken off. The
/// made arrows' destroy is `DestroyMadeAmmo` (0x006A5D63 for an empty slot, 0x006A5D72 for real arrows left).
#[test]
fn equip_0x006bc7f0_runs_the_ammunition_step_before_the_slot_is_asked() {
    let mut r = Rig::new();
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let bow = r.item(BOW);
    assert!(r.equip(c, bow, 0));
    let made = r.slot(c, 2).unwrap();
    assert!(r.made(made));
    let bolts = r.item(BOLTS);
    assert!(!r.equip(c, bolts, 0), "bolts do not go in the main hand");
    assert_eq!(r.slot(c, 0), None);
    assert!(r.w.backpack(c).contains(&bow));
    assert!(r.w.get(made).is_none(), "the made arrows are destroyed");

    let mut r = Rig::new();
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let sword = r.item(SWORD);
    assert!(r.equip(c, sword, 0));
    let arrows = r.item(ARROWS);
    assert!(r.equip(c, arrows, 2));
    assert_eq!(r.slot(c, 0), None, "a sword shoots nothing: off it comes");
    assert!(r.w.backpack(c).contains(&sword));
    // Real arrows over real arrows: the destroy leaves them, the move puts them out.
    let more = r.item(ARROWS);
    assert!(r.equip(c, more, 2));
    assert!(r.w.backpack(c).contains(&arrows));
}

/// After the move, a melee weapon (0x006BCAC6) unequips the set's real ammunition (0x006BCB26) after its own EQUIP: the
/// creature's script hears the sword's EQUIP (11) first and the arrows' UNEQUIP (12) last, and the arrows are in the
/// backpack. A shield (0x006BCAB8) does too; a staff (0x006BCAD4) leaves its own made ammunition (0x006BCB1C); an empty
/// slot 2 (0x006BCB0D) has nothing to take off. A slot of 255 lets the item choose (0x006BC995), and what the slot held
/// is put out into the backpack (0x006BCA5D).
#[test]
fn equip_0x006bc7f0_clears_real_ammunition_after_the_new_items_equip() {
    let mut r = Rig::new();
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    r.w.get_mut(c).unwrap().script = "listener".into();
    r.scripts = std::mem::take(&mut r.scripts).with("listener", keep_kind(c, "last"));
    let arrows = r.item(ARROWS);
    assert!(r.equip(c, arrows, 2));
    let sword = r.item(SWORD);
    assert!(r.equip(c, sword, 0));
    assert_eq!(r.slot(c, 2), None);
    assert!(r.w.backpack(c).contains(&arrows));
    assert_eq!(
        r.w.get(c).unwrap().locals.ints.get("last"),
        Some(&12),
        "UNEQUIP after EQUIP"
    );

    // A shield clears real arrows; a second sword chooses the main hand and puts the first out.
    let arrows = r.item(ARROWS);
    assert!(r.equip(c, arrows, 2));
    let shield = r.item(SHIELD);
    assert!(r.equip(c, shield, 1));
    assert_eq!(r.slot(c, 2), None);
    let second = r.item(SWORD);
    assert!(r.equip(c, second, 255));
    assert_eq!(r.slot(c, 0), Some(second));
    assert!(r.w.backpack(c).contains(&sword));

    // A staff's own made bolt stays in slot 2 after the staff's equip.
    let mut r = Rig::new();
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let staff = r.item(STAFF);
    assert!(r.equip(c, staff, 0));
    let bolt = r.slot(c, 2).expect("the staff's made bolt");
    assert!(r.made(bolt));
}

/// `CCCreature::Unequip` (0x006B7690) sends the training event 1070 with the slot the item left (0x006B788D), after a
/// move done by a member of the active party; a creature outside it (0x006B784B) sends nothing.
#[test]
fn unequip_0x006b7690_sends_training_event_1070_with_the_slot() {
    let mut r = Rig::new();
    let hero = r.training(1070, Some(0));
    let sword = r.item(SWORD);
    assert!(r.equip(hero, sword, 0));
    assert!(r.unequip(hero, sword));
    assert_eq!(r.module_int("kind"), Some(1070));

    let mut r = Rig::new();
    r.training(1070, None);
    let stranger = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let sword = r.item(SWORD);
    assert!(r.equip(stranger, sword, 0));
    assert!(r.unequip(stranger, sword));
    assert_eq!(r.module_int("kind"), None);
}

/// Nothing in `CCCreature::Unequip` asks that the item is worn (0x006B776B): UnequipItem of an item in a chest moves it into
/// the creature's backpack and answers 1; one already there is a move done with nothing moved; a loose item, in no location
/// (0x006B7708), is moved too.
#[test]
fn unequip_0x006b7690_moves_an_item_not_worn_into_the_backpack() {
    let mut r = Rig::new();
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let chest = r.w.add(ObjectType::Placeable, "chest", "chest", r.area, [0.0; 3]);
    let sword = r.item(SWORD);
    r.w.get_mut(sword).unwrap().item.as_mut().unwrap().owner = chest;
    r.w.get_mut(chest).unwrap().inventory.push(sword);
    assert!(r.unequip(c, sword));
    assert!(r.w.backpack(c).contains(&sword));
    assert!(!r.w.get(chest).unwrap().inventory.contains(&sword));
    assert!(r.unequip(c, sword), "already in the backpack");
    let loose = r.item(SHIELD);
    assert!(r.unequip(c, loose));
    assert!(r.w.backpack(c).contains(&loose));
}

/// The slot `SendEvent(0x42E, slot)` carries (0x006B788D) is the item's location key's (0x006B7710): a worn item's own, and
/// for an item in a backpack or a chest 0xFF, which `ListItemLocation::FindItemLocation` (0x007CAA00) writes beside the
/// item's index in the list (key +0, 0x007CAA3E) and its `StackingGroupID` (key +4, item +0x600). Neither of those is an
/// owner, so what the item's holder or group is does not change the slot: a step waiting for slot 255 hears an item taken
/// from a chest, whatever its group, and one waiting for the main hand does not.
#[test]
fn unequip_0x006b7690_sends_slot_0xff_for_an_item_in_a_list_location() {
    for (waits, heard) in [(255u64, true), (0, false)] {
        let mut r = Rig::new();
        let hero = r.training(1070, Some(waits));
        let chest = r.w.add(ObjectType::Placeable, "chest", "chest", r.area, [0.0; 3]);
        let sword = r.item(SWORD);
        let data = r.w.get_mut(sword).unwrap().item.as_mut().unwrap();
        data.owner = chest;
        data.props.stacking_group = 3.0;
        r.w.get_mut(chest).unwrap().inventory.push(sword);
        assert!(r.unequip(hero, sword));
        assert_eq!(r.module_int("kind").is_some(), heard, "step waiting for slot {waits}");
    }
}

/// After a move done, real ammunition (0x006B77A7) with a launcher in the set's main hand (0x006B77E1) whose `Ammo` is not 0
/// (0x006B7813) has ammunition made in its place: taking real arrows off a bow leaves made arrows; with a sword in the main
/// hand, or none, nothing is made. Made ammunition unequipped is destroyed (0x006B773D).
#[test]
fn unequip_0x006b7690_makes_ammunition_for_the_launcher() {
    let mut r = Rig::new();
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let bow = r.item(BOW);
    assert!(r.equip(c, bow, 0));
    let arrows = r.item(ARROWS);
    assert!(r.equip(c, arrows, 2));
    assert!(r.unequip(c, arrows));
    let made = r.slot(c, 2).expect("made arrows in their place");
    assert!(r.made(made));
    assert!(r.unequip(c, made));
    assert!(r.w.get(made).is_none());

    for main in [Some(SWORD), None] {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
        if let Some(base) = main {
            let item = r.item(base);
            assert!(r.equip(c, item, 0));
        }
        let arrows = r.item(ARROWS);
        assert!(r.equip(c, arrows, 2));
        assert!(r.unequip(c, arrows));
        assert_eq!(r.slot(c, 2), None);
    }
}

/// A backpack that refuses the item (`MoveItemTo` 0x00762990's `CanAddChecked`) leaves it worn: the move is not done
/// (0x006B7797), UnequipItem answers 0, and no ammunition is made.
#[test]
fn unequip_0x006b7690_refused_by_a_full_backpack_leaves_the_item_worn() {
    let mut r = Rig::new();
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let sword = r.item(SWORD);
    assert!(r.equip(c, sword, 0));
    // SetMaxInventorySize(1) (405) and one item in the pack.
    r.call(c, SET_MAX_INVENTORY_SIZE, &[I(1), O(c)]);
    let other = r.item(BOLTS);
    r.w.get_mut(other).unwrap().item.as_mut().unwrap().owner = c;
    r.w.get_mut(c).unwrap().inventory.push(other);
    assert!(!r.unequip(c, sword));
    assert_eq!(r.slot(c, 0), Some(sword));
}

/// `MakeAmmunition` (0x006A0750) loads its base item's bitm_base `DefaultResource` template over the item it makes
/// (0x006A0855), so the made arrows carry the template's fields (its tag here), still made and not droppable; and it equips
/// them through `CCCreature::Equip` with the flags as they are (0x006A08D3), so the equipment's `CanEquipItemInSlot` asks
/// whether the creature may use them: a damaged template's arrows are not equipped. With no DefaultResource (0x006A0832)
/// the made item is the bare base item (the other tests' bows).
#[test]
fn make_ammunition_0x006a0750_loads_the_default_resource_and_asks_the_slot() {
    let mut r = Rig::new();
    r.rows
        .strings
        .insert((6, "DefaultResource", ARROWS), "gen_im_arrow".into());
    r.rows.templates.insert(
        "gen_im_arrow".into(),
        ItemTemplate {
            base_item: ARROWS,
            stack: 1,
            tag: "gen_im_arrow_tag".into(),
            ability: -1,
            ..Default::default()
        },
    );
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let bow = r.item(BOW);
    assert!(r.equip(c, bow, 0));
    let made = r.slot(c, 2).expect("arrows made for the bow");
    let o = r.w.get(made).unwrap();
    assert_eq!(o.tag, "gen_im_arrow_tag");
    let data = o.item.as_ref().unwrap();
    assert!(data.made && !data.droppable);

    let mut r = Rig::new();
    r.rows
        .strings
        .insert((6, "DefaultResource", ARROWS), "gen_im_arrow".into());
    r.rows.templates.insert(
        "gen_im_arrow".into(),
        ItemTemplate {
            base_item: ARROWS,
            stack: 1,
            damaged: true,
            ability: -1,
            ..Default::default()
        },
    );
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let bow = r.item(BOW);
    assert!(r.equip(c, bow, 0));
    assert_eq!(
        r.slot(c, 2),
        None,
        "the creature cannot use damaged arrows: none equipped"
    );
    // MakeAmmunition ignores Equip's answer (0x006A08D3, then the end at 0x006A08EC): the arrows made are left unheld, not
    // destroyed, held by no one and in no slot or pack.
    let left =
        r.w.by_tag("gen_im_arrow", 0)
            .expect("the arrows made are not destroyed");
    assert!(!r.w.backpack(c).contains(&left));
    assert!(r.w.get(c).unwrap().equipped.values().all(|&i| i != left));
    assert_eq!(r.w.get(left).unwrap().item.as_ref().unwrap().owner, OBJECT_INVALID);
}

/// `DestroyMadeAmmo` (0x006A5CD0) does nothing under the global flag 0x200 (0x006A5D0E), the flag a weapon-set switch holds:
/// an EQUIP handler of the switch that unequips the made arrows leaves them in their slot (Unequip still answers done).
#[test]
fn destroy_made_ammo_0x006a5cd0_keeps_made_ammunition_under_a_switch() {
    let mut r = Rig::new();
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let bow = r.item(BOW);
    assert!(r.equip(c, bow, 0));
    let made = r.slot(c, 2).unwrap();
    // The switch to set 1 and back; on the way back the EQUIP handler unequips the made arrows (UnequipItem 393).
    r.w.get_mut(c).unwrap().script = "on_equip".into();
    let ops = vec![
        Op::Const(O(made)),
        Op::Const(O(c)),
        Op::Action {
            command: UNEQUIP_ITEM,
            args: 2,
        },
    ];
    r.scripts = std::mem::take(&mut r.scripts).with("on_equip", ops);
    r.with(|f| paragon_core::switch_weapon_set(f, c, 1));
    r.with(|f| paragon_core::switch_weapon_set(f, c, 0));
    assert!(
        r.w.get(made).is_some(),
        "made arrows survive an unequip inside the switch"
    );
    // Outside the switch the same unequip destroys them.
    assert!(r.unequip(c, made));
    assert!(r.w.get(made).is_none());
}

/// `CCItem::CreateItemsFromTemplate` (0x007595A0) through CreateItemOnObject (212): a count of 1 (0x00759612) is one item
/// with the template's own stack; a larger count of an item that stacks (0x00759621) is split into full stacks and the
/// rest (0x0075963A, 0x007596AD); one that does not stack (0x00759621) is that many items (0x00759719). No template
/// (0x007595DF) makes none.
#[test]
fn create_items_from_template_0x007595a0_keeps_the_templates_stack_for_one() {
    let mut r = Rig::new();
    r.rows.templates.insert(
        "quiver".into(),
        ItemTemplate {
            base_item: ARROWS,
            stack: 20,
            ability: -1,
            ..Default::default()
        },
    );
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let stack = |w: &World, i: u32| w.get(i).unwrap().item.as_ref().unwrap().stack;
    let one = r.call(
        c,
        CREATE_ITEM_ON_OBJECT,
        &[resource("quiver"), O(c), I(1), text(""), I(0), I(1)],
    );
    let [O(one)] = one[..] else { panic!("{one:?}") };
    assert_eq!(stack(&r.w, one), 20);

    let mut r = Rig::new();
    r.rows.templates.insert(
        "quiver".into(),
        ItemTemplate {
            base_item: ARROWS,
            stack: 20,
            ability: -1,
            ..Default::default()
        },
    );
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    r.call(
        c,
        CREATE_ITEM_ON_OBJECT,
        &[resource("quiver"), O(c), I(150), text(""), I(0), I(1)],
    );
    let mut stacks: Vec<i32> = r.w.backpack(c).iter().map(|&i| stack(&r.w, i)).collect();
    stacks.sort_unstable();
    assert_eq!(stacks, [51, 99]);

    r.rows.templates.insert(
        "blade".into(),
        ItemTemplate {
            base_item: SWORD,
            stack: 1,
            ability: -1,
            ..Default::default()
        },
    );
    let d = creature(&mut r.w, r.area, 0, [0.0; 3]);
    r.call(
        d,
        CREATE_ITEM_ON_OBJECT,
        &[resource("blade"), O(d), I(3), text(""), I(0), I(1)],
    );
    assert_eq!(r.w.backpack(d).len(), 3);
    let none = r.call(
        d,
        CREATE_ITEM_ON_OBJECT,
        &[resource("nothing"), O(d), I(3), text(""), I(0), I(1)],
    );
    assert_eq!(none, [O(OBJECT_INVALID)]);
}

/// `CCCreatureStats::UpdateQuickbarUsable` (0x0071D4A0) is a round-robin: each call asks `CanUseAbility` of the one slot at
/// the cursor and moves the cursor on (0x0071D53E), and only the call that ends the cycle publishes the reasons to the
/// ability instances (`PublishQuickslotReasons` 0x0071D2B0, `SetInstanceError` 0x0062AFD0). So an item slot whose item is
/// gone shows its reason only once every slot of the bar has been asked. A creature neither controlled (0x0071D4F3) nor
/// selected (0x0071D4F7: none selected; 0x0071D50F: another) is not refreshed, the selected one is; a creature with no bars
/// (0x0071D4B4) is left alone.
#[test]
fn update_quickbar_usable_0x0071d4a0_publishes_once_a_cycle() {
    let mut r = Rig::new();
    let hero = r.w.hero();
    paragon_core::set_selection(&mut r.w, hero, false);
    let mut bar = paragon_core::Quickbar::default();
    for n in 0..3 {
        let mut slot = QuickSlot::ability(POTION_ABILITY);
        slot.tag = format!("potion{n}");
        slot.template = format!("potion{n}_resref");
        bar.slots.insert((0, n), slot);
    }
    r.w.interface.quickbars.insert(hero, bar);
    // The bar is rebuilt each frame by the creature's update (`RefreshIsInParty` 0x006BD4D0): its item instances exist.
    paragon_core::rebuild_movie_quick_slots(&mut r.w, hero);
    let errors = |w: &World| -> Vec<i32> {
        let bar = &w.interface.quickbars[&hero];
        (0..3)
            .map(|n| bar.error(POTION_ABILITY, &format!("potion{n}")))
            .collect()
    };
    for _ in 0..2 {
        r.with(|f| paragon_core::update_quickbar_usable(f, hero));
        assert_eq!(errors(&r.w), [-1, -1, -1], "nothing shown before the cycle ends");
    }
    r.with(|f| paragon_core::update_quickbar_usable(f, hero));
    assert_eq!(errors(&r.w), [paragon_core::REASON_NO_ITEM; 3]);

    // Another creature's bar, neither controlled nor selected, is left as it is.
    let other = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let mut bar = paragon_core::Quickbar::default();
    bar.slots.insert((0, 0), QuickSlot::ability(POTION_ABILITY));
    r.w.interface.quickbars.insert(other, bar);
    paragon_core::rebuild_movie_quick_slots(&mut r.w, other);
    r.with(|f| paragon_core::update_quickbar_usable(f, other));
    assert_eq!(r.w.interface.quickbars[&other].error(POTION_ABILITY, ""), -1);
    r.w.interface.selected_char = Some(hero);
    r.with(|f| paragon_core::update_quickbar_usable(f, other));
    assert_eq!(
        r.w.interface.quickbars[&other].error(POTION_ABILITY, ""),
        -1,
        "another is selected"
    );
    // Selected, its one-slot bar is a cycle of one.
    r.w.interface.selected_char = Some(other);
    r.with(|f| paragon_core::update_quickbar_usable(f, other));
    assert_eq!(
        r.w.interface.quickbars[&other].error(POTION_ABILITY, ""),
        paragon_core::REASON_NO_ITEM
    );
    // No bars: nothing to refresh, nothing made.
    let bare = creature(&mut r.w, r.area, 0, [0.0; 3]);
    r.w.interface.selected_char = Some(bare);
    r.with(|f| paragon_core::update_quickbar_usable(f, bare));
    assert!(!r.w.interface.quickbars.contains_key(&bare));
}

/// `AbilityChains::RebuildMovieQuickSlots` (0x0062E680) makes the instance of an item slot's ability only while the party
/// data is dirty (0x0062E688, cleared at 0x0062E7B0) and only for a slot whose resref (+0x20) is not empty
/// (`CResRef::IsNotEmpty` 0x0062E750, the test before `CreateAbilityInstance` 0x0062E763). `PublishQuickslotReasons`
/// (0x0071D2B0) reaches an instance through `SetInstanceError` (0x0062AFD0), which sets nothing where `FindInstance` finds
/// none: so a slot of an item with no template shows no reason, and a slot given its template after the rebuild has none
/// until `SetQuickslotBar` (0x00719B07) or `SetQuickslot` (0x0071F47C) marks the bar dirty again.
#[test]
fn rebuild_movie_quick_slots_0x0062e680_makes_an_item_instance_only_for_a_slot_with_a_resref_while_dirty() {
    let mut r = Rig::new();
    let hero = r.w.hero();
    paragon_core::set_selection(&mut r.w, hero, false);
    let mut bar = paragon_core::Quickbar::default();
    for n in 0..2 {
        let mut slot = QuickSlot::ability(POTION_ABILITY);
        slot.tag = format!("potion{n}");
        bar.slots.insert((0, n), slot);
    }
    bar.slots.get_mut(&(0, 1)).unwrap().template = "potion1_resref".into();
    r.w.interface.quickbars.insert(hero, bar);
    let cycle = |r: &mut Rig| {
        paragon_core::rebuild_movie_quick_slots(&mut r.w, hero);
        for _ in 0..2 {
            r.with(|f| paragon_core::update_quickbar_usable(f, hero));
        }
        let bar = &r.w.interface.quickbars[&hero];
        [
            bar.error(POTION_ABILITY, "potion0"),
            bar.error(POTION_ABILITY, "potion1"),
        ]
    };
    assert_eq!(
        cycle(&mut r),
        [-1, paragon_core::REASON_NO_ITEM],
        "only the slot with a resref has an instance to show its reason"
    );
    // The first slot is given its resref, but the bar is not dirty: nothing is rebuilt.
    r.w.interface
        .quickbars
        .get_mut(&hero)
        .unwrap()
        .slots
        .get_mut(&(0, 0))
        .unwrap()
        .template = "potion0_resref".into();
    assert_eq!(cycle(&mut r)[0], -1, "a clean bar is not rebuilt");
    // SetQuickslotBar (328) marks it dirty, and the rebuild makes the instance.
    r.call(hero, SET_QUICKSLOT_BAR, &[O(hero), I(1)]);
    r.call(hero, SET_QUICKSLOT_BAR, &[O(hero), I(0)]);
    assert_eq!(cycle(&mut r)[0], paragon_core::REASON_NO_ITEM);
}

/// `CCCreature::SetAppearance` (0x006C1400) on a changed appearance removes the projectiles stuck in the creature
/// (`RemoveProjectilesStuckInTarget` at 0x006C15AA): SetAppearanceType (178) to another row (0x006C1470) lets them go; the
/// same row changes nothing (0x006C1575).
#[test]
fn set_appearance_0x006c1400_lets_the_stuck_projectiles_go_on_a_change() {
    let mut r = Rig::new();
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    r.w.get_mut(c).unwrap().appearance = 5;
    r.call(c, SET_APPEARANCE_TYPE, &[O(c), I(5), I(0)]);
    assert!(!r.w.unstuck.contains(&c), "the same row is no change");
    r.call(c, SET_APPEARANCE_TYPE, &[O(c), I(6), I(0)]);
    assert!(r.w.unstuck.contains(&c));
}

/// #444: an ammunition equip in the middle of a staff's draw. `CCCreature::RefreshWieldedWeapons` (0x006A6640), which
/// `OnItemEquipped` and `OnItemUnequipped` run for the slot, keeps drawn weapons drawn for any slot but the hands
/// (0x006A6663, 0x006A6667: it raises the events 3 and 4 again) and sheathes both only for a hand's slot or weapons not
/// drawn (`UpdateWeaponTrees(0, 0)` 0x006A6685, `SetWeaponsDrawn(0, 0)`). So once EquipR has drawn the staff's hand,
/// its made bolt destroyed and made again (slot 2: the shot's ammunition step, `MakeAmmunition` 0x006A0750 through
/// `CCCreature::Equip`) leaves the main hand drawn.
#[test]
fn refresh_wielded_weapons_0x006a6640_an_ammunition_equip_keeps_a_drawn_hand() {
    let mut r = Rig::new();
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let staff = r.item(STAFF);
    assert!(r.equip(c, staff, 0));
    let bolt = r.slot(c, 2).unwrap();
    // EquipR (event 3) of the draw.
    paragon_core::equip_animation_event(r.w.get_mut(c).unwrap(), 3);
    assert!(r.unequip(c, bolt), "the made bolt destroyed, slot 2 emptied");
    r.with(|f| paragon_core::shot_fired(f, c));
    assert_eq!(r.slot(c, 2), None, "nothing is made with RANGEDAMMO empty (0x006A678E)");
    let real = r.item(STAFF_BOLT);
    assert!(r.equip(c, real, 2));
    r.with(|f| paragon_core::shot_fired(f, c));
    assert!(
        r.slot(c, 2).is_some_and(|b| r.made(b)),
        "a bolt made again once the real one is spent"
    );
    let o = r.w.get(c).unwrap();
    assert!(paragon_core::hand_drawn(o, true), "the main hand stays drawn");
    assert!(paragon_core::weapons_drawn(o));
}

/// `CCItem::CanStack` (0x00755CB0) through `ItemLocation::Add` (0x00762240): items alike merge into one stack in the
/// pack (CreateItemOnObject, 212), and an item already held is not moved again nor merged onto itself (the move's
/// already-there test, 0x00762A62), so its stack stays as it was.
#[test]
fn can_stack_0x00755cb0_merges_alike_items_and_never_an_item_onto_itself() {
    let mut r = Rig::new();
    r.rows.templates.insert(
        "quiver".into(),
        ItemTemplate {
            base_item: ARROWS,
            stack: 5,
            ability: -1,
            ..Default::default()
        },
    );
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let stack = |w: &World, i: u32| w.get(i).unwrap().item.as_ref().unwrap().stack;
    let first = r.call(
        c,
        CREATE_ITEM_ON_OBJECT,
        &[resource("quiver"), O(c), I(1), text(""), I(0), I(1)],
    );
    let [O(first)] = first[..] else { panic!("{first:?}") };
    let pack_before = r.w.backpack(c).len();
    r.call(
        c,
        CREATE_ITEM_ON_OBJECT,
        &[resource("quiver"), O(c), I(1), text(""), I(0), I(1)],
    );
    assert_eq!(
        r.w.backpack(c).len(),
        pack_before,
        "the second quiver merged onto the first"
    );
    assert_eq!(stack(&r.w, first), 10);
    // The item moved to the pack it is in: nothing happens, no doubling.
    r.with(|f| paragon_core::acquire_item(f, c, first));
    assert_eq!(stack(&r.w, first), 10);
    assert_eq!(r.w.backpack(c), [first]);
}

/// A table with one row: `Layout` 5, `EnableWeaponSets` 0, `AvailableEquipmentSlots` 7.
struct LayoutRow;

impl Data for LayoutRow {
    fn m2da_int(&self, _: i32, column: &str, _: i32, _: &str) -> Option<i32> {
        match column {
            "Layout" => Some(5),
            "EnableWeaponSets" => Some(0),
            "AvailableEquipmentSlots" => Some(7),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        Some("x".into())
    }
    fn ini_value(&self, _: &str, _: &str) -> Option<String> {
        None
    }
    fn m2da_rows(&self, _: i32, _: &str) -> Option<i32> {
        Some(1)
    }
    fn m2da_row_id(&self, _: i32, index: i32, _: &str) -> Option<i32> {
        Some(index)
    }
}

/// A host with no tables.
struct NoTables;

impl Data for NoTables {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn ini_value(&self, _: &str, _: &str) -> Option<String> {
        None
    }
}

/// `CCCreature::LoadEquipmentLayout` 0x006A3EB0 at 0x006A3FA9: the row-0 row gives the Layout (+0x634), the weapon sets
/// switch (EnableWeaponSets != 0, +0x644) and the slots (+0xCB0); no table leaves the constructor's values.
#[test]
fn load_equipment_layout_0x006a3eb0_reads_layout_and_weapon_sets() {
    let l = paragon_core::equipment_layout(&LayoutRow, "anyone");
    assert_eq!((l.layout, l.can_switch_weapon_sets, l.available_slots), (5, false, 7));
    let none = paragon_core::equipment_layout(&NoTables, "anyone");
    assert_eq!(
        (none.layout, none.can_switch_weapon_sets, none.available_slots),
        (0, true, -1)
    );
}

/// SetItemMaterialType (`ForScript_SetItemMaterialType` 0x00756540) ends by calling its holder's slot 0x28 with the item
/// (0x007566D8), which for a list location is `ListItemLocation::ReAddItem` (0x007CA770): the item is taken out and added
/// again, and `FindLocationFor` (0x007CA5E0) places one that does not stack beside the first item it `CanMergeWith`
/// (0x00755A70: the material among what must be alike), so a changed material moves it there. An item in the list
/// that nothing merges with stays at the end, and an item whose holder is a wearer's slot is left where it is.
#[test]
fn set_item_material_type_0x00756540_re_adds_the_item_to_its_list_location() {
    let mut r = Rig::new();
    let chest = r.w.add(ObjectType::Placeable, "chest", "chest", r.area, [0.0; 3]);
    let [a, b, c] = [(SWORD, 1), (SWORD, 2), (SWORD, 1)].map(|(base, material)| {
        let item = r.item(base);
        let data = r.w.get_mut(item).unwrap().item.as_mut().unwrap();
        data.material = material;
        data.owner = chest;
        r.w.get_mut(chest).unwrap().inventory.push(item);
        item
    });
    // B takes A's material: removed and added again, it goes beside A, the first it merges with.
    r.call(chest, SET_ITEM_MATERIAL_TYPE, &[O(b), I(1)]);
    assert_eq!(r.w.get(chest).unwrap().inventory, [b, a, c]);
    // Given a material nothing has, it goes to the end.
    r.call(chest, SET_ITEM_MATERIAL_TYPE, &[O(b), I(3)]);
    assert_eq!(r.w.get(chest).unwrap().inventory, [a, c, b]);
    // It is the same item still, in the same holder, and the re-add raised no event.
    assert_eq!(r.w.get(b).unwrap().item.as_ref().unwrap().owner, chest);
    assert!(events(&mut r.w).is_empty());
}

/// `CCItem::RemoveProperty` (0x007562E0) ends by telling the item's holder through its slot 0x28 (CALL at 0x007563AE), as
/// AddProperty does: for a list location `ListItemLocation::ReAddItem` (0x007CA770) takes the item out and adds it again, so one
/// whose property lists now equal an entry's goes beside it (`CanMergeWith` 0x00755A70 compares them).
#[test]
fn remove_property_0x007562e0_re_adds_the_item_to_its_list_location() {
    /// Fixture: a property id the middle sword alone has.
    const PROPERTY: i32 = 1003;
    /// Fixture: its power.
    const POWER: i32 = 2;
    let mut r = Rig::new();
    let chest = r.w.add(ObjectType::Placeable, "chest", "chest", r.area, [0.0; 3]);
    let [a, b, c] = [SWORD; 3].map(|base| {
        let item = r.item(base);
        r.w.get_mut(item).unwrap().item.as_mut().unwrap().owner = chest;
        r.w.get_mut(chest).unwrap().inventory.push(item);
        item
    });
    {
        let props = &mut r.w.get_mut(b).unwrap().item.as_mut().unwrap().props;
        props.properties.push(PROPERTY);
        props.powers.push(POWER);
        props.property_effects.push(-1);
    }
    r.call(chest, REMOVE_ITEM_PROPERTY, &[O(b), I(PROPERTY)]);
    assert_eq!(r.w.get(chest).unwrap().inventory, [b, a, c]);
}

/// SetItemIrremovable (`ForScript_SetItemIrremovable` 0x00752BF0), SetItemIndestructible (0x00752C30) and SetItemAbilityId
/// (0x00752D80) each end by calling the item's holder's slot 0x28 with it (the `CALL EAX` at 0x00752C1E, 0x00752C5E and 0x00752DAE):
/// `ListItemLocation::ReAddItem` (0x007CA770) for a list location, which takes the item out and adds it again, so one whose
/// attribute now equals an entry's goes beside it (`CanMergeWith` 0x00755A70 compares all three).
#[test]
fn item_attribute_setters_0x00752bf0_0x00752c30_0x00752d80_re_add_the_item_to_its_list_location() {
    for (command, set) in [
        (SET_ITEM_IRREMOVABLE, 0),
        (SET_ITEM_INDESTRUCTIBLE, 0),
        (SET_ITEM_ABILITY_ID, 0), // the value is the others' own, read below
    ] {
        let mut r = Rig::new();
        let chest = r.w.add(ObjectType::Placeable, "chest", "chest", r.area, [0.0; 3]);
        let [a, b, c] = [SWORD; 3].map(|base| {
            let item = r.item(base);
            r.w.get_mut(item).unwrap().item.as_mut().unwrap().owner = chest;
            r.w.get_mut(chest).unwrap().inventory.push(item);
            item
        });
        // B differs from the others in the attribute, so it stays where it is until the setter makes it alike.
        {
            let data = r.w.get_mut(b).unwrap().item.as_mut().unwrap();
            match command {
                SET_ITEM_IRREMOVABLE => data.irremovable = true,
                SET_ITEM_INDESTRUCTIBLE => data.indestructible = true,
                _ => data.ability = 9,
            }
        }
        // The value that makes B alike is the others' own: for the ability, what the template load gives an item whose
        // template has none, `INVALID_ITEM_ABILITY` (a negative AbilityID read as 200000, 0x007575ED-0x007575EF).
        let set = if command == SET_ITEM_ABILITY_ID {
            r.w.get(a).unwrap().item.as_ref().unwrap().ability
        } else {
            set
        };
        // SetItemAbilityId takes nPower too (script.ldf), which its handler leaves on the stack.
        let args = [O(b), I(set), I(0)];
        r.call(
            chest,
            command,
            &args[..if command == SET_ITEM_ABILITY_ID { 3 } else { 2 }],
        );
        assert_eq!(r.w.get(chest).unwrap().inventory, [b, a, c], "command {command}");
        assert!(events(&mut r.w).is_empty(), "the re-add raised no event");
    }
}

/// `ListItemLocation::FindLocationFor` (0x007CA5E0), the one search `ItemLocation::Add` (0x00762240) places an arriving item
/// by: one that does not stack goes just before the first entry it `CanMergeWith` (0x00755A70), not at the end.
#[test]
fn find_location_for_0x007ca5e0_places_an_arriving_item_before_the_entry_it_merges_with() {
    let mut r = Rig::new();
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let [a, b, new] = [(SWORD, 1), (SWORD, 2), (SWORD, 2)].map(|(base, material)| {
        let item = r.item(base);
        r.w.get_mut(item).unwrap().item.as_mut().unwrap().material = material;
        item
    });
    r.with(|f| paragon_core::acquire_item(f, c, a));
    r.with(|f| paragon_core::acquire_item(f, c, b));
    r.with(|f| paragon_core::acquire_item(f, c, new));
    assert_eq!(r.w.backpack(c), [a, new, b], "beside the alike item, not at the end");
}

/// `CAppearance::SlotOfInventorySlot` (0x007480D0), `Items::MaskToSlot` (0x00A66490), `SetSlotFromItem` (0x00748DA0) and
/// `ClearInventorySlot` (0x007489C0): the appearance slot an item's looks go in, and what equip and unequip write there (the
/// heraldry list a save keeps, GFF4 0x3FC6).
#[test]
fn slot_of_inventory_slot_and_mask_to_slot_pick_the_appearance_slot_that_equip_and_unequip_write() {
    use paragon_core::animation::character::{
        NO_BASE_ITEM, NO_SLOT, NO_VARIATION, SlotLooks, mask_to_slot, slot_of_inventory_slot,
    };
    assert_eq!(
        [0, 1, 2, 3, 4, 5, 6, 7, 8].map(slot_of_inventory_slot),
        [3, 4, 4, NO_SLOT, 0, 5, 2, 1, 6]
    );
    // The lowest set bit of the mask, none past bit 19 or for an empty mask.
    assert_eq!(
        [0b1010, 0, 1 << 19, 1 << 20].map(mask_to_slot),
        [1, NO_SLOT, 19, NO_SLOT]
    );
    let mut looks = SlotLooks::default();
    /// Fixture: a chest item's base item and variation.
    const BASE_ITEM: u16 = 123;
    /// Fixture: a chest item's variation.
    const VARIATION: u8 = 4;
    /// Fixture: the chest's inventory slot.
    const CHEST: i32 = 4;
    /// Fixture: a heraldry byte.
    const HERALDRY: u8 = 9;
    /// Fixture: a material.
    const MATERIAL: i32 = 33;
    looks.set_slot_from_item(CHEST, BASE_ITEM, VARIATION, HERALDRY, MATERIAL);
    assert_eq!((looks.heraldry[0], looks.material[0]), (Some(HERALDRY), MATERIAL));
    // The base item and variation are kept too (0x00748DA0: SetSlotBaseItem, SetSlotVariation), read by 0x00747CF0, 0x00747D30.
    assert_eq!(
        (looks.get_slot_base_item(0), looks.get_slot_variation(0)),
        (BASE_ITEM, VARIATION)
    );
    // An inventory slot with no appearance slot writes nothing.
    /// Fixture: an inventory slot with no appearance slot.
    const NO_APPEARANCE_SLOT: i32 = 3;
    looks.set_slot_from_item(NO_APPEARANCE_SLOT, BASE_ITEM, VARIATION, HERALDRY, MATERIAL);
    assert_eq!(looks.heraldry.iter().flatten().count(), 1);
    looks.clear_inventory_slot(CHEST);
    assert_eq!((looks.heraldry[0], looks.material[0]), (Some(0xFF), -1));
    assert_eq!(
        (looks.get_slot_base_item(0), looks.get_slot_variation(0)),
        (NO_BASE_ITEM, NO_VARIATION)
    );
    // A slot nothing has written holds the constructor's -1 and a slot of 7 or more answers 0xFF (0x00747DC5).
    let fresh = SlotLooks::default();
    assert_eq!(fresh.get_slot_material_type(3), -1);
    assert_eq!(fresh.get_slot_material_type(7), 0xFF);
    assert_eq!(fresh.get_slot_material_type(NO_SLOT), 0xFF);
    // A slot of 7 or more is not kept (0x00747D90, 0x00747DD0).
    looks.set_slot_heraldry(7, 1);
    looks.set_slot_material_type(NO_SLOT, 1);
    assert_eq!(looks.heraldry.iter().flatten().count(), 1);
}

/// `SetItemStackSize` (0x0066A8A0, command 301): the size is clamped to 0..StackSize and a size equal to the item's own does
/// nothing (`0066a94b CMP size,[+0x5F0] / JZ`), so an item already at 0 asked for 0 is not destroyed; a different size is
/// stored, and a clamped size of 0 destroys the item (`0066a95a`).
#[test]
fn set_item_stack_size_0x0066a8a0_does_nothing_for_the_same_size() {
    let mut r = Rig::new();
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let stack = |w: &World, i: u32| w.get(i).and_then(|o| o.item.as_ref()).map(|i| i.stack);

    let empty = r.item(ARROWS);
    r.w.get_mut(empty).unwrap().item.as_mut().unwrap().stack = 0;
    r.call(c, SET_ITEM_STACK_SIZE, &[O(empty), I(0)]);
    assert_eq!(
        stack(&r.w, empty),
        Some(0),
        "0066a94b: the same size leaves the item alone"
    );

    let arrows = r.item(ARROWS);
    r.call(c, SET_ITEM_STACK_SIZE, &[O(arrows), I(500)]);
    assert_eq!(stack(&r.w, arrows), Some(99), "0066a90c: at most StackSize");
    r.call(c, SET_ITEM_STACK_SIZE, &[O(arrows), I(-4)]);
    assert!(r.w.get(arrows).is_none(), "0066a95a: a clamped size of 0 destroys it");
}

/// `CCCreature::OnItemAdded` (0x006A2EE0, slot 7 of the possessor): an item added to a creature outside the party, or with
/// no party, raises no INVENTORY_ADDED (the OR of 2 into the flags at 0x006A2F32, which `RaiseInventoryAddedEvent`
/// 0x00763100 tests at 0x00763123); a party member's is told.
#[test]
fn on_item_added_0x006a2ee0_tells_only_a_party_member() {
    const INVENTORY_ADDED: i32 = 6;
    let mut r = Rig::new();
    let hero = r.w.hero();
    let stranger = creature(&mut r.w, r.area, 0, [0.0; 3]);
    r.rows.templates.insert(
        "sword".into(),
        ItemTemplate {
            base_item: SWORD,
            stack: 1,
            ability: -1,
            ..Default::default()
        },
    );
    // CreateItemOnObject (212) into the backpack.
    let told = |r: &mut Rig, to: u32| {
        r.call(
            to,
            CREATE_ITEM_ON_OBJECT,
            &[resource("sword"), O(to), I(1), text(""), I(0), I(1)],
        );
        events(&mut r.w).into_iter().filter(|e| e.1 == INVENTORY_ADDED).count()
    };
    assert!(told(&mut r, hero) > 0, "a party member is told");
    assert_eq!(told(&mut r, stranger), 0, "a creature outside the party is not");
}

/// `CCCreature::ConsumeAmmunition` (0x006A6740): an empty slot (0x006A678E), made ammunition (0x006A67A1) and an item with no `Projectile` (0x006A67D6)
/// are left alone, and ammunition is made only after a real one was spent and the slot is empty (0x006A6821), never over a
/// stack with items left.
#[test]
fn consume_ammunition_0x006a6740_makes_ammunition_only_after_a_spent_real_one() {
    let mut r = Rig::new();
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let bow = r.item(BOW);
    assert!(r.equip(c, bow, 0));
    let made = r.slot(c, 2).unwrap();
    r.with(|f| paragon_core::shot_fired(f, c));
    assert_eq!(r.slot(c, 2), Some(made), "made ammunition is not spent");
    assert!(r.unequip(c, made));
    r.with(|f| paragon_core::shot_fired(f, c));
    assert_eq!(r.slot(c, 2), None, "an empty slot is left empty");
    let bolts = r.item(BOLTS);
    assert!(r.equip(c, bolts, 2));
    r.with(|f| paragon_core::shot_fired(f, c));
    assert_eq!(r.slot(c, 2), Some(bolts), "no Projectile, no change");
}

/// `CCCreature::HandleMessage_AcquireItemMessage` (0x006A70E0): the "Click" (GUI sound row 0x12, 0x006A7164) plays whenever the
/// item exists, before the move; an id that is no item plays nothing.
#[test]
fn acquire_item_0x006a70e0_plays_the_click_for_an_item_that_exists() {
    let mut r = Rig::new();
    let hero = r.w.hero();
    let chest = r.w.add(ObjectType::Placeable, "chest", "chest", r.area, [0.0; 3]);
    let sword = r.item(SWORD);
    r.w.get_mut(sword).unwrap().item.as_mut().unwrap().owner = chest;
    r.w.get_mut(chest).unwrap().inventory.push(sword);
    let loot = r.with(|f| paragon_core::acquire_item(f, hero, sword));
    assert_eq!(loot.sound_row, Some(0x12));
    let none = r.with(|f| paragon_core::acquire_item(f, hero, 99_999));
    assert_eq!(none.sound_row, None);
}

/// `CCCreature::HandleMessage_DropItemMessage` (0x006A72E0): an id that is no item (`GetItemById` 0, 0x006A732A) is not
/// answered done; an item is destroyed and answered done.
#[test]
fn drop_item_0x006a72e0_destroys_an_item_and_refuses_an_id_that_is_none() {
    let mut r = Rig::new();
    let hero = r.w.hero();
    let sword = r.item(SWORD);
    assert!(!r.with(|f| paragon_core::drop_item_gui(f, hero, 99_999)).done);
    assert!(r.with(|f| paragon_core::drop_item_gui(f, hero, sword)).done);
    assert!(r.w.get(sword).is_none());
}

/// `CCCreature::CanEquipItemInSlot` (0x006AF630): a base item with no `EquippableSlots` cell reads as mask 0, so no slot takes
/// it (0x006AF664); a damaged item the creature cannot use is refused whichever slot is asked, `FindLocationFor`'s search
/// included (the use test is always made, 0x006AF6D3).
#[test]
fn can_equip_item_in_slot_0x006af630_refuses_a_missing_column_and_an_unusable_item() {
    let mut r = Rig::new();
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let columnless = r.item(777);
    assert!(!r.equip(c, columnless, 0));
    assert!(!r.equip(c, columnless, 255));
    let sword = r.item(SWORD);
    r.w.get_mut(sword).unwrap().item.as_mut().unwrap().damaged = true;
    assert!(!r.equip(c, sword, 255));
    assert!(!r.equip(c, sword, 0));
    r.w.get_mut(sword).unwrap().item.as_mut().unwrap().damaged = false;
    assert!(r.equip(c, sword, 255));
}

/// `CCCreature::RemoveItemsByTag` (0x006B3410): where the backpack gave fewer than `n`, the equipment's move alone is returned
/// (0x006B34CF) and so alone destroyed by the command: the items taken out of the backpack are destroyed by no one
/// (0x006B350F drops the first move). Enough in the backpack, and they are destroyed.
#[test]
fn remove_items_by_tag_0x006b3410_returns_only_the_equipment_move_when_the_backpack_is_short() {
    let mut r = Rig::new();
    let c = creature(&mut r.w, r.area, 0, [0.0; 3]);
    let worn = r.item(SWORD);
    assert!(r.equip(c, worn, 0));
    let packed = r.item(SWORD);
    assert!(r.unequip(c, packed), "into the backpack");
    assert_eq!(r.slot(c, 0), Some(worn));
    assert_eq!(r.call(c, REMOVE_ITEMS_BY_TAG, &[O(c), S("i".into()), I(1)]), []);
    assert!(r.w.get(packed).is_none(), "enough in the backpack: destroyed");
    assert!(r.w.get(worn).is_some());
    let packed = r.item(SWORD);
    assert!(r.unequip(c, packed));
    assert_eq!(r.call(c, REMOVE_ITEMS_BY_TAG, &[O(c), S("i".into()), I(2)]), []);
    assert!(r.w.backpack(c).is_empty(), "taken out of the backpack");
    assert!(r.w.get(packed).is_some(), "and destroyed by no one");
    assert!(r.w.get(worn).is_none(), "the equipment's move is destroyed");
}

/// `Equipment::SwitchToSet` (0x007977D0, 0x0079780C): a set at or past the set count (two) changes nothing.
#[test]
fn switch_to_set_0x007977d0_ignores_a_set_past_the_count() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    call(&mut w, c, 273, &[O(c), I(5)]);
    assert_eq!(w.get(c).unwrap().state.get("weapon_set").copied().unwrap_or(0), 0);
}

/// `SlotItemLocation::PositionToLocation` (0x00797420) converts the saved Position with the x87 rounding set toward zero
/// (`OR 0xC00` at 0x00797432): a fractional slot or set is truncated, not rounded.
#[test]
fn position_to_location_0x00797420_truncates_toward_zero() {
    assert_eq!(paragon_core::position_to_location([2.0, 1.0]), (2, 1));
    assert_eq!(paragon_core::position_to_location([2.7, 0.5]), (2, 0));
    assert_eq!(paragon_core::position_to_location([-0.9, 1.99]), (0, 1));
}

/// `GetItemsInInventory` (0x00672410) lists a creature's `Inventory` by `Inventory::CreateIterator` (0x00740530), which
/// appends the Backpack (+0x4) and the PlotItems (+0x14) and never the Money: a copper item is not listed, with
/// bIgnorePlotItems or without, while a plot item is listed unless the flag is set.
#[test]
fn get_items_in_inventory_0x00672410_never_lists_copper() {
    const COPPER: i32 = 17;
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let add = |w: &mut World, base_item: i32, plot: bool| {
        let item = w.add(ObjectType::Item, "i", "i", area, [0.0; 3]);
        let mut data = ItemData::of(&ItemTemplate {
            base_item,
            stack: 1,
            ..Default::default()
        });
        data.owner = c;
        data.plot = plot;
        w.get_mut(item).unwrap().item = Some(data);
        w.get_mut(c).unwrap().inventory.push(item);
        item
    };
    let (plain, plot) = (add(&mut w, 1, false), add(&mut w, 1, true));
    add(&mut w, COPPER, false);
    let list = |w: &mut World, ignore_plot: i32| {
        let got = call(
            w,
            c,
            GET_ITEMS_IN_INVENTORY,
            &[O(c), I(0), I(0), S(Arc::from("")), I(ignore_plot)],
        );
        let [Value::Array(_, items)] = got.as_slice() else {
            panic!("{got:?}")
        };
        items.clone()
    };
    assert_eq!(list(&mut w, 0), [O(plain), O(plot)]);
    assert_eq!(list(&mut w, 1), [O(plain)]);
}
