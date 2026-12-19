//! What the crate's tests share: a world with an area the hero stands in (so its creatures are in an AI level list and
//! updated), a script command run as a script runs it, the events queued, and the game's data as a test gives it: the
//! constant [`Tables`] and the [`Fixture`] built at run time, one small fixture a concern of the trait.
#![allow(dead_code)] // the helpers serve tests in many modules; not every test build uses each

pub(crate) mod trace;

use crate::math::Vec3;
use std::sync::Arc;

use crate::scripting::machine::Machine;
use crate::scripting::machine::Op;
use crate::scripting::machine::Script;
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A world, its area, and the hero in it, inactive (it perceives and is perceived by none, and takes no turn of its
/// own).
pub(crate) fn world() -> (World, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, area);
    w.activity_mut(hero).unwrap().active = false;
    (w, area)
}

/// The frames of the loading mode that carry an area's load steps on once the host has begun them
/// ([`crate::world::area::area_load_steps`]): core's frame walked over `scripts` and `data` with no host (step 4's
/// drain, step 5's world update, steps 6 to 8), at most four frames, until the steps have ended or are held. What
/// the frames' scripts ran, in order.
pub(crate) fn load_frames(
    w: &mut World,
    scripts: &mut dyn crate::scripting::events::Scripts,
    data: &dyn crate::world::game::Data,
) -> crate::scripting::events::Dispatched {
    use crate::world::area::AreaLoadStep;
    let mut done = crate::scripting::events::Dispatched::default();
    for _ in 0..4 {
        let mut game = crate::game::Game::new(w, data, Some(&mut *scripts));
        let ran = crate::frame::walk_frame(
            &mut game,
            &mut crate::game_modes::game_mode_controller::NoHost,
            0.0,
            0.0,
            &crate::frame::OpenHost,
            &mut |_, _| {},
        );
        done.absorb(ran);
        if matches!(
            w.area_load_steps().step,
            AreaLoadStep::Idle | AreaLoadStep::WaitForTravel
        ) {
            break;
        }
    }
    done
}

/// The end of an area's load as an area transition makes it, into the controlled creature's area: the loading mode
/// entered, the area load's steps begun by the host ([`crate::world::area::area_load_steps`], `saved` the loading
/// state's +0x68; its AREALOAD_SPECIAL handed to the area's queue due now, where the host runs it at once), the frames
/// that carry them on ([`load_frames`]), and the mode left by the controller's next update. What the scripts ran, in
/// order.
pub(crate) fn area_load(
    w: &mut World,
    saved: bool,
    scripts: &mut dyn crate::scripting::events::Scripts,
    data: &dyn crate::world::game::Data,
) -> crate::scripting::events::Dispatched {
    w.begin_loading(crate::gui::mode_effects::LoadKind::AreaTransition as i32);
    assert!(w.begin_area_load_steps(), "the loading mode");
    crate::world::area::area_load_steps(w, saved, &mut World::add_event_now);
    let done = load_frames(w, scripts, data);
    w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
    done
}

impl World {
    /// A creature's own fields, for a test that knows its object is a creature: the object named in the panic where it
    /// is of another class.
    #[track_caller]
    pub(crate) fn creature_data(&self, id: u32) -> &crate::game::combat::CreatureData {
        match self.creature(id) {
            Some(c) => c,
            None => panic!(
                "object {id} ({:?}) is no creature",
                self.get(id).map(|o| (o.kind, &o.tag))
            ),
        }
    }

    /// [`World::creature_data`], to change it.
    #[track_caller]
    pub(crate) fn creature_data_mut(&mut self, id: u32) -> &mut crate::game::combat::CreatureData {
        let what = self.get(id).map(|o| (o.kind, o.tag.clone()));
        match self.creature_mut(id) {
            Some(c) => c,
            None => panic!("object {id} ({what:?}) is no creature"),
        }
    }
}

/// The disables (false) and enables (true) written to `o`'s look-at since its last update, in the order of the calls.
pub(crate) fn look_at_switches(w: &World, o: u32) -> Vec<bool> {
    w.look_at_written(o).map_or_else(Vec::new, |l| l.switches().to_vec())
}

/// How many resumes were asked of `o`'s look-at since its last update.
pub(crate) fn look_at_resumes(w: &World, o: u32) -> u32 {
    w.look_at_written(o)
        .map_or(0, crate::animation::looking::LookAtWrites::resumes)
}

/// One kind of what every look-at was written since its last update (`of` a record's writes of that kind), creature by
/// creature in the order of their ids, each creature's in the order of its calls. A look-at hears only its own writes,
/// so the order of the calls across creatures is none of it: compare with [`as_heard`] of the calls.
fn look_at_writes<T: Clone>(w: &World, of: impl Fn(&crate::animation::looking::LookAtWrites) -> &[T]) -> Vec<(u32, T)> {
    w.ids_holding::<crate::animation::looking::LookAtWrites>()
        .into_iter()
        .filter_map(|id| w.look_at_written(id).map(|l| (id, l)))
        .flat_map(|(id, l)| of(l).iter().map(move |t| (id, t.clone())))
        .collect()
}

/// Calls on look-ats, (creature, write) in the order made, as the look-ats hear them: creature by creature in the order
/// of their ids, each creature's in the order made ([`look_at_writes`]).
pub(crate) fn as_heard<T: Clone>(calls: &[(u32, T)]) -> Vec<(u32, T)> {
    let mut heard = calls.to_vec();
    heard.sort_by_key(|&(id, _)| id);
    heard
}

/// The disables (false) and enables (true) written to every look-at ([`look_at_writes`]).
pub(crate) fn switches_written(w: &World) -> Vec<(u32, bool)> {
    look_at_writes(w, crate::animation::looking::LookAtWrites::switches)
}

