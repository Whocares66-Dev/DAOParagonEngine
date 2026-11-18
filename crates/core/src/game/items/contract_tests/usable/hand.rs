//! What a hand's weapon gives a script: its attack rating, base damage and armour penetration, which are cells of its base item,
//! and the cells an item has for itself (`GetItemAttackRating`, `GetPiercingType`).

use super::*;
use crate::game::items::BITM_BASE;
use crate::scripting::commands::names::{
    GET_ITEM_ATTACK_RATING, GET_WEAPON_ARMOR_PENETRATION, GET_WEAPON_ATTACK_RATING, GET_WEAPON_BASE_DAMAGE,
};
use crate::scripting::value::Value::Float as F;

/// The longsword's cell (base item 2) in the main hand and the kite shield's (base item 6) in the off hand.
const MAIN_CELL: i32 = 9;
const OFF_CELL: i32 = 3;
/// The base items of the longsword and the kite shield in the test tables.
const LONGSWORD_BASE: i32 = 2;
const SHIELD_BASE: i32 = 6;

/// A stat a script asks of a hand's weapon: GetWeaponAttackRating (693), GetWeaponBaseDamage (699), GetWeaponArmorPenetration
/// (703), each a column of bitm_base.
#[derive(Clone, Copy)]
enum Stat {
    AttackRating,
    BaseDamage,
    ArmourPenetration,
}

const STATS: [Stat; 3] = [Stat::AttackRating, Stat::BaseDamage, Stat::ArmourPenetration];

impl Stat {
    fn column(self) -> &'static str {
        match self {
            Stat::AttackRating => "combatrating",
            Stat::BaseDamage => "basedamage",
            Stat::ArmourPenetration => "armourpenetration",
        }
    }

    /// bitm_base's cell of `base` for this stat: `cell`, or none.
    fn set_cell(self, g: &mut Game, base: i32, cell: Option<i32>) {
        let key = (BITM_BASE, self.column().to_string(), base);
        match (self, cell) {
            (Stat::BaseDamage, Some(v)) => _ = g.data.ints.insert(key, v),
            (Stat::BaseDamage, None) => _ = g.data.ints.remove(&key),
            (_, Some(v)) => _ = g.data.floats.insert(key, v as f32),
            (_, None) => _ = g.data.floats.remove(&key),
        }
    }

    /// What the stat's command leaves for the hand: GetWeaponArmorPenetration also takes the target.
    fn ask(self, g: &mut Game, attacker: u32, target: u32, hand: i32) -> Vec<Value> {
        match self {
            Stat::AttackRating => g.call(attacker, GET_WEAPON_ATTACK_RATING, &[O(attacker), I(hand)]),
            Stat::BaseDamage => g.call(attacker, GET_WEAPON_BASE_DAMAGE, &[O(attacker), I(hand)]),
            Stat::ArmourPenetration => g.call(
                attacker,
                GET_WEAPON_ARMOR_PENETRATION,
                &[O(attacker), O(target), I(hand)],
            ),
        }
    }

    /// The cell `cell` as the command answers it: an int for the damage, a float for the others; 0 for none.
    fn answer(self, cell: Option<i32>) -> Value {
        let v = cell.unwrap_or(0);
        match self {
            Stat::BaseDamage => I(v),
            _ => F(v as f32),
        }
    }
}

/// A creature with the longsword in its main hand and the kite shield in its off hand, the swords' cells [`MAIN_CELL`] and
/// the shield's [`OFF_CELL`] (the cells `main` and `off` where given): the creature and the sword.
fn armed(g: &mut Game, stat: Stat, main: Option<i32>, off: Option<i32>) -> (u32, u32) {
    stat.set_cell(g, LONGSWORD_BASE, main);
    stat.set_cell(g, SHIELD_BASE, off);
    let c = g.stranger();
    let (sword, shield) = (g.create("sword", c, 1), g.create("shield", c, 1));
    assert!(g.equip(c, sword, MAIN, -1));
    assert!(g.equip(c, shield, OFF_HAND, -1));
    (c, sword)
}

/// A hand a script asks about, and whose weapon answers.
struct Asked {
    case: &'static str,
    hand: i32,
    from: i32,
}

const fn asked(case: &'static str, hand: i32, from: i32) -> Asked {
    Asked { case, hand, from }
}

const ASKED: [Asked; 5] = [
    asked("hand 1", 1, MAIN_CELL),
    asked("hand 0", 0, OFF_CELL),
    asked("hand 2", 2, OFF_CELL),
    asked("hand minus 1", -1, OFF_CELL),
    asked("hand 100", 100, OFF_CELL),
];

