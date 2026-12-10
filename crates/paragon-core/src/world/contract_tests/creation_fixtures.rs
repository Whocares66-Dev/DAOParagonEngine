//! Object templates and script-driven creation.

use super::placement_fixtures::GROUND_Z;
use super::{area, bare_world, functions, object};
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A world in explore whose area has a controlled creature, as CreateObject needs one for its area (`CREATEOBJECT`
/// 0x00669550 makes nothing without): the world and that area.
pub(super) fn creating_world() -> (World, u32) {
    let mut w = bare_world();
    let here = area(&mut w, "area");
    let hero = object(&mut w, here, ObjectType::Creature, "hero", Vec3::new(500.0, 500.0, 0.0));
    crate::game::party::selection::select(&mut functions(&mut w).game, hero, false);
    w.enter_mode(crate::gui::GameMode::Explore);
    (w, here)
}

/// A host for CreateObject: ground at 7 m everywhere, and the templates `wolf.utc` (tagged grey_wolf, script
/// wolf_core), `chest.utp` (all defaults) and `lever.utp` (tagged the_lever, script lever_script, plot 1, appearance
/// 12).
pub(super) struct Templates;

impl crate::world::game::Data for Templates {
    fn ground_height(&self, _: Vec3) -> Option<f32> {
        Some(GROUND_Z)
    }
    fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
        match resref {
            "wolf.utc" => Some(crate::world::game::ObjectTemplate {
                tag: "grey_wolf".into(),
                script: "wolf_core".into(),
                ..Default::default()
            }),
            "chest.utp" => Some(Default::default()),
            "lever.utp" => Some(crate::world::game::ObjectTemplate {
                tag: "the_lever".into(),
                script: "lever_script".into(),
                state: vec![("protection.plot", 1)],
                appearance: 12,
                ..Default::default()
            }),
            _ => None,
        }
    }
}

/// The script's object type bits CreateObject takes (script.ldf's `OBJECT_TYPE_CREATURE` 32, `OBJECT_TYPE_PLACEABLE`
/// 512, [`ObjectType::bit`]).
pub(super) const CREATURE_BIT: i32 = 32;

pub(super) const PLACEABLE_BIT: i32 = 512;

/// A location in `area` at (3, 4, 0) facing 90.
pub(super) fn spot(area: u32) -> crate::game::commands::Location {
    crate::game::commands::Location {
        area,
        position: Vec3::new(3.0, 4.0, 0.0),
        facing: 90.0,
        orientation: None,
    }
}

/// The engine's CreateObject (`CREATEOBJECT` 0x00669550 through `CCArea::CreateObject` 0x00687830) of the type bits
/// `kind` from `template` at `at`, with `script` as its event script, active or not, and `no_perm_death`, `data` the
/// host (none: every template loads with defaults); the id made, or OBJECT_INVALID.
pub(super) fn create(
    w: &mut World,
    data: Option<&dyn crate::world::game::Data>,
    made: Made<'_>,
    at: crate::game::commands::Location,
) -> u32 {
    let mut f = functions(w);
    f.game.tables = data.unwrap_or(&crate::game::NO_TABLES);
    crate::world::objects::create::create_object(
        &mut f.game,
        made.kind,
        made.template,
        at,
        made.script,
        made.active,
        made.no_perm_death,
    )
}

/// What CreateObject is asked to make: the type bits, the template, the event script, active or not, and bNoPermDeath.
#[derive(Clone, Copy, Debug)]
pub(super) struct Made<'a> {
    pub(super) kind: i32,
    pub(super) template: &'a str,
    pub(super) script: &'a str,
    pub(super) active: bool,
    pub(super) no_perm_death: i32,
}

impl<'a> Made<'a> {
    /// `template` of the type bits `kind`, active, with no script given and bNoPermDeath clear.
    pub(super) fn of(kind: i32, template: &'a str) -> Self {
        Self {
            kind,
            template,
            script: "",
            active: true,
            no_perm_death: crate::scripting::commands::NO_PERM_DEATH_CLEAR,
        }
    }
}

/// `o`'s kind, tag, event script and appearance.
pub(super) fn made_as(w: &World, o: u32) -> (ObjectType, String, String, i32) {
    let x = w.get(o).expect("the object");
    let script = w.script_state(o).expect("the object").script.clone();
    let appearance = w.model_state(o).expect("the object").appearance;
    (x.kind, x.tag.clone(), script, appearance)
}

/// The number of objects the world holds.
pub(super) fn object_count(w: &World) -> usize {
    w.ids().len()
}
