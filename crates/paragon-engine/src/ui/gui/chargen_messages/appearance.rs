use super::CharGenState;
use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::gui::tree::{Member, Tree};

/// What the appearance page is made for: the creature's own race, gender and background (property 37), as the scripts
/// left them. The select handlers keep none of the choices (0x00736760 to 0x00736C80 only raise the events, whose
/// scripts set them on the creature), so they are read off the creature: the world's hero where a handler has just run
/// its events, the tree's `CharGenCreature` (read from the hero each frame) in the frame's own pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Looks {
    pub(super) race: i32,
    /// The appearance's gender, 2 female and any other 1 (the race and gender's row, `race_gender`).
    gender: i32,
    pub(super) background: i32,
}

/// The creature's property that is its background (`Attributes.37`, as the creation movie reads it for the background
/// defaults' row, CreatureUtils.BackgroundDefaultsIndex).
const BACKGROUND: i32 = 37;
/// The appearance's female gender; any other is made male.
const FEMALE: i32 = 2;
const MALE: i32 = 1;

impl Looks {
    fn new(race: i32, gender: i32, background: f32) -> Self {
        Self {
            race,
            gender: if gender == FEMALE { FEMALE } else { MALE },
            background: background as i32,
        }
    }

    /// The world's hero, the creature creation works on.
    pub(super) fn of_hero(world: &paragon_core::world::World) -> Self {
        let hero = world.hero();
        let c = world.creature(hero);
        Self::new(
            c.map_or(0, |c| c.identity.race),
            paragon_core::world::creature::appearance::gender(c),
            world.property(hero, BACKGROUND, paragon_core::world::properties::PropertyValue::Total),
        )
    }

    /// The creature as the tree last read it.
    fn of_member(m: &Member) -> Self {
        Self::new(m.race, m.gender, m.attributes.get(&BACKGROUND).map_or(0.0, |a| a.1))
    }
}

fn reset_portrait_sliders(
    sliders: &mut [paragon_core::gui::panels::appearance::Slider],
    install: &paragon_assets::Index,
) {
    // The portrait sliders read the paper creature's portrait record, which the appearance scene's start filled from
    // the Default row (0x00739D20, getters 0x007FE900 to 0x007FE9C0).
    let pose = crate::ui::portrait::paper_default(install);
    for s in sliders {
        if let Some(v) = pose.slider_value(s.id) {
            s.value = v;
            s.stored = v;
        }
    }
}

/// The appearance page's groups and sliders made again for the race and gender chosen (GUIPaperdoll builds them for the
/// hero's, 0x0080ADA0), their first values read back from the head preset at `state.preset_at` (0x0080AC50,
/// gui_appearance.rs). The movie's values written for the old ones are let go.
pub(super) fn appearance_sliders(
    state: &mut CharGenState,
    looks: Looks,
    tree: &mut Tree,
    install: &paragon_assets::Index,
    talks: &Talks,
) {
    build_sliders(state, looks, tree, install, talks, None);
}

pub(super) fn build_sliders(
    state: &mut CharGenState,
    looks: Looks,
    tree: &mut Tree,
    install: &paragon_assets::Index,
    talks: &Talks,
    character: Option<(Vec<u8>, String)>,
) {
    use paragon_core::game_modes::chargen::gui_paperdoll::{CharFileHead, load_head_from_char_file};
    if looks.race == 0 {
        return;
    }
    state.ensure_morph_config(install);
    let Some(config) = &state.morph_config else { return };
    let Looks {
        race,
        gender,
        background,
    } = looks;
    let rg = paragon_core::gui::panels::appearance::race_gender(race, gender);
    let lists = crate::ui::appearance::lists(config, rg);
    state.seeded_head = character.is_some();
    if let Some((file, name)) = character {
        match load_head_from_char_file(true, Some(&file), &name, lists("heads")) {
            CharFileHead::Loaded { preset_at } => {
                if let Some(at) = preset_at {
                    state.preset_at = at as f32;
                }
                state.preset = file;
            }
            CharFileHead::Reset => {
                state.preset.clear();
                state.loaded.clear();
                state.sliders_for = None;
                return;
            }
            CharFileHead::Untouched => return,
        }
    } else {
        state.preset = paragon_core::gui::panels::appearance::preset(&lists, state.preset_at)
            .and_then(|name| install.read(&name.to_ascii_lowercase()).ok())
            .filter(|file| paragon_core::gui::panels::appearance::load_head_preset_by_name(Some(file)).is_some())
            .unwrap_or_default();
    }
    let loaded = crate::ui::appearance::load_preset(
        install,
        &state.preset,
        race,
        gender,
        background,
        config,
        !state.seeded_head,
    );
    state.loaded = loaded.edits;
    let name = |id: u32| talks.string(id).unwrap_or_default();
    tree.appearance = paragon_core::gui::panels::appearance::AppearanceView {
        groups: paragon_core::gui::panels::appearance::groups(&name),
        sliders: paragon_core::gui::panels::appearance::sliders(
            &lists,
            race,
            gender,
            background,
            loaded.morph.as_ref().map(crate::ui::appearance::preset_head).as_ref(),
            &loaded.models,
            state.preset_at,
            &name,
        ),
        beard: false,
    };
    reset_portrait_sliders(&mut tree.appearance.sliders, install);
    tree.written
        .retain(|path, _| !path.starts_with("GUICharGen.AppearanceSliders."));
    state.sliders_for = Some((looks, state.preset_at));
    state.head_made = None;
    state.last_head_error = None;
}

