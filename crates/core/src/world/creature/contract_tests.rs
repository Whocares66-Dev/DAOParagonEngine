//! The creature's requirements (the creature proper as the exe has it, GOG 1.05: its numbers, its life and death, its
//! corpse, its senses, its updates, its combat state and the script commands of its own state), each the description of
//! the one test that checks it, a file a mechanism under `contract_tests/`. A test changes a creature as a script does
//! (`SetCreatureProperty` and the other script commands), as the world's update does (whole frames of
//! [`crate::frame::update_creatures`], as `World_Update` 0x0064B010 runs them, the host's rooms and sight a test's), or
//! as a load does, and reads what a script, the creature's event queue, the host or a save is given.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update`, `within N updates` or `within N ms`, `for`, `until`, `before`, `after`, `never`, `in
//! this order`; a continuous value carries its tolerance. Several cases of one requirement are one test with a named
//! case table. Timings over updates are asserted with [`crate::test_support::trace`]. Every test is set up through this
//! file's [`world`] and [`creature`] (and the few set-ups beside them), so a change to what a rule is given is made
//! here.
//!
//! # Components
//!
//! A sentence's subject is one of these, each the module that holds the rule:
//!
//! - `the creature`: `world/creature.rs` and `world/creature/` (`CCCreature`: its life and death, its state and the
//!   script commands of it).
//! - `the properties`: `world/properties/` (`CreatureProperties`, `CreatureProperty` and its variants, regeneration).
//! - `perception`: `game/combat/perception.rs` (`CCCreature::UpdatePerception` and its tests of who is perceived).
//! - `the world update`: `frame.rs`'s `update_creatures` (`CCCreature::Update`, its parts and their order).
//! - `the corpse`: `game/combat/decay.rs` and `game/combat/body_bag.rs` (the decay and the body bag).
//!
//! set_location.rs's sentences came whole from the command chain's contract_tests/places.rs and keep its subjects (the
//! class's SetLocation, `CCCreature::SetLocation`, `CCCreature::RemoveFromArea`) until the world's rollout.
//!
//! # Lodged elsewhere
//!
//! The rest of what setting an object into or out of an area does (`CCObject::SetLocation`'s own steps: the team, the
//! scene, ENTER and EXIT; the location values and the facing) is the world's (world/contract_tests/places.rs,
//! facing.rs, object_lists.rs).
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled.
//!
//! 1. The interface's mirror of a creature's properties: the exe copies a property's base, current, total and modifier
//!    into its `CCreatureAttribute` only in `CCCreature::AIUpdate` (0x006BD4D0, `RefreshCreatureAttributes` 0x0071E300
//!    called at 0x006BD6D5 while the dirty byte is set), for every creature of combatant type 0, so `GetLevel`
//!    (0x00630460), the ability prerequisites (0x0071A230) and the party's tracking (`Attributes[15]`, 0x006B87DD) read
//!    values as of the last refresh, one client update behind a write. Paragon reads the properties at once, and
//!    refreshes the shown level in the per-frame update (`refresh_shown_level`, game/creature_update.rs, from
//!    `client_update`), which `frame::update_creatures` does not run.
//!    properties::the_interfaces_mirror_holds_the_fields_a_propertys_class_keeps states which fields, and
//!    tracking::the_leader_tracks_a_trackable_creature_by_its_shown_level both readings (shown, never shown); the lag
//!    is no requirement until it is measured in the running game.
//! 2. A creature with no perception range from its host: Paragon takes 30 m, the hero 35 m (`DEFAULT_RANGE`,
//!    `HERO_RANGE`, game/combat/perception.rs); the exe always has the template's PerceptionClass row (class 9 by
//!    default, 0x0071E9AB; `LoadFromTemplate` 0x0071F60D). No requirement states the stand-ins; settled when the
//!    template load always gives the range.
//! 3. A stealthed hostile the leader tracks past its own range counts as a stealthed hostile met (0x006B890A), so the
//!    stealth countdown is not zeroed (`find_newcomers`, game/combat/perception.rs). No requirement states it yet: the
//!    case needs the leader, a Survival range, a running countdown and a later stealthed APPEAR's timing in one row.
//! 4. An Update called directly (`Conversation::SendAmbientContinue` 0x007F26F0, the call at 0x007F27B3): the exe runs
//!    `CCCreature::Update` 0x006BE4B0 inside the call; Paragon files it as owed (`frame.rs` `update_out_of_turn`) and
//!    runs it whole at the head of the next pass (`update_creatures`, `take_owed`). They differ in what a script
//!    reading the creature right after AMBIENT_CONTINUE sees. The code's reason: the host holds parts of the update
//!    (the twitch, the approach timer, the commands' step). The caller is the conversation's
//!    (conversation/scene_objects.rs, `send_ambient_continue`), which holds the game but none of those parts.

use crate::frame::{CreatureHost, update_creatures};
use crate::math::Vec3;
use crate::scripting::commands::names::{
    ENGINE_SET_IMMORTAL, GET_ATTACK_TARGET, GET_COMBAT_STATE, GET_CREATURE_PROPERTY, IS_DEAD, IS_PERCEIVING,
    SET_COMBAT_STATE, SET_CREATURE_PROPERTY, SET_GROUP_HOSTILITY, SET_GROUP_ID, SET_MAX_HEALTH, SET_PLOT,
};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{self, Float as F, Int as I, Object as O};
use crate::test_support::{call, events};
use crate::world::World;
use crate::world::properties::definitions::{Row, Rows};
use crate::world::properties::property::Kind;
use crate::world::state::object::ObjectType;

/// properties.gda's ids these tests use: the six attributes, health, mana or stamina, the attack (EngineLink 1), the
/// defence-like simple property (EngineLink 2), and the regeneration rates of health and mana out of combat and in it.
pub(super) const STR: i32 = 1;
pub(super) const DEX: i32 = 2;
pub(super) const CON: i32 = 6;
pub(super) const HEALTH: i32 = crate::game::combat::HEALTH;
pub(super) const MANA: i32 = crate::game::combat::MANA_STAMINA;
pub(super) const ATTACK: i32 = 9;
pub(super) const SIMPLE_LINKED: i32 = 16;
pub(super) const HEALTH_REGEN: i32 = 14;
pub(super) const HEALTH_REGEN_COMBAT: i32 = 28;
pub(super) const MANA_REGEN: i32 = 29;
pub(super) const MANA_REGEN_COMBAT: i32 = 30;
/// The Level (property 15), which the party's tracking reads (`Attributes[15]`, 0x00632008).
pub(super) const LEVEL: i32 = crate::game::creature_update::LEVEL;
/// An id properties.gda has no row for.
pub(super) const NO_ROW: i32 = 99;
/// The engine links of the attack (`Formula_Attack` 0x0079CB30), defence (`Formula_Defense` 0x0079CC90), health
/// (`Formula_Health` 0x0079CEA0) and mana or stamina (`Formula_ManaStamina` 0x0079CF50).
pub(super) const LINK_ATTACK: i32 = 1;
pub(super) const LINK_DEFENSE: i32 = 2;
pub(super) const LINK_HEALTH: i32 = 6;
pub(super) const LINK_MANA: i32 = 7;
/// The attributes' limits in these rows.
pub(super) const ATTRIBUTE_MAX: f32 = 100.0;
/// The events a creature's script is told: PERCEPTION_APPEAR, PERCEPTION_DISAPPEAR, MANA_STAM_DEPLETED.
pub(super) const APPEAR: i32 = 25;
pub(super) const DISAPPEAR: i32 = 26;
pub(super) const MANA_STAM_DEPLETED: i32 = 64;