/// When a script asks a creature's weapon stat for hand 1, the item script commands shall immediately answer the main
/// hand's weapon's cell, for any other hand the off hand's. [`ScriptCommand:: GetWeaponCombatStat` 0x0066A3B0;
/// `CCCreature::GetWeaponCombatRating` 0x006A8680 at 0x006A8698, 0x006A869D; `GetWeaponBaseDamage` 0x006A86F0 at
/// 0x006A870A, 0x006A870F; `GetHandWeaponArmourPenetration` 0x006A87E0 at 0x006A87F8, 0x006A87FD; `GetHandItems`
/// 0x006A2B4E]
/// The armour penetration rows state the exe's reading of a bitm_base cell, which Paragon's own note doubts: open item U3.
#[test]
fn hand_1_is_the_main_hand_and_any_other_hand_the_off_hand() {
    for stat in STATS {
        for Asked { case, hand, from } in ASKED {
            let mut g = Game::new();
            let (c, _) = armed(&mut g, stat, Some(MAIN_CELL), Some(OFF_CELL));
            assert_eq!(stat.ask(&mut g, c, c, hand), [stat.answer(Some(from))], "{case}");
        }
    }
}

/// Where the sword is put in the empty-handed creature.
#[derive(Clone, Copy)]
enum Put {
    Nowhere,
    MainHand,
    OffHand,
}

/// Where the sword is put, the hand asked, and the answer (none for 0).
struct Empty {
    case: &'static str,
    put: Put,
    hand: i32,
    cell: Option<i32>,
}

const fn empty(case: &'static str, put: Put, hand: i32, cell: Option<i32>) -> Empty {
    Empty { case, put, hand, cell }
}

const EMPTY: [Empty; 8] = [
    empty("no weapon, hand 1", Put::Nowhere, 1, None),
    empty("no weapon, hand 0", Put::Nowhere, 0, None),
    empty("no weapon, hand 2", Put::Nowhere, 2, None),
    empty("no weapon, minus 1", Put::Nowhere, -1, None),
    empty("main hand alone, off", Put::MainHand, 0, None),
    empty("main hand alone, main", Put::MainHand, 1, Some(MAIN_CELL)),
    empty("off hand alone, main", Put::OffHand, 1, None),
    empty("off hand alone, off", Put::OffHand, 0, Some(MAIN_CELL)),
];

/// When a script asks a creature's weapon stat for a hand that holds no item, the item script commands shall immediately
/// answer 0. [`CCCreature::GetHandItems` 0x006A2B40 at 0x006A2B4E, 0x006A2B65; `GetWeaponCombatRating` 0x006A8680 at
/// 0x006A86B6; `GetWeaponBaseDamage` 0x006A86F0 at 0x006A8728; `GetHandWeaponArmourPenetration` 0x006A87E0 at 0x006A8816]
#[test]
fn an_empty_hand_answers_0() {
    for stat in STATS {
        for Empty { case, put, hand, cell } in EMPTY {
            let mut g = Game::new();
            stat.set_cell(&mut g, LONGSWORD_BASE, Some(MAIN_CELL));
            let c = g.stranger();
            let sword = g.create("sword", c, 1);
            match put {
                Put::Nowhere => {}
                Put::MainHand => assert!(g.equip(c, sword, MAIN, -1)),
                Put::OffHand => assert!(g.equip(c, sword, OFF_HAND, -1)),
            }
            assert_eq!(stat.ask(&mut g, c, c, hand), [stat.answer(cell)], "{case}");
        }
    }
}

/// The cells of the sword and the shield, the hand asked, and the answer (none for 0).
struct Cells {
    case: &'static str,
    main: Option<i32>,
    off: Option<i32>,
    hand: i32,
    cell: Option<i32>,
}

const fn cells(case: &'static str, main: Option<i32>, off: Option<i32>, hand: i32, cell: Option<i32>) -> Cells {
    Cells {
        case,
        main,
        off,
        hand,
        cell,
    }
}

const CELLS: [Cells; 4] = [
    cells("the shield has none", Some(MAIN_CELL), None, 0, None),
    cells("the sword has one", Some(MAIN_CELL), None, 1, Some(MAIN_CELL)),
    cells("the sword has none", None, Some(OFF_CELL), 1, None),
    cells("none at all", None, None, 1, None),
];

/// When a script asks a creature's weapon stat for a hand whose weapon's base item has no cell for it, the item script
/// commands shall immediately answer 0. [`CCCreature::GetWeaponCombatRating` 0x006A8680 at 0x006A86BA..0x006A86D3;
/// `GetWeaponBaseDamage` 0x006A86F0 at 0x006A874D, 0x006A8751; `GetHandWeaponArmourPenetration` 0x006A87E0 at
/// 0x006A8821..0x006A8829]
#[test]
fn a_weapon_without_the_cell_answers_0() {
    for stat in STATS {
        for Cells {
            case,
            main,
            off,
            hand,
            cell,
        } in CELLS
        {
            let mut g = Game::new();
            let (c, _) = armed(&mut g, stat, main, off);
            assert_eq!(stat.ask(&mut g, c, c, hand), [stat.answer(cell)], "{case}");
        }
    }
}

