//! Runs a creature's script on an event, as Paragon would, and says where it stops:
//! `cargo run -p paragon-data --example event -- bhm100cr_templar 3` (a template, the event's
//! type). The creature is made from its .utc (its EventScript, VarTable and appearance), the
//! scripts and tables are the install's.
use paragon_assets::Index;
use paragon_core::scripting::delivery::ScriptHost;
use paragon_core::scripting::events::{EventData, Queued, Scripts, dispatch};
use paragon_core::scripting::machine::Script;
use paragon_core::world::World;
use paragon_core::world::game::Data;
use paragon_core::world::state::object::ObjectType;
use paragon_data::install_data::InstallData;
use paragon_data::save::campaign::load_script;
use paragon_data::talk_tables::Talks;
use paragon_formats::template::{Template, Variable};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

struct Install {
    index: Arc<Index>,
    talks: Talks,
    cache: Mutex<HashMap<String, Option<Arc<Script>>>>,
}

impl Install {
    fn tables(&self) -> InstallData<'_> {
        InstallData::new(&self.index, Some(&self.talks))
    }
}

impl Scripts for &Install {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.cache
            .lock()
            .unwrap()
            .entry(name.to_ascii_lowercase())
            .or_insert_with_key(|key| load_script(&self.index, key).ok().map(Arc::new))
            .clone()
    }
}

// Command start and completion can deliver events synchronously between queue drains.
impl ScriptHost for Install {
    fn with(&self, run: &mut dyn FnMut(&mut dyn Scripts, &dyn Data)) {
        let mut scripts = self;
        run(&mut scripts, &self.tables());
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let template = args.get(1).map_or("bhm100cr_templar", String::as_str);
    let kind: i32 = args.get(2).and_then(|k| k.parse().ok()).unwrap_or(3);
    let game = paragon_assets::game_install();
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
    let index = Arc::new(index);
    let (talks, unread) = Talks::new(index.clone());
    if let Some(error) = unread {
        eprintln!("Unread talk tables: {error}");
    }
    let install = Arc::new(Install {
        index,
        talks,
        cache: Mutex::default(),
    });
    world.set_script_host(install.clone());
    let mut scripts = install.as_ref();
    let tables = install.tables();
    for step in 0..20 {
        world.clock_mut().now = f64::from(step) * 0.5;
        let done = dispatch(&mut world, &mut scripts, &tables);
        for line in &done.log {
            println!("log: {line}");
        }
        for (name, target, kind, result) in &done.ran {
            println!(
                "{:.1} s: {name} on event {kind} of {target}: {result:?}",
                world.clock().now
            );
        }
        if let Some(c) = world.start_next(creature, &tables).cloned() {
            println!("command: {} {:?} {:?}", c.kind, c.ints, c.floats);
            world.complete(&tables, creature, 1);
        }
    }
}