/// The scripts' `SetLookAtEnabled` written to every look-at ([`look_at_writes`]).
pub(crate) fn asked_written(w: &World) -> Vec<(u32, bool)> {
    look_at_writes(w, crate::animation::looking::LookAtWrites::asked)
}

/// The conversation slot's writes to every look-at ([`look_at_writes`]).
pub(crate) fn conversation_written(w: &World) -> Vec<(u32, Option<u32>)> {
    look_at_writes(w, crate::animation::looking::LookAtWrites::conversation_targets)
}

/// A creature of `group` at `at` in `area`.
pub(crate) fn creature(w: &mut World, area: u32, group: i32, at: Vec3) -> u32 {
    let c = w.add(ObjectType::Creature, "c", "c", area, at);
    w.standing_mut(c).unwrap().allegiance.group = group;
    c
}

/// A creature's current health (property 7, value kind 3, `PROPERTY_VALUE_CURRENT`).
pub(crate) fn set_health(w: &mut World, c: u32, health: f32) {
    w.properties_mut(c)
        .unwrap()
        .store(crate::game::combat::HEALTH, crate::world::properties::CURRENT, health);
}

/// Pushes a valid effect carrying `flags` onto `object`.
pub(crate) fn hold_effect_flags(w: &mut World, object: u32, flags: i32) {
    w.effects_mut(object).unwrap().push(crate::game::effects::EffectData {
        flags,
        ..Default::default()
    });
}

/// `names` declared on `o`'s variable table as ints of 0, as its template's VarTable declares a variable: a script's
/// SetLocalInt of a name keeps it only where the name is declared (`FindOrCreateVariable` 0x00703BF0 asked with create
/// 0 by every script setter).
pub(crate) fn declare_ints(w: &mut World, o: u32, names: &[&str]) {
    let l = &mut w.script_state_mut(o).expect("an object with a variable table").locals;
    for name in names {
        l.ints.declare((*name).to_owned(), 0);
    }
}

/// [`declare_ints`] of object variables, each OBJECT_INVALID.
pub(crate) fn declare_objects(w: &mut World, o: u32, names: &[&str]) {
    let l = &mut w.script_state_mut(o).expect("an object with a variable table").locals;
    for name in names {
        l.objects
            .declare((*name).to_owned(), crate::scripting::value::OBJECT_INVALID);
    }
}

/// [`declare_ints`] of event variables, each the empty event (type 0), as `CreateVariable` (0x00703A00) makes one.
pub(crate) fn declare_events(w: &mut World, o: u32, names: &[&str]) {
    let l = &mut w.script_state_mut(o).expect("an object with a variable table").locals;
    for name in names {
        l.events
            .insert((*name).to_owned(), crate::scripting::events::EventData::new(0));
    }
}

/// The numbered int locals a test's recording script keeps are the decimal names below this: an event's int 1 under its
/// type, the count of its events under the type plus 1000, the flows' sequence under the type plus 2000; the engine's
/// event types run to 1026 (`ambient_continue`) and the tests' own to 1066, all below 2000.
const RECORDED_NUMBERS: i32 = 4000;

/// The ints a test's recording script keeps by name: the event's ints 0 to 3, its type, the current and previous
/// command's types, the queue's size and what a handler queued.
const RECORDED_INTS: [&str; 9] = ["i0", "i1", "i2", "i3", "kind", "cur", "prev", "queued", "held"];

/// The objects a test's recording script keeps: the event's objects 0 to 3, its creator, its target and an order's.
const RECORDED_OBJECTS: [&str; 7] = ["o0", "o1", "o2", "o3", "creator", "target", "order target"];

/// The events a test's recording script keeps: the event it runs on.
const RECORDED_EVENTS: [&str; 1] = ["e"];

/// Every local a test's recording script (the commands' stage's `recorder`, `pending_turn_recorder`, the abilities'
/// `recorder` and `keeper`) keeps, declared on
/// `o` as its template would declare them: a script's set of an undeclared name keeps nothing (`FindOrCreateVariable`
/// 0x00703BF0 with create 0).
pub(crate) fn declare_recorded(w: &mut World, o: u32) {
    declare_ints(w, o, &RECORDED_INTS);
    declare_objects(w, o, &RECORDED_OBJECTS);
    declare_events(w, o, &RECORDED_EVENTS);
    let l = &mut w.script_state_mut(o).expect("an object with a variable table").locals;
    for n in 0..RECORDED_NUMBERS {
        l.ints.declare(n.to_string(), 0);
    }
}

/// A script command run by `caller` with `args`, as a script's ACTION runs it; what it leaves on the stack.
pub(crate) fn call(w: &mut World, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    call_counted(w, caller, command, args, args.len() as u8)
}

/// [`call`] with the argument count given apart from the cells (a vector is three cells and one argument), using any
/// tables installed on `w`.
pub(crate) fn call_counted(w: &mut World, caller: u32, command: u16, cells: &[Value], args: u8) -> Vec<Value> {
    let (ran, stack) = w.with_installed_tables(|game| {
        crate::scripting::delivery::nested(game, None, |f| call_with_functions(f, caller, command, cells, args))
    });
    ran.unwrap();
    stack
}

/// A location cell as a script holds one: an empty location (no area, the origin).
pub(crate) fn location_cell() -> Value {
    crate::game::commands::script_commands::location_value(crate::game::commands::Location::empty())
}

/// An effect cell as a script holds one: a type-0 effect, what `Effect()` makes.
pub(crate) fn effect_cell() -> Value {
    let effect =
        crate::world::state::engine_structures::EngineData::Effect(crate::game::effects::EffectData::default());
    Value::Engine(crate::scripting::value::Engine::new(
        crate::game::effects::EFFECT,
        effect,
    ))
}

