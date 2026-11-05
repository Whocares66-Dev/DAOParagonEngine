//! An area's load as rules on plain data (issue #392), moved out of the app's world/area.rs and level.rs's `spawn_area`: how an
//! area's VarTables and instance fields become the script world's locals and states, and how the area, its triggers, waypoints and
//! stores become objects of the script world. The app reads the files (`.are`, templates), draws what is placed and applies a
//! save's overlay; this is the script world's side of it.

use crate::vm::events::{EventData, Queued};
use crate::world::{Locals, ObjectType, World};

/// A VarTable text's type for a resource (`GetLocalResource`'s); any other is a string's (3).
pub const RESOURCE_TEXT: u8 = 12;

/// An area file's or instance's VarTable laid over locals: ints, floats, strings and resources, each over what the locals have.
/// `texts` are (name, type, text).
pub fn set_vars(locals: &mut Locals, ints: &[(String, i64)], floats: &[(String, f32)], texts: &[(String, u8, String)]) {
    for (name, value) in ints {
        locals.ints.insert(name.clone(), *value as i32);
    }
    for (name, value) in floats {
        locals.floats.insert(name.clone(), *value);
    }
    for (name, kind, value) in texts {
        if *kind == RESOURCE_TEXT {
            locals.resources.insert(name.clone(), value.clone());
        } else {
            locals.strings.insert(name.clone(), value.clone());
        }
    }
}

/// The area object's variables as the area is made with them, before a save's are laid over: the `.are`'s whole VarTable
/// (AREA_PARTY_CAMP, PARTY_PICKER_ENABLED, ...) and AREA_ID (its row of areadata.gda, which the engine reads when the area loads,
/// 0x00688340).
pub fn declared_locals(
    ints: &[(String, i64)],
    floats: &[(String, f32)],
    texts: &[(String, u8, String)],
    area_id: Option<i32>,
) -> Locals {
    let mut l = Locals::default();
    set_vars(&mut l, ints, floats, texts);
    if let Some(n) = area_id {
        l.ints.insert("AREA_ID".into(), n);
    }
    l
}

/// An instance's own fields in an `.are`, those the engine reads over its template's (`instance_state`).
#[derive(Clone, Copy, Debug, Default)]
pub struct InstanceValues {
    pub treasure_category: Option<i32>,
    pub pick_lock: Option<i32>,
    pub trap_detection: Option<i32>,
    pub trap_disarm: Option<i32>,
    pub is_selectable: Option<bool>,
    pub useable: Option<bool>,
    pub team: Option<i32>,
    pub rank: Option<i32>,
}

/// An instance's own fields as script states, those it has alone, to be set over its template's (#275). The engine loads the
/// template, then runs the object's field reader over the .are instance (a placeable: 0x0074EFE0 loads the .utp through slot +0x1C0
/// at 0x0074F0BE, then CCPlaceable::ReadFields 0x00750370 through slot +0x5C with flag 2 at 0x0074F0FA; a creature:
/// CCCreature::ReadFields 0x006C06F0), each field read with the current value as its default (0x00A37050), so a field the instance
/// has replaces the template's and one it lacks leaves it. The states are the getters' (objects.rs FIELDS and creature.rs STATES):
/// PickLock getter 157's, TrapDetection 411's and TrapDisarm 413's, TreasureCategory a placeable's 817's and a creature's 315's,
/// IsSelectable the interactive flag (SetObjectInteractive, getter 677), Useable a placeable's interactive flag (the same), TeamId
/// and Rank GetTeam's (807) and GetCreatureRank's (183). InteractRadius and Trackable have no reader in Paragon yet.
pub fn instance_state(f: &InstanceValues) -> Vec<(&'static str, i32)> {
    [
        ("treasure_category", f.treasure_category),
        ("pick_lock_level", f.pick_lock),
        ("trap_detection_difficulty", f.trap_detection),
        ("trap_disarm_difficulty", f.trap_disarm),
        ("interactive", f.is_selectable.map(i32::from)),
        ("interactive", f.useable.map(i32::from)),
        ("team", f.team),
        ("rank", f.rank),
    ]
    .into_iter()
    .filter_map(|(key, value)| value.map(|v| (key, v)))
    .collect()
}