/// The head the appearance sliders make, made again when the movie moves one (GUIPaperdoll's setters queue
/// CommandCreateMorph, 0x00802BF0) and given to the paperdoll's figure (character::make_head). A new place of the
/// Preset slider loads that preset and reads the sliders back from it (0x0080AC50).
pub(in crate::ui::gui) fn appearance_head(
    tree: Res<SharedTree>,
    install: Res<Install>,
    talks: Res<Talks>,
    mut state: ResMut<CharGenState>,
    mut morphs: ResMut<crate::creature::character::HeroMorphs>,
) {
    let mut t = tree.lock();
    let Some(looks) = t.chargen_creature.as_ref().map(Looks::of_member) else {
        return;
    };
    // Avoid dereferencing `ResMut<HeroMorphs>` on no-op frames; `ui::stage::keep_figure`
    // rebuilds the entire paperdoll whenever `HeroMorphs::is_changed()` fires.
    if make_appearance_head(
        &mut state,
        looks,
        &mut t,
        &install.0,
        &talks,
        morphs.bypass_change_detection(),
    ) {
        morphs.set_changed();
    }
}

/// [`appearance_head`]'s work, which `CommitHeadMorph` (0x00803000) also has done before it takes the head: the
/// paperdoll's queued commands run (0x00803060 to 0x00803116), so the head is the one the sliders stand on.
/// Returns `true` if a new head morph was composed and written into `morphs`.
pub(super) fn make_appearance_head(
    state: &mut CharGenState,
    looks: Looks,
    t: &mut Tree,
    install: &paragon_assets::Index,
    talks: &Talks,
    morphs: &mut crate::creature::character::HeroMorphs,
) -> bool {
    make_appearance_head_with(state, looks, t, install, talks, morphs, crate::ui::appearance::compose)
}

impl CharGenState {
    /// A failed composition leaves the last usable preview on screen. Never save that
    /// preview as the result of the failed slider change.
    pub(super) fn head_for_commit(&self, morphs: &crate::creature::character::HeroMorphs) -> Option<Vec<u8>> {
        if self.last_head_error.is_some() {
            return None;
        }
        morphs.made_head_file().filter(|file| !file.is_empty())
    }
}