/// The value kinds a script names (script.ldf's `PROPERTY_VALUE_TOTAL`, `_BASE`, `_CURRENT`, `_MODIFIER`).
pub(super) const TOTAL: i32 = 1;
pub(super) const BASE: i32 = 2;
pub(super) const CURRENT: i32 = 3;
pub(super) const MODIFIER: i32 = 4;

/// The rows a test's properties.gda has.
pub(super) fn rows() -> Rows {
    let row = |kind, min, max, link, regen, regen_combat| Row {
        kind,
        min,
        max,
        link,
        regen,
        regen_combat,
    };
    let mut rows: Rows = (1..=6)
        .map(|id| (id, row(Kind::Attribute, 0.0, ATTRIBUTE_MAX, 0, 0, 0)))
        .collect();
    rows.insert(
        HEALTH,
        row(
            Kind::Depletable,
            0.0,
            1000.0,
            LINK_HEALTH,
            HEALTH_REGEN,
            HEALTH_REGEN_COMBAT,
        ),
    );
    rows.insert(
        MANA,
        row(Kind::Depletable, 0.0, 1000.0, LINK_MANA, MANA_REGEN, MANA_REGEN_COMBAT),
    );
    rows.insert(ATTACK, row(Kind::Attribute, -100.0, 100.0, LINK_ATTACK, 0, 0));
    rows.insert(SIMPLE_LINKED, row(Kind::Simple, -100.0, 100.0, LINK_DEFENSE, 0, 0));
    for rate in [HEALTH_REGEN, HEALTH_REGEN_COMBAT, MANA_REGEN, MANA_REGEN_COMBAT] {
        rows.insert(rate, row(Kind::Attribute, -100.0, 100.0, 0, 0, 0));
    }
    rows.insert(LEVEL, row(Kind::Attribute, 0.0, ATTRIBUTE_MAX, 0, 0, 0));
    rows
}

/// A world whose hero stands in its area (inactive: it perceives and is perceived by none), with [`rows`] read and the
/// time slice's clock still.
pub(super) fn world() -> (World, u32) {
    let (mut w, area) = crate::test_support::world();
    w.slice_mut().set_clock(|| 0);
    w.set_property_rows(rows());
    (w, area)
}

/// An active creature of `group` at `at`, updated at AI level 1, alive: health 50 of 100 and mana 20 of 100, as scripts
/// write them.
pub(super) fn creature(w: &mut World, area: u32, group: i32, at: Vec3) -> u32 {
    let c = crate::test_support::creature(w, area, group, at);
    w.activity_mut(c).unwrap().active = true;
    crate::ai::ai_level::store_ai_level(w, c, 1);
    for (p, kind, v) in [
        (HEALTH, BASE, 100.0),
        (HEALTH, CURRENT, 50.0),
        (MANA, BASE, 100.0),
        (MANA, CURRENT, 20.0),
    ] {
        set(w, c, p, kind, v);
    }
    w.clear_look_at_writes();
    w.forget_told_on::<crate::game::effects::death::DeathNotice>();
    c
}

/// The objects whose throttle the rules stored the wake-up value in since the last look, in id order, every store taken
/// ([`crate::game::creature_throttle::ThrottleStore`]).
pub(super) fn throttles_woken(w: &mut World) -> Vec<u32> {
    use crate::game::creature_throttle::ThrottleStore;
    w.ids()
        .into_iter()
        .filter(|&o| w.remove_part::<ThrottleStore>(o).is_some_and(|s| s.wake))
        .collect()
}

/// What the rules last stored in `c`'s throttle since the last look, taken: true the wake-up value, false a hide's 0.0.
pub(super) fn throttle_stored(w: &mut World, c: u32) -> Option<bool> {
    w.remove_part::<crate::game::creature_throttle::ThrottleStore>(c)
        .map(|s| s.wake)
}

/// The statue changes the host was told, kept, in the order told: (creature, made a statue).
pub(super) fn statues_told(w: &World) -> Vec<(u32, bool)> {
    w.told::<crate::world::creature::setters::StatueChange>()
        .into_iter()
        .map(|s| (s.creature, s.statue))
        .collect()
}

/// A creature as its template's load leaves it: of `group` at `at` in `area`, inactive, none of its properties written.
pub(super) fn template_creature(w: &mut World, area: u32, group: i32, at: Vec3) -> u32 {
    crate::test_support::creature(w, area, group, at)
}

/// A placeable at `at` in `area`, as an area's load makes it.
pub(super) fn placeable(w: &mut World, area: u32, at: Vec3) -> u32 {
    w.add(ObjectType::Placeable, "p", "p", area, at)
}

/// A row of properties.gda (or HeroicStats, HeroicPartyStats): its kind, limits and engine link, no regeneration.
pub(super) fn row(kind: Kind, min: f32, max: f32, link: i32) -> Row {
    Row {
        kind,
        min,
        max,
        link,
        regen: 0,
        regen_combat: 0,
    }
}

/// A world as [`world`] gives it, its properties.gda the [`rows`] with each of `changed` put in, or taken out for
/// `None` (ids 1000 up HeroicStats' rows, 2000 up HeroicPartyStats').
pub(super) fn world_with(changed: &[(i32, Option<Row>)]) -> (World, u32) {
    let (mut w, area) = world();
    let mut rows = rows();
    for &(id, r) in changed {
        match r {
            Some(r) => rows.insert(id, r),
            None => rows.remove(&id),
        };
    }
    w.set_property_rows(rows);
    (w, area)
}

/// A world whose properties are read from the install's `tables` (properties.gda 98, HeroicStats, HeroicPartyStats) as
/// the engine reads them at its start (`load_property_rows`), with its hero set up (a character type) or not yet.
pub(super) fn world_from_tables(tables: &crate::test_support::TableRows, hero_set_up: bool) -> (World, u32) {
    let (mut w, area) = crate::test_support::world();
    if !hero_set_up {
        let hero = w.hero();
        w.creature_data_mut(hero).profile.char_type = 0;
    }
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(tables);
    crate::world::properties::load_property_rows(f.game.world, f.game.tables());
    (w, area)
}

