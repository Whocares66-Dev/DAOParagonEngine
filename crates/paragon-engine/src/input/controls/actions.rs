//! Primary actions on objects under the cursor.

use bevy::prelude::*;

/// What the core's action rules ask of the app (`paragon_core::gui::explore_actions::ActionHost`): the install's game
/// data, and which creatures have a conversation (the dialogue marks).
pub struct ClickHost<'a> {
    data: crate::scripting::install_data::InstallData<'a>,
    talkers: std::borrow::Cow<'a, [u32]>,
}

impl<'a> ClickHost<'a> {
    pub fn new(install: &'a paragon_assets::Index, talkers: Vec<u32>) -> Self {
        Self {
            data: crate::scripting::install_data::InstallData::new(install, None),
            talkers: talkers.into(),
        }
    }
}

impl paragon_core::gui::explore_actions::ActionHost for ClickHost<'_> {
    fn data(&self) -> Option<&dyn paragon_core::world::game::Data> {
        Some(&self.data)
    }

    fn has_conversation(&self, creature: u32) -> bool {
        self.talkers.contains(&creature)
    }
}

/// The act button's release on an object (`PerformPrimaryActionOnTargetUnderCursor` 0x007132B0 → 0x00712830), the
/// core's rules (core `gui/explore_actions.rs`): the kind the object offers, carried out by the selected members, the
/// orders' events run at once on the scripts ([`crate::scripting::with_world_functions`]).
pub(crate) fn act_on(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    target: u32,
    talkers: Vec<u32>,
) {
    let host = ClickHost::new(install, talkers);
    let kind = paragon_core::gui::explore_actions::get_primary_action_kind(world, &host, target);
    info!(
        "primary action {kind} on {}",
        world.get(target).map_or("?", |o| o.tag.as_str())
    );
    crate::scripting::with_world_functions(world, install, cache, talks, |f| {
        paragon_core::gui::explore_actions::perform_action_on_target(f, target, kind, false);
    });
}

/// The primary click's kind for a creature (0x0070CAD0, ID 16224): the core's [`paragon_core::primary_kind`], with
/// `has_dialog` the target's conversation.
pub fn creature_kind(
    w: &paragon_core::world::World,
    install: &paragon_assets::Index,
    target: u32,
    has_dialog: bool,
) -> i32 {
    let talker = [target];
    let host = ClickHost {
        data: crate::scripting::install_data::InstallData::new(install, None),
        talkers: std::borrow::Cow::Borrowed(if has_dialog { &talker } else { &[] }),
    };
    paragon_core::gui::explore_actions::get_primary_action_kind(w, &host, target)
}
