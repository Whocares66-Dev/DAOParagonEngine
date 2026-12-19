//! The app's answers to core's two conversation edges: the scripts and plots as the install's machine runs them
//! ([`Installed`]), and the install's conversations and talk tables ([`InstallFiles`]).

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::ScriptCache;
use bevy::prelude::*;
use paragon_core::conversation as rules;
use paragon_core::conversation::file::ConversationFile;
use std::sync::Arc;

/// The install's scripts and plots.
pub(crate) struct Installed<'a> {
    pub install: &'a paragon_assets::Index,
    pub cache: &'a mut ScriptCache,
    pub talks: Option<&'a Talks>,
}

/// RunScript's third argument as a conversation's two calls give it (`RunScript(script, ownerId, 1, -1)`:
/// `Conversation::RunAction` 0x007EEDC0 at 0x007EEE37 and `Conversation::RunLineConditionScript` 0x007F0420 at
/// 0x007F04FA): OBJECT_SELF counts as valid whatever the owner's id, so in a conversation of no owner too (a
/// slideshow's, owned by OBJECT_INVALID), where the id alone would say it has no self.
const SELF_VALID: bool = true;

impl rules::Scripts for Installed<'_> {
    fn run(&mut self, world: &mut paragon_core::world::World, name: &str, owner: u32) -> Result<Option<i32>, String> {
        let ran = crate::scripting::run_script_in(world, self.install, self.cache, self.talks, name, owner, SELF_VALID);
        if let Err(e) = &ran {
            warn!("conversation script {name}: {e}");
        }
        ran
    }

    fn release_look_at(
        &mut self,
        world: &mut paragon_core::world::World,
        creature: u32,
    ) -> Option<rules::scene_objects::ReleaseShown> {
        crate::scripting::with_world_functions(world, self.install, self.cache, self.talks, |f| {
            rules::scene_objects::release_look_at(&mut f.game, creature, None)
        })
    }

    fn with_game(
        &mut self,
        world: &mut paragon_core::world::World,
        rule: &mut dyn FnMut(&mut paragon_core::game::Game<'_>),
    ) {
        crate::scripting::with_world_functions(world, self.install, self.cache, self.talks, |f| rule(&mut f.game));
    }
}

/// The install's conversations (paragon-data's reading, a failure logged) and the talk tables.
pub(crate) struct InstallFiles<'a> {
    pub install: &'a paragon_assets::Index,
    pub talks: &'a Talks,
}

impl rules::Files for InstallFiles<'_> {
    fn open(&self, name: &str) -> Option<Arc<ConversationFile>> {
        paragon_data::conversations::read(self.install, name)
            .map_err(|e| warn!("{e}"))
            .ok()
    }

    fn text_empty(&self, strref: u32) -> bool {
        self.talks.text(strref).is_empty()
    }
}

/// `rule` run with a [`rules::walk::Talk`] over the app's rules' world, with the install's scripts and files and the
/// talk tables (the seam's [`crate::scripting::rules::with_scripts`]: an exclusive system's, the rules holding the
/// whole world while they run). None where a part is missing ([`crate::scripting::rules::ScriptResources::available`]).
pub(crate) fn talk<R>(world: &mut World, rule: impl FnOnce(&mut rules::walk::Talk<'_>) -> R) -> Option<R> {
    crate::scripting::rules::with_scripts(world, |world, install, cache, talks| {
        let talks = talks?;
        let mut scripts = Installed {
            install,
            cache,
            talks: Some(talks),
        };
        let files = InstallFiles { install, talks };
        Some(rule(&mut rules::walk::Talk {
            world,
            scripts: &mut scripts,
            files: &files,
        }))
    })
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::Installed;
    use crate::scripting::ScriptCache;
    use paragon_core::conversation::Scripts as _;
    use paragon_core::scripting::commands::names::GET_PC_SPEAKER;
    use paragon_core::scripting::machine::{Op, Pair, Script};
    use paragon_core::scripting::value::{OBJECT_INVALID, Value};

    /// A conversation's script runs with a valid OBJECT_SELF whoever owns the conversation (`RunScript`'s third
    /// argument 1 at 0x007EEE37 and 0x007F04FA, stored apart from the id by `RunScript` 0x00A31E70): GetPCSpeaker
    /// (0x00661870), which answers a creature in a run with a valid self alone, answers one for a conversation of no
    /// owner as for the hero's.
    #[test]
    fn a_conversations_script_has_a_valid_self_with_no_owner() {
        let install =
            paragon_assets::Index::build(&std::env::temp_dir().join("conversation_self_valid"), None, None).unwrap();
        let mut world = paragon_core::world::World::default();
        let hero = world.hero();
        // Whether GetPCSpeaker answers a creature.
        let mut cache = ScriptCache::holding(Script::assemble(
            "asks_self",
            vec![
                Op::Const(Value::Object(OBJECT_INVALID)),
                Op::Action {
                    command: GET_PC_SPEAKER,
                    args: 0,
                },
                Op::NotEqual(Pair::ObjectObject),
                Op::Retn,
            ],
        ));
        let mut scripts = Installed {
            install: &install,
            cache: &mut cache,
            talks: None,
        };
        for owner in [OBJECT_INVALID, hero] {
            assert_eq!(
                scripts.run(&mut world, "asks_self", owner),
                Ok(Some(1)),
                "owner {owner:x}"
            );
        }
    }
}
