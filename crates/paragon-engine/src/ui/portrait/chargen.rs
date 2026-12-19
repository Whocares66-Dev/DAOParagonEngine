//! Character creation's review-page save and end-of-creation files.

use super::{PAPERDOLL, PortraitNames, Registered, paper_default};
use crate::save::savewrite::{HeroFolder, new_hero_folder};
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::ui::gui::chargen_messages::CharGenState;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::app::screenshot::Request;
use paragon_core::game_modes::chargen::gui_char_gen::{SaveInfoStep, handle_message_char_gen_save_info_message};
use paragon_core::game_modes::chargen::gui_paperdoll::{CharData, Hero, PortraitRecord};
use paragon_core::gui::GameMode;
use paragon_core::gui::hero_stats::{HeroStatsXml, write_hero_stats_xml};
use paragon_core::gui::paperdoll::update_character_portrait;
use paragon_core::gui::portrait::paper_moves;
use paragon_core::world::properties::PropertyValue::Base;
use paragon_formats::{gff4, gff4_writer, head_preset};
use std::path::{Path, PathBuf};

/// Property ID for the creature's background (`0x25`, `CCCreatureStats::GetBackground`).
const BACKGROUND_PROPERTY: i32 = 37;

pub(super) struct CreationFiles {
    folder: Option<String>,
    steps: Vec<SaveInfoStep>,
    portrait: Option<(PathBuf, Vec<u8>)>,
    screenshot: Option<Request>,
    char_file: Option<Vec<u8>>,
    stats: Option<HeroStatsXml>,
}

pub(super) fn files_due(state: Res<CharGenState>) -> bool {
    state.save_info_due || state.character_portrait_due || state.hero_stats_due
}

/// The appearance page's portrait sliders by id, as `CharGenStartAppearanceScene` (0x00739D20) adds them to group 8
/// (50 to 57): Look Up / Down, Turn Left / Right, Camera Distance, Move Left / Right, Move Up / Down, Background and
/// Expression, each over one float of the paper creature's portrait record.
const LOOK_UP_DOWN: u8 = 0x32;
const TURN_LEFT_RIGHT: u8 = 0x33;
const CAMERA_DISTANCE: u8 = 0x34;
const MOVE_LEFT_RIGHT: u8 = 0x35;
const MOVE_UP_DOWN: u8 = 0x36;
const BACKGROUND: u8 = 0x38;
const EXPRESSION: u8 = 0x39;

/// The paper creature's portrait record (its +0x598) as the appearance page stands: the Default row's values copied at
/// scene start (`CharGenStartAppearanceScene` 0x00739D20, [`paper_default`]) under each slider's stored value and each
/// moved portrait slider (`GUIPaperdoll::SetPortrait*` 0x007FF310 to 0x007FF4E0, [`paper_moves`]), with the Background
/// slider kept unrounded (`SetPortraitBackground` 0x007FF450). When `fallback_background` is `Some`, it stands in for
/// the Default row's backdrop if the Background slider has neither a moved nor a stored value.
pub(crate) fn paper_portrait_record(
    install: &paragon_assets::Index,
    tree: &paragon_core::gui::tree::Tree,
    fallback_background: Option<f32>,
) -> PortraitRecord {
    let pose = paper_default(install);
    let moved = paper_moves(tree);
    let held = |id: u8| pose.slider_value(id).unwrap_or_default();
    let value = |id: u8, fallback: f32| {
        moved
            .iter()
            .find(|(i, _)| *i == id)
            .map(|&(_, v)| v)
            .or_else(|| tree.appearance.sliders.iter().find(|s| s.id == id).map(|s| s.stored))
            .unwrap_or(fallback)
    };
    PortraitRecord {
        pitch: value(LOOK_UP_DOWN, held(LOOK_UP_DOWN)),
        yaw: value(TURN_LEFT_RIGHT, held(TURN_LEFT_RIGHT)),
        distance: value(CAMERA_DISTANCE, held(CAMERA_DISTANCE)),
        move_h: value(MOVE_LEFT_RIGHT, held(MOVE_LEFT_RIGHT)),
        move_v: value(MOVE_UP_DOWN, held(MOVE_UP_DOWN)),
        background: value(BACKGROUND, fallback_background.unwrap_or_else(|| held(BACKGROUND))),
        expression: value(EXPRESSION, held(EXPRESSION)),
    }
}