fn make_appearance_head_with(
    state: &mut CharGenState,
    looks: Looks,
    t: &mut Tree,
    install: &paragon_assets::Index,
    talks: &Talks,
    morphs: &mut crate::creature::character::HeroMorphs,
    compose_head: impl FnOnce(
        &paragon_assets::Index,
        &crate::ui::appearance::HeadOf<'_>,
    ) -> Result<(paragon_assets::Morph, Vec<u8>), String>,
) -> bool {
    if t.front_end != 1
        || looks.race == 0
        || t.appearance.sliders.is_empty()
        || state.sliders_for.is_some_and(|(for_looks, _)| for_looks != looks)
    {
        return false;
    }
    // The sliders the movie has moved, with their values.
    let moved = |t: &Tree| paragon_core::gui::panels::appearance::moved(&t.appearance.sliders, &t.written);
    let mut now = moved(t);
    if let Some(&(_, at)) = now.iter().find(|(id, _)| *id == 0x28) {
        // `SetHeadPreset` (0x0080AD80) gives the value as the movie sets it to `LoadHeadPreset`, which keeps it
        // (+0x298).
        state.preset_at = at;
        appearance_sliders(state, looks, t, install, talks);
        now = moved(t);
    }
    let key = (looks, state.preset_at, now);
    if state.head_made.as_ref() == Some(&key) && morphs.made_head().is_some() {
        // The player may have returned to the previous selection after a failed edit.
        state.last_head_error = None;
        return false;
    }
    let Some(config) = &state.morph_config else {
        return false;
    };
    let Looks {
        race,
        gender,
        background,
    } = looks;
    let head = crate::ui::appearance::HeadOf {
        config,
        race,
        background,
        gender,
        preset: &state.preset,
        loaded: &state.loaded,
        sliders: &t.appearance.sliders,
        moved: &key.2,
    };
    let beard = crate::ui::appearance::head_bearded(&head);
    let morph = match compose_head(install, &head) {
        Ok(morph) => {
            state.last_head_error = None;
            morph
        }
        Err(e) => {
            let failed = (key, e);
            if state.last_head_error.as_ref() != Some(&failed) {
                warn!("character creation: the head: {}", failed.1);
                state.last_head_error = Some(failed);
            }
            return false;
        }
    };
    morphs.make_head(Some(morph));
    if t.appearance.beard && !beard {
        // Turning a beard off leaves previously beard-zeroed sliders at 0 instead of preset defaults.
        state.sliders_for = None;
    }
    t.appearance.beard = beard;
    // A beard sets the mouth's, the cheeks', the chin's and the jaw's sliders to 0 in the editor (0x00809980's
    // setters), which the movie is shown (seen in the game: they stay 0 when the beard is taken off again). The build's
    // own setters ask for no other head (`CommandCreateMorph::Execute` 0x007C11D0's building byte): the head stands
    // made from the sliders as they are left.
    let rg = paragon_core::gui::panels::appearance::race_gender(race, gender);
    let Tree {
        appearance, written, ..
    } = t;
    let left = paragon_core::gui::panels::appearance::command_create_morph_execute(
        &mut appearance.sliders,
        written,
        rg,
        beard,
    );
    state.head_made = Some((looks, key.1, left));
    true
}

