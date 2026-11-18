//! Runs a creature's script on an event, as Paragon would, and says where it stops:
//! `cargo run -p paragon-data --example event -- bhm100cr_templar 3` (a template, the event's
//! type). The creature is made from its .utc (its EventScript, VarTable and appearance), the
//! scripts and tables are the install's.
use daolib_sys::{Creature, CreatureInt, CreatureText, Index, Ncs, TemplateVar};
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
    let utc = Creature::parse(&index.read(&format!("{template}.utc")).unwrap()).unwrap();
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
        let o = world.get_mut(creature).unwrap();
        o.script = utc.text(CreatureText::EventScript).unwrap_or_default();
        o.appearance = utc.int(CreatureInt::AppearanceType).unwrap_or(0) as i32;
        let tree = index.table_cell("apr_base.gda", o.appearance, "CombatModelTree").ok();
        let humanoid = tree.and_then(|c| c.text().map(|t| t.contains("combat_humanoid")));
        o.insert_state("humanoid", humanoid.unwrap_or(false).into());
        for (key, field) in [
            ("allegiance.group", CreatureInt::GroupId),
            ("allegiance.team", CreatureInt::TeamId),
            ("creature.profile.rank", CreatureInt::Rank),
            ("protection.plot", CreatureInt::Plot),
            ("creature.identity.gender", CreatureInt::Gender),
            ("creature.identity.race", CreatureInt::Race),
            ("creature.profile.package", CreatureInt::Package),
            ("creature.profile.package_ai", CreatureInt::PackageAI),
            ("creature.profile.combatant", CreatureInt::Combatant),
            ("protection.immortal", CreatureInt::Immortal),
        ] {
            if let Some(v) = utc.int(field) {
                o.set_word(key, v as i32);
            }
        }
        for (name, value) in utc.vars() {
            match value {
                TemplateVar::Int(v) => _ = o.locals.ints.declare(name, v),
                TemplateVar::Float(v) => _ = o.locals.floats.declare(name, v),
                TemplateVar::String(v) | TemplateVar::Resource(v) => _ = o.locals.strings.declare(name, v),
                TemplateVar::Object => {
                    _ = o
                        .locals
                        .objects
                        .declare(name, paragon_core::scripting::value::OBJECT_INVALID)
                }
            }
        }
    }
    // NAME=value arguments after the event: ints set on the creature, as an area's instance does.
    for pair in args.iter().skip(3) {
        if let Some((name, value)) = pair.split_once('=')
            && let (Some(o), Ok(v)) = (world.get_mut(creature), value.parse::<i32>())
        {
            o.locals.ints.insert(name.to_owned(), v);
        }
    }
    let mut event = EventData::new(kind);
    event.target = creature;
    event.creator = creature;
    world.queue(Queued {
        at: 0.0,
        event,
        script: None,
    });
    let mut scripts = Install(&index, HashMap::new());
    let tables = Tables(&index);
    for step in 0..20 {
        world.now = f64::from(step) * 0.5;
        let done = dispatch(&mut world, &mut scripts, Some(&tables));
        for line in &done.log {
            println!("log: {line}");
        }
        for (name, target, kind, result) in &done.ran {
            println!("{:.1} s: {name} on event {kind} of {target}: {result:?}", world.now);
        }
        if let Some(c) = world.start_next(creature, &paragon_core::game::NoTables).cloned() {
            println!("command: {} {:?} {:?}", c.kind, c.ints, c.floats);
            world.complete(creature, 1);
        }
    }
}