/// Serializes a `CHAR V0.1` GFF4 `.chr` file matching `GUIPaperdoll::WriteCharFile` (0x007BE490).
pub(crate) fn serialize_char_file(data: &CharData, recipe: &head_preset::Preset) -> Vec<u8> {
    use gff4::{LIST, Type};
    use gff4_writer::{FieldSpec as F, Writer};

    let mut w = Writer::new("CHAR", "V0.1");
    let model_id = w.add_template("mod ", &[F::scalar(23016, Type::String), F::scalar(23017, Type::F32)]);
    let mat_id = w.add_template(
        "mat ",
        &[
            F::scalar(23009, Type::String),
            F::scalar(23010, Type::String),
            F::scalar(23011, Type::S32),
            F::scalar(23012, Type::F32),
        ],
    );
    let mat_vec_id = w.add_template(
        "mat4",
        &[
            F::scalar(23009, Type::String),
            F::scalar(23010, Type::String),
            F::scalar(23011, Type::S32),
            F::scalar(23013, Type::Vector4),
        ],
    );
    let tex_id = w.add_template(
        "mat4",
        &[
            F::scalar(23019, Type::String),
            F::scalar(23020, Type::String),
            F::scalar(23021, Type::String),
        ],
    );
    let mop_id = w.add_template(
        "MOP ",
        &[
            F::scalar(23008, Type::String),
            F::typed(23000, Type::String, LIST),
            F::typed(23001, Type::String, LIST),
            F::of_struct(23018, model_id, LIST),
            F::of_struct(23014, mat_id, LIST),
            F::of_struct(23015, mat_vec_id, LIST),
            F::of_struct(23022, tex_id, LIST),
        ],
    );
    let ablt_id = w.add_template("ABLT", &[F::scalar(0x3D0FE, Type::U32), F::scalar(0x3D0FF, Type::S32)]);
    let appr_id = w.add_template(
        "APPR",
        &[
            F::scalar(0x3D0F6, Type::U8),
            F::scalar(0x3D0F7, Type::S32),
            F::scalar(0x3D0F8, Type::S32),
            F::scalar(0x3D0F9, Type::S32),
            F::scalar(0x3D0FC, Type::String),
            F::typed(0x3D0FB, Type::S32, LIST),
            F::typed(0x3D100, Type::F32, LIST),
            F::of_struct(0x3D0FA, ablt_id, LIST),
        ],
    );
    let root = w.root(
        "TOP ",
        &[
            F::of_struct(0x3D0F4, mop_id, 0),
            F::of_struct(0x3D0F5, appr_id, 0),
            F::scalar(0x3D0FD, Type::String),
        ],
    );

    let morph = w.child(root, 0x3D0F4);
    w.string(morph, 23008, "Head_Morph");
    w.strings(morph, 23000, &recipe.parts);
    w.strings(morph, 23001, &recipe.tints);
    for (slot, m) in w
        .structs(morph, 23018, recipe.models.len())
        .into_iter()
        .zip(&recipe.models)
    {
        w.string(slot, 23016, &m.model);
        w.f32(slot, 23017, m.weight);
    }
    for (slot, v) in w
        .structs(morph, 23014, recipe.values.len())
        .into_iter()
        .zip(&recipe.values)
    {
        w.string(slot, 23009, &v.node);
        w.string(slot, 23010, &v.parameter);
        w.i32(slot, 23011, v.index);
        w.f32(slot, 23012, v.value);
    }
    for (slot, v) in w
        .structs(morph, 23015, recipe.vectors.len())
        .into_iter()
        .zip(&recipe.vectors)
    {
        w.string(slot, 23009, &v.node);
        w.string(slot, 23010, &v.parameter);
        w.i32(slot, 23011, v.index);
        w.vector4(slot, 23013, v.value);
    }
    for (slot, t) in w
        .structs(morph, 23022, recipe.textures.len())
        .into_iter()
        .zip(&recipe.textures)
    {
        w.string(slot, 23019, &t.node);
        w.string(slot, 23020, &t.parameter);
        w.string(slot, 23021, &t.texture);
    }

    let app = w.child(root, 0x3D0F5);
    w.u8(app, 0x3D0F6, data.gender);
    w.i32(app, 0x3D0F7, data.race as i32);
    w.i32(app, 0x3D0F8, data.class as i32);
    w.i32(app, 0x3D0F9, data.background as i32);
    w.string(app, 0x3D0FC, &data.name);
    let abilities: Vec<i32> = data.abilities.iter().map(|&id| id as i32).collect();
    w.numbers(app, 0x3D0FB, &abilities);
    for (slot, (&id, &points)) in w
        .structs(app, 0x3D0FA, data.attribute_ids.len())
        .into_iter()
        .zip(data.attribute_ids.iter().zip(&data.attribute_points))
    {
        w.u32(slot, 0x3D0FE, id);
        w.i32(slot, 0x3D0FF, points);
    }
    w.floats(app, 0x3D100, &data.portrait);
    w.string(root, 0x3D0FD, &data.preset);

    w.save()
}

