//! Runs a creature's script on an event, as Paragon would, and says where it stops:
//! `cargo run -p paragon-script --example event -- bhm100cr_templar 3` (a template, the event's
//! type). The creature is made from its .utc (its EventScript, VarTable and appearance), the
//! scripts and tables are the install's.
use daolib_sys::{Gff3, Index, Ncs};
use paragon_script::{
    Data, EventData, Fields, Instruction, ObjectType, Queued, Script, Scripts, World, dispatch, op_of,
};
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
    let utc = Gff3::parse(&index.read(&format!("{template}.utc")).unwrap()).unwrap();
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "area", "area", world.module(), [0.0; 3]);
    let creature = world.add(ObjectType::Creature, template, template, area, [0.0; 3]);
    {
        let o = world.get_mut(creature).unwrap();
        o.script = utc.text("EventScript").unwrap_or_default();
        o.appearance = utc.int("Appearance Data/Appearance_Type").unwrap_or(0) as i32;
        let model_type = index.table_cell("apr_base.gda", o.appearance, "ModelType").ok();
        let humanoid = model_type.and_then(|c| c.text().map(|t| t.to_ascii_lowercase().starts_with('p')));
        o.state.insert("humanoid", humanoid.unwrap_or(false).into());
        for (key, field) in [
            ("group", "GroupId"),
            ("team", "TeamId"),
            ("rank", "Rank"),
            ("plot", "Plot"),
            ("gender", "Appearance Data/Gender"),
            ("race", "Race"),
            ("package", "Package"),
            ("package_ai", "PackageAI"),
            ("combatant", "Combatant"),
            ("immortal", "Immortal"),
        ] {
            if let Some(v) = utc.int(field) {
                o.state.insert(key, v as i32);
            }
        }
        for i in 0..utc.count("VarTable") {
            let Some(name) = utc.text(&format!("VarTable[{i}]/Name")) else {
                continue;
            };
            let value = format!("VarTable[{i}]/Value");
            match utc.int(&format!("VarTable[{i}]/Type")) {
                Some(1) => _ = o.locals.ints.insert(name, utc.int(&value).unwrap_or(0) as i32),
                Some(2) => _ = o.locals.floats.insert(name, utc.float(&value).unwrap_or(0.0) as f32),
                Some(3 | 12) => _ = o.locals.strings.insert(name, utc.text(&value).unwrap_or_default()),
                _ => {}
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
        if let Some(c) = world.start_next(creature).cloned() {
            println!("command: {} {:?} {:?}", c.kind, c.ints, c.floats);
            world.complete(creature, 1);
        }
    }
}
