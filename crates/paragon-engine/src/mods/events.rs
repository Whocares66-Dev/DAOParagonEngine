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

/// Rebind the provider when the campaign index or talk-table resource is replaced.
pub(super) fn sync_providers(
    install: Option<Res<Install>>,
    talks: Option<Res<Talks>>,
    mut mod_tables: ResMut<ModTables>,
) {
    let (Some(install), Some(talks)) = (install, talks) else {
        return;
    };
    if !install.is_changed() && !talks.is_changed() && mod_tables.data().is_some() {
        return;
    }
    *mod_tables = ModTables::new(Arc::new(OwnedTableProvider {
        install: install.0.clone(),
        talks: talks.clone(),
    }));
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

#[test]
fn mod_tables_follow_replaced_campaign_install() {
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec as Field, Writer};
    use std::fs;

    let root = std::env::temp_dir().join(format!("paragon-mod-provider-{}", std::process::id()));
    let campaign = |name: &str, value| {
        let game = root.join(name);
        let tables = game.join("packages/core/data/talktables");
        fs::create_dir_all(&tables).unwrap();
        fs::write(
            tables.join("core_en-us.tlk"),
            paragon_formats::tlk::encode(&[(42, Some(name))]),
        )
        .unwrap();
        let index = Index::build_for_campaign(&game, None, None, name).unwrap();
        let mut gda = Writer::new("G2DA", "V0.2");
        let column = gda.add_template(
            "colm",
            &[Field::scalar(10001, Type::U32), Field::scalar(10999, Type::U8)],
        );
        let row = gda.add_template(
            "rows",
            &[Field::scalar(10005, Type::S32), Field::scalar(10006, Type::S32)],
        );
        let top = gda.root(
            "gtop",
            &[
                Field::of_struct(10002, column, LIST),
                Field::of_struct(10003, row, LIST),
            ],
        );
        for (col, label) in gda.structs(top, 10002, 2).into_iter().zip(["ID", "Value"]) {
            gda.u32(col, 10001, paragon_formats::gda::hash(label));
            gda.u8(col, 10999, 1);
        }
        let probe = gda.structs(top, 10003, 1)[0];
        gda.i32(probe, 10005, 0);
        gda.i32(probe, 10006, value);
        index.add_virtual_file("fixture", "probe.gda", gda.save());
        Arc::new(index)
    };

    let mut app = App::new();
    let first = campaign("Single Player", 11);
    let talks = Talks::new(first.clone());
    app.init_resource::<ModTables>()
        .insert_resource(Install(first))
        .insert_resource(talks.clone())
        .add_systems(Update, sync_providers);
    let check = |app: &App, name: &str, value| {
        let tables = app.world().resource::<ModTables>();
        assert_eq!(tables.talk_string(42).as_deref(), Some(name));
        assert_eq!(tables.data().unwrap().m2da_int(-1, "Value", 0, "probe"), Some(value));
    };
    app.update();
    check(&app, "Single Player", 11);
    let next = campaign("DAO_PRC_EP_1", 22);
    app.insert_resource(Install(next.clone()));
    talks.reload(next);
    app.update();
    fs::remove_dir_all(root).unwrap();
    check(&app, "DAO_PRC_EP_1", 22);
}
