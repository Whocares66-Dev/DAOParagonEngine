use super::ScriptsReady;
use crate::conversation::dialogue::talks::Talks;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use bevy::ecs::change_detection::Tick;
use bevy::prelude::*;
use paragon_core::gui::full_screen::Screen;
use paragon_data::tables::Tables;

/// The level-up's list of a type for a creature, made by paragon-core's `ability_chains` (the one rule of what it has
/// and can learn) and served under `CharGenCreature.Stats`. The handlers' `GetCreatureById` (0x005D58C0) is called at
/// 0x007180A0 (`GameModeGUI::HandleMessage_FindAbilityChainsMessage` 0x00718090) and at 0x0071945F (`GameModeCharGen`'s
/// 0x00719450).
pub(in crate::ui::gui) fn make_chains(
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
    creature: u32,
    kind: i32,
    mode: i32,
) {
    // 0x007180A9 / 0x00719466: an id that is no creature makes no list and leaves the served ones.
    let Some(entries) = crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
        paragon_core::gui::chains::handle_message_find_ability_chains_message(&mut f.game, creature, kind, mode)
    }) else {
        return;
    };
    let views = entries
        .into_iter()
        .map(|entry| {
            let cell = |column: &str| {
                install
                    .worksheet_cell(1, entry.id, column)
                    .ok()
                    .and_then(|c| c.number())
                    .map(|n| n as f32)
            };
            let mut columns = std::collections::HashMap::new();
            for (name, column) in [
                ("AbilityType", "AbilityType"),
                ("Conditions", "Conditions"),
                ("ConditionMode", "Condition_Mode"),
                ("Cooldown", "Cooldown"),
                ("Cost", "Cost"),
                ("CostUpkeep", "CostUpkeep"),
                ("PrereqLevel", "PrereqLevel"),
                ("PrereqAttributeID", "PrereqAttribute"),
                ("PrereqAttributeValue", "PrereqAttValue"),
                ("Speed", "Speed"),
                ("NameStrRef", "NameStrRef"),
                ("DescStrRef", "DescStrRef"),
                ("TooltipStrRef", "ToolTipStrRef"),
            ] {
                if let Some(v) = cell(column) {
                    columns.insert(name, v);
                }
            }
            let requires_combat_training = columns.get("AbilityType").is_some_and(|&t| t as i32 == 1)
                && install
                    .worksheet_cell(111, entry.gui_type, "CombatTraining")
                    .ok()
                    .and_then(|c| c.number())
                    .is_some_and(|n| n as i32 != 0);
            columns.insert("RequiresCombatTraining", f32::from(u8::from(requires_combat_training)));
            let name = install
                .worksheet_cell(1, entry.id, "Label")
                .ok()
                .and_then(|c| c.text().map(str::to_owned))
                .unwrap_or_default();
            paragon_core::gui::tree::ChainView { entry, name, columns }
        })
        .collect::<Vec<_>>();
    debug!(
        "level-up: {} abilities of type {kind} listed for {creature} (mode {mode})",
        views.len()
    );
    tree.lock().chains_found(kind, views);
}

/// The skills' or the spells' list for a creature, made now where that screen is up (gui_abilities.rs).
pub(super) fn abilities_chains(
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
    creature: u32,
) {
    let kind = {
        let t = tree.lock();
        match t.full_screens.base() {
            Screen::Skills => 3,
            Screen::SpellsTalents => match t.members.iter().find(|m| m.id == creature) {
                Some(m) if m.class_has_mana => 2,
                Some(_) => 1,
                None => return,
            },
            _ => return,
        }
    };
    make_chains(
        tree,
        world,
        install,
        cache,
        talks,
        creature,
        kind,
        paragon_core::gui::panels::abilities::SPELLBOOK,
    );
}

/// Snapshot of the creature's chain-relevant ECS state, tracked via Bevy change detection so idle frames while
/// LevelUp/Skills/SpellsTalents are open never queue an exclusive world command.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui::gui) struct ChainVersion {
    creature: u32,
    kind: Option<i32>,
    abilities: Option<Tick>,
    properties: Option<Tick>,
    replaced: u32,
}

/// While the level-up screen is up its three lists are kept for the creature (the engine answers `FindAbilityChains` as
/// the message is sent, before the movie's next statement reads the list, which a message taken a frame later cannot
/// do): made again when the creature's abilities, level or attributes change. The skills' and the spells' screen
/// likewise, for the creature selected, in the book's mode (gui_abilities.rs).
pub(in crate::ui::gui) fn levelup_chains(
    tree: Option<Res<SharedTree>>,
    objects: Option<Res<paragon_core::world::state::object_table::Objects>>,
    abilities: Query<Option<Ref<paragon_core::game::abilities::held::Abilities>>>,
    properties: Query<Option<Ref<paragon_core::world::properties::set::CreatureProperties>>>,
    replaced: Option<Res<rules::RulesReplaced>>,
    scripts: ScriptsReady,
    mut was_open: Local<bool>,
    mut last: Local<Option<ChainVersion>>,
    mut commands: Commands,
) {
    let Some(tree) = tree else { return };
    let selected = {
        let t = tree.lock();
        if t.up(Screen::LevelUp) {
            Some((t.levelup, None))
        } else {
            paragon_core::gui::panels::abilities::kind_of_selected(&t).map(|(creature, kind)| (creature, Some(kind)))
        }
    };
    let reopened = selected.is_some() && !*was_open;
    *was_open = selected.is_some();
    let Some((creature, kind)) = selected else {
        return;
    };
    if reopened {
        *last = None;
    }
    if !scripts.is_ready() {
        return;
    }
    let entity = objects.as_deref().and_then(|o| o.entity(creature));
    let now = ChainVersion {
        creature,
        kind,
        abilities: entity
            .and_then(|e| abilities.get(e).ok().flatten())
            .map(|r| r.last_changed()),
        properties: entity
            .and_then(|e| properties.get(e).ok().flatten())
            .map(|r| r.last_changed()),
        replaced: replaced.as_deref().map_or(0, |r| r.0),
    };
    if *last == Some(now) {
        return;
    }
    *last = Some(now);
    let tree = tree.clone();
    commands.queue(move |world: &mut World| {
        let (mode, kinds) = if kind.is_some() {
            (paragon_core::gui::panels::abilities::SPELLBOOK, kind.as_slice())
        } else {
            (2, &[1, 2, 3][..])
        };
        rules::with_scripts(world, |world, install, cache, talks| {
            let Some(talks) = talks else { return };
            for &kind in kinds {
                make_chains(&tree, world, install, cache, talks, creature, kind, mode);
            }
        });
    });
}
