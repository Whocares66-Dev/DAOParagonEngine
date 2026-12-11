//! Bridges core modding events and cached 2DA table reads into [`paragon_plugin`] ECS resources and messages.

use std::sync::Arc;

use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::modding::ModCoreEvents;
use paragon_core::tables::TABLE_PROPERTIES;
use paragon_core::world::game::Data;
use paragon_plugin::combat::{ClassMeta, ModTableProvider, ModTables, PropertyMeta, TABLE_RULES_CLASSES};
use paragon_plugin::hooks::{
    AreaChanged, CombatStateChanged, CommandEnded, CooldownStarted, CreatureDied, DamageDealt, DialogueLine,
    EffectApplied, EffectRemoved, GameLoaded, SpellCast,
};

use crate::conversation::dialogue::talks::Talks;
use crate::world::level::Install;

/// Owned `ModTableProvider` that serves 2DA and talk-table reads directly from `Install` + `Talks`.
struct OwnedTableProvider {
    install: Arc<Index>,
    talks: Talks,
}

impl OwnedTableProvider {
    fn reader(&self) -> paragon_data::install_data::InstallData<'_> {
        paragon_data::install_data::InstallData::new(&self.install, Some(&self.talks))
    }
}

impl Data for OwnedTableProvider {
    fn m2da_int(&self, table: i32, column: &str, row: i32, default: &str) -> Option<i32> {
        self.reader().m2da_int(table, column, row, default)
    }

    fn m2da_float(&self, table: i32, column: &str, row: i32, default: &str) -> Option<f32> {
        self.reader().m2da_float(table, column, row, default)
    }

    fn m2da_string(&self, table: i32, column: &str, row: i32, default: &str) -> Option<String> {
        self.reader().m2da_string(table, column, row, default)
    }
}

impl ModTableProvider for OwnedTableProvider {
    fn as_data(&self) -> &dyn Data {
        self
    }

    fn talk_string(&self, strref: u32) -> Option<String> {
        self.talks.string(strref)
    }

    fn property_table(&self) -> Vec<PropertyMeta> {
        let data = self.reader();
        let mut out = Vec::new();
        for row in 0..128 {
            let name_ref = data.m2da_int(TABLE_PROPERTIES, "NameStrID", row, "");
            let stat_name = data.m2da_string(TABLE_PROPERTIES, "Stat", row, "");
            if name_ref.is_none() && stat_name.is_none() {
                continue;
            }
            let label = name_ref
                .and_then(|r| u32::try_from(r).ok())
                .filter(|&r| r > 0)
                .and_then(|r| self.talks.string(r))
                .filter(|s| !s.is_empty())
                .or(stat_name)
                .unwrap_or_default();
            if label.is_empty() {
                continue;
            }
            let precision = data.m2da_int(TABLE_PROPERTIES, "Precision", row, "").unwrap_or(0);
            let ui_mapping = data.m2da_int(TABLE_PROPERTIES, "UIMapping", row, "").unwrap_or(0);
            out.push(PropertyMeta {
                id: row,
                label,
                precision,
                ui_mapping,
            });
        }
        out
    }

    fn class_table(&self) -> Vec<ClassMeta> {
        let data = self.reader();
        let mut out = Vec::new();
        for row in 0..64 {
            let name_ref = data.m2da_int(TABLE_RULES_CLASSES, "NameStrRef", row, "");
            let fallback_label = data.m2da_string(TABLE_RULES_CLASSES, "Label", row, "");
            if name_ref.is_none() && fallback_label.is_none() {
                continue;
            }
            let name = name_ref
                .and_then(|r| u32::try_from(r).ok())
                .filter(|&r| r > 0)
                .and_then(|r| self.talks.string(r))
                .filter(|s| !s.is_empty())
                .or(fallback_label)
                .unwrap_or_default();
            let base_class = data.m2da_int(TABLE_RULES_CLASSES, "BaseClass", row, "").unwrap_or(0);
            let starting_ability = data
                .m2da_int(TABLE_RULES_CLASSES, "StartingAbility1", row, "")
                .unwrap_or(0);
            let icon = data
                .m2da_string(TABLE_RULES_CLASSES, "Icon", row, "")
                .unwrap_or_default();
            if !name.is_empty() || starting_ability > 0 {
                out.push(ClassMeta {
                    id: row,
                    name,
                    base_class,
                    starting_ability,
                    icon,
                });
            }
        }
        out
    }
}

/// Ensures [`ModTables`] is installed once `Install` & `Talks` exist.
pub(super) fn sync_providers(
    install: Option<Res<Install>>,
    talks: Option<Res<Talks>>,
    mut mod_tables: ResMut<ModTables>,
    mut installed: Local<bool>,
) {
    if *installed {
        return;
    }
    let (Some(install), Some(talks)) = (install, talks) else {
        return;
    };
    *mod_tables = ModTables::new(Arc::new(OwnedTableProvider {
        install: install.0.clone(),
        talks: talks.clone(),
    }));
    *installed = true;
}