/// A creature in a conversation as one of its participants (the dialogue's frozen set), or out of it again.
pub(super) fn talking(w: &mut World, c: u32, on: bool) {
    if on {
        w.insert_frozen(c);
    } else {
        w.remove_frozen(c);
    }
}

/// A creature's weapons as its template and its last draw left them: its weapon-set record (`WeaponSet::of_id`: -1
/// none, 0 one weapon, 1 weapon and shield, 3 dual), each hand's drawn byte (`CCCombatData` +8, +9) and the template's
/// WeaponsDrawn byte (+0x0A); no tree order left over.
pub(super) fn arm(w: &mut World, c: u32, record: i32, main: bool, off: bool, template: bool) {
    use crate::game::combat::combat_data::{DrawnHand, WeaponSet};
    // An object of another class has no weapons to arm.
    let Some(o) = w.creature_mut(c) else { return };
    o.combat.set_weapon_set(WeaponSet::of_id(record));
    o.combat.set_weapons_drawn(main, DrawnHand::Main);
    o.combat.set_weapons_drawn(off, DrawnHand::Off);
    o.combat.set_keeps_weapons_drawn(template);
    o.tree_orders.clear();
}

/// `effect` held by `c`, as an effect's apply or a save's load leaves it.
pub(super) fn give_effect(w: &mut World, c: u32, effect: crate::game::effects::EffectData) {
    w.effects_mut(c).unwrap().push(effect);
}

/// A command of `kind` queued at the back of `c`'s list, not static.
pub(super) fn queue_command(w: &mut World, c: u32, kind: i32) {
    let command = crate::game::commands::CommandData {
        kind,
        ..Default::default()
    };
    w.add_command(c, command);
}

/// `c` made an active member of the party, as a script's SetFollowerState(ACTIVE) makes it.
pub(super) fn join_party(w: &mut World, c: u32) {
    crate::game::party::membership::set_follower_state(w, c, crate::game::party::membership::ACTIVE);
}

/// `c`'s appearance, the apr_base row its template names (+0x7B0 +0x58).
pub(super) fn of_appearance(w: &mut World, c: u32, row: i32) {
    w.model_state_mut(c).unwrap().appearance = row;
}

/// `c` seen by the party (`CCCreature` +0xB80), as the party's perception last left it.
pub(super) fn seen_by_party(w: &mut World, c: u32) {
    w.creature_data_mut(c).seen_by_party = true;
}

/// `c`'s modal list (the stats' active modes), as a save's load leaves it.
pub(super) fn in_modes(w: &mut World, c: u32, modes: &[i32]) {
    w.creature_data_mut(c).modal = modes.to_vec();
}

/// A droppable item of `holder`'s, carried in its own list or, `worn`, in its main hand (slot 0), as its template's
/// inventory leaves it.
pub(super) fn droppable(w: &mut World, holder: u32, worn: bool) -> u32 {
    let item = crate::game::combat::tests::item(w, holder, true);
    if worn {
        let o = w.holdings_mut(holder).unwrap();
        o.inventory.retain(|&i| i != item);
        o.equipped.insert(crate::game::items::SLOT_MAIN, item);
    }
    item
}

/// `c`'s money, as a script's or a loot's gift of copper leaves it.
pub(super) fn money(w: &mut World, c: u32, copper: i32) {
    w.set_money(c, copper);
}

/// An object of `kind` (no creature) tagged `tag` at `at` in `area`, as an area's load makes it.
pub(super) fn object(w: &mut World, area: u32, kind: ObjectType, tag: &str, at: Vec3) -> u32 {
    w.add(kind, tag, tag, area, at)
}

/// A creature as [`creature`] makes it, its tag `tag` as its template gives it.
pub(super) fn tagged(w: &mut World, area: u32, tag: &str, group: i32, at: Vec3) -> u32 {
    let c = creature(w, area, group, at);
    w.retag(c, tag);
    c
}

/// A command of `kind` under way on `c` (begun by its commands' step), static or not.
pub(super) fn doing(w: &mut World, c: u32, kind: i32, is_static: bool) {
    let command = crate::game::commands::CommandData {
        kind,
        is_static,
        ..Default::default()
    };
    w.orders_mut(c).unwrap().current = Some(command);
}

/// A static command of `kind` queued at the back of `c`'s list (a death's or a sheathe's).
pub(super) fn queue_static_command(w: &mut World, c: u32, kind: i32) {
    let command = crate::game::commands::CommandData {
        kind,
        is_static: true,
        ..Default::default()
    };
    w.add_command(c, command);
}

/// An item of no base held by nothing, as a template's make leaves it before it is given.
pub(super) fn loose_item(w: &mut World) -> u32 {
    let item = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
    let data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate::default());
    w.insert_part(item, data);
    item
}

/// An item in `holder`'s backpack (the party's for a pool member: `pack_of`), plot or not, not droppable, as a save's
/// load leaves it.
pub(super) fn carried(w: &mut World, holder: u32, plot: bool) -> u32 {
    let item = loose_item(w);
    let data = w.item_mut(item).unwrap();
    data.plot = plot;
    data.droppable = false;
    data.owner = holder;
    let pack = w.pack_of(holder);
    w.holdings_mut(pack).unwrap().inventory.push(item);
    item
}

/// No party: the party object destroyed, as before the module makes one.
pub(super) fn no_party(w: &mut World) {
    let party = w.party();
    w.destroy(party);
}

/// `c` drawn by the host at the LOD class `class` (the class its last model build filed).
pub(super) fn drawn_at_lod(w: &mut World, c: u32, class: i32) {
    w.model_state_mut(c).unwrap().lod_class = class;
}

/// `c`'s corpse as `ms` of decay leave it (the decay time `CCCreature` +0xC88).
pub(super) fn dead_for(w: &mut World, c: u32, ms: f64) {
    w.creature_data_mut(c).decay.dead_ms = ms;
}

/// `c`'s local int `name` as a script's SetLocalInt leaves it.
pub(super) fn local_int(w: &mut World, c: u32, name: &str, value: i32) {
    w.script_state_mut(c).unwrap().locals.set_int(name, value);
}

/// An id that names no object: a creature made in `area` and destroyed, as a script holding its id after the
/// destruction meets it.
pub(super) fn gone(w: &mut World, area: u32) -> u32 {
    let c = template_creature(w, area, 0, Vec3::ZERO);
    w.destroy(c);
    c
}