/// A structure cell of type byte `kind`, told apart from another of the same kind by `n`: a fixture for the stack and
/// array rules, which carry a structure without reading it; 0 is the null structure.
pub(crate) fn structure(kind: u8, n: u64) -> Value {
    use crate::scripting::value::Engine;
    use crate::world::state::engine_structures::EngineData;
    Value::Engine(if n == 0 {
        Engine::null(kind)
    } else {
        Engine::new(kind, EngineData::Player(n))
    })
}

/// An empty object array cell.
pub(crate) fn objects_cell() -> Value {
    Value::array(crate::scripting::value::OBJECTS, Vec::new())
}

/// The events due, in the order queued: (to whom, kind, object 0, ints).
pub(crate) fn events(w: &mut World) -> Vec<(u32, i32, u32, Vec<i32>)> {
    std::iter::from_fn(|| w.next_given_to())
        .map(|(to, q)| {
            let object = q.event.data.objects().first().copied().unwrap_or(u32::MAX);
            (to, q.event.kind, object, q.event.data.ints().to_vec())
        })
        .collect()
}

/// In a [`Tables`] row: any table, or any row.
pub(crate) const ANY: i32 = i32::MIN;
/// In a [`Tables`] row: any column.
pub(crate) const ANY_COLUMN: &str = "*";

/// The game's data tables as a test gives them: one row a cell, `(table, column, row, value)`, the first row that fits
/// a read answering it (as the arms of a `match` do), [`ANY`] and [`ANY_COLUMN`] fitting every table, row or column. A
/// cell no row gives is absent, as a table without it is to the engine; every other answer of [`Data`] is the trait's
/// own. A column is matched case-insensitively by [`paragon_formats::gda::hash`], as the install matches columns.
///
/// [`Data`]: crate::world::game::Data
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tables {
    pub(crate) ints: &'static [(i32, &'static str, i32, i32)],
    pub(crate) floats: &'static [(i32, &'static str, i32, f32)],
    pub(crate) strings: &'static [(i32, &'static str, i32, &'static str)],
}

impl Tables {
    /// No cell at all.
    pub(crate) const NONE: Self = Self {
        ints: &[],
        floats: &[],
        strings: &[],
    };
}

/// bitm_base's EquippableSlots of a longsword (row 2): the main hand and the off hand (3), the cell an equip's slot
/// test reads (`CCCreature::CanEquipItemInSlot` 0x006AF630), for a test that equips a sword over tables of its own.
pub(crate) const SWORD_SLOTS: Tables = Tables {
    ints: &[(crate::game::items::BITM_BASE, "EquippableSlots", 2, 3)],
    ..Tables::NONE
};

fn column_matches_hash(column: &str, want_hash: u32) -> bool {
    column == ANY_COLUMN || paragon_formats::gda::hash(column) == want_hash
}

/// The value of the first of `rows` that fits the cell asked, matching columns case-insensitively by `gda::hash`.
fn cell<T: Copy>(rows: &[(i32, &str, i32, T)], table: i32, column: &str, row: i32) -> Option<T> {
    cell_hashed(rows, table, paragon_formats::gda::hash(column) as i32, row)
}

/// The value of the first of `rows` that fits the cell asked by its column's hash.
fn cell_hashed<T: Copy>(rows: &[(i32, &str, i32, T)], table: i32, column_hash: i32, row: i32) -> Option<T> {
    let want = column_hash as u32;
    rows.iter()
        .find(|(t, c, r, _)| (*t == ANY || *t == table) && column_matches_hash(c, want) && (*r == ANY || *r == row))
        .map(|found| found.3)
}

impl crate::world::game::Data for Tables {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        cell(self.ints, table, column, row)
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        cell(self.floats, table, column, row)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        cell(self.strings, table, column, row).map(str::to_owned)
    }
    fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
        cell_hashed(self.ints, table, column_hash, row)
    }
    fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
        cell_hashed(self.floats, table, column_hash, row)
    }
    fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
        cell_hashed(self.strings, table, column_hash, row).map(str::to_owned)
    }
}

/// The data tables as a test builds them at run time: [`Tables`]' rows owned, and with them the rest of what the trait
/// asks of a table: its row ids in index order (which give its row count), its cells by a column's hash, its column
/// count. A cell is the first row given that fits, [`ANY`] and [`ANY_COLUMN`] fitting every table, row or column; a
/// column is matched case-insensitively by [`paragon_formats::gda::hash`], as the install finds a column by its name's
/// hash. Both named and hashed reads check both named and hashed rows.
#[derive(Clone, Debug, Default)]
pub(crate) struct TableRows {
    pub(crate) ints: Vec<(i32, String, i32, i32)>,
    pub(crate) floats: Vec<(i32, String, i32, f32)>,
    pub(crate) texts: Vec<(i32, String, i32, String)>,
    /// A table's row ids, in index order.
    pub(crate) ids: Vec<(i32, Vec<i32>)>,
    /// `(table, column hash, row, value)`.
    pub(crate) hashed_ints: Vec<(i32, i32, i32, i32)>,
    pub(crate) hashed_floats: Vec<(i32, i32, i32, f32)>,
    pub(crate) hashed_texts: Vec<(i32, i32, i32, String)>,
    /// `(table, its column count)`.
    pub(crate) columns: Vec<(i32, i32)>,
    /// Item templates by resref.
    pub(crate) items: Vec<(String, crate::game::items::ItemTemplate)>,
}

