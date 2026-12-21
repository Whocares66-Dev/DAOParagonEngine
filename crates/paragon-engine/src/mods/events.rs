//! Bridges core modding events and cached 2DA table reads into [`paragon_plugin`] ECS resources and messages.

use std::sync::Arc;

use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::modding::ModCoreEvents;
use paragon_core::tables::TABLE_PROPERTIES;
use paragon_core::world::game::Data;
use paragon_data::tables::Tables;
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
    crate::scripting::install_data::forward_tables!(reader());
}

impl ModTableProvider for OwnedTableProvider {
    fn as_data(&self) -> &dyn Data {
        self
    }

    fn talk_string(&self, strref: u32) -> Option<String> {
        self.talks.string(strref)
    }

    fn worksheet_rows(&self, table: i32) -> Vec<i32> {
        self.install.worksheet_rows(table).unwrap_or_default()
    }

    fn property_table(&self) -> Vec<PropertyMeta> {
        let data = self.reader();
        let mut out = Vec::new();
        for row in self.install.worksheet_rows(TABLE_PROPERTIES).unwrap_or_default() {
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
        for row in self.install.worksheet_rows(TABLE_RULES_CLASSES).unwrap_or_default() {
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

/// Emits high-level state-transition messages ([`AreaChanged`], [`CombatStateChanged`], [`DialogueLine`]), each on
/// the event that makes it, not on a value seen to differ:
/// - [`AreaChanged`] when an area is shown (`AreaToShow` is inserted at each area transition and each load, a load of
///   the same area included), once the hero stands in it, with the area shown before (reset to `None` when
///   [`crate::scripting::rules::RulesReplaced`] changes across a load or module replacement);
/// - [`CombatStateChanged`] at each switch of the game mode into or out of combat (`StateTransitionEvent<GameMode>`,
///   core's switch as published), not at the first mode;
/// - [`DialogueLine`] at each line the dialogue mode shows (`ShowLine` bumps the line's presentation), the same line
///   shown again included.
#[expect(
    clippy::too_many_arguments,
    reason = "observes area, combat, and dialogue transitions"
)]
pub(super) fn emit_world_state_events(
    hero: Option<Res<paragon_core::world::ActiveHero>>,
    objects: Option<Res<paragon_core::world::state::object_table::Objects>>,
    places: Query<&paragon_core::world::state::object::place::Place>,
    base_objects: Query<&paragon_core::world::state::object::Object>,
    (area_shown, rules_replaced, switches): (
        Option<Res<crate::world::level::AreaToShow>>,
        Option<Res<crate::scripting::rules::RulesReplaced>>,
        Option<MessageReader<StateTransitionEvent<paragon_core::gui::GameMode>>>,
    ),
    dialogue: Option<Res<crate::conversation::dialogue::Dialogue>>,
    talks: Option<Res<Talks>>,
    (mut area_changed, mut combat_changed, mut dialogue_line): (
        MessageWriter<AreaChanged>,
        MessageWriter<CombatStateChanged>,
        MessageWriter<DialogueLine>,
    ),
    (mut last_area, mut last_rules, mut area_pending, mut last_line): (
        Local<Option<u32>>,
        Local<Option<u32>>,
        Local<bool>,
        Local<Option<paragon_core::conversation::dialogue_mode::LinePresentation>>,
    ),
) {
    let rules_generation = rules_replaced.as_deref().map(|r| r.0);
    if *last_rules != rules_generation {
        *last_rules = rules_generation;
        *last_area = None;
    }
    if area_shown.is_some_and(|a| a.is_changed()) {
        *area_pending = true;
    }
    if *area_pending
        && let (Some(hero), Some(objects)) = (hero, objects)
        && let Some(entity) = objects.entity(hero.0)
        && let Ok(place) = places.get(entity)
        && place.area != 0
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
        *area_pending = false;
    }

    for switch in switches
        .into_iter()
        .flat_map(|mut s| s.read().copied().collect::<Vec<_>>())
    {
        let (Some(exited), Some(entered)) = (switch.exited, switch.entered) else {
            continue;
        };
        let in_combat = entered == paragon_core::gui::GameMode::Combat;
        if (exited == paragon_core::gui::GameMode::Combat) != in_combat {
            combat_changed.write(CombatStateChanged { in_combat });
        }
    }

    if let Some(dialogue) = dialogue {
        let shown = dialogue.mode.presentation();
        if let (Some(presentation), Some(speaker), Some(_), Some(_)) = (
            shown,
            dialogue.speaker(),
            dialogue.mode.shown_line(),
            dialogue.mode.file(),
        ) && *last_line != Some(presentation)
        {
            let text = talks.as_deref().map_or_else(
                || dialogue.mode.npc_text().1.unwrap_or_default().to_owned(),
                |t| t.npc_text(&dialogue.mode),
            );
            dialogue_line.write(DialogueLine { speaker, text });
        }
        *last_line = shown;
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
        let data = tables.data().unwrap();
        assert_eq!(data.string(42).as_deref(), Some(name));
        assert_eq!(data.m2da_rows(-1, "probe"), Some(1));
        assert_eq!(data.m2da_row_id(-1, 0, "probe"), Some(0));
        assert_eq!(data.m2da_cell_is_float(-1, "Value", 0, "probe"), Some(false));
        assert_eq!(data.m2da_int(-1, "Value", 0, "probe"), Some(value));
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

/// An area shown is an [`AreaChanged`] each time, the same area shown again by a load included; a switch into or out
/// of combat is a [`CombatStateChanged`] each time, and a forced re-entry of a mode is none.
#[test]
fn world_state_events_follow_the_shows_and_the_switches() {
    use paragon_core::game_modes::game_mode_controller::GameModeController;
    use paragon_core::gui::GameMode;
    use paragon_core::world::state::object::ObjectType;
    let mut world = paragon_core::world::World::default();
    let area = world.add(
        ObjectType::Area,
        "a",
        "a",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let hero = world.hero();
    world.put_in_area(hero, area);
    let mut app = App::new();
    world.move_into(app.world_mut());
    app.add_plugins(crate::modes::ModesPlugin)
        .add_message::<AreaChanged>()
        .add_message::<CombatStateChanged>()
        .add_message::<DialogueLine>()
        .add_systems(Update, emit_world_state_events);
    let areas = |app: &mut App| {
        app.world_mut()
            .resource_mut::<Messages<AreaChanged>>()
            .drain()
            .map(|a| (a.previous_area, a.area))
            .collect::<Vec<_>>()
    };
    let combats = |app: &mut App| {
        app.world_mut()
            .resource_mut::<Messages<CombatStateChanged>>()
            .drain()
            .map(|c| c.in_combat)
            .collect::<Vec<_>>()
    };
    app.update();
    assert!(areas(&mut app).is_empty(), "no area shown yet");
    for (shown, previous) in [
        ("the area shown", None),
        ("the same area shown again by a load", Some(area)),
    ] {
        app.insert_resource(crate::world::level::AreaToShow(None));
        app.update();
        assert_eq!(areas(&mut app), [(previous, area)], "{shown}");
        app.update();
        assert!(areas(&mut app).is_empty(), "{shown}: once");
    }
    combats(&mut app);
    for (mode, told) in [
        (GameMode::Combat, vec![true]),
        (GameMode::Combat, vec![]),
        (GameMode::Explore, vec![false]),
    ] {
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_game_mode(mode, true, None);
        crate::modes::update_for_test(app.world_mut());
        app.update();
        assert_eq!(combats(&mut app), told, "{mode:?}");
    }
}

/// `OwnedTableProvider` iterates the merged worksheet's actual row IDs (`worksheet_rows`) rather than fixed `0..128`
/// / `0..64` ranges so Awakening specialization classes (`20000..`) and sparse DLC/mod property rows are visible.
#[test]
fn owned_table_provider_reads_sparse_dlc_rows_beyond_fixed_bounds() {
    use paragon_formats::gda::{Cell, hash};
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec as Field, Writer};

    fn make_gda(names: &[&str], rows: &[&[Cell]]) -> Vec<u8> {
        let mut table = Writer::new("G2DA", "V0.2");
        let column = table.add_template(
            "colm",
            &[Field::scalar(10001, Type::U32), Field::scalar(10999, Type::U8)],
        );
        let kind = |cell: &Cell| match cell {
            Cell::Text(_) => (Type::String, 0),
            Cell::Int(_) => (Type::S32, 1),
            Cell::Float(_) => (Type::F32, 2),
        };
        let fields: Vec<_> = rows[0]
            .iter()
            .enumerate()
            .map(|(i, c)| Field::scalar(10005 + i as u32, kind(c).0))
            .collect();
        let row = table.add_template("rows", &fields);
        let root = table.root(
            "gtop",
            &[
                Field::of_struct(10002, column, LIST),
                Field::of_struct(10003, row, LIST),
            ],
        );
        for (i, col) in table.structs(root, 10002, names.len()).into_iter().enumerate() {
            table.u32(col, 10001, hash(names[i]));
            table.u8(col, 10999, kind(&rows[0][i]).1);
        }
        for (at, cells) in table.structs(root, 10003, rows.len()).into_iter().zip(rows) {
            for (field, cell) in fields.iter().zip(*cells) {
                match cell {
                    Cell::Int(n) => table.i32(at, field.label, *n as i32),
                    Cell::Float(n) => table.f32(at, field.label, *n as f32),
                    Cell::Text(s) => table.string(at, field.label, s),
                }
            }
        }
        table.save()
    }

    let dir = std::env::temp_dir().join(format!("paragon-mod-sparse-{}", std::process::id()));
    let index = Arc::new(Index::build(&dir, None, None).unwrap());
    index.add_virtual_file(
        "base",
        "m2da_base.gda",
        make_gda(
            &["ID", "Worksheet"],
            &[
                &[Cell::Int(i64::from(TABLE_PROPERTIES)), Cell::Text("properties".into())],
                &[Cell::Int(i64::from(TABLE_RULES_CLASSES)), Cell::Text("cla_data".into())],
            ],
        ),
    );
    index.add_virtual_file(
        "base",
        "properties.gda",
        make_gda(
            &["ID", "NameStrID", "Stat", "Precision", "UIMapping"],
            &[&[
                Cell::Int(250),
                Cell::Int(0),
                Cell::Text("MOD_CUSTOM_STAT".into()),
                Cell::Int(2),
                Cell::Int(1),
            ]],
        ),
    );
    index.add_virtual_file(
        "base",
        "cla_data.gda",
        make_gda(
            &["ID", "NameStrRef", "Label", "BaseClass", "StartingAbility1", "Icon"],
            &[&[
                Cell::Int(20_001),
                Cell::Int(0),
                Cell::Text("GUARDIAN".into()),
                Cell::Int(1),
                Cell::Int(999),
                Cell::Text("ico_guardian".into()),
            ]],
        ),
    );
    let provider = OwnedTableProvider {
        talks: Talks::new(index.clone()),
        install: index,
    };
    let props = provider.property_table();
    assert_eq!(props.len(), 1);
    assert_eq!((props[0].id, props[0].label.as_str()), (250, "MOD_CUSTOM_STAT"));

    let classes = provider.class_table();
    assert_eq!(classes.len(), 1);
    assert_eq!((classes[0].id, classes[0].name.as_str()), (20_001, "GUARDIAN"));
}

/// Inline dialogue text (`Talks::npc_text`) reaches mods via [`DialogueLine`], and bumping
/// [`crate::scripting::rules::RulesReplaced`] resets `last_area` so [`AreaChanged::previous_area`]
/// is `None` after a load.
#[test]
fn dialogue_line_emits_inline_text_and_rules_replaced_resets_previous_area() {
    use paragon_core::conversation::ambient::AmbientDialogs;
    use paragon_core::conversation::file::{ConversationFile, FileLine};
    use paragon_core::conversation::walk::Talk;
    use paragon_core::gui::ConversationRequest;
    use paragon_core::scripting::value::OBJECT_INVALID;
    use paragon_core::world::state::object::ObjectType;

    struct SingleFile(Arc<ConversationFile>);
    impl paragon_core::conversation::Files for SingleFile {
        fn open(&self, _: &str) -> Option<Arc<ConversationFile>> {
            Some(Arc::clone(&self.0))
        }

        fn text_empty(&self, _: u32) -> bool {
            false
        }
    }

    let mut rules = paragon_core::world::World::default();
    let area = rules.add(
        ObjectType::Area,
        "a",
        "a",
        rules.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let speaker = rules.add(ObjectType::Creature, "npc", "npc", area, paragon_core::math::Vec3::ZERO);
    let hero = rules.hero();
    rules.put_in_area(hero, area);

    let file = SingleFile(Arc::new(ConversationFile {
        name: "inline_dlg".into(),
        starts: vec![0],
        lines: vec![Some(FileLine {
            text: u32::MAX,
            inline_text: Some("Inline mod greeting".into()),
            no_vo_in_game: true,
            ..FileLine::default()
        })],
        ..ConversationFile::default()
    }));
    let install = crate::test_support::empty_install();
    let mut cache = crate::scripting::ScriptCache::default();
    let talks = Talks::default();
    let mut scripts = crate::conversation::dialogue::rules_host::Installed {
        install: &install,
        cache: &mut cache,
        talks: Some(&talks),
    };
    let mut talk = Talk {
        world: &mut rules,
        scripts: &mut scripts,
        files: &file,
    };
    let mut barks = AmbientDialogs::default();
    let mut dialogue = crate::conversation::dialogue::Dialogue::default();
    assert!(dialogue.mode.accept(
        &mut talk,
        &mut barks,
        ConversationRequest {
            owner: speaker,
            other: OBJECT_INVALID,
            file: "inline_dlg".into(),
            tag: "npc".into(),
            forced: false,
        },
        None,
    ));
    dialogue.mode.enter(&mut talk, &mut barks);

    let mut app = App::new();
    crate::scripting::rules::rules_into(app.world_mut(), rules);
    app.add_plugins(crate::modes::ModesPlugin)
        .insert_resource(dialogue)
        .insert_resource(talks)
        .add_message::<AreaChanged>()
        .add_message::<CombatStateChanged>()
        .add_message::<DialogueLine>()
        .add_systems(Update, emit_world_state_events);

    app.insert_resource(crate::world::level::AreaToShow(None));
    app.update();

    let lines: Vec<(u32, String)> = app
        .world_mut()
        .resource_mut::<Messages<DialogueLine>>()
        .drain()
        .map(|d| (d.speaker, d.text))
        .collect();
    assert_eq!(lines, [(speaker, "Inline mod greeting".to_owned())]);

    let areas = |app: &mut App| {
        app.world_mut()
            .resource_mut::<Messages<AreaChanged>>()
            .drain()
            .map(|a| (a.previous_area, a.area))
            .collect::<Vec<_>>()
    };
    assert_eq!(areas(&mut app), [(None, area)]);

    // Simulate an in-session transition without module replacement: previous_area is retained.
    app.insert_resource(crate::world::level::AreaToShow(None));
    app.update();
    assert_eq!(areas(&mut app), [(Some(area), area)]);

    // Simulate a save load / module replacement (`RulesReplaced` bumped): previous_area resets to None.
    app.world_mut()
        .resource_mut::<crate::scripting::rules::RulesReplaced>()
        .0 += 1;
    app.insert_resource(crate::world::level::AreaToShow(None));
    app.update();
    assert_eq!(areas(&mut app), [(None, area)]);
}