/// `c`'s quickbar locked, as the interface's lock of a creature's bar leaves it (`Quickbar` +`locked`).
pub(super) fn locked_quickbar(w: &mut World, c: u32) {
    let bar = crate::gui::quickbar::Quickbar {
        locked: true,
        ..Default::default()
    };
    w.interface_mut().quickbars.insert(c, bar);
}

/// A creature at the origin of `area`, as [`creature`] makes it: whether it is a humanoid is its appearance's
/// (`CAppearance::IsCombatHumanoid` 0x0069F030), which nothing stores on the creature.
pub(super) fn humanoid(w: &mut World, area: u32) -> u32 {
    creature(w, area, 0, Vec3::ZERO)
}

/// An item in `c`'s main hand (equipment slot 0), as its equip leaves it.
pub(super) fn in_hand(w: &mut World, c: u32) -> u32 {
    let area = w.place(c).unwrap().area;
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    w.holdings_mut(c).unwrap().equipped.insert(0, item);
    item
}

/// An area as its `.are` loads it, tagged `tag`, its `Name` the strref `name` or none.
pub(super) fn named_area(w: &mut World, tag: &str, name: Option<i32>) -> u32 {
    use crate::world::state::script_variables::Locals;
    crate::world::area::add_area_object(w, None, tag, "", Locals::default(), name)
}

/// `GetCreatureProperty(c, p, kind)`.
pub(super) fn get(w: &mut World, c: u32, p: i32, kind: i32) -> f32 {
    match call(w, c, GET_CREATURE_PROPERTY, &[O(c), I(p), I(kind)])[..] {
        [F(v)] => v,
        ref other => panic!("{other:?}"),
    }
}

/// `SetCreatureProperty(c, p, value, kind)`.
pub(super) fn set(w: &mut World, c: u32, p: i32, kind: i32, value: f32) {
    call(w, c, SET_CREATURE_PROPERTY, &[O(c), I(p), F(value), I(kind)]);
}

/// A script command's one int answer.
pub(super) fn int(w: &mut World, caller: u32, command: u16, args: &[Value]) -> i32 {
    match call(w, caller, command, args)[..] {
        [I(v)] => v,
        ref other => panic!("{other:?}"),
    }
}

pub(super) fn is_dead(w: &mut World, c: u32) -> bool {
    int(w, c, IS_DEAD, &[O(c)]) != 0
}

pub(super) fn perceives(w: &mut World, a: u32, b: u32) -> bool {
    int(w, a, IS_PERCEIVING, &[O(a), O(b)]) != 0
}

/// The death effects a creature holds.
pub(super) fn death_effects(w: &World, c: u32) -> usize {
    w.effects(c).map_or(0, |o| {
        o.valid()
            .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH)
            .count()
    })
}

/// The host's rooms and sight as a test gives them: every room sees every other but the pairs in `unseen_rooms` (a pair
/// `(c, c)` puts `c` in no room), every segment is clear but the pairs in `blind`, and a creature's room sees the rooms
/// of its entry in `rooms` (every room where it has none).
#[derive(Default)]
pub(super) struct Sight {
    pub(super) blind: Vec<(u32, u32)>,
    pub(super) unseen_rooms: Vec<(u32, u32)>,
    pub(super) rooms: Vec<(u32, crate::world::rooms::RoomMask)>,
}

impl CreatureHost for Sight {
    fn views(&self, _: &World, a: u32, b: u32) -> bool {
        !self.unseen_rooms.contains(&(a, b))
    }
    fn rooms_seen(&self, _: &World, id: u32) -> crate::world::rooms::RoomMask {
        self.rooms
            .iter()
            .find(|(c, _)| *c == id)
            .map_or(crate::world::rooms::RoomMask::ALL, |(_, mask)| *mask)
    }
    fn sees(&self, _: &World, a: u32, b: u32) -> bool {
        !self.blind.contains(&(a, b))
    }
}

/// Whole frames of the world's update, one of each of `ms`, the commands' step recorded: who stepped, in order.
pub(super) fn frames(w: &mut World, host: &dyn CreatureHost, ms: &[f32]) -> Vec<u32> {
    frames_with(w, host, None, ms)
}

/// [`frames`] with the install's tables as `data` gives them.
pub(super) fn frames_with(
    w: &mut World,
    host: &dyn CreatureHost,
    data: Option<&dyn crate::world::game::Data>,
    ms: &[f32],
) -> Vec<u32> {
    let mut stepped = Vec::new();
    for &ms in ms {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = data;
        update_creatures(&mut f, ms, false, host, &mut |_, id| stepped.push(id));
    }
    stepped
}

/// The hero, the party's leader and its controlled creature, made active and alive at `at` as [`creature`] makes one,
/// of the party's group (0).
pub(super) fn leader(w: &mut World, at: Vec3) -> u32 {
    let hero = w.hero();
    w.place_mut(hero).unwrap().position = at;
    w.activity_mut(hero).unwrap().active = true;
    w.standing_mut(hero).unwrap().allegiance.group = crate::game::party::membership::PARTY_GROUP;
    crate::ai::ai_level::store_ai_level(w, hero, 1);
    for (p, kind, v) in [(HEALTH, BASE, 100.0), (HEALTH, CURRENT, 50.0)] {
        set(w, hero, p, kind, v);
    }
    w.clear_look_at_writes();
    w.forget_told_on::<crate::game::effects::death::DeathNotice>();
    hero
}

/// `c` made the controlled creature, the selection's one member, as the player's click on its portrait makes it.
pub(super) fn control(w: &mut World, c: u32) {
    w.party_state_mut().selection.put(&[c]);
}

/// No creature controlled: the selection emptied.
pub(super) fn control_none(w: &mut World) {
    w.party_state_mut().selection.put(&[]);
}

/// `c`'s perception range, as its template's PerceptionClass gives it (ranges.gda's PrimaryRange, `LoadFromTemplate`
/// 0x0071F60D).
pub(super) fn perception_range(w: &mut World, c: u32, metres: f32) {
    w.creature_data_mut(c).perception.set_range(metres);
}

/// One of `c`'s fields as its template or a script's setter leaves it, by its record's path as a template's list names
/// it ([`crate::world::World::set_object_field`]): `creature.concealment.stealth_mode` (+0x7F0),
/// `creature.profile.combatant` (+0xBD4), `creature.concealment.trackable` (+0xB94), `interaction.interactive` (+0x42C),
/// `protection.immortal` (+0x2C0), `creature.profile.char_type` (+0x7D4), ...
pub(super) fn template_field(w: &mut World, c: u32, key: &'static str, value: i32) {
    w.set_object_field(c, key, crate::world::state::record::Value::Int(value));
}

/// `c` with `event` switched off for its script (`CCObject::SetEventEnabled`, the gate 0x00698490 asks).
pub(super) fn switch_off(w: &mut World, c: u32, event: i32) {
    w.script_state_mut(c).unwrap().disabled_events.insert(event);
}