impl TableRows {
    pub(crate) fn int(mut self, table: i32, column: &str, row: i32, value: i32) -> Self {
        self.ints.push((table, column.to_owned(), row, value));
        self
    }
    pub(crate) fn float(mut self, table: i32, column: &str, row: i32, value: f32) -> Self {
        self.floats.push((table, column.to_owned(), row, value));
        self
    }
    pub(crate) fn text(mut self, table: i32, column: &str, row: i32, value: &str) -> Self {
        self.texts.push((table, column.to_owned(), row, value.to_owned()));
        self
    }
    /// A table's row ids in index order: `m2da_rows` answers how many, `m2da_row_id` each.
    pub(crate) fn ids(mut self, table: i32, ids: &[i32]) -> Self {
        self.ids.push((table, ids.to_vec()));
        self
    }
    pub(crate) fn int_hashed(mut self, table: i32, column_hash: i32, row: i32, value: i32) -> Self {
        self.hashed_ints.push((table, column_hash, row, value));
        self
    }
    pub(crate) fn float_hashed(mut self, table: i32, column_hash: i32, row: i32, value: f32) -> Self {
        self.hashed_floats.push((table, column_hash, row, value));
        self
    }
    pub(crate) fn text_hashed(mut self, table: i32, column_hash: i32, row: i32, value: &str) -> Self {
        self.hashed_texts.push((table, column_hash, row, value.to_owned()));
        self
    }
    pub(crate) fn columns(mut self, table: i32, count: i32) -> Self {
        self.columns.push((table, count));
        self
    }
    /// An item template under `resref`, its stack `stack` and the rest the default's.
    pub(crate) fn item(mut self, resref: &str, stack: i32) -> Self {
        let template = crate::game::items::ItemTemplate {
            stack,
            ..Default::default()
        };
        self.items.push((resref.to_owned(), template));
        self
    }
    /// The rows of a constant [`Tables`] after those already given.
    pub(crate) fn with(mut self, rows: &Tables) -> Self {
        self.ints
            .extend(rows.ints.iter().map(|&(t, c, r, v)| (t, c.to_owned(), r, v)));
        self.floats
            .extend(rows.floats.iter().map(|&(t, c, r, v)| (t, c.to_owned(), r, v)));
        self.texts.extend(
            rows.strings
                .iter()
                .map(|&(t, c, r, v)| (t, c.to_owned(), r, v.to_owned())),
        );
        self
    }
    fn row_ids(&self, table: i32) -> Option<&Vec<i32>> {
        self.ids.iter().find(|(t, _)| *t == table).map(|(_, ids)| ids)
    }
}

/// The value of the first of `rows` that fits the cell asked, matching columns case-insensitively by `gda::hash`.
fn named<T: Clone>(rows: &[(i32, String, i32, T)], table: i32, column: &str, row: i32) -> Option<T> {
    named_hashed(rows, table, paragon_formats::gda::hash(column) as i32, row)
}

/// The value of the first of `rows` that fits the cell asked by its column's hash.
fn named_hashed<T: Clone>(rows: &[(i32, String, i32, T)], table: i32, column_hash: i32, row: i32) -> Option<T> {
    let want = column_hash as u32;
    rows.iter()
        .find(|(t, c, r, _)| (*t == ANY || *t == table) && column_matches_hash(c, want) && (*r == ANY || *r == row))
        .map(|found| found.3.clone())
}

/// The value of the first of `rows` that fits the cell asked, the column a hash.
fn hashed<T: Clone>(rows: &[(i32, i32, i32, T)], table: i32, column_hash: i32, row: i32) -> Option<T> {
    rows.iter()
        .find(|(t, c, r, _)| (*t == ANY || *t == table) && *c == column_hash && (*r == ANY || *r == row))
        .map(|found| found.3.clone())
}

impl crate::world::game::Data for TableRows {
    fn item_template(&self, resref: &str) -> Option<crate::game::items::ItemTemplate> {
        self.items.iter().find(|(r, _)| r == resref).map(|(_, t)| t.clone())
    }
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        named(&self.ints, table, column, row)
            .or_else(|| hashed(&self.hashed_ints, table, paragon_formats::gda::hash(column) as i32, row))
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        named(&self.floats, table, column, row).or_else(|| {
            hashed(
                &self.hashed_floats,
                table,
                paragon_formats::gda::hash(column) as i32,
                row,
            )
        })
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        named(&self.texts, table, column, row).or_else(|| {
            hashed(
                &self.hashed_texts,
                table,
                paragon_formats::gda::hash(column) as i32,
                row,
            )
        })
    }
    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        self.row_ids(table).map(|ids| ids.len() as i32)
    }
    fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
        self.row_ids(table)?.get(usize::try_from(index).ok()?).copied()
    }
    fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
        hashed(&self.hashed_ints, table, column_hash, row).or_else(|| named_hashed(&self.ints, table, column_hash, row))
    }
    fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
        hashed(&self.hashed_floats, table, column_hash, row)
            .or_else(|| named_hashed(&self.floats, table, column_hash, row))
    }
    fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
        hashed(&self.hashed_texts, table, column_hash, row)
            .or_else(|| named_hashed(&self.texts, table, column_hash, row))
    }
    fn m2da_columns(&self, table: i32) -> Option<i32> {
        self.columns.iter().find(|(t, _)| *t == table).map(|found| found.1)
    }
}

/// The talk table as a test gives it: a string by its id.
#[derive(Clone, Debug, Default)]
pub(crate) struct Strings(pub(crate) Vec<(i32, String)>);

impl Strings {
    pub(crate) fn string(mut self, id: i32, text: &str) -> Self {
        self.0.push((id, text.to_owned()));
        self
    }
    fn get(&self, id: i32) -> Option<String> {
        self.0.iter().find(|(i, _)| *i == id).map(|found| found.1.clone())
    }
}

/// The plots as a test gives them: files the world's plot manager enters, each named for its plot, as a new game enters
/// the install's ([`enter_plots`]).
#[derive(Clone, Debug, Default)]
pub(crate) struct Plots(pub(crate) Vec<crate::world::plots::plot::PlotData>);

impl Plots {
    pub(crate) fn plot(mut self, plot: crate::world::plots::plot::PlotData) -> Self {
        self.0.push(plot);
        self
    }
    /// The plots entered into the world's plot manager and the journal's headings.
    pub(crate) fn enter(&self, world: &mut crate::world::World) {
        enter_plots(world, self.0.iter().cloned());
    }
}

