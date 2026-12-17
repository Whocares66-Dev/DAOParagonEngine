//! Access to the rules in the app's Bevy world. Systems can query objects and resources directly. Core operations
//! that span the world use [`rules`] and [`rules_mut`]. [`with_scripts`] and [`with_game`] supply the install,
//! shared script cache, and talk tables.
//! [`rules_into`] installs the initial world, and [`unload_module`] replaces it on a load or a new game.

use super::{ScriptCache, with_world_functions};
use crate::conversation::dialogue::talks::Talks;
use crate::creature::character::HeroMorphs;
use bevy::prelude::*;
use paragon_core::world::ActiveModule;

/// Whether the app holds a rules' world (a test's app may have none).
pub(crate) fn has_rules(world: &World) -> bool {
    world.contains_resource::<ActiveModule>()
}

/// The resources required by GUI and dialogue scripts, including the talk tables.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct ScriptResources<'w> {
    _module: Res<'w, ActiveModule>,
    _install: Res<'w, crate::world::level::Install>,
    _cache: Res<'w, ScriptCache>,
    #[cfg_attr(not(feature = "gui"), expect(dead_code))] // Only GUI navigation reads the field.
    pub(crate) talks: Res<'w, Talks>,
}

impl ScriptResources<'_> {
    pub(crate) fn available(world: &World) -> bool {
        has_rules(world)
            && world.contains_resource::<crate::world::level::Install>()
            && world.contains_resource::<ScriptCache>()
            && world.contains_resource::<Talks>()
    }
}

/// Core's world, read: for a system that takes `&World` and calls core's rules over it.
pub(crate) fn rules(world: &World) -> &paragon_core::world::World {
    paragon_core::world::World::from_ecs(world)
}

/// Core's world, to change it from an exclusive system.
pub(crate) fn rules_mut(world: &mut World) -> &mut paragon_core::world::World {
    paragon_core::world::World::from_ecs_mut(world)
}

/// `world` made the app's rules' world, in place of the one it held (core's `World::move_into`): its objects and state
/// moved in, the app's own entities and resources kept.
pub(crate) fn rules_into(app: &mut World, mut world: paragon_core::world::World) {
    transfer_hero_morph(app, &mut world);
    world.move_into(app);
    replaced(app);
}

/// Part of `CClientExoApp::UnloadModule` (0x005D6A50): core's `World::unload_module` over the app's rules' world, `made`
/// the next module's world in place of the one the app held (a load, a new game), the process's own kept, and the
/// replacement counted.
pub(crate) fn unload_module(app: &mut World, mut made: paragon_core::world::World) {
    transfer_hero_morph(app, &mut made);
    rules_mut(app).unload_module(made);
    // ScriptDelivery came from the prepared world. Party placement needs the installed tables
    // for collision and effect reapplication before the next frame's ensure_script_host.
    super::refresh_script_host_now(app);
    replaced(app);
}

/// Core only moves its own resources. Take the saved head from the incoming world before core consumes it.
/// A fresh game has no saved head and must leave the creation paperdoll free of the previous hero's face (#301).
fn transfer_hero_morph(app: &mut World, incoming: &mut paragon_core::world::World) {
    let saved = incoming.ecs_mut().remove_resource::<HeroMorphs>().unwrap_or_default();
    app.get_resource_or_init::<HeroMorphs>().load_saved_head(saved);
}

/// How many times the app's rules' world has been replaced ([`rules_into`], [`unload_module`]), wrapping: a reader that
/// keeps what the rules told past a frame (the effects' orders waiting for a level drawn, `take_effect_orders`) lets it
/// go when this changes, as the replace let the old world's untaken messages go (core's `told::replace`).
#[derive(Resource, Default, Debug)]
pub(crate) struct RulesReplaced(pub(crate) u32);

/// [`RulesReplaced`] counted (put in where the app has none yet).
fn replaced(app: &mut World) {
    let mut count = app.get_resource_or_init::<RulesReplaced>();
    count.0 = count.0.wrapping_add(1);
}

/// Call core with the install, shared script cache and available talk tables. The install, cache and rules are required.
pub(crate) fn with_scripts<T>(
    world: &mut World,
    call: impl FnOnce(&mut paragon_core::world::World, &paragon_assets::Index, &mut ScriptCache, Option<&Talks>) -> T,
) -> Option<T> {
    if !has_rules(world) {
        return None;
    }
    let install = crate::world::level::Install::of(world)?;
    // A clone of the cache shares its scripts: what the call reads is kept for the next.
    let mut cache = world.get_resource::<ScriptCache>()?.clone();
    let talks = world.get_resource::<Talks>().cloned();
    Some(call(rules_mut(world), &install, &mut cache, talks.as_ref()))
}