/// The install's tables perception and the party's tracking read: globals.gda's STEALTH_CHECK_INTERVAL_MS Value (row
/// 11, the hashed column `Value`) where `stealth_interval_ms` gives one, survival.gda (112) rows 1 to 4 as the game
/// ships them (Range 60, 72, 85, 100; DetectLevel -2, 0, 2, 10000; Stealth only row 4's), ranges.gda (134) row 16's
/// PrimaryRange 71, and abi_base's row of Survival 2 for AddAbility.
pub(super) fn tables(stealth_interval_ms: Option<f32>) -> crate::test_support::TableRows {
    /// globals.gda's row of STEALTH_CHECK_INTERVAL_MS and the hash of its column `Value`.
    const STEALTH_INTERVAL_ROW: i32 = 11;
    const VALUE_COLUMN: i32 = 0x3FC1_3DE1;
    let mut t = crate::test_support::TableRows::default()
        .int(1, "AbilityType", 100_052, 1)
        .float(134, "PrimaryRange", 16, 71.0);
    for (row, range, detect, stealth) in [(1, 60, -2, 0), (2, 72, 0, 0), (3, 85, 2, 0), (4, 100, 10_000, 1)] {
        t = t
            .int(112, "Range", row, range)
            .int(112, "DetectLevel", row, detect)
            .int(112, "Stealth", row, stealth);
    }
    match stealth_interval_ms {
        Some(ms) => t.float_hashed(crate::TABLE_GLOBAL, VALUE_COLUMN, STEALTH_INTERVAL_ROW, ms),
        None => t,
    }
}

/// `c`'s Level (property 15) and the abilities its character sheet holds, and the party's tracking worked out again
/// (`CCParty::UpdateSurvival` 0x00631F30) with [`tables`].
pub(super) fn learn(w: &mut World, c: u32, level: f32, abilities: &[i32]) {
    set(w, c, LEVEL, BASE, level);
    let o = w.abilities_mut(c).unwrap();
    for a in abilities.iter().copied() {
        o.give(crate::game::abilities::held::AbilityType::Talent, a);
    }
    crate::game::combat::perception::refresh_survival(w, &tables(None));
}

/// A perceiver of group 0 at the origin with a perception range of `range` metres, and a creature of `group` at `at`,
/// both as [`creature`] makes them.
pub(super) fn perceiver_and(w: &mut World, area: u32, group: i32, at: Vec3, range: f32) -> (u32, u32) {
    let me = creature(w, area, 0, Vec3::ZERO);
    let other = creature(w, area, group, at);
    perception_range(w, me, range);
    (me, other)
}

/// Three creatures 5 m apart in the controlled creature's area, each perceiving the other two after one frame, the
/// events of that frame taken: `me` of group 0, `other` of `group`, `third` of group 5 (hostile to neither 0 nor 1 by
/// the default matrix).
pub(super) fn three_perceiving(group: i32) -> (World, u32, u32, u32) {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, Vec3::ZERO);
    let other = creature(&mut w, area, group, Vec3::new(5.0, 0.0, 0.0));
    let third = creature(&mut w, area, 5, Vec3::new(0.0, 5.0, 0.0));
    for c in [me, other, third] {
        perception_range(&mut w, c, 10.0);
    }
    frames(&mut w, &Sight::default(), &[16.0]);
    events(&mut w);
    (w, me, other, third)
}

/// Which side of the party's edge a creature stands.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Side {
    Outsider,
    Member,
}

/// A perceiver at the origin with a range of 10 m and a stealthed creature hostile to it 5 m off, each on its `Side`.
pub(super) fn stealthed_hostile(w: &mut World, area: u32, perceiver: Side, hidden: Side) -> (u32, u32) {
    let (mine, theirs) = if hidden == Side::Member { (1, 0) } else { (0, 1) };
    let me = creature(w, area, mine, Vec3::ZERO);
    let foe = creature(w, area, theirs, Vec3::new(5.0, 1.0, 0.0));
    perception_range(w, me, 10.0);
    for (c, side) in [(me, perceiver), (foe, hidden)] {
        if side == Side::Member {
            join_party(w, c);
        }
    }
    template_field(w, foe, "creature.concealment.stealth_mode", 1);
    (me, foe)
}

/// A member of the active party in `area` of `level` with `abilities` ([`learn`]), alive.
pub(super) fn party_member(w: &mut World, area: u32, level: f32, abilities: &[i32]) -> u32 {
    let m = creature(w, area, 0, Vec3::new(0.0, 1.0, 0.0));
    join_party(w, m);
    learn(w, m, level, abilities);
    m
}

/// The leader ([`leader`] at the origin, a perception range of 35 m) with `abilities` at `level` ([`learn`]).
pub(super) fn tracking_leader(level: f32, abilities: &[i32]) -> (World, u32, u32) {
    let (mut w, area) = world();
    let hero = leader(&mut w, Vec3::ZERO);
    perception_range(&mut w, hero, 35.0);
    learn(&mut w, hero, level, abilities);
    (w, area, hero)
}

/// The install's rooms as a test gives them to a script command: whether a perceiver's room is found and sees the
/// other's (`GetRoomById` 0x0067B430).
pub(super) struct RoomsSee(pub(super) bool);

impl crate::world::game::Data for RoomsSee {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn room_views(&self, _: &World, _: u32, _: u32) -> Option<bool> {
        Some(self.0)
    }
}

/// The events queued to `to`: (kind, object 0, ints), in the order queued.
pub(super) fn told(w: &mut World, to: u32) -> Vec<(i32, u32, Vec<i32>)> {
    events(w)
        .into_iter()
        .filter(|e| e.0 == to)
        .map(|(_, kind, object, ints)| (kind, object, ints))
        .collect()
}

/// A script's write of a property: `SetCreatureProperty` of a value kind, or `UpdateCreatureProperty`'s addition.
#[derive(Clone, Copy, Debug)]
pub(super) enum Write {
    Set(i32, f32),
    Add(i32, f32),
}

/// `UpdateCreatureProperty(c, p, delta, kind)`.
pub(super) fn update(w: &mut World, c: u32, p: i32, kind: i32, delta: f32) {
    call(
        w,
        c,
        crate::scripting::commands::names::UPDATE_CREATURE_PROPERTY,
        &[O(c), I(p), F(delta), I(kind)],
    );
}

/// A write of `c`'s property `p` as a script makes it.
pub(super) fn write(w: &mut World, c: u32, p: i32, how: Write) {
    match how {
        Write::Set(kind, v) => set(w, c, p, kind, v),
        Write::Add(kind, v) => update(w, c, p, kind, v),
    }
}