/// Plots entered as a new game enters the install's files (`load_plot_resources`, with no tables: no codex
/// sections), each file named for its plot; the journal's headings kept.
pub(crate) fn enter_plots(
    world: &mut crate::world::World,
    plots: impl IntoIterator<Item = crate::world::plots::plot::PlotData>,
) {
    let files = plots.into_iter().map(|plot| crate::world::plots::plot::PlotFile {
        resource: format!("{}{}", plot.resref, crate::world::plots::plot::PLOT_RESOURCE_EXTENSION),
        plot: Arc::new(plot),
    });
    let taken = world.plots_mut().manager.load_plot_resources(files);
    world.plots_mut().journal.file_plot_resources(&taken, |_| false);
}

/// The placeables' state controllers as a test gives them: a state's row `(appearance, state, row)`, the first that
/// fits answering, [`ANY`] fitting every appearance or state; and a table's state count where the test gives one.
#[derive(Clone, Debug, Default)]
pub(crate) struct Placeables {
    pub(crate) states: Vec<(i32, i32, [i32; 7])>,
    /// `(appearance, how many states its controller has)`.
    pub(crate) counts: Vec<(i32, i32)>,
}

impl Placeables {
    pub(crate) fn state(mut self, appearance: i32, state: i32, row: [i32; 7]) -> Self {
        self.states.push((appearance, state, row));
        self
    }
    pub(crate) fn count(mut self, appearance: i32, count: i32) -> Self {
        self.counts.push((appearance, count));
        self
    }
    fn get(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        self.states
            .iter()
            .find(|(a, s, _)| (*a == ANY || *a == appearance) && (*s == ANY || *s == state))
            .map(|found| found.2)
    }
    fn count_of(&self, appearance: i32) -> Option<i32> {
        self.counts
            .iter()
            .find(|(a, _)| *a == ANY || *a == appearance)
            .map(|found| found.1)
    }
}

/// An install whose every creature and placeable template loads with no field of its own: what CreateObject and a
/// pool's creatures need to be made (`CCArea::CreateObjectFromTemplate` 0x006861F0 makes nothing where the template
/// does not load), for a test that asks nothing of the template.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct EveryTemplate;

impl crate::world::game::Data for EveryTemplate {
    fn object_template(&self, _: &str) -> Option<crate::world::game::ObjectTemplate> {
        Some(crate::world::game::ObjectTemplate::default())
    }
}

/// An install whose one template is the body bag's, `gen_ip_bodybag.utp` as the install has it: its tag, its script,
/// its Health 1 and its Useable 1. What SpawnBodyBag needs to make a bag (`CCArea::CreateObject` 0x00687830 makes
/// nothing where the template does not load, #596), with the scene's tables and death clip length.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BodyBagInstall {
    pub(crate) tables: Tables,
    pub(crate) death_clip_ms: i32,
}

impl BodyBagInstall {
    /// The bag's template and no table.
    pub(crate) const BARE: Self = Self {
        tables: Tables::NONE,
        death_clip_ms: 0,
    };
}

/// The body bag template's name.
const BODY_BAG_TEMPLATE: &str = "gen_ip_bodybag.utp";

impl crate::world::game::Data for BodyBagInstall {
    fn m2da_int(&self, table: i32, column: &str, row: i32, name: &str) -> Option<i32> {
        crate::world::game::Data::m2da_int(&self.tables, table, column, row, name)
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, name: &str) -> Option<f32> {
        crate::world::game::Data::m2da_float(&self.tables, table, column, row, name)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, name: &str) -> Option<String> {
        crate::world::game::Data::m2da_string(&self.tables, table, column, row, name)
    }
    fn animation_step_length(&self, _: &World, _: u32, row: i32) -> i32 {
        if row == crate::game::performing::DIE {
            self.death_clip_ms
        } else {
            0
        }
    }
    fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
        (resref == BODY_BAG_TEMPLATE).then(|| crate::world::game::ObjectTemplate {
            tag: "gen_ip_bodybag".to_owned(),
            script: "placeable_core".to_owned(),
            ..crate::world::game::ObjectTemplate::default()
        })
    }
    fn with_template_fields(
        &self,
        resref: &str,
        read: &mut dyn FnMut(&dyn crate::world::state::record::Source),
    ) -> bool {
        use crate::world::state::record::{Label, Value};
        if resref != BODY_BAG_TEMPLATE {
            return false;
        }
        read(&Fields::of([
            (Label::Name("Health"), Value::Int(1)),
            (Label::Name("Useable"), Value::Int(1)),
        ]));
        true
    }
}

/// [`call`] over [`BodyBagInstall`]: a script command whose run may make a body bag.
pub(crate) fn call_bag(w: &mut World, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    call_with_data(w, Some(&BodyBagInstall::BARE), caller, command, args, args.len() as u8).1
}

/// The area's collision and placement as a test gives them: one answer each, whatever is asked; an answer not given is
/// the trait's own (a host with no collision).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Collision {
    /// The ground's height everywhere.
    pub(crate) ground: Option<f32>,
    pub(crate) capsule_overlaps: Option<bool>,
    pub(crate) controllers_overlap: Option<bool>,
    pub(crate) line_of_sight: Option<bool>,
    pub(crate) attack_line_of_sight: Option<bool>,
    pub(crate) location_safe: Option<bool>,
    pub(crate) walk_straight: Option<bool>,
    /// What GetSafeLocation and NearestFree find, whatever they are asked.
    pub(crate) safe: Option<Option<Vec3>>,
}

/// A search's answer as a test gives it: the spot found, or nothing.
pub(crate) fn found_or_nothing(spot: Option<Vec3>) -> crate::world::placement::SafeSearch {
    spot.map_or(
        crate::world::placement::SafeSearch::Nothing,
        crate::world::placement::SafeSearch::Found,
    )
}