/// An object an area places has a template and a tag, each standing for the other where it has none: (template, tag).
pub fn names(template: &str, tag: &str) -> (String, String) {
    (
        if template.is_empty() { tag } else { template }.to_owned(),
        if tag.is_empty() { template } else { tag }.to_owned(),
    )
}

/// What a creature's script, state and VarTable a template gives (a placed object's, then its instance's over it).
pub struct TemplateLocals {
    pub script: String,
    pub locals: Locals,
}

/// The area as an object of the script world: under the id a save gave it, its script, and the file's whole VarTable as its locals
/// (also kept as `declared_vars`, what the file declared before a save's variables go over them). The caller applies what the save
/// tree kept of the area object (its variables and effects) over these.
pub fn add_area_object(world: &mut World, saved_id: Option<u32>, tag: &str, script: &str, declared: Locals) -> u32 {
    let module = world.module();
    let id = world.add_as(saved_id, ObjectType::Area, tag, tag, module, [0.0; 3]);
    if let Some(a) = world.get_mut(id) {
        a.script = script.to_owned();
        a.locals = declared.clone();
    }
    world.declared_vars.insert(id, declared);
    id
}

/// The hero is in the area, which becomes the current list the scripts' GetObjectByTag searches (`World::by_tag`).
pub fn enter_area(world: &mut World, area_object: u32) {
    let hero = world.hero();
    if let Some(h) = world.get_mut(hero) {
        h.area = area_object;
    }
    world.enter(area_object);
}

/// The module's load, as the engine raises it (lib-agent-2, 0x00605430): MODULE_LOAD (20) and, for a new game, MODULE_START (19),
/// queued to the module; a saved game's load sends MODULE_LOAD alone (DAOLib dev/LOAD_EVENTS.md).
pub fn send_module_events(world: &mut World, from_save: bool) {
    let module = world.module();
    let kinds: &[i32] = if from_save { &[20] } else { &[20, 19] };
    for &kind in kinds {
        let mut e = EventData::new(kind);
        e.target = module;
        e.creator = module;
        let at = world.now;
        world.queue(Queued {
            at,
            event: e,
            script: None,
        });
    }
}

/// Whether the module's own load events are due as an area is shown: once, with the first area, and not while the start menu holds
/// the module unloaded (the engine's pregame mode: New Game's `LoadModule` sends them).
pub fn module_events_due(sent: bool, held: bool) -> bool {
    !sent && !held
}

/// A trigger an area places (a template's, or a music region), as an object of the area: with no SPAWN if a save restored it
/// (`World::mark_spawned`, its first-entry flag set), its script and locals from its template (a `.utt`) where it has one, else its
/// region's script, and its own VarTable over them (`vars`).
pub struct TriggerObject<'a> {
    pub saved_id: Option<u32>,
    pub restored: bool,
    pub tag: &'a str,
    pub template: &'a str,
    pub at: [f32; 3],
    pub active: bool,
    pub template_locals: Option<TemplateLocals>,
    pub region_script: &'a str,
}

/// Makes the trigger an object under the area object; returns its id.
pub fn add_trigger(world: &mut World, area_object: u32, t: TriggerObject, vars: impl FnOnce(&mut Locals)) -> u32 {
    let id = world.add_as(t.saved_id, ObjectType::Trigger, t.tag, t.template, area_object, t.at);
    // An object restored from a save sends no SPAWN (its first-entry flag set: World::mark_spawned).
    if !t.restored {
        world.add_to_area(id);
    } else {
        world.mark_spawned(id);
    }
    if let Some(o) = world.get_mut(id) {
        o.active = t.active;
        match t.template_locals {
            Some(tt) => {
                o.script = tt.script;
                o.locals = tt.locals;
            }
            None => o.script = t.region_script.to_owned(),
        }
        vars(&mut o.locals);
    }
    id
}

/// A waypoint of the area as an object the scripts find by tag (a transition's destination, a patrol's): its facing in degrees.
/// The caller sets its map note (CCWayPoint load, exe 0x007C4522) and applies what a save kept of it.
pub fn add_waypoint(
    world: &mut World,
    area_object: u32,
    saved_id: Option<u32>,
    tag: &str,
    template: &str,
    at: [f32; 3],
    active: bool,
    facing: f32,
) -> u32 {
    let id = world.add_as(saved_id, ObjectType::Waypoint, tag, template, area_object, at);
    if let Some(o) = world.get_mut(id) {
        o.active = active;
        o.facing = facing;
    }
    id
}