/// A depletable's current as a save holds it, read back by a load: stored as written, nothing clamped.
pub(super) fn load_current(w: &mut World, c: u32, p: i32, current: f32) {
    let saved = crate::world::properties::property::SavedProperty {
        index: p,
        base: get(w, c, p, BASE),
        modifier: get(w, c, p, MODIFIER),
        current: Some(current),
        ..Default::default()
    };
    crate::world::properties::save::load(w, c, &[saved], &[], &[]);
}

/// A depletable's two regeneration ids as a save holds them, read back by a load, its values as they are.
pub(super) fn load_rate_ids(w: &mut World, c: u32, p: i32, regen: i32, combat_regen: i32) {
    let saved = crate::world::properties::property::SavedProperty {
        index: p,
        base: get(w, c, p, BASE),
        modifier: get(w, c, p, MODIFIER),
        current: Some(get(w, c, p, CURRENT)),
        regen: Some(regen),
        combat_regen: Some(combat_regen),
    };
    crate::world::properties::save::load(w, c, &[saved], &[], &[]);
}

/// The six attributes' bases (STR 1 to CON 6), each `value`, as a script writes them.
pub(super) fn attributes(w: &mut World, c: u32, value: f32) {
    for id in 1..=6 {
        set(w, c, id, BASE, value);
    }
}

/// The rate properties' totals `c` regenerates by: health 3 out of combat and 5 in it, mana 4 and 6.
pub(super) fn rates(w: &mut World, c: u32) {
    for (rate, total) in [
        (HEALTH_REGEN, 3.0),
        (HEALTH_REGEN_COMBAT, 5.0),
        (MANA_REGEN, 4.0),
        (MANA_REGEN_COMBAT, 6.0),
    ] {
        set(w, c, rate, BASE, total);
    }
}

/// `c` taken out of the party pool, as a script's SetFollowerState(0) takes it.
pub(super) fn leave_pool(w: &mut World, c: u32) {
    crate::game::party::membership::set_follower_state(w, c, 0);
}

/// The ids of properties.gda's rows [`save_world`] adds: a simple, an attribute, a depletable regenerating by
/// [`HEALTH_REGEN`] and [`HEALTH_REGEN_COMBAT`], a derived one, an attribute whose default is 5; HeroicStats' rows from
/// 1000 (limits both 0, to 9999, to 100); HeroicPartyStats' from 2001 (to 99, limits both 0).
pub(super) const SAVED_SIMPLE: i32 = 52;
pub(super) const SAVED_ATTRIBUTE: i32 = 53;
pub(super) const SAVED_DEPLETABLE: i32 = 54;
pub(super) const SAVED_DERIVED: i32 = 55;
pub(super) const SAVED_FROM_FIVE: i32 = 56;
pub(super) const SAVED_HEROIC_UNLIMITED: i32 = 1000;
pub(super) const SAVED_HEROIC: i32 = 1001;
pub(super) const SAVED_HEROIC_SMALL: i32 = 1002;
pub(super) const SAVED_PARTY: i32 = 2001;
pub(super) const SAVED_PARTY_UNLIMITED: i32 = 2002;

/// A world whose properties.gda adds the rows of the `SAVED_` ids to [`rows`].
pub(super) fn save_world() -> (World, u32) {
    let depletable = Row {
        regen: HEALTH_REGEN,
        regen_combat: HEALTH_REGEN_COMBAT,
        ..row(Kind::Depletable, 0.0, 1000.0, 0)
    };
    world_with(&[
        (SAVED_SIMPLE, Some(row(Kind::Simple, 0.0, 99.0, 0))),
        (SAVED_ATTRIBUTE, Some(row(Kind::Attribute, 0.0, 1000.0, 0))),
        (SAVED_DEPLETABLE, Some(depletable)),
        (SAVED_DERIVED, Some(row(Kind::Derived, 0.0, 100.0, 0))),
        (SAVED_FROM_FIVE, Some(row(Kind::Attribute, 5.0, 100.0, 0))),
        (SAVED_HEROIC_UNLIMITED, Some(row(Kind::Simple, 0.0, 0.0, 0))),
        (SAVED_HEROIC, Some(row(Kind::Simple, 0.0, 9999.0, 0))),
        (SAVED_HEROIC_SMALL, Some(row(Kind::Simple, 0.0, 100.0, 0))),
        (SAVED_PARTY, Some(row(Kind::Simple, 0.0, 99.0, 0))),
        (SAVED_PARTY_UNLIMITED, Some(row(Kind::Simple, 0.0, 0.0, 0))),
    ])
}

/// The ids of the rows [`defaults_world`] adds: attributes with a Min above 0 (5), below 0 (-5) and a Max below the Min
/// (20 to 10), a depletable from 50, a heroic and a party-wide simple one; health from 1, as properties.gda has it.
pub(super) const DEFAULT_MIN_ABOVE: i32 = 40;
pub(super) const DEFAULT_MIN_BELOW: i32 = 41;
pub(super) const DEFAULT_MAX_BELOW_MIN: i32 = 42;
pub(super) const DEFAULT_FROM_FIFTY: i32 = 43;
pub(super) const DEFAULT_HEROIC: i32 = 1001;
pub(super) const DEFAULT_PARTY_WIDE: i32 = 2003;

/// A world whose properties.gda adds the rows of the `DEFAULT_` ids to [`rows`] and has health from 1.
pub(super) fn defaults_world() -> (World, u32) {
    world_with(&[
        (DEFAULT_MIN_ABOVE, Some(row(Kind::Attribute, 5.0, 1000.0, 0))),
        (DEFAULT_MIN_BELOW, Some(row(Kind::Attribute, -5.0, 1000.0, 0))),
        (DEFAULT_MAX_BELOW_MIN, Some(row(Kind::Attribute, 20.0, 10.0, 0))),
        (DEFAULT_FROM_FIFTY, Some(row(Kind::Depletable, 50.0, 1000.0, 0))),
        (HEALTH, Some(row(Kind::Depletable, 1.0, 1000.0, 0))),
        (DEFAULT_HEROIC, Some(row(Kind::Simple, 0.0, 1000.0, 0))),
        (DEFAULT_PARTY_WIDE, Some(row(Kind::Simple, 0.0, 1000.0, 0))),
    ])
}

/// The attribute, skill and talent points a level-up spends (properties.gda's ids).
pub(super) const ATTRIBUTE_POINTS: i32 = 34;
pub(super) const SKILL_POINTS: i32 = 35;
pub(super) const TALENT_POINTS: i32 = 36;

/// A world whose properties.gda has the three points rows (from -100 to 100), but those of `missing`.
pub(super) fn points_world(missing: &[i32]) -> (World, u32) {
    let changed: Vec<_> = [ATTRIBUTE_POINTS, SKILL_POINTS, TALENT_POINTS]
        .into_iter()
        .map(|p| {
            (
                p,
                (!missing.contains(&p)).then_some(row(Kind::Attribute, -100.0, 100.0, 0)),
            )
        })
        .collect();
    world_with(&changed)
}