/// The animation clips' lengths as a test gives them: `(appearance, animation row, seconds)`, the first that fits
/// answering, [`ANY`] fitting every appearance or row; the gender is not asked.
#[derive(Clone, Debug, Default)]
pub(crate) struct Clips(pub(crate) Vec<(i32, i32, f32)>);

impl Clips {
    pub(crate) fn length(mut self, appearance: i32, row: i32, seconds: f32) -> Self {
        self.0.push((appearance, row, seconds));
        self
    }
    fn get(&self, appearance: i32, row: i32) -> Option<f32> {
        self.0
            .iter()
            .find(|(a, r, _)| (*a == ANY || *a == appearance) && (*r == ANY || *r == row))
            .map(|found| found.2)
    }
}

/// The game's data as a test gives it, one fixture a concern of [`Data`]: the tables, the talk table's strings, the
/// placeables' states, the collision and placement answers, the clips' lengths. A test builds the concerns it needs and
/// leaves the rest empty; every answer no concern gives is the trait's own.
///
/// [`Data`]: crate::world::game::Data
#[derive(Clone, Debug, Default)]
pub(crate) struct Fixture {
    pub(crate) tables: TableRows,
    pub(crate) strings: Strings,
    pub(crate) placeables: Placeables,
    pub(crate) collision: Collision,
    pub(crate) clips: Clips,
}

impl Fixture {
    pub(crate) fn tables(mut self, tables: TableRows) -> Self {
        self.tables = tables;
        self
    }
    pub(crate) fn strings(mut self, strings: Strings) -> Self {
        self.strings = strings;
        self
    }
    pub(crate) fn placeables(mut self, placeables: Placeables) -> Self {
        self.placeables = placeables;
        self
    }
    pub(crate) fn collision(mut self, collision: Collision) -> Self {
        self.collision = collision;
        self
    }
    pub(crate) fn clips(mut self, clips: Clips) -> Self {
        self.clips = clips;
        self
    }
}

impl crate::world::game::Data for Strings {
    fn string(&self, id: i32) -> Option<String> {
        self.get(id)
    }
}

impl crate::world::game::Data for Placeables {
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        self.get(appearance, state)
    }
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        self.count_of(appearance)
            .or_else(|| self.get(appearance, 0).map(|_| i32::MAX))
    }
}

/// [`Collision`]'s answers, for itself and for the [`Fixture`] that holds one (`$at` the path to it from `self`).
macro_rules! collision_answers {
    ($($at:ident)?) => {
        fn ground_height(&self, _: &crate::world::World, _: Vec3) -> Option<f32> {
            self$(.$at)?.ground
        }
        fn capsule_overlaps(&self, _: &crate::world::World, _: Vec3, _: f32, _: f32, _: f32) -> Option<bool> {
            self$(.$at)?.capsule_overlaps
        }
        fn controllers_overlap(
            &self,
            _: crate::world::placement::Placed,
            _: crate::world::placement::Placed,
        ) -> Option<bool> {
            self$(.$at)?.controllers_overlap
        }
        fn line_of_sight(&self, _: &crate::world::World, _: Vec3, _: Vec3) -> Option<bool> {
            self$(.$at)?.line_of_sight
        }
        fn attack_line_of_sight(
            &self,
            _: &crate::world::World,
            _: Vec3,
            _: Vec3,
            _: u32,
            _: Vec3,
            _: u32,
        ) -> Option<bool> {
            self$(.$at)?.attack_line_of_sight
        }
        fn location_safe(
            &self,
            _: &crate::world::World,
            _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
            _: Vec3,
            _: &crate::world::placement::SafeProbe,
        ) -> Option<bool> {
            self$(.$at)?.location_safe
        }
        fn walk_straight(
            &self,
            _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
            _: Vec3,
            _: Vec3,
            _: crate::ai::pathfinding::area_grids::PathfinderMover,
        ) -> Option<bool> {
            self$(.$at)?.walk_straight
        }
        fn get_safe_location(
            &self,
            _: &crate::world::World,
            _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
            _: Vec3,
            _: crate::ai::pathfinding::placement::SafeLocationAsk,
            _: &crate::world::placement::SafeProbe,
        ) -> Option<crate::world::placement::SafeSearch> {
            self$(.$at)?.safe.map(crate::test_support::found_or_nothing)
        }
        fn nearest_free(
            &self,
            _: &crate::world::World,
            _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
            _: Vec3,
            _: crate::math::Vec2,
            _: f32,
            _: &crate::world::placement::SafeProbe,
        ) -> Option<crate::world::placement::SafeSearch> {
            self$(.$at)?.safe.map(crate::test_support::found_or_nothing)
        }
    };
}

impl crate::world::game::Data for Clips {
    fn animation_length(&self, appearance: i32, _gender: i32, row: i32) -> Option<f32> {
        self.get(appearance, row)
    }
}

impl crate::world::game::Data for Collision {
    collision_answers!();
}

/// Fixture: the ground's height under every spot of [`GROUNDED`], below the z 0 a test makes its creatures at, so a
/// snap to it shows.
pub(crate) const GROUND_UNDER: f32 = -1.0;

/// A walk grid whose ground is at [`GROUND_UNDER`] everywhere and that answers nothing else: what a snap to the ground
/// (`CCCreature::SnapToGround` 0x006B1790) puts a creature with a controller on.
pub(crate) const GROUNDED: Collision = Collision {
    ground: Some(GROUND_UNDER),
    capsule_overlaps: None,
    controllers_overlap: None,
    line_of_sight: None,
    attack_line_of_sight: None,
    location_safe: None,
    walk_straight: None,
    safe: None,
};

/// Whether `object` stands on [`GROUNDED`]'s ground: snapped to it.
pub(crate) fn snapped(w: &World, object: u32) -> bool {
    w.place(object).is_some_and(|o| o.position.z == GROUND_UNDER)
}