/// When a script asks a creature's weapon stat after the weapon's material is changed, the item script commands shall
/// immediately answer the base item's cell as the table holds it. [`CCCreature::GetWeaponCombatRating` 0x006A8680 at
/// 0x006A86BA..0x006A86D3; `GetWeaponBaseDamage` 0x006A86F0 at 0x006A872C..0x006A8759; `GetHandWeaponArmourPenetration`
/// 0x006A87E0]
#[test]
fn the_weapons_material_does_not_change_the_cell() {
    for stat in STATS {
        let mut g = Game::new();
        let (c, sword) = armed(&mut g, stat, Some(MAIN_CELL), Some(OFF_CELL));
        assert_eq!(stat.ask(&mut g, c, c, 1), [stat.answer(Some(MAIN_CELL))]);
        g.call(c, SET_ITEM_MATERIAL_TYPE, &[O(sword), I(2)]);
        assert_eq!(stat.ask(&mut g, c, c, 1), [stat.answer(Some(MAIN_CELL))]);
    }
}

/// When a script asks a creature's weapon stat while the weapon is in the other weapon set, the item script commands
/// shall immediately answer 0 until that set is switched to. [`CCCreature::GetHandItems` 0x006A2B40;
/// `Equipment::GetItemAt` 0x00797C00 at 0x00797C13..0x00797C1D]
#[test]
fn the_hands_are_the_active_weapon_sets() {
    for stat in STATS {
        let mut g = Game::new();
        stat.set_cell(&mut g, LONGSWORD_BASE, Some(MAIN_CELL));
        let c = g.stranger();
        let sword = g.create("sword", c, 1);
        assert!(g.equip(c, sword, MAIN, 1));
        assert_eq!(stat.ask(&mut g, c, c, 1), [stat.answer(None)], "set 1 is not active");
        for (set, cell) in [(1, Some(MAIN_CELL)), (0, None)] {
            g.call(c, SWITCH_WEAPON_SET, &[O(c), I(set)]);
            assert_eq!(stat.ask(&mut g, c, c, 1), [stat.answer(cell)], "set {set} is active");
        }
    }
}

/// A creature in a pair, armed or with nothing in its hands.
#[derive(Clone, Copy)]
enum Party {
    Armed,
    Bare,
}

/// The attacker and the target the script names, and the answer for hand 1.
struct Against {
    case: &'static str,
    attacker: Party,
    target: Party,
    cell: Option<i32>,
}

const fn against(case: &'static str, attacker: Party, target: Party, cell: Option<i32>) -> Against {
    Against {
        case,
        attacker,
        target,
        cell,
    }
}

const AGAINST: [Against; 4] = [
    against("armed against bare", Party::Armed, Party::Bare, Some(MAIN_CELL)),
    against("armed against itself", Party::Armed, Party::Armed, Some(MAIN_CELL)),
    against("bare against armed", Party::Bare, Party::Armed, None),
    against("bare against bare", Party::Bare, Party::Bare, None),
];

/// When a script asks GetWeaponArmorPenetration, the item script commands shall immediately answer the first object's
/// hand weapon's cell, the second object (the target) never read. [`ScriptCommand::GetWeaponCombatStat` 0x0066A3B0 at
/// 0x0066A3DC, 0x0066A4F7, 0x0066A53F; `CCCreature::GetHandWeaponArmourPenetration` 0x006A87E0]
#[test]
fn armour_penetration_reads_the_first_objects_hand_whoever_the_target_is() {
    for Against {
        case,
        attacker,
        target,
        cell,
    } in AGAINST
    {
        let mut g = Game::new();
        let (armed_one, _) = armed(&mut g, Stat::ArmourPenetration, Some(MAIN_CELL), Some(OFF_CELL));
        let bare = g.stranger();
        let pick = |party| match party {
            Party::Armed => armed_one,
            Party::Bare => bare,
        };
        let got = Stat::ArmourPenetration.ask(&mut g, pick(attacker), pick(target), 1);
        assert_eq!(got, [Stat::ArmourPenetration.answer(cell)], "{case}");
    }
}

/// The base item row whose CombatRating GetItemAttackRating's tests give their item.
const RATED_BASE: i32 = 310;
/// A base item row with no CombatRating cell.
const UNRATED_BASE: i32 = 311;
/// The CombatRating of [`RATED_BASE`].
const RATING: f32 = 3.5;