pub(super) fn appearance_message(
    name: &str,
    tokens: &[&str],
    state: &mut CharGenState,
    tree: &mut Tree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
) -> bool {
    match name {
        // `CharGenStartAppearanceScene <forward> <seeded>` (0x00739D20): whichever page it begins, the head is reset
        // (`CAppearance::ResetHead` 0x0074BA60, called at 0x00739E44, and the head saved before is forgotten,
        // `ClearPlayerCharMorph` 0x007FEED0 at 0x00739E4F) before the message's words are read (0x00739E54). Going
        // forward (the first word 1) with the second 0 the paperdoll loads its first head preset (`LoadHeadPreset(0)`,
        // 0x00739E7A), so the sliders go back to its values, and the portrait sliders to the Default row's camera;
        // otherwise the preset, the moved values and the portrait record stay (core's
        // `handle_message_char_gen_start_appearance_scene_message`). The sliders are made again either way (0x0073A0C6
        // on), from the editor as it then is.
        "GUICharGen.CharGenStartAppearanceScene" => {
            use paragon_core::game_modes::chargen::gui_char_gen::AppearanceSceneStep;
            let word = |at: usize| tokens.get(at).and_then(|t| t.parse::<i32>().ok()).unwrap_or(0);
            let steps =
                paragon_core::game_modes::chargen::gui_char_gen::handle_message_char_gen_start_appearance_scene_message(
                    word(0),
                    word(1),
                );
            let looks = Looks::of_hero(world);
            let will_begin_over = steps.contains(&AppearanceSceneStep::BeginOver);
            let target_preset = if will_begin_over { 0.0 } else { state.preset_at };
            let target_moved = if will_begin_over {
                Vec::new()
            } else {
                paragon_core::gui::panels::appearance::moved(&tree.appearance.sliders, &tree.written)
            };
            let has_head = world
                .ecs()
                .get_resource::<crate::creature::character::HeroMorphs>()
                .is_some_and(|m| m.made_head().is_some());
            let keep_existing = has_head
                && !(state.seeded_head && will_begin_over)
                && !tree.appearance.sliders.is_empty()
                && state.sliders_for == Some((looks, target_preset))
                && state
                    .head_made
                    .as_ref()
                    .is_some_and(|(l, p, m)| *l == looks && *p == target_preset && *m == target_moved);
            let mut begun_over = false;
            for step in steps {
                match step {
                    AppearanceSceneStep::ResetHead => {
                        if !keep_existing {
                            world
                                .ecs_mut()
                                .get_resource_or_init::<crate::creature::character::HeroMorphs>()
                                .reset_head();
                        }
                        // `ResetHead`'s `SetMorphName("")` (0x0074BAC5) on the paperdoll's hero's appearance (+0x58,
                        // +0x7B0).
                        let hero = world.hero();
                        if let Some(h) = world.creature_mut(hero) {
                            h.morph_name = paragon_core::animation::character::set_morph_name("").to_owned();
                        }
                    }
                    AppearanceSceneStep::ClearPlayerCharMorph => {
                        world
                            .ecs_mut()
                            .get_resource_or_init::<crate::creature::character::HeroMorphs>()
                            .clear_player_char_morph();
                    }
                    // The portrait record's Default row camera is `paper_default`'s, which the sliders read as they are
                    // made. The record the handler writes is the paper creature's alone, all seven floats (0x00739FDB
                    // to 0x0073A042 through its +0x598): the hero's own backdrop, which a Background set wrote
                    // (`SetPortraitBackground` 0x007FF450), is left as it is here and replaced with the rest when the
                    // page is left (`SavePortraitSettingsToPlayerChar` 0x007FECF0, events.rs).
                    AppearanceSceneStep::BeginOver => {
                        state.preset_at = 0.0;
                        begun_over = true;
                    }
                    AppearanceSceneStep::MakeSliders => {
                        if keep_existing {
                            if begun_over {
                                tree.written
                                    .retain(|path, _| !path.starts_with("GUICharGen.AppearanceSliders."));
                                reset_portrait_sliders(&mut tree.appearance.sliders, install);
                            }
                        } else if begun_over || !state.seeded_head || state.sliders_for != Some((looks, target_preset))
                        {
                            // A seeded character's embedded recipe can differ from its named preset.
                            // Not begun over, the editor and the portrait record stay as the page left them: the values
                            // the movie moved the sliders to are kept, read back as the sliders are made again, and the
                            // head is made from them again.
                            let kept: Vec<(String, String)> = if begun_over {
                                Vec::new()
                            } else {
                                tree.written
                                    .iter()
                                    .filter(|(path, _)| path.starts_with("GUICharGen.AppearanceSliders."))
                                    .map(|(p, v)| (p.clone(), v.clone()))
                                    .collect()
                            };
                            appearance_sliders(state, looks, tree, install, talks);
                            tree.written.extend(kept);
                        }
                    }
                }
            }
        }
        // `CharGenResetCreature` (0x00738410, core's `handle_message_char_gen_reset_creature_message`), which the movie
        // sends as its first scene, the choice between a new hero and an imported one, starts (CharGen.as
        // StartScene_CharacterGeneration). The template is laid over the new hero here, with the install's script. The
        // screen's creature (+0xC0) is the world's hero; the paperdoll's refresh is the slider put back at 0 and the
        // sliders made again from that preset (the figure follows the hero's looks, stage.rs); `CharGenCreature` is
        // republished from the world's hero each frame (`chargen_creature` above), so its publication has nothing to
        // do.
        "GUICharGen.CharGenResetCreature" => {
            use paragon_core::game_modes::chargen::gui_char_gen::ResetCreatureStep;
            let steps = paragon_core::game_modes::chargen::gui_char_gen::handle_message_char_gen_reset_creature_message(
                world,
                |w, hero| {
                    let template = paragon_core::game::party::player::hero_template(None);
                    if !crate::scripting::hero_template_script(w, install, hero, &template) {
                        return false;
                    }
                    crate::ui::stage::dress_as_default_player(w, install, hero);
                    true
                },
            );
            for step in steps {
                match step {
                    ResetCreatureStep::ClearCharGenCreature => tree.chargen_creature = None,
                    ResetCreatureStep::RefreshPaperdoll(hero) => {
                        // A26-14: clear any morph and folder identity left over from a cancelled hero import preview.
                        if let Some(mut morphs) = world
                            .ecs_mut()
                            .get_resource_mut::<crate::creature::character::HeroMorphs>()
                        {
                            morphs.clear_player_char_morph();
                            morphs.reset_head();
                        }
                        world
                            .ecs_mut()
                            .insert_resource(crate::save::savewrite::HeroFolder::default());
                        super::sound_set_messages::refresh_paper_voice(world, &mut state.paper_voice);
                        state.preset_at = 0.0;
                        appearance_sliders(state, Looks::of_hero(world), tree, install, talks);
                        info!("character creation: the hero made again ({hero})");
                    }
                    ResetCreatureStep::SetCharGenCreature(hero) => {
                        state.creature = Some(hero);
                    }
                }
            }
        }

        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::panels::appearance::Slider;

    #[test]
    fn reset_auditions_the_fresh_hero_instead_of_the_previous_preview() {
        use paragon_core::game_modes::chargen::sound_set_messages::handle_message_set_sound_set;
        use paragon_core::world::creature::set_sound_set::sound_set;

        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut world = crate::scripting::world_of_campaign(&crate::test_support::game().unwrap(), &install);
        let mut state = CharGenState::default();
        assert!(handle_message_set_sound_set(
            &mut world,
            true,
            Some(&mut state.paper_voice),
            "preview"
        ));
        assert!(appearance_message(
            "GUICharGen.CharGenResetCreature",
            &[],
            &mut state,
            &mut Tree::default(),
            &mut world,
            &install,
            &Talks::default(),
        ));
        assert!(world.creature(world.hero()).is_some());
        assert_eq!(state.paper_voice.sound_set, sound_set(&world, world.hero()));
        assert_ne!(state.paper_voice.sound_set, "preview");
    }

    /// When the appearance scene is begun over, the paper creature's portrait record shall go back to the Default
    /// row's values, every portrait slider's set let go, and the hero's own backdrop shall stay as the last Background
    /// set left it. [`CharGenStartAppearanceScene` 0x00739D20 writes the paper creature's record alone, 0x00739FDB to
    /// 0x0073A042; `SetPortraitBackground` 0x007FF450 wrote the hero's]
    #[test]
    fn beginning_the_appearance_scene_over_resets_the_paper_creatures_portrait_alone() {
        use paragon_core::game_modes::chargen::gui_paperdoll::set_portrait_background;
        use paragon_core::gui::portrait::paper_moves;

        /// Fixture: the Background and the Expression sliders' ids.
        const BACKGROUND_SLIDER: u8 = 0x38;
        const EXPRESSION_SLIDER: u8 = 0x39;
        /// Fixture: what the movie sets them to.
        const BACKDROP: f32 = 5.0;
        const EXPRESSION: f32 = 0.5;

        let dir = std::env::temp_dir().join(format!("paragon_chargen_begin_over_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = paragon_assets::Index::build(&dir, None, None).expect("empty index");
        let talks = Talks::default();
        let mut world = paragon_core::world::World::default();
        let hero = paragon_core::game::party::player::create_hero(&mut world, |_, _| true).expect("hero");
        world.creature_mut(hero).unwrap().identity.race = 3;
        world.creature_mut(hero).unwrap().identity.gender = 1;
        let mut state = CharGenState {
            morph_config: Some(paragon_assets::MorphConfig::load(b"<morph_config/>")),
            ..CharGenState::default()
        };
        let mut tree = Tree {
            front_end: 1,
            ..Tree::default()
        };
        let begin_over = |state: &mut CharGenState, tree: &mut Tree, world: &mut paragon_core::world::World| {
            appearance_message(
                "GUICharGen.CharGenStartAppearanceScene",
                &["1", "0"],
                state,
                tree,
                world,
                &install,
                &talks,
            )
        };
        assert!(begin_over(&mut state, &mut tree, &mut world));
        assert!(paper_moves(&tree).is_empty(), "fixture: the page as begun");

        // The movie sets the Background and the Expression sliders; the Background's set writes the hero's backdrop.
        for (slider, value) in [(BACKGROUND_SLIDER, BACKDROP), (EXPRESSION_SLIDER, EXPRESSION)] {
            let at = tree
                .appearance
                .sliders
                .iter()
                .position(|s| s.id == slider)
                .expect("a portrait slider");
            tree.written
                .insert(format!("GUICharGen.AppearanceSliders.{at}.Value"), value.to_string());
        }
        assert!(set_portrait_background(&mut world, BACKDROP));
        assert_eq!(
            paper_moves(&tree),
            [(BACKGROUND_SLIDER, BACKDROP), (EXPRESSION_SLIDER, EXPRESSION)]
        );

        assert!(begin_over(&mut state, &mut tree, &mut world));
        assert!(
            paper_moves(&tree).is_empty(),
            "the paper creature's record is the row's"
        );
        let row = crate::ui::portrait::paper_default(&install);
        for slider in &tree.appearance.sliders {
            if let Some(value) = row.slider_value(slider.id) {
                assert_eq!((slider.value, slider.stored), (value, value), "slider {:#x}", slider.id);
            }
        }
        assert_eq!(
            world.creature(hero).unwrap().portrait_background,
            Some(BACKDROP),
            "the hero's backdrop is not the handler's to write"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn empty_mop_preset() -> Vec<u8> {
        let mut out = Vec::with_capacity(44);
        out.extend_from_slice(b"GFF V4.0PC  MOP V0.1");
        out.extend_from_slice(&1u32.to_le_bytes()); // 1 template
        out.extend_from_slice(&44u32.to_le_bytes()); // data offset
        out.extend_from_slice(b"MOP ");
        out.extend_from_slice(&0u32.to_le_bytes()); // field count
        out.extend_from_slice(&u32::MAX.to_le_bytes()); // field offset
        out.extend_from_slice(&0u32.to_le_bytes()); // struct size
        out
    }

    #[test]
    fn failed_head_compose_does_not_record_head_made_and_retries_without_moving_slider() {
        let dir = std::env::temp_dir().join(format!("paragon_chargen_head_retry_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = paragon_assets::Index::build(&dir, None, None).expect("empty index");
        let talks = Talks::default();
        let looks = Looks {
            race: 3,
            gender: 1,
            background: 1,
        };
        let mut tree = Tree {
            front_end: 1,
            ..Tree::default()
        };
        tree.appearance.sliders.push(Slider {
            id: 0x05,
            group: 1,
            name: "Eye Size".to_owned(),
            stored: 0.0,
            value: 0.0,
            min: -1.0,
            max: 1.0,
            integral: false,
        });
        let mut state = CharGenState {
            morph_config: Some(paragon_assets::MorphConfig::load(b"<morph_config/>")),
            preset: empty_mop_preset(),
            ..CharGenState::default()
        };
        let mut morphs = crate::creature::character::HeroMorphs::default();

        let fake_compose = |install: &paragon_assets::Index, head: &crate::ui::appearance::HeadOf<'_>| {
            let morph = paragon_assets::Morph::compose(install, head.preset).map_err(|e| e.to_string())?;
            Ok((morph, vec![1, 2, 3]))
        };

        // 1. Initial compose succeeds and records `head_made`.
        make_appearance_head_with(
            &mut state,
            looks,
            &mut tree,
            &install,
            &talks,
            &mut morphs,
            fake_compose,
        );
        let first_head = morphs.made_head().expect("initial head composed");
        assert_eq!(state.head_made, Some((looks, 0.0, Vec::new())));

        // 2. Move a slider while the preset data is unreadable: compose fails, keeps previous head, and does NOT
        //    record the new slider key in `head_made`.
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".to_owned(), "0.5".to_owned());
        state.preset = b"not a valid mop preset".to_vec();
        make_appearance_head_with(
            &mut state,
            looks,
            &mut tree,
            &install,
            &talks,
            &mut morphs,
            fake_compose,
        );
        assert_eq!(morphs.made_head().as_deref(), Some(first_head.as_str()));
        assert_eq!(state.head_made, Some((looks, 0.0, Vec::new())));

        assert!(state.head_for_commit(&morphs).is_none());
        // 3. Preset becomes readable again: retrying WITHOUT moving any slider succeeds and updates the head.
        state.preset = empty_mop_preset();
        make_appearance_head_with(
            &mut state,
            looks,
            &mut tree,
            &install,
            &talks,
            &mut morphs,
            fake_compose,
        );
        let second_head = morphs.made_head().expect("retried head composed");
        assert_ne!(second_head, first_head);
        assert_eq!(state.head_for_commit(&morphs), Some(vec![1, 2, 3]));
        assert_eq!(state.head_made, Some((looks, 0.0, vec![(0x05, 0.5)])));
        assert!(state.last_head_error.is_none());

        // 4. Also verify real `make_appearance_head` fails cleanly without recording `head_made` when `HEAD_FILE_BASE` is missing.
        state.head_made = None;
        make_appearance_head(&mut state, looks, &mut tree, &install, &talks, &mut morphs);
        assert_eq!(state.head_made, None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn start_appearance_scene_preserves_identical_head_and_rebuilds_on_change() {
        let dir = std::env::temp_dir().join(format!("paragon_chargen_start_app_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = paragon_assets::Index::build(&dir, None, None).expect("empty index");
        let talks = Talks::default();

        let mut world = paragon_core::world::World::default();
        let hero = paragon_core::game::party::player::create_hero(&mut world, |_, _| true).expect("hero");
        world.creature_mut(hero).unwrap().identity.race = 3;
        world.creature_mut(hero).unwrap().identity.gender = 1;
        world.creature_mut(hero).unwrap().morph_name = "old_morph".to_owned();
        let looks = Looks::of_hero(&world);

        let mut tree = Tree {
            front_end: 1,
            ..Tree::default()
        };
        tree.appearance.sliders.push(Slider {
            id: 0x05,
            group: 1,
            name: "Eye Size".to_owned(),
            stored: 0.0,
            value: 0.0,
            min: -1.0,
            max: 1.0,
            integral: false,
        });
        tree.appearance.sliders.push(Slider {
            id: 0x35, // Portrait zoom slider
            group: 8,
            name: "Zoom".to_owned(),
            stored: 0.9,
            value: 0.9,
            min: 0.0,
            max: 1.0,
            integral: false,
        });

        let mut state = CharGenState {
            morph_config: Some(paragon_assets::MorphConfig::load(b"<morph_config/>")),
            preset: empty_mop_preset(),
            sliders_for: Some((looks, 0.0)),
            ..CharGenState::default()
        };
        let mut morphs = crate::creature::character::HeroMorphs::default();
        morphs.embed_morph(b"saved".to_vec());
        let compose_calls = std::cell::Cell::new(0usize);
        let fake_compose = |install: &paragon_assets::Index, head: &crate::ui::appearance::HeadOf<'_>| {
            compose_calls.set(compose_calls.get() + 1);
            let morph = paragon_assets::Morph::compose(install, head.preset).map_err(|e| e.to_string())?;
            Ok((morph, vec![1, 2, 3]))
        };

        make_appearance_head_with(
            &mut state,
            looks,
            &mut tree,
            &install,
            &talks,
            &mut morphs,
            fake_compose,
        );
        assert_eq!(compose_calls.get(), 1);
        let initial_head = morphs.made_head().expect("initial head");
        assert_eq!(morphs.hero_morph_bytes(), b"saved");
        world.ecs_mut().insert_resource(morphs);
        // Record a stray slider write before BeginOver to verify BeginOver still clears it.
        tree.written
            .insert("GUICharGen.AppearanceSliders.1.Value".to_owned(), "0.8".to_owned());

        // 1. No-op `CharGenStartAppearanceScene 1 0` (Next into Appearance with identical preset 0):
        //    preserves `made_head` without recomposing, clears `morph_name`, clears embedded morph, clears slider
        //    writes, and resets portrait slider.
        assert!(appearance_message(
            "GUICharGen.CharGenStartAppearanceScene",
            &["1", "0"],
            &mut state,
            &mut tree,
            &mut world,
            &install,
            &talks,
        ));
        let morphs_after = world.ecs().resource::<crate::creature::character::HeroMorphs>();
        assert_eq!(
            morphs_after.made_head().as_deref(),
            Some(initial_head.as_str()),
            "no-op StartAppearanceScene must keep the existing Head_Morph"
        );
        assert!(
            morphs_after.hero_morph_bytes().is_empty(),
            "ClearPlayerCharMorph must still run on the fast path"
        );
        assert_eq!(world.creature(hero).unwrap().morph_name, "");
        assert!(
            !tree
                .written
                .keys()
                .any(|p| p.starts_with("GUICharGen.AppearanceSliders."))
        );
        let default_zoom = crate::ui::portrait::paper_default(&install)
            .slider_value(0x35)
            .expect("portrait zoom default");
        assert!((tree.appearance.sliders[1].value - default_zoom).abs() < 1e-6);

        // Running `make_appearance_head_with` afterward must also be a 0-compose no-op.
        let mut morphs = world
            .ecs_mut()
            .remove_resource::<crate::creature::character::HeroMorphs>()
            .unwrap();
        make_appearance_head_with(
            &mut state,
            looks,
            &mut tree,
            &install,
            &talks,
            &mut morphs,
            fake_compose,
        );
        assert_eq!(compose_calls.get(), 1, "no recompose after no-op StartAppearanceScene");
        assert_eq!(morphs.made_head().as_deref(), Some(initial_head.as_str()));

        // 2. When gender actually changes, `CharGenStartAppearanceScene 1 0` MUST reset and rebuild.
        world.ecs_mut().insert_resource(morphs);
        world.creature_mut(hero).unwrap().identity.gender = 2;
        assert!(appearance_message(
            "GUICharGen.CharGenStartAppearanceScene",
            &["1", "0"],
            &mut state,
            &mut tree,
            &mut world,
            &install,
            &talks,
        ));
        assert_eq!(
            world
                .ecs()
                .resource::<crate::creature::character::HeroMorphs>()
                .made_head(),
            None,
            "changed looks must reset head"
        );
        assert_eq!(state.head_made, None);
        assert_eq!(state.sliders_for, Some((Looks::of_hero(&world), 0.0)));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn appearance_head_never_composes_mismatched_preset_after_import() {
        let dir = std::env::temp_dir().join(format!("paragon_chargen_import_head_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = paragon_assets::Index::build(&dir, None, None).expect("empty index");
        let talks = Talks::default();
        let human_male = Looks {
            race: 3,
            gender: 1,
            background: 0,
        };
        let elf_female = Looks {
            race: 2,
            gender: 2,
            background: 1,
        };
        let mut state = CharGenState {
            morph_config: Some(paragon_assets::MorphConfig::load(&[])),
            preset: empty_mop_preset(),
            sliders_for: Some((human_male, 0.0)),
            ..CharGenState::default()
        };
        let mut tree = Tree {
            front_end: 1,
            ..Tree::default()
        };
        tree.appearance.sliders.push(Slider {
            id: 0x05,
            group: 1,
            name: "Sentinel".to_owned(),
            stored: 0.0,
            value: 0.0,
            min: -1.0,
            max: 1.0,
            integral: false,
        });
        let mut morphs = crate::creature::character::HeroMorphs::default();
        let mut called = false;
        make_appearance_head_with(
            &mut state,
            elf_female,
            &mut tree,
            &install,
            &talks,
            &mut morphs,
            |_, _| {
                called = true;
                Err("must not compose mismatched preset".into())
            },
        );
        assert!(!called, "mismatched sliders_for must never compose a stale preset head");
        assert_eq!(morphs.made_head(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn appearance_head_does_not_mark_hero_morphs_changed_on_noop_frame() {
        #[derive(Resource, Default)]
        struct ObservedChanged(bool);
        fn observe(morphs: Res<crate::creature::character::HeroMorphs>, mut obs: ResMut<ObservedChanged>) {
            obs.0 = morphs.is_changed();
        }
        let dir = std::env::temp_dir().join(format!("paragon_chargen_noop_morphs_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = paragon_assets::Index::build(&dir, None, None).expect("empty index");
        let tree = SharedTree::default();
        {
            let mut t = tree.lock();
            t.front_end = 1;
            t.chargen_creature = Some(Member {
                race: 3,
                gender: 1,
                ..Default::default()
            });
        }
        let mut app = App::new();
        app.insert_resource(tree)
            .insert_resource(Install(std::sync::Arc::new(install)))
            .init_resource::<Talks>()
            .init_resource::<CharGenState>()
            .init_resource::<crate::creature::character::HeroMorphs>()
            .init_resource::<ObservedChanged>()
            .add_systems(Update, (appearance_head, observe).chain());
        // First update sees resource addition (`is_added` => `is_changed`).
        app.update();
        // Second update with no new head composed must leave `HeroMorphs` unchanged so
        // `ui::stage::keep_figure` does not despawn/respawn the paperdoll every frame.
        app.update();
        assert!(
            !app.world().resource::<ObservedChanged>().0,
            "appearance_head must not mark HeroMorphs changed on a no-op frame"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reset_creature_clears_imported_morph_and_hero_folder() {
        let dir = std::env::temp_dir().join(format!("paragon_chargen_reset_morph_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = paragon_assets::Index::build(&dir, None, None).expect("empty index");
        let talks = Talks::default();
        let mut world = paragon_core::world::World::default();
        let mut morphs = crate::creature::character::HeroMorphs::default();
        morphs.embed_morph(vec![1, 2, 3, 4]);
        world.ecs_mut().insert_resource(morphs);
        world
            .ecs_mut()
            .insert_resource(crate::save::savewrite::HeroFolder(Some("ImportedWarden".into())));

        let mut state = CharGenState::default();
        let mut tree = Tree::default();
        assert!(appearance_message(
            "GUICharGen.CharGenResetCreature",
            &[],
            &mut state,
            &mut tree,
            &mut world,
            &install,
            &talks,
        ));

        let morphs = world.ecs().resource::<crate::creature::character::HeroMorphs>();
        assert!(
            morphs.hero_morph_bytes().is_empty(),
            "CharGenResetCreature must clear imported embedded morph bytes"
        );
        assert!(morphs.made_head().is_none());
        assert_eq!(
            world.ecs().resource::<crate::save::savewrite::HeroFolder>().0,
            None,
            "CharGenResetCreature must reset HeroFolder so a new hero does not inherit an imported folder"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