/// HeroicStats (table 0x10D) and HeroicPartyStats (0x10E), as `LoadHeroicDefinitions` 0x007966D0 finds them.
pub(super) const HEROIC_STATS: i32 = 0x10D;
pub(super) const HEROIC_PARTY_STATS: i32 = 0x10E;

/// An install's properties.gda of six rows whose IDs (10 to 60) are not their indices: an attribute linked to the
/// defence (link 2, DEX's share), a depletable regenerating by 14 and 28, one with no Type from -5 to 50, a derived
/// one, a depletable with no regeneration, one of an unknown Type.
pub(super) fn properties_gda() -> crate::test_support::TableRows {
    use crate::test_support::{ANY, ANY_COLUMN, TableRows};
    let t = crate::world::properties::PROPERTIES_TABLE;
    TableRows::default()
        .int(t, "EngineLink", 10, 2)
        .int(t, "NonCombatEffect", 20, 14)
        .int(t, "CombatEffect", 20, 28)
        .int(t, ANY_COLUMN, ANY, 0)
        .float(t, "Min", 30, -5.0)
        .float(t, "Max", 30, 50.0)
        .float(t, "Min", ANY, 0.0)
        .float(t, "Max", ANY, 1000.0)
        .text(t, "Type", 10, "attribute")
        .text(t, "Type", 20, "Depletable")
        .text(t, "Type", 40, "derived")
        .text(t, "Type", 50, "DEPLETABLE")
        .text(t, "Type", 60, "nonsense")
        .ids(t, &[10, 20, 30, 40, 50, 60])
}

/// An install's properties.gda of four attributes; HeroicStats (IDs 5, 6, 7): an attribute linked to the defence with
/// Max 15, one with no Type and Min -5, a depletable whose row has regeneration columns; HeroicPartyStats (IDs 3, 4): a
/// simple one with Max 50, one with no Type.
pub(super) fn heroic_stats() -> crate::test_support::TableRows {
    use crate::test_support::{ANY, ANY_COLUMN, TableRows};
    let t = crate::world::properties::PROPERTIES_TABLE;
    TableRows::default()
        .int(HEROIC_STATS, "EngineLink", 5, 2)
        .int(HEROIC_STATS, "NonCombatEffect", 7, 14)
        .int(HEROIC_STATS, "CombatEffect", 7, 28)
        .int(ANY, ANY_COLUMN, ANY, 0)
        .float(HEROIC_STATS, "Max", 5, 15.0)
        .float(HEROIC_STATS, "Min", 6, -5.0)
        .float(HEROIC_PARTY_STATS, "Max", 3, 50.0)
        .float(ANY, "Min", ANY, 0.0)
        .float(ANY, "Max", ANY, 1000.0)
        .text(t, "Type", ANY, "ATTRIBUTE")
        .text(HEROIC_STATS, "Type", 5, "attribute")
        .text(HEROIC_STATS, "Type", 7, "Depletable")
        .text(HEROIC_PARTY_STATS, "Type", 3, "simple")
        .ids(t, &[0, 1, 2, 3])
        .ids(HEROIC_STATS, &[5, 6, 7])
        .ids(HEROIC_PARTY_STATS, &[3, 4])
}

/// The hero set up after the install's tables were read (a character type given), and the tables read again, as the
/// engine reads them once the hero is made.
pub(super) fn set_up_hero(w: &mut World, tables: &crate::test_support::TableRows) {
    let hero = w.hero();
    w.creature_data_mut(hero).profile.char_type = 1;
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(tables);
    crate::world::properties::load_property_rows(f.game.world, f.game.tables());
}

/// The object a health case asks of: a creature whose health's current a save holds (none: its row's default, Min 1),
/// one whose properties.gda has no health row, a placeable with its health set by a script (or none), a waypoint, an
/// item.
#[derive(Clone, Copy)]
pub(super) enum Thing {
    Creature(Option<f32>),
    NoHealthRow(f32),
    Placeable(Option<i32>),
    Waypoint,
    Item,
}

/// A world with health from Min 1 (as properties.gda has it) and the object `of` names, health's base 100.
pub(super) fn thing(of: Thing) -> (World, u32) {
    let health = row(Kind::Depletable, 1.0, 1000.0, LINK_HEALTH);
    let changed = [(
        HEALTH,
        if matches!(of, Thing::NoHealthRow(_)) {
            None
        } else {
            Some(health)
        },
    )];
    let (mut w, area) = world_with(&changed);
    let o = match of {
        Thing::Creature(current) => {
            let c = template_creature(&mut w, area, 0, Vec3::ZERO);
            set(&mut w, c, HEALTH, BASE, 100.0);
            if let Some(v) = current {
                load_current(&mut w, c, HEALTH, v);
            }
            c
        }
        Thing::NoHealthRow(v) => {
            let c = template_creature(&mut w, area, 0, Vec3::ZERO);
            load_current(&mut w, c, HEALTH, v);
            c
        }
        Thing::Placeable(health) => {
            let p = placeable(&mut w, area, Vec3::ZERO);
            if let Some(v) = health {
                let hero = w.hero();
                call(
                    &mut w,
                    hero,
                    crate::scripting::commands::names::SET_PLACEABLE_HEALTH,
                    &[O(p), I(v)],
                );
            }
            p
        }
        Thing::Waypoint => w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO),
        Thing::Item => w.add(ObjectType::Item, "it", "it", area, Vec3::ZERO),
    };
    (w, o)
}

// ---------------------------------------------------------------------------------------------------------------------
// A creature set into or out of an area (`CCCreature::SetLocation`, `CCCreature::RemoveFromArea`): the set-ups of
// set_location.rs, whose requirements came whole from the command chain's contract_tests/places.rs.

/// The place a test's move puts its creature.
pub(super) const GIVEN: Vec3 = Vec3::new(1.0, 2.0, 0.0);
/// The equipment slot the test's item is worn in.
pub(super) const SLOT: i32 = 3;
/// The visual effects row the test's effects show.
pub(super) const VISUAL_ROW: i32 = 77;
/// The effects' duration type, a permanent one.
pub(super) const PERMANENT: i32 = 3;

/// The objects of a test of places: a creature `c` in `area`, a second area `there` and a placeable in `area`, beside
/// a world map, a pin, three other creatures and a party object.
pub(super) struct Places {
    pub(super) w: World,
    pub(super) c: u32,
    pub(super) area: u32,
    pub(super) there: u32,
    pub(super) placeable: u32,
}