/// Read the rules once for both the review-page Save (0x007371C0) and creation's end
/// (0x007FCD02, 0x007FCD0D). The portrait, `.chr`, and XML share the folder named by the first request.
pub(super) fn creation_files(
    world: &World,
    state: Res<CharGenState>,
    mode: Res<State<GameMode>>,
    folder: Res<HeroFolder>,
    names: Res<PortraitNames>,
    registered: Res<Registered>,
    stage: Res<crate::ui::stage::Stage>,
    tree: Option<Res<SharedTree>>,
    install: Option<Res<Install>>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
) -> CreationFiles {
    let rules = rules::rules(world);
    let players = paragon_assets::save::own_characters_dir();
    let hero_id = state.creature.unwrap_or_else(|| rules.hero());
    let hero_name = rules
        .get(hero_id)
        .and_then(|h| h.name.text.as_deref())
        .unwrap_or_default();
    let mut folder = folder.0.clone();
    let make_folder = |path: &Path| {
        std::fs::create_dir_all(path)
            .map_err(|e| warn!("character folder {}: {e}", path.display()))
            .is_ok()
    };
    let steps = if state.save_info_due {
        handle_message_char_gen_save_info_message(
            rules,
            *mode.get() == GameMode::CharGen,
            &mut folder,
            &players,
            new_hero_folder(&players, hero_name),
            make_folder,
        )
    } else {
        Vec::new()
    };
    let (portrait, screenshot) = if state.character_portrait_due || steps.contains(&SaveInfoStep::RefreshPaperdoll) {
        // The paper creature existed when creation ended. Its surface remains registered after the stage closes.
        let png = names.0.get(&PAPERDOLL).and_then(|name| {
            registered
                .0
                .lock()
                .unwrap()
                .get(&name.to_ascii_lowercase())
                .map(paragon_gui::gfx::encode_png)
        });
        let pictures = update_character_portrait(
            &mut folder,
            &players,
            new_hero_folder(&players, hero_name),
            make_folder,
            true,
            png.is_some(),
            stage.screenshot.is_some(),
        );
        (
            pictures.portrait.zip(png).map(|(request, bytes)| (request.path, bytes)),
            pictures.screenshot,
        )
    } else {
        (None, None)
    };
    let writes_char = steps.iter().any(|s| matches!(s, SaveInfoStep::WriteCharFile(Some(_))));
    let char_file = if writes_char
        && let (Some(install), Some(tree)) = (install.as_deref(), tree.as_deref())
        && let Some(creature) = rules.creature(hero_id)
    {
        let gender = paragon_core::world::creature::appearance::gender(Some(creature));
        let race = creature.identity.race;
        let class = rules.property(hero_id, paragon_core::game::abilities::gate::CURRENT_CLASS, Base) as i32;
        let background = rules.property(hero_id, BACKGROUND_PROPERTY, Base) as i32;
        let t = tree.lock();
        let portrait_record = paper_portrait_record(&install.0, &t, creature.portrait_background);
        state
            .head_recipe_and_preset(&install.0, &t, race, gender, background)
            .and_then(|(recipe, preset_name)| {
                let hero = Hero {
                    gender: gender as u8,
                    race: race as u32,
                    class: class as u32,
                    background: background as u32,
                    name: hero_name.to_owned(),
                };
                let data = CharData::for_writing(Some(hero), true, state.picks(), &portrait_record, &preset_name)?;
                Some(serialize_char_file(&data, &recipe))
            })
    } else {
        None
    };
    // `WriteCharFile` (0x007BE490) ends by writing `HeroStats.xml` (0x007BFC58) alongside the `.chr`.
    let stats_due = state.hero_stats_due || char_file.is_some();
    let stats = install.filter(|_| stats_due).and_then(|install| {
        let data = crate::scripting::install_data::InstallData::new(&install.0, talks.as_deref());
        write_hero_stats_xml(rules, &data, &players, folder.as_deref().unwrap_or_default())
    });
    CreationFiles {
        folder,
        steps,
        portrait,
        screenshot,
        char_file,
        stats,
    }
}