impl crate::world::game::Data for Fixture {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        self.tables.m2da_int(table, column, row, file)
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        self.tables.m2da_float(table, column, row, file)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.tables.m2da_string(table, column, row, file)
    }
    fn m2da_rows(&self, table: i32, file: &str) -> Option<i32> {
        self.tables.m2da_rows(table, file)
    }
    fn m2da_row_id(&self, table: i32, index: i32, file: &str) -> Option<i32> {
        self.tables.m2da_row_id(table, index, file)
    }
    fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
        self.tables.m2da_int_hashed(table, column_hash, row)
    }
    fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
        self.tables.m2da_float_hashed(table, column_hash, row)
    }
    fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
        self.tables.m2da_string_hashed(table, column_hash, row)
    }
    fn m2da_columns(&self, table: i32) -> Option<i32> {
        self.tables.m2da_columns(table)
    }
    fn string(&self, id: i32) -> Option<String> {
        self.strings.get(id)
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        self.placeables.placeable_state(appearance, state)
    }
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        self.placeables.placeable_state_count(appearance)
    }
    fn animation_length(&self, appearance: i32, _gender: i32, row: i32) -> Option<f32> {
        self.clips.get(appearance, row)
    }
    collision_answers!(collision);
}

/// A test's scripts, and its tables where it has any, as the world's installed script machine
/// ([`crate::scripting::delivery::ScriptHost`]): what the deliveries at once made inside the world's own calls run.
pub(crate) struct Installed<S> {
    scripts: std::sync::Mutex<S>,
    data: Option<&'static (dyn crate::world::game::Data + Sync)>,
}

/// [`Installed`]'s scripts for one caller: each load locks them for that load alone, so a run nested in a run asks
/// freely.
pub(crate) struct EachLoad<'a, S>(&'a std::sync::Mutex<S>);

impl<S: crate::scripting::events::Scripts> crate::scripting::events::Scripts for EachLoad<'_, S> {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.lock().expect("no test panics while loading").load(name)
    }
}

impl<S: crate::scripting::events::Scripts> Installed<S> {
    /// The same scripts for a drain (`events::dispatch`) the test runs itself.
    pub(crate) fn scripts(&self) -> EachLoad<'_, S> {
        EachLoad(&self.scripts)
    }

    /// The scripts themselves, for a test that reads what they recorded.
    pub(crate) fn inner(&self) -> std::sync::MutexGuard<'_, S> {
        self.scripts.lock().expect("no test panics while loading")
    }
}

impl<S: crate::scripting::events::Scripts + Send> crate::scripting::delivery::ScriptHost for Installed<S> {
    fn with(&self, run: &mut dyn FnMut(&mut dyn crate::scripting::events::Scripts, &dyn crate::world::game::Data)) {
        let data = self
            .data
            .map_or(&crate::game::NO_TABLES as &dyn crate::world::game::Data, |data| data);
        run(&mut EachLoad(&self.scripts), data);
    }
}

/// No script by any name, for a machine installed for its tables alone.
pub(crate) struct NoScript;

impl crate::scripting::events::Scripts for NoScript {
    fn load(&mut self, _name: &str) -> Option<Arc<Script>> {
        None
    }
}

/// Scripts by name, as a test's host loads them.
#[derive(Clone, Default)]
pub(crate) struct ScriptTable(pub(crate) std::collections::HashMap<String, Arc<Script>>);

impl ScriptTable {
    /// One script loaded under its own name.
    pub(crate) fn one(script: Arc<Script>) -> Self {
        Self::default().with(script)
    }

    /// `script` added under its own name.
    pub(crate) fn with(mut self, script: Arc<Script>) -> Self {
        self.0.insert(script.name.clone(), script);
        self
    }

    /// `name` added, assembled from `ops` (appending `Op::Retn` when absent).
    pub(crate) fn with_ops(mut self, name: &str, mut ops: Vec<Op>) -> Self {
        if !matches!(ops.last(), Some(Op::Retn)) {
            ops.push(Op::Retn);
        }
        self.0.insert(name.to_owned(), Arc::new(Script::assemble(name, ops)));
        self
    }

    /// Inserts `script` under `name`.
    pub(crate) fn insert(&mut self, name: impl Into<String>, script: Arc<Script>) {
        self.0.insert(name.into(), script);
    }

    /// Inserts a script named `name` assembled from `ops` (appending `Op::Retn` when absent).
    pub(crate) fn add(&mut self, name: &str, mut ops: Vec<Op>) {
        if !matches!(ops.last(), Some(Op::Retn)) {
            ops.push(Op::Retn);
        }
        self.0.insert(name.to_owned(), Arc::new(Script::assemble(name, ops)));
    }
}

impl From<std::collections::HashMap<String, Arc<Script>>> for ScriptTable {
    fn from(map: std::collections::HashMap<String, Arc<Script>>) -> Self {
        Self(map)
    }
}