/// A world whose bitm_base gives [`RATED_BASE`] the rating [`RATING`], and an item of it, and one of a row with no rating.
fn rated_game() -> (Game, u32, u32, u32) {
    let mut g = usable_game();
    add_template(&mut g, "rated", RATED_BASE);
    add_template(&mut g, "unrated", UNRATED_BASE);
    g.data
        .floats
        .insert((BITM_BASE, "combatrating".into(), RATED_BASE), RATING);
    let c = g.stranger();
    let (rated, unrated) = (g.loose("rated"), g.loose("unrated"));
    (g, c, rated, unrated)
}

/// When GetItemAttackRating is run on an item, the item script commands shall immediately pop the item alone and push its
/// base item's CombatRating, whatever its material or cost. [`ScriptCommand::GetItemAttackRating` 0x0065E230 at
/// 0x0065E24B, 0x0065E28C]
#[test]
fn an_items_attack_rating_is_its_base_items_cell_alone() {
    let (mut g, c, rated, _) = rated_game();
    let ops = vec![
        Op::Const(I(UNDER)),
        Op::Const(O(rated)),
        Op::Action {
            command: GET_ITEM_ATTACK_RATING,
            args: 1,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("contract", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    g.with(|f| machine.run(&script, f).unwrap());
    assert_eq!(machine.stack(), [I(UNDER), F(RATING)]);
    let data = g.data(rated);
    data.material = 60;
    data.material_progress = 3;
    data.value = 999;
    assert_eq!(g.call(c, GET_ITEM_ATTACK_RATING, &[O(rated)]), [F(RATING)]);
}

/// The object a script names for GetItemAttackRating.
#[derive(Clone, Copy)]
enum Named {
    ItemWithoutCell,
    Creature,
    NoObject,
}

/// The object named and what is pushed.
struct Rating {
    case: &'static str,
    named: Named,
}

const fn rating(case: &'static str, named: Named) -> Rating {
    Rating { case, named }
}

const RATINGS: [Rating; 3] = [
    rating("a row with no cell", Named::ItemWithoutCell),
    rating("a creature", Named::Creature),
    rating("no object", Named::NoObject),
];

/// When GetItemAttackRating is run on an object that is no item or an item whose base item row has no CombatRating cell,
/// the item script commands shall immediately push 0.0. [`ScriptCommand::GetItemAttackRating` 0x0065E230 at 0x0065E233,
/// 0x0065E270; `GetItemById` 0x005D5870]
#[test]
fn an_attack_rating_without_a_cell_or_an_item_is_0() {
    for Rating { case, named } in RATINGS {
        let (mut g, c, _, unrated) = rated_game();
        // A row of the creature's id would hold a rating, if the creature's id were read as a row.
        g.data.floats.insert((BITM_BASE, "combatrating".into(), c as i32), 8.0);
        let object = match named {
            Named::ItemWithoutCell => unrated,
            Named::Creature => c,
            Named::NoObject => OBJECT_INVALID,
        };
        assert_eq!(g.call(c, GET_ITEM_ATTACK_RATING, &[O(object)]), [F(0.0)], "{case}");
    }
}

/// A template and its base item's PiercingType cell (none for no cell).
struct Piercing {
    case: &'static str,
    resref: &'static str,
    cell: Option<i32>,
    answer: i32,
}

const fn piercing(case: &'static str, resref: &'static str, cell: Option<i32>, answer: i32) -> Piercing {
    Piercing {
        case,
        resref,
        cell,
        answer,
    }
}

const PIERCINGS: [Piercing; 3] = [
    piercing("a blade", "sword", Some(1), 1),
    piercing("a maul", "greatsword", Some(2), 2),
    piercing("no cell", "shield", None, 0),
];

/// When an item's piercing type is asked, the item shall immediately answer its base item's PiercingType, 0 where the row
/// has no cell. [`CCItem::GetPiercingType` 0x007532A0 at 0x007532AB, 0x007532C5]
#[test]
fn an_items_piercing_type_is_its_base_items_cell() {
    for Piercing {
        case,
        resref,
        cell,
        answer,
    } in PIERCINGS
    {
        let mut g = Game::new();
        let item = g.loose(resref);
        let base = g.data(item).base_item;
        if let Some(v) = cell {
            base_int(&mut g, "PiercingType", base, v);
        }
        assert_eq!(g.with(|f| f.get_piercing_type(item)), answer, "{case}");
    }
}

/// When an item's piercing type is asked with no rules to ask, the item shall immediately answer 0.
/// [`CCItem::GetPiercingType` 0x007532A0 at 0x007532A9..0x007532AE]
#[test]
fn an_items_piercing_type_with_no_rules_is_0() {
    let mut g = Game::new();
    let sword = g.loose("sword");
    let f = crate::scripting::delivery::functions(&mut g.w);
    assert!(f.game.tables.is_none());
    assert_eq!(f.get_piercing_type(sword), 0);
}
