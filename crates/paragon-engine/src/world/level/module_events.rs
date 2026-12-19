//! The module's load events, sent once on the arrival in its first area.

use bevy::prelude::*;

/// Whether the module's own load events (MODULE_LOAD, MODULE_START) have been sent: once, with
/// the first area; an area entered later sends only its own.
#[derive(Resource, Default)]
pub struct ModuleLoaded {
    pub sent: bool,
    /// The start menu is up and no module is loaded yet (the engine's pregame mode): the events wait for New Game's
    /// `LoadModule` (gui.rs), which sends them with [`send_module_events`].
    pub held: bool,
}

impl ModuleLoaded {
    /// Save restoration already sent MODULE_LOAD and ran MODULE_GETCHARSTAGE before it read the party
    /// (`CCModule::Load` 0x00605430). The first area must not run the module scripts again.
    pub(crate) const RESTORED: Self = Self {
        sent: true,
        held: false,
    };
}

/// Supply the installed script machine to [`paragon_core::world::area::send_module_events`].
pub fn send_module_events(
    world: &mut paragon_core::world::World,
    from_save: bool,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
) {
    // Step 8 (`GameModeLoading::UpdateGameLoad` 0x006C7B7C): a new game sets male gender before `CCModule::Load`;
    // a save load set the saved hero's gender in `world_from_save_running` before reading module state.
    if !from_save && let Some(talks) = talks {
        talks.set_gender(false);
    }
    // `CCModule::Load` (0x00605430) calls `LoadCampaignCif` (0x00604E30), which runs field `17105` client scripts
    // after declaring module variables and before queueing MODULE_LOAD / MODULE_START or running MODULE_GETCHARSTAGE.
    if world.module_lists().client_scripts().next().is_some() {
        crate::scripting::with_world_functions(world, install, cache, talks, |f| {
            paragon_core::world::area::run_client_scripts(f);
        });
    }
    paragon_core::world::area::send_module_events(world, from_save, |world, module, stage| {
        crate::scripting::with_world_functions(world, install, cache, talks, |f| {
            f.run_event_script(module, stage); // CALL 0x005FEB00 at 0x0060576E
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::scripting::commands::names::{
        GET_LOCAL_INT, GET_MODULE, IS_OBJECT_VALID, SET_LOCAL_INT, SET_LOCAL_OBJECT,
    };
    use paragon_core::scripting::value::OBJECT_INVALID;
    use paragon_core::world::World;
    use paragon_core::world::state::object::ObjectType;

    fn ncs_program(body: &[u8]) -> Vec<u8> {
        let total = u32::try_from(13 + body.len()).expect("script length");
        let mut out = Vec::with_capacity(total as usize);
        out.extend_from_slice(b"NCS V1.0B");
        out.extend_from_slice(&total.to_be_bytes());
        out.extend_from_slice(body);
        out
    }

    fn push_int(code: &mut Vec<u8>, value: i32) {
        code.extend_from_slice(&[0x04, 0x03]);
        code.extend_from_slice(&value.to_be_bytes());
    }

    fn push_str(code: &mut Vec<u8>, text: &str) {
        code.extend_from_slice(&[0x04, 0x05]);
        code.extend_from_slice(&(u16::try_from(text.len()).expect("len")).to_be_bytes());
        code.extend_from_slice(text.as_bytes());
    }

    fn push_self(code: &mut Vec<u8>) {
        code.extend_from_slice(&[0x04, 0x06, 0x00, 0x00, 0x00, 0x00]);
    }

    fn push_action(code: &mut Vec<u8>, command: u16, args: u8) {
        code.extend_from_slice(&[0x05, 0x00]);
        code.extend_from_slice(&command.to_be_bytes());
        code.push(args);
    }

    /// Builds a client script that reads `seq` from the module, increments it, writes `order_key = seq`,
    /// `valid_key = IsObjectValid(OBJECT_SELF)`, and `self_key = OBJECT_SELF` on the module.
    fn recorder_ncs(order_key: &str, valid_key: &str, self_key: &str) -> Vec<u8> {
        let mut code = Vec::new();
        // next = GetLocalInt(GetModule(), "seq") + 1
        push_str(&mut code, "seq");
        push_action(&mut code, GET_MODULE, 0);
        push_action(&mut code, GET_LOCAL_INT, 2);
        push_int(&mut code, 1);
        code.extend_from_slice(&[0x14, 0x20]); // ADD II
        // SetLocalInt(GetModule(), "seq", next) — copy top of stack before storing
        code.extend_from_slice(&[0x03, 0x01]); // CPTOPSP -4, 4
        code.extend_from_slice(&(-4i32).to_be_bytes());
        code.extend_from_slice(&4u16.to_be_bytes());
        push_str(&mut code, "seq");
        push_action(&mut code, GET_MODULE, 0);
        push_action(&mut code, SET_LOCAL_INT, 3);
        // SetLocalInt(GetModule(), order_key, next)
        push_str(&mut code, order_key);
        push_action(&mut code, GET_MODULE, 0);
        push_action(&mut code, SET_LOCAL_INT, 3);
        // SetLocalInt(GetModule(), valid_key, IsObjectValid(OBJECT_SELF))
        push_self(&mut code);
        push_action(&mut code, IS_OBJECT_VALID, 1);
        push_str(&mut code, valid_key);
        push_action(&mut code, GET_MODULE, 0);
        push_action(&mut code, SET_LOCAL_INT, 3);
        // SetLocalObject(GetModule(), self_key, OBJECT_SELF)
        push_self(&mut code);
        push_str(&mut code, self_key);
        push_action(&mut code, GET_MODULE, 0);
        push_action(&mut code, SET_LOCAL_OBJECT, 3);
        code.extend_from_slice(&[0x20, 0x00]); // RETN
        ncs_program(&code)
    }

    fn declare_module_vars(world: &mut World) {
        let locals = &mut world.script_state_mut(world.module()).expect("module state").locals;
        for name in [
            "seq",
            "camp_order",
            "camp_valid",
            "ext_order",
            "ext_valid",
            "stage_order",
        ] {
            locals.ints.declare(name.to_owned(), 0);
        }
        for name in ["camp_self", "ext_self", "stage_self"] {
            locals.objects.declare(name.to_owned(), OBJECT_INVALID);
        }
    }

    /// `CCModule::LoadCampaignCif` (`0x00604E30`) -> `CClientExoApp::RunScriptOnControlledCreature` (`0x005D6B50`):
    /// runs campaign `17105` then each add-in `17105` after module variables are declared and before
    /// `MODULE_GETCHARSTAGE`, passing the controlled creature as valid `OBJECT_SELF` when in an area and invalid self
    /// when no creature is controlled or when the controlled creature has no area.
    #[test]
    fn client_scripts_run_in_order_on_controlled_creature_before_char_stage() {
        let root = std::env::temp_dir().join(format!("paragon-module-client-scripts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let install = paragon_assets::Index::build(&root, None, None).unwrap();
        install.add_virtual_file(
            "test",
            "camp_client.ncs",
            recorder_ncs("camp_order", "camp_valid", "camp_self"),
        );
        install.add_virtual_file(
            "test",
            "ext_client.ncs",
            recorder_ncs("ext_order", "ext_valid", "ext_self"),
        );
        install.add_virtual_file(
            "test",
            "mod_event.ncs",
            recorder_ncs("stage_order", "ext_valid", "stage_self"),
        );

        // Case 1: controlled creature in an area -> valid OBJECT_SELF == controlled creature.
        let mut world = World::default();
        let module = world.module();
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "a", "a", module, Default::default());
        world.place_mut(hero).unwrap().area = area;
        paragon_core::game::party::selection::set_selection(&mut world, hero, false);
        assert_eq!(
            paragon_core::game::party::selection::controlled(world.party_state()),
            hero
        );
        declare_module_vars(&mut world);
        world.script_state_mut(module).unwrap().script = "mod_event".into();
        world.module_lists_mut().client_script = "camp_client".into();
        world.module_lists_mut().add_in_client_scripts = vec!["ext_client".into()];

        let cache = crate::scripting::ScriptCache::default();
        send_module_events(&mut world, false, &install, &cache, None);
        let locals = &world.script_state(module).unwrap().locals;
        assert_eq!(locals.ints.get("camp_order"), Some(&1));
        assert_eq!(locals.ints.get("ext_order"), Some(&2));
        assert_eq!(locals.ints.get("stage_order"), Some(&3));
        assert_eq!(locals.ints.get("camp_valid"), Some(&1));
        assert_eq!(locals.objects.get("camp_self"), Some(&hero));
        assert_eq!(locals.objects.get("ext_self"), Some(&hero));

        // Case 2: controlled creature has no area -> `RunScriptOnControlledCreature` sets `selfValid = 0`.
        let mut no_area = World::default();
        let module = no_area.module();
        let hero = no_area.hero();
        paragon_core::game::party::selection::set_selection(&mut no_area, hero, false);
        assert_eq!(
            paragon_core::game::party::selection::controlled(no_area.party_state()),
            hero
        );
        declare_module_vars(&mut no_area);
        no_area.module_lists_mut().client_script = "camp_client".into();
        send_module_events(&mut no_area, false, &install, &cache, None);
        let locals = &no_area.script_state(module).unwrap().locals;
        assert_eq!(locals.ints.get("camp_order"), Some(&1));
        assert_eq!(locals.ints.get("camp_valid"), Some(&0));
        assert_eq!(locals.objects.get("camp_self"), Some(&OBJECT_INVALID));

        // Case 3: nobody controlled -> `OBJECT_INVALID` with `selfValid = 0`.
        let mut nobody = World::default();
        let module = nobody.module();
        let hero = nobody.hero();
        nobody.destroy(hero);
        declare_module_vars(&mut nobody);
        nobody.module_lists_mut().client_script = "camp_client".into();
        send_module_events(&mut nobody, false, &install, &cache, None);
        let locals = &nobody.script_state(module).unwrap().locals;
        assert_eq!(locals.ints.get("camp_order"), Some(&1));
        assert_eq!(locals.ints.get("camp_valid"), Some(&0));
        assert_eq!(locals.objects.get("camp_self"), Some(&OBJECT_INVALID));
    }
}