/// Apply the requests in order. Only the screenshot needs a GPU readback.
pub(super) fn write_creation_files(
    In(files): In<CreationFiles>,
    mut commands: Commands,
    mut state: ResMut<CharGenState>,
    mut folder: ResMut<HeroFolder>,
    saving: Option<ResMut<crate::save::saving::Saving>>,
    screenshot: Option<Res<crate::ui::paperdoll::CharGenScreenshot>>,
) {
    state.save_info_due = false;
    state.character_portrait_due = false;
    state.hero_stats_due = false;
    folder.0 = files.folder;
    let write = |path: &Path, bytes: &[u8]| match std::fs::write(path, bytes) {
        Ok(()) => info!("character creation: {}", path.display()),
        Err(e) => warn!("character creation: {}: {e}", path.display()),
    };
    let mut pictures = Some(|| {
        if let Some((path, png)) = files.portrait {
            write(&path, &png);
        }
        if let Some(request) = files.screenshot
            && !screenshot.is_some_and(|s| s.save(&mut commands, request))
        {
            warn!("character portrait: the screenshot paperdoll has no target to write");
        }
    });
    let mut saving = saving.filter(|s| s.screen.movie);
    let mut char_file = files.char_file;
    let mut stats = files.stats;
    for step in files.steps {
        match step {
            SaveInfoStep::ShowScene(_) => {
                if let Some(saving) = saving.as_mut() {
                    saving.screen.up = true;
                }
            }
            SaveInfoStep::RefreshPaperdoll => {
                if let Some(save) = pictures.take() {
                    save();
                }
            }
            SaveInfoStep::WriteCharFile(Some(path)) => {
                if let Some(bytes) = char_file.take() {
                    write(&path, &bytes);
                    if let Some(xml) = stats.take() {
                        write(&xml.path, &xml.file_bytes());
                    }
                } else {
                    warn!(
                        "character file: {}: missing head recipe or creature data",
                        path.display()
                    );
                }
            }
            SaveInfoStep::WriteCharFile(None) => warn!("character file: the hero's name cannot name a file"),
            SaveInfoStep::CloseScene(_) => {
                if let Some(saving) = saving.as_mut() {
                    saving.screen.outro = true;
                }
            }
        }
    }
    if let Some(save) = pictures {
        save();
    }
    if let Some(xml) = stats {
        write(&xml.path, &xml.file_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::game_modes::chargen::Picks;

    #[test]
    fn serialize_char_file_round_trips_through_seeded_reader_and_head_preset() {
        let mut picks = Picks::default();
        picks.assign_attribute(1, 3);
        picks.assign_attribute(2, 2);
        picks.assign_ability(4020);
        picks.assign_ability(10001);
        let portrait = PortraitRecord {
            pitch: -3.5,
            yaw: 15.0,
            distance: 0.65,
            move_h: 0.01,
            move_v: 0.04,
            background: 2.0,
            expression: 0.25,
        };
        let hero = Hero {
            gender: 2,
            race: 3,
            class: 1,
            background: 4,
            name: "Aeducan".into(),
        };
        let data = CharData::for_writing(Some(hero), true, &picks, &portrait, "hf_cps_p01.mop").unwrap();
        let recipe = head_preset::Preset {
            name: "Head_Morph".into(),
            parts: vec![
                "hf_hed_base".into(),
                "hf_eye_base".into(),
                "hf_har_01".into(),
                String::new(),
                "hf_nek_base".into(),
                "hf_lsh_base".into(),
            ],
            tints: vec!["t3_skn_01".into(), "t3_lip_01".into()],
            models: vec![head_preset::ModelWeight {
                model: "UH_NOS_30a_0".into(),
                weight: 0.42,
            }],
            values: vec![head_preset::MaterialValue {
                node: "FaceM1".into(),
                parameter: "g_vFacialHairWeights".into(),
                index: 2,
                value: 1.0,
            }],
            vectors: vec![head_preset::MaterialVector {
                node: "HairM1".into(),
                parameter: "mml_vTintMaskColours".into(),
                index: 0,
                value: [0.1, 0.2, 0.3, 0.4],
            }],
            textures: vec![head_preset::Texture {
                node: "FaceM1".into(),
                parameter: "mml_tDiffuse".into(),
                texture: "uh_hed_fema_0d".into(),
            }],
        };

        let bytes = serialize_char_file(&data, &recipe);
        let (fields, preset_name) = paragon_data::seeded_characters::read(&bytes, "Aeducan.chr").unwrap();
        assert_eq!(preset_name, "hf_cps_p01.mop");
        assert_eq!(
            (
                fields.gender,
                fields.race,
                fields.class,
                fields.background,
                fields.name.as_str()
            ),
            (2, 3, 1, 4, "Aeducan")
        );
        assert_eq!(fields.attributes, [(1, 3), (2, 2)]);
        assert_eq!(fields.abilities, [4020, 10001]);
        assert_eq!(fields.portrait, portrait.to_list());

        let file = gff4::File::parse(&bytes).unwrap();
        assert_eq!(file.file_type(), "CHAR");
        let parsed_recipe = head_preset::Preset::of(&file.root().unwrap().child(0x3D0F4).unwrap());
        assert_eq!(parsed_recipe, recipe);
        assert!(paragon_assets::HeadPreset::parse(&bytes).is_ok());
    }
}