/// A store of the area as an object the merchants' plots find by tag (`store_` and the merchant's), with its template's script and
/// variables where it has them, active as the area has it, and its own VarTable over them. A store reads no ObjectID from a save: it
/// gets a new id at each load (SAVES.md). The caller gives it its mark-up, mark-down and stock.
pub fn add_store(
    world: &mut World,
    area_object: u32,
    tag: &str,
    template: &str,
    at: [f32; 3],
    active: bool,
    template_locals: Option<TemplateLocals>,
    vars: impl FnOnce(&mut Locals),
) -> u32 {
    let id = world.add_as(None, ObjectType::Store, tag, template, area_object, at);
    if let Some(tt) = template_locals
        && let Some(o) = world.get_mut(id)
    {
        o.script = tt.script;
        o.locals = tt.locals;
        o.active = active;
        vars(&mut o.locals);
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vartable_lays_over_the_locals_with_resources_apart_from_strings() {
        let mut l = Locals::default();
        l.ints.insert("A".into(), 1);
        set_vars(
            &mut l,
            &[("A".into(), 5), ("B".into(), 2)],
            &[("F".into(), 1.5)],
            &[
                ("S".into(), 3, "text".into()),
                ("R".into(), RESOURCE_TEXT, "res".into()),
            ],
        );
        assert_eq!((l.ints["A"], l.ints["B"], l.floats["F"]), (5, 2, 1.5));
        assert_eq!((l.strings["S"].as_str(), l.resources["R"].as_str()), ("text", "res"));
        assert!(!l.strings.contains_key("R") && !l.resources.contains_key("S"));
    }

    #[test]
    fn the_area_declares_its_id_with_its_vartable() {
        let l = declared_locals(&[("AREA_PARTY_CAMP".into(), 1)], &[], &[], Some(54));
        assert_eq!((l.ints["AREA_PARTY_CAMP"], l.ints["AREA_ID"]), (1, 54));
        assert!(!declared_locals(&[], &[], &[], None).ints.contains_key("AREA_ID"));
    }

    #[test]
    fn an_instance_gives_only_the_fields_it_has() {
        assert!(instance_state(&InstanceValues::default()).is_empty());
        let f = InstanceValues {
            pick_lock: Some(30),
            useable: Some(false),
            team: Some(4),
            ..InstanceValues::default()
        };
        assert_eq!(
            instance_state(&f),
            vec![("pick_lock_level", 30), ("interactive", 0), ("team", 4)]
        );
    }

    #[test]
    fn a_template_and_a_tag_stand_for_each_other() {
        assert_eq!(names("", "wp"), ("wp".to_owned(), "wp".to_owned()));
        assert_eq!(names("utc", ""), ("utc".to_owned(), "utc".to_owned()));
        assert_eq!(names("utc", "tag"), ("utc".to_owned(), "tag".to_owned()));
    }

    #[test]
    fn the_module_events_are_due_once_and_not_while_held() {
        assert!(module_events_due(false, false));
        assert!(!module_events_due(true, false));
        assert!(!module_events_due(false, true));
    }

    #[test]
    fn a_new_games_module_load_queues_load_and_start_and_a_saves_load_alone() {
        let mut world = World::default();
        send_module_events(&mut world, false);
        let both = (world.has_queued(20), world.has_queued(19));
        let mut world = World::default();
        send_module_events(&mut world, true);
        assert_eq!(both, (true, true));
        assert_eq!((world.has_queued(20), world.has_queued(19)), (true, false));
    }

    #[test]
    fn the_area_object_keeps_what_the_file_declared() {
        let mut world = World::default();
        let declared = declared_locals(&[("X".into(), 7)], &[], &[], Some(1));
        let id = add_area_object(&mut world, None, "area", "script", declared);
        enter_area(&mut world, id);
        assert_eq!(world.get(id).unwrap().script, "script");
        assert_eq!(world.declared_vars[&id].ints["X"], 7);
        assert_eq!(world.get(world.hero()).unwrap().area, id);
    }
}