impl<const N: usize> From<[(&str, Arc<Script>); N]> for ScriptTable {
    fn from(entries: [(&str, Arc<Script>); N]) -> Self {
        Self(entries.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    }
}

impl crate::scripting::events::Scripts for ScriptTable {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

/// abi_base as an item's ability reads it: every ability of AbilityType 4, the item type
/// (`ScriptBackend::GetAbilityType` 0x00719990, which `CCCreatureStats::AddAbility` 0x0071EAC0 asks for every ability,
/// an item's too).
static ITEM_ABILITY_TYPES: Tables = Tables {
    ints: &[(
        crate::tables::abi_base::ID,
        "AbilityType",
        ANY,
        crate::game::abilities::held::ITEM,
    )],
    ..Tables::NONE
};

/// The world's machine installed with [`ITEM_ABILITY_TYPES`] and no script, as the game's machine holds the tables:
/// what the party's pack hands an item's ability to its members through (`CCParty::AddItemAbilityToMembers`
/// 0x0062FA70).
pub(crate) fn install_item_ability_types(w: &mut World) {
    install_scripts(w, NoScript, Some(&ITEM_ABILITY_TYPES));
}

/// Installs `scripts` and `data` as `w`'s script machine and hands the installed scripts back.
pub(crate) fn install_scripts<S: crate::scripting::events::Scripts + Send + 'static>(
    w: &mut World,
    scripts: S,
    data: Option<&'static (dyn crate::world::game::Data + Sync)>,
) -> Arc<Installed<S>> {
    let installed = Arc::new(Installed {
        scripts: std::sync::Mutex::new(scripts),
        data,
    });
    w.set_script_host(installed.clone());
    installed
}

/// `run` with `grid` as the walk grid of the area `object` is in, the grid read back into `grid` after it: a test that
/// keeps its grid in hand between steps hands it to the world for each.
pub(crate) fn on_walk_grid<T>(
    world: &mut World,
    object: u32,
    grid: &mut crate::ai::pathfinding::grid::WalkGrid,
    run: impl FnOnce(&mut World) -> T,
) -> T {
    let area = world.place(object).expect("the object").area;
    world.set_walk_grid(
        area,
        grid.clone(),
        Arc::new(crate::world::objects::walk_patch::test_types::OneType::default()),
    );
    let out = run(world);
    *grid = world.walk_grid(area).expect("its grid").clone();
    out
}

/// `grid` made the walk grid of the area `object` is in.
pub(crate) fn give_walk_grid(world: &mut World, object: u32, grid: crate::ai::pathfinding::grid::WalkGrid) {
    let area = world.place(object).expect("the object").area;
    world.set_walk_grid(
        area,
        grid,
        Arc::new(crate::world::objects::walk_patch::test_types::OneType::default()),
    );
}

/// A property's value kind as a script passes it: a script's number as given, or a [`PropertyValue`]'s.
///
/// [`PropertyValue`]: crate::world::properties::PropertyValue
pub(crate) trait ValueKindNumber {
    fn number(self) -> i32;
}

impl ValueKindNumber for i32 {
    fn number(self) -> i32 {
        self
    }
}

impl ValueKindNumber for crate::world::properties::PropertyValue {
    fn number(self) -> i32 {
        Self::number(self)
    }
}

/// A struct of fields by label as a test gives it, for the record walkers: a template's or a save's, each whole number
/// narrowed as a read at its width narrows it, with the labels a walk asked and set noted.
#[derive(Default)]
pub(crate) struct Fields {
    /// The struct's fields: its template's labels, each with its value (none for a field the template has and nothing
    /// set yet).
    pub values:
        std::collections::BTreeMap<crate::world::state::record::Label, Option<crate::world::state::record::Value>>,
    /// The labels asked, in order.
    pub asked: std::cell::RefCell<Vec<crate::world::state::record::Label>>,
    /// The labels set, in order, with their widths.
    pub set: Vec<(crate::world::state::record::Label, crate::world::state::record::Width)>,
}

impl Fields {
    /// A struct holding `values`.
    pub(crate) fn of(
        values: impl IntoIterator<Item = (crate::world::state::record::Label, crate::world::state::record::Value)>,
    ) -> Self {
        Self {
            values: values.into_iter().map(|(l, v)| (l, Some(v))).collect(),
            ..Self::default()
        }
    }

    /// A save's struct whose template has `labels`, nothing set in it.
    pub(crate) fn template(labels: &[u32]) -> Self {
        Self {
            values: labels
                .iter()
                .map(|&l| (crate::world::state::record::Label::Number(l), None))
                .collect(),
            ..Self::default()
        }
    }
}

impl crate::world::state::record::Source for Fields {
    fn get(
        &self,
        label: crate::world::state::record::Label,
        width: crate::world::state::record::Width,
    ) -> Option<crate::world::state::record::Value> {
        use crate::world::state::record::Value;
        self.asked.borrow_mut().push(label);
        // A whole number as a read at the field's width gives it, as the file's own readers do.
        self.values.get(&label).cloned().flatten().map(|v| match v {
            Value::Int(v) => Value::Int(width.narrow(i64::from(v))),
            v => v,
        })
    }
}

impl crate::world::state::record::Sink for Fields {
    fn set(
        &mut self,
        label: crate::world::state::record::Label,
        width: crate::world::state::record::Width,
        value: &crate::world::state::record::Value,
    ) -> bool {
        let Some(slot) = self.values.get_mut(&label) else {
            return false;
        };
        *slot = Some(value.clone());
        self.set.push((label, width));
        true
    }
}

/// The world timer's millisecond ([`World::world_ms`]) at the clock's `seconds`: now's, moved by the whole milliseconds
/// from now to then.
pub(crate) fn ms_at(w: &crate::world::World, seconds: f64) -> i64 {
    w.world_ms() + ((seconds - w.clock().now) * 1000.0).round() as i64
}

/// Runs `command` with `args` arguments over `cells` (pushed last first, so the first is popped first) in `f`: how
/// the run ended and the stack it left. The single script-assembly implementation for test script calls.
pub(crate) fn call_with_functions(
    f: &mut crate::scripting::commands::Functions<'_>,
    caller: u32,
    command: u16,
    cells: &[Value],
    args: u8,
) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
    let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action { command, args });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let ran = machine.run(&script, f);
    (ran, machine.stack().to_vec())
}

/// [`call_counted`] with the tables `data` where given, the run's failure kept: how the run ended and the stack it
/// left.
pub(crate) fn call_with_data(
    w: &mut World,
    data: Option<&dyn crate::world::game::Data>,
    caller: u32,
    command: u16,
    cells: &[Value],
    args: u8,
) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = data.unwrap_or(&crate::game::NO_TABLES);
    call_with_functions(&mut f, caller, command, cells, args)
}