pub(super) fn places() -> Places {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.add(ObjectType::Map, "m", "m", area, Vec3::ZERO);
    w.add(ObjectType::MapPatch, "pin", "pin", area, Vec3::ZERO);
    for i in 0..3 {
        w.add(ObjectType::Creature, &format!("l{i}"), "l", area, Vec3::ZERO);
    }
    w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
    Places {
        w,
        c,
        area,
        there,
        placeable,
    }
}

impl Places {
    /// One script command run by `c`: what it left on the stack.
    pub(super) fn cmd(&mut self, command: u16, args: &[Value]) -> Vec<Value> {
        call(&mut self.w, self.c, command, args)
    }
}

/// The hero, controlled, put in an area of its own `here`, with a second area `there`: (world, hero, here, there).
pub(super) fn controlled_in_area() -> (World, u32, u32, u32) {
    let mut w = World::default();
    let c = w.hero();
    let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    w.put_in_area(c, here);
    (w, c, here, there)
}

/// The class's SetLocation of `object` (`CCObject::SetLocation` 0x00696F90 and the class's own) with the mode given.
pub(super) fn class_set_location(w: &mut World, object: u32, area: u32, at: Vec3, mode: i32) {
    crate::game::commands::script_commands::class_set_location(
        &mut crate::scripting::delivery::functions(w).game,
        object,
        area,
        at,
        mode,
    );
}

/// A location in `area` at `position` held by its engine facing alone.
pub(super) fn faced(area: u32, position: Vec3, facing: f32) -> crate::game::commands::Location {
    crate::game::commands::Location {
        area,
        position,
        facing,
        orientation: None,
    }
}

/// A world with a plate trigger over (-1..1, -1..1) in its area and a living, active creature at `at`, its trigger set
/// empty: (world, area, trigger, creature).
pub(super) fn plate(at: Vec3) -> (World, u32, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, area);
    w.activity_mut(hero).unwrap().active = false;
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    w.script_state_mut(trigger).unwrap().script = "plate".into();
    w.set_trigger_outlines(vec![(trigger, square(crate::math::Vec2::ZERO))]);
    let c = w.add(ObjectType::Creature, "c", "c", area, at);
    w.activity_mut(c).unwrap().active = true;
    let o = w.properties_mut(c).unwrap();
    o.store(crate::game::combat::HEALTH, crate::world::properties::CURRENT, 10.0);
    (w, area, trigger, c)
}

/// A trigger's square, 2 m a side, about `centre`.
pub(super) fn square(centre: crate::math::Vec2) -> Vec<crate::math::Vec2> {
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .map(|(x, y)| crate::math::Vec2::new(centre.x + x, centre.y + y))
        .to_vec()
}

/// A second plate trigger, 2 m a side about `centre`, in `area` beside the triggers there.
pub(super) fn second_plate(w: &mut World, area: u32, centre: crate::math::Vec2) -> u32 {
    let trigger = w.add(
        ObjectType::Trigger,
        "t2",
        "t2",
        area,
        Vec3::new(centre.x, centre.y, 0.0),
    );
    w.insert_trigger_outline(trigger, square(centre));
    trigger
}

/// `c`'s triggers worked out where it stands (`CCCreature::RefreshTriggerMembership` 0x006B2F70), as a change of its
/// place, health, activity or life asks.
pub(super) fn triggers_refreshed(w: &mut World, c: u32) {
    crate::game::combat::aoe::refresh_trigger_membership(w, c);
}

/// `c` put at `at` behind any script's back (no OnPositionChanged).
pub(super) fn stand_at(w: &mut World, c: u32, at: Vec3) {
    w.place_mut(c).expect("the creature").position = at;
}

/// `c` dead or alive by its current health, as a death or a resurrection leaves it.
pub(super) fn alive(w: &mut World, c: u32, alive: bool) {
    w.set_dead_for_test(c, !alive);
}

/// The ENTER and EXIT events due now, taken, as (to whom, kind, creator), in the queue's order.
pub(super) fn trigger_events(w: &mut World) -> Vec<(u32, i32, u32)> {
    use crate::game::combat::aoe::{ENTER, EXIT};
    std::iter::from_fn(|| w.next_due_to())
        .filter(|(_, q)| matches!(q.event.kind, ENTER | EXIT))
        .map(|(to, q)| (to, q.event.kind, q.event.creator))
        .collect()
}

/// Where a case row of the class's SetLocation sends its object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum To {
    Here,
    There,
    Nowhere,
}

/// A visual effect of `id` held by `holder`, its picture stopped as a hide leaves it.
pub(super) fn stopped_visual(holder: u32, id: i32) -> crate::game::effects::EffectData {
    crate::game::effects::EffectData {
        id,
        kind: crate::game::effects::TYPE_VISUAL_EFFECT,
        duration_type: PERMANENT,
        creator: holder,
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            ints: vec![VISUAL_ROW],
            ..crate::game::data_arrays::Lists::default()
        }),
        visual: crate::game::effects::Visual::None,
        ..Default::default()
    }
}

/// How a case row sets its creature's location.
#[derive(Clone, Copy, Debug)]
pub(super) enum By {
    /// The script's SetLocation (`script_commands::set_location`).
    Script,
    /// The class's SetLocation, mode 0.
    Class,
}

/// A living creature in `here`, with `there` a second area: (world, creature, here, there).
pub(super) fn creature_in_two_areas() -> (World, u32, u32, u32) {
    let mut w = World::default();
    let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", here, Vec3::ZERO);
    w.set_dead_for_test(c, false);
    (w, c, here, there)
}

/// A creature of `places` with a PlayAnimation under way: a command only a hard clear ends.
pub(super) fn playing(p: &mut Places) -> u32 {
    use crate::scripting::commands::names::{ADD_COMMAND, COMMAND_PLAY_ANIMATION};
    let c = p.c;
    let play = p.cmd(COMMAND_PLAY_ANIMATION, &[I(640), I(1), I(0), I(1)]).remove(0);
    p.cmd(ADD_COMMAND, &[O(c), play, I(0), I(0), I(0)]);
    p.w.start_next(c, &crate::game::NoTables);
    assert!(p.w.orders(c).unwrap().current.is_some());
    c
}

mod body_bag;
mod class_rank;
mod combat_state;
mod definitions;
mod formulas;
mod gender;
mod groups;
mod health;
mod hero;
mod immortal;
mod items_told;
mod level_up;
mod life;
mod mirror;
mod model;
mod nearest;
mod perceived_lists;
mod perception;
mod perception_hostility;
mod pickable;
mod properties;
mod queries;
mod regeneration;
mod ring;
mod roam;
mod rooms;
mod save;
mod script_state;
mod set_location;
mod sound_set;
mod statue;
mod stealth;
mod tracking;
mod trigger_perception;
mod update;
mod weapons;