/// Bevy message writers for all bridged [`ModCoreEvents`] channels.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct CoreEventWriters<'w> {
    cmd_ended: MessageWriter<'w, CommandEnded>,
    cd_started: MessageWriter<'w, CooldownStarted>,
    damage_dealt: MessageWriter<'w, DamageDealt>,
    spell_cast: MessageWriter<'w, SpellCast>,
    effect_applied: MessageWriter<'w, EffectApplied>,
    effect_removed: MessageWriter<'w, EffectRemoved>,
    creature_died: MessageWriter<'w, CreatureDied>,
    game_loaded: MessageWriter<'w, GameLoaded>,
}

/// Drains [`ModCoreEvents`] before [`paragon_plugin::ModStage::PreWorldTick`].
pub(super) fn drain_pre_tick_core_events(events: Option<ResMut<ModCoreEvents>>, writers: CoreEventWriters) {
    drain_core_events(events, writers);
}

/// Drains [`ModCoreEvents`] after [`paragon_plugin::ModStage::WorldTick`] and before
/// [`paragon_plugin::ModStage::PostWorldTick`].
pub(super) fn drain_post_tick_core_events(events: Option<ResMut<ModCoreEvents>>, writers: CoreEventWriters) {
    drain_core_events(events, writers);
}

/// Drains [`ModCoreEvents`] from `paragon-core` into typed Bevy messages for mods.
fn drain_core_events(events: Option<ResMut<ModCoreEvents>>, mut writers: CoreEventWriters) {
    let Some(mut events) = events else {
        return;
    };
    for rec in events.take_command_ended() {
        writers.cmd_ended.write(CommandEnded::from(rec));
    }
    for rec in events.take_cooldown_set() {
        writers.cd_started.write(CooldownStarted::from(rec));
    }
    for rec in events.take_damage_dealt() {
        writers.damage_dealt.write(DamageDealt::from(rec));
    }
    for rec in events.take_spell_cast() {
        writers.spell_cast.write(SpellCast::from(rec));
    }
    for rec in events.take_effect_applied() {
        writers.effect_applied.write(EffectApplied::from(rec));
    }
    for rec in events.take_effect_removed() {
        writers.effect_removed.write(EffectRemoved::from(rec));
    }
    for rec in events.take_creature_died() {
        writers.creature_died.write(CreatureDied::from(rec));
    }
    if events.take_game_loaded() {
        writers.game_loaded.write(GameLoaded);
    }
}

/// Emits high-level state-transition messages ([`AreaChanged`], [`CombatStateChanged`], [`DialogueLine`])
/// observed from Paragon's live ECS state.
#[expect(
    clippy::too_many_arguments,
    reason = "observes area, combat, and dialogue transitions"
)]
pub(super) fn emit_world_state_events(
    hero: Option<Res<paragon_core::world::ActiveHero>>,
    objects: Option<Res<paragon_core::world::state::object_table::Objects>>,
    places: Query<&paragon_core::world::state::object::place::Place>,
    base_objects: Query<&paragon_core::world::state::object::Object>,
    mode: Option<Res<State<paragon_core::gui::GameMode>>>,
    dialogue: Option<Res<crate::conversation::dialogue::Dialogue>>,
    talks: Option<Res<Talks>>,
    mut area_changed: MessageWriter<AreaChanged>,
    mut combat_changed: MessageWriter<CombatStateChanged>,
    mut dialogue_line: MessageWriter<DialogueLine>,
    mut last_area: Local<Option<u32>>,
    mut last_combat: Local<Option<bool>>,
    mut last_line: Local<Option<(u32, u32)>>,
) {
    if let (Some(hero), Some(objects)) = (hero, objects)
        && let Some(entity) = objects.entity(hero.0)
        && let Ok(place) = places.get(entity)
        && place.area != 0
        && *last_area != Some(place.area)
    {
        let area_tag = objects
            .entity(place.area)
            .and_then(|ae| base_objects.get(ae).ok())
            .map_or_default(|o| o.tag.clone());
        area_changed.write(AreaChanged {
            previous_area: *last_area,
            area: place.area,
            area_tag,
        });
        *last_area = Some(place.area);
    }

    if let Some(mode) = mode {
        let in_combat = *mode.get() == paragon_core::gui::GameMode::Combat;
        if *last_combat != Some(in_combat) {
            if last_combat.is_some() {
                combat_changed.write(CombatStateChanged { in_combat });
            }
            *last_combat = Some(in_combat);
        }
    }

    if let Some(dialogue) = dialogue {
        if let (Some(speaker), Some(line), Some(file)) =
            (dialogue.speaker(), dialogue.mode.shown_line(), dialogue.mode.file())
        {
            let current = (speaker, line);
            if *last_line != Some(current) {
                let text = file
                    .line(line)
                    .and_then(|npc| talks.as_deref().and_then(|t| t.string(npc.text)))
                    .unwrap_or_default();
                dialogue_line.write(DialogueLine { speaker, text });
                *last_line = Some(current);
            }
        } else if last_line.is_some() {
            *last_line = None;
        }
    }
}