/// Core's script functions over the rules' world with the install's scripts and data, for one call ([`with_scripts`]'s
/// parts): what the scripts print, logged.
pub(crate) fn with_game<T>(
    world: &mut World,
    call: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>) -> T,
) -> Option<T> {
    with_scripts(world, |rules, install, cache, talks| {
        with_world_functions(rules, install, cache, talks, call)
    })
}

/// `call` over a game of the rules' world with the game's tables and no scripts, for an exclusive system calling a rule
/// that reads them inside the call (an object's activation or show applies its effects again, `CCObject::SetActive`
/// 0x00698CD0, `SetVisible` 0x0069A950): the install's tables where the app has the install, else those of the machine
/// installed in the rules' world (none in a test's app).
pub(crate) fn with_tables<T>(world: &mut World, call: impl FnOnce(&mut paragon_core::game::Game<'_>) -> T) -> T {
    let install = crate::world::level::Install::of(world);
    let rules = rules_mut(world);
    match install {
        Some(install) => super::install_data::with_install_data(rules, &install, |f| call(&mut f.game)),
        None => rules.with_installed_tables(|f| call(f)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved_hero(bytes: &[u8]) -> paragon_core::world::World {
        let mut world = paragon_core::world::World::default();
        world
            .ecs_mut()
            .get_resource_or_init::<HeroMorphs>()
            .embed_morph(bytes.to_vec());
        world
    }

    #[test]
    fn rules_into_installs_the_saved_hero_morph_at_startup() {
        let mut app = World::new();
        rules_into(&mut app, saved_hero(b"saved head"));
        assert_eq!(app.resource::<HeroMorphs>().hero_morph_bytes(), b"saved head");
    }

    #[test]
    fn unload_module_replaces_the_hero_and_keeps_the_composed_name_counter() {
        let mut app = World::new();
        rules_into(&mut app, saved_hero(b"first"));
        let compose = |app: &mut World| {
            let mut morphs = app.resource_mut::<HeroMorphs>();
            let morph = paragon_assets::Morph {
                parts: vec!["face".into()],
                tints: Vec::new(),
                meshes: Vec::new(),
                bones: Vec::new(),
                parameters: Vec::new(),
            };
            morphs.make_head(Some((morph, b"working head".to_vec())));
            morphs.made_head()
        };
        assert_eq!(compose(&mut app).as_deref(), Some("Head_Morph0"));

        unload_module(&mut app, saved_hero(b"second"));
        let loaded = app.resource::<HeroMorphs>();
        assert_eq!(loaded.hero_morph_bytes(), b"second");
        assert!(loaded.made_head().is_none());
        assert_eq!(compose(&mut app).as_deref(), Some("Head_Morph1"));

        unload_module(&mut app, paragon_core::world::World::default());
        let fresh = app.resource::<HeroMorphs>();
        assert!(fresh.hero_morph_bytes().is_empty());
        assert!(fresh.made_head().is_none());
        assert_eq!(compose(&mut app).as_deref(), Some("Head_Morph2"));
    }

    #[test]
    fn module_replacement_has_installed_tables_before_the_next_frame() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = World::new();
        rules_into(&mut app, paragon_core::world::World::default());
        app.insert_resource(crate::world::level::Install(install));
        app.init_resource::<ScriptCache>();
        crate::scripting::refresh_script_host_now(&mut app);

        unload_module(&mut app, paragon_core::world::World::default());

        assert!(rules_mut(&mut app).with_installed_tables(|game| game.tables.has_install()));
    }

    /// Fixture: the time the call sets.
    const SET_AT: f64 = 5.0;

    /// A script call made through the seam shall change the app's own rules' world, with the install's tables, whether
    /// or not the talk tables are loaded, and leave the talk tables in the world after; with no install none is made.
    #[test]
    fn with_game_calls_on_the_apps_rules_with_or_without_the_talk_tables() {
        let mut app = App::new();
        rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_resource::<ScriptCache>();
        assert!(with_game(app.world_mut(), |_| ()).is_none(), "no install: no call");
        let Some(install) = crate::test_support::install() else {
            return;
        };
        app.insert_resource(crate::world::level::Install(install));
        let tables = with_game(app.world_mut(), |f| {
            f.game.world.clock_mut().now = SET_AT;
            f.game.tables.has_install()
        });
        assert_eq!(tables, Some(true));
        assert_eq!(rules(app.world()).clock().now, SET_AT);
        app.init_resource::<Talks>();
        let tables = with_game(app.world_mut(), |f| {
            f.game.world.clock_mut().now = 2.0 * SET_AT;
            f.game.tables.has_install()
        });
        assert_eq!(tables, Some(true));
        assert_eq!(rules(app.world()).clock().now, 2.0 * SET_AT);
        assert!(app.world().contains_resource::<Talks>());
    }
}
