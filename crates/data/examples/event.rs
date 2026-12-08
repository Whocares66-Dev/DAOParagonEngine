//! Runs a creature's script on an event, as Paragon would, and says where it stops:
//! `cargo run -p paragon-data --example event -- bhm100cr_templar 3` (a template, the event's
//! type). The creature is made from its .utc (its EventScript, VarTable and appearance), the
//! scripts and tables are the install's.
use paragon_assets::{Index, Ncs};
use paragon_core::scripting::decode::Fields;
use paragon_core::scripting::decode::op_of;
use paragon_core::scripting::events::EventData;
use paragon_core::scripting::events::Queued;
use paragon_core::scripting::events::Scripts;
use paragon_core::scripting::events::dispatch;
use paragon_core::scripting::machine::Instruction;
use paragon_core::scripting::machine::Script;
use paragon_core::world::World;
use paragon_core::world::game::Data;
use paragon_core::world::state::object::ObjectType;
use paragon_data::tables::Tables as _;
use paragon_formats::template::{Template, Variable};
use std::collections::HashMap;
use std::sync::Arc;

struct Install<'a>(&'a Index, HashMap<String, Option<Arc<Script>>>);

impl Scripts for Install<'_> {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        let key = name.to_ascii_lowercase();
        if let Some(s) = self.1.get(&key) {
            return s.clone();
        }
        let ncs = self.0.read(&format!("{key}.ncs")).and_then(|b| Ncs::parse(&b)).ok();
        let script = ncs.and_then(|n| {
            n.code
                .iter()
                .map(|i| {
                    op_of(&Fields {
                        opcode: i.opcode,
                        kind: i.kind,
                        value: i.value,
                        second: i.second,
                        third: i.third,
                        real: i.real,
                        text: &i.text,
                    })
                    .map(|op| Instruction { offset: i.offset, op })
                })
                .collect::<Result<Vec<_>, _>>()
                .ok()
        });
        let made = script.map(|code| Arc::new(Script::new(key.clone(), code)));
        self.1.insert(key, made.clone());
        made
    }
}

struct Tables<'a>(&'a Index);

impl Data for Tables<'_> {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        self.0
            .worksheet_cell(table, row, column)
            .ok()?
            .number()
            .map(|n| n as i32)
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        self.0
            .worksheet_cell(table, row, column)
            .ok()?
            .number()
            .map(|n| n as f32)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        self.0
            .worksheet_cell(table, row, column)
            .ok()?
            .text()
            .map(str::to_owned)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let template = args.get(1).map_or("bhm100cr_templar", String::as_str);
    let kind: i32 = args.get(2).and_then(|k| k.parse().ok()).unwrap_or(3);
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let bytes = index.read(&format!("{template}.utc")).unwrap();
    let file = Template::parse(&bytes).unwrap();
    let utc = file.creature();
    let look = utc.appearance_data();
    let mut world = World::default();
    let area = world.add(
        ObjectType::Area,
        "area",
        "area",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let creature = world.add(
        ObjectType::Creature,
        template,
        template,
        area,
        paragon_core::math::Vec3::ZERO,
    );
    {
        world.model_state_mut(creature).unwrap().appearance = look
            .as_ref()
            .and_then(paragon_formats::template::AppearanceData::appearance_type)
            .unwrap_or(0);
        let byte = |v: Option<u8>| v.map(i32::from);
        for (key, value) in [
            ("allegiance.group", utc.group_id().map(|v| v as i32)),
            ("allegiance.team", utc.team_id()),
            ("creature.profile.rank", utc.rank()),
            ("protection.plot", byte(utc.plot())),
            (
                "creature.identity.gender",
                byte(
                    look.as_ref()
                        .and_then(paragon_formats::template::AppearanceData::gender),
                ),
            ),
            ("creature.identity.race", utc.race()),
            ("creature.profile.package", utc.package()),
            ("creature.profile.package_ai", utc.package_ai()),
            ("creature.profile.combatant", utc.combatant()),
            ("protection.immortal", byte(utc.immortal())),
        ] {
            if let Some(v) = value {
                world.set_object_field(creature, key, paragon_core::world::state::record::Value::Int(v));
            }
        }
        let s = world.script_state_mut(creature).unwrap();
        s.script = utc.event_script().unwrap_or_default();
        for (name, value) in utc.var_table().iter().filter_map(|e| Some((e.name()?, e.value()?))) {
            match value {
                Variable::Int(v) => _ = s.locals.ints.declare(name, v),
                Variable::Float(v) => _ = s.locals.floats.declare(name, v),
                Variable::String(v) | Variable::Resource(v) => _ = s.locals.strings.declare(name, v),
                Variable::Object => {
                    _ = s
                        .locals
                        .objects
                        .declare(name, paragon_core::scripting::value::OBJECT_INVALID);
                }
                Variable::Other(_) => {}
            }
        }
    }
    // NAME=value arguments after the event: ints set on the creature, as an area's instance does.
    for pair in args.iter().skip(3) {
        if let Some((name, value)) = pair.split_once('=')
            && let (Some(o), Ok(v)) = (world.script_state_mut(creature), value.parse::<i32>())
        {
            o.locals.ints.insert(name.to_owned(), v);
        }
    }
    let mut event = EventData::new(kind);
    event.target = creature;
    event.creator = creature;
    world.queue(Queued {
        at: world.world_ms(),
        event,
        script: None,
    });
    let mut scripts = Install(&index, HashMap::new());
    let tables = Tables(&index);
    for step in 0..20 {
        world.clock_mut().now = f64::from(step) * 0.5;
        let done = dispatch(&mut world, &mut scripts, Some(&tables));
        for line in &done.log {
            println!("log: {line}");
        }
        for (name, target, kind, result) in &done.ran {
            println!(
                "{:.1} s: {name} on event {kind} of {target}: {result:?}",
                world.clock().now
            );
        }
        if let Some(c) = world.start_next(creature, &paragon_core::game::NoTables).cloned() {
            println!("command: {} {:?} {:?}", c.kind, c.ints, c.floats);
            world.complete(&paragon_core::game::NoTables, creature, 1);
        }
    }
}
