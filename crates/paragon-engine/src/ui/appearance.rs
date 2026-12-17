//! Character creation's appearance page (#165): the slider groups and the sliders its right panel lists
//! (`GUICharGen.AppearanceSliderGroups`, `GUICharGen.AppearanceSliders`), which the engine's GUIPaperdoll builds for
//! the hero's race and gender.
//!
//! What was taken from where:
//! - The movie (chargen.gfx, AppearanceSoundSetScene.as:240-278, 390-492): it counts the groups and lists each one's
//!   `.Name` and observes its `.Enabled`; for the group chosen it counts the sliders and, for each whose `.Group` is
//!   that group, reads `.Name`, `.Value`, `.Min`, `.Max` and `.Integral`, observes `.Value` and writes a moved slider's
//!   value to it (SetValue). Group 9 is the voice list (SoundSetList_mc, from the sound set tables), no sliders.
//! - The engine, read in the GOG exe (disassembly, DAOLib's tools/daoexe.py; DAOLib dev/CHARGEN.md, "The appearance
//!   sliders and chargenmorphcfg.xml"): the groups are made with their talk-table names in this order at 0x0073B81B
//!   (374691 Preset, 374692, 374704, 374712, 374721, 374731, ...). 0x0080ADA0 builds the slider definitions, each an
//!   id, a talk-table label (374693 to 374757), a range, an integral flag and a getter and setter on the head; which it
//!   builds hangs on the creature (0x006A3650 at 0x0080C407: a male takes the beard and the stubble, a female the
//!   make-up). CharGenStartAppearance SceneMessage (0x00739D20) then adds them to the screen at 0x0073A0B1 to
//!   0x0073A44C through 0x00739B10(id, group), which leaves an id 0x0080ADA0 did not build: that call list is the order
//!   and the groups here. The list sliders' ranges are chargenmorphcfg.xml's lists' counts (core's
//!   preset::ReadMorphConfig).
//! - The running game (Eluvian's `data` on the tree, 2026-10-22, after CharGenStartAppearanceScene, for a human male
//!   and female, an elf male and a dwarf male): the names, groups, ranges and integral flags as listed here, the same
//!   as read, and the first values read back from the preset as 0x00805F20 does (below).
//!
//!
//! The head the sliders make (#172): the engine's editor, GUIPaperdoll's, read in the GOG exe (Ghidra over
//! DAOrigins.exe).
//! - A preset is loaded by 0x0080AC50: the editor reset (0x00808040: the values 0, the intensities 1, eyebrows -1), the
//!   preset's parts, tints, targets and material values taken (0x00809F50), the sliders' values read back from them
//!   (0x00805F20), and the sliders' own targets taken out again (0x0080AB30, through 0x00808510 with every value 0),
//!   what is left kept as the preset's own (+0x1E8).
//! - A slider's value is kept as the engine stores it (+0x1F8 + 4 * id): a morph slider's as a target weight, `weight`
//!   here (0x007FEBB0, with the race and gender's scales of 0x007FDD00), shown to the movie through `shown`
//!   (0x007FE9E0); the others as the movie gives it.
//! - Every change queues CommandCreateMorph (0x00802BF0), which makes the head from a copy of the editor (0x007C11D0 ->
//!   0x00809980): the preset's own targets, each morph slider's pair of targets (0x00808510: its negative half's weight
//!   on one, its positive half's on the other), the eye and nose shapes (0x007FE330, 0x007FE650: one target of a race
//!   and gender's list, with its weight), then a beard takes the jaw and chin shapes out (the 18 targets at
//!   0x00809980), a man loses the make-up, a woman the beard, and a woman or an elf the stubble. Core composes it
//!   (preset::ComposeHead) and the figure is made again with it.
//! - The list sliders' setters (hair, beard, colours, eyebrows, stubble, skin, make-up) are DAOLib dev/CHARGEN.md's
//!   table, "Choices and colours" (read), and their first values are read back as 0x00805F20 does: an entry's place in
//!   its list.
//!
//! A pair slider's value read back is one target's weight less its pair's (0x00805F20 at 0x00805F69 on: the positive
//! target's less the negative's); the slider setters 0x00809980 calls with a beard (0 into the mouth, cheek, chin and
//! jaw sliders) only store the slider (SetMouthHeight 0x00803300: the weight into +0x1F8 and a queued update), the
//! targets having been written by ApplySliderValues (0x00808510) before. Left: the tattoos (0x22 to 0x24: their list is
//! the paperdoll's +0x2C4 vector, which 0x00805F20 walks), the head swapped alone on the figure (the engine's
//! ApplyMorph keeps the figure and its animation; here the figure is made again).

use paragon_assets::{HeadPreset, Index, Morph, MorphConfig};

use paragon_core::gui::panels::appearance::*;

/// The config's lists bound to a race and gender, as core's rules take them ([`Lists`]).
pub(crate) fn lists<'a>(config: &'a MorphConfig, rg: u8) -> impl Fn(&str) -> &'a [String] + 'a {
    move |kind| config.list(kind, rg)
}

/// A composed preset as core's rules read it: its parts, tints, FaceM1's textures and vectors and HairM1's vectors.
pub(crate) fn preset_head(m: &Morph) -> PresetHead<'_> {
    let node = |name: &str| {
        m.parameters
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, p)| p)
    };
    let face = node("FaceM1");
    PresetHead {
        parts: &m.parts,
        tints: &m.tints,
        face_textures: face.map_or(&[], |p| p.textures.as_slice()),
        face_vectors: face.map_or(&[], |p| p.vectors.as_slice()),
        hair_vectors: node("HairM1").map_or(&[], |p| p.vectors.as_slice()),
    }
}

/// What the head is made from: the race and gender, the preset's file, the sliders as built (their read-back values)
/// and the ones the movie has moved since, with their new values.
pub(crate) struct HeadOf<'a> {
    pub(crate) config: &'a MorphConfig,
    pub(crate) race: i32,
    pub(crate) gender: i32,
    pub(crate) background: i32,
    pub(crate) preset: &'a [u8],
    /// What the preset's load adds to the recipe ([`load_preset`]).
    pub(crate) loaded: &'a [Edit],
    pub(crate) sliders: &'a [Slider],
    pub(crate) moved: &'a [(u8, f32)],
}

/// Whether the head has a beard (core's [`bearded`] over the head's sliders).
pub(crate) fn head_bearded(head: &HeadOf) -> bool {
    bearded(head.sliders, head.moved)
}

/// An edit of core's (the editor's reset and a preset's load, [`load_preset`]) made on a parsed preset.
pub(crate) fn apply_edit(edit: &Edit, p: &mut HeadPreset) {
    match edit {
        Edit::Part(slot, name) => p.set_part(*slot, name),
        Edit::Tint(slot, name) => p.set_tint(*slot, name),
        Edit::Value(node, parameter, index, value) => p.set_value(node, parameter, *index, *value),
        Edit::Texture(node, parameter, name) => p.set_texture(node, parameter, name),
    }
}

/// Result of loading a head preset: the reset/race edits applied on top of the file, the composed morph for reading
/// slider defaults back, and the preset's blend-target weights.
pub(crate) struct LoadedPreset {
    pub(crate) edits: Vec<Edit>,
    pub(crate) morph: Option<Morph>,
    pub(crate) models: Vec<(String, f32)>,
}

/// What the editor's reset (core's [`reset_morph_editor`], 0x00808040) and the preset's load (`LoadHeadPresetFile`,
/// 0x00809F50) leave in the recipe beyond the file: parses `preset` once, composes to compute the reset edits and race
/// rule (a Dalish elf and a dwarf commoner wear the first tattoo, `SetTattoo(1.0)` 0x008039B0), and reuses the composed
/// morph directly when no edits were added instead of composing a second time.
pub(crate) fn load_preset(
    install: &Index,
    preset: &[u8],
    race: i32,
    gender: i32,
    background: i32,
    config: &MorphConfig,
    apply_race_rule: bool,
) -> LoadedPreset {
    let rg = race_gender(race, gender);
    let mut parsed = HeadPreset::parse(preset).ok();
    let made = parsed.as_ref().and_then(|p| p.compose(install).ok());
    let file = made.as_ref().map(preset_head);
    let mut edits = reset_morph_editor(file.as_ref(), config.list("tattoo_colors", rg));
    let tattoos = tattoo_list(race, background, config.list("tattoos", rg));
    if apply_race_rule && default_tattoo(race, background) {
        edits.extend(set_tattoo(
            RESET_TATTOO,
            DEFAULT_TATTOO,
            RESET_TATTOO_INTENSITY,
            &tattoos,
        ));
    }
    let morph = if edits.is_empty() {
        made
    } else if let Some(p) = parsed.as_mut() {
        for edit in &edits {
            apply_edit(edit, p);
        }
        p.compose(install).ok()
    } else {
        None
    };
    let models = parsed.as_mut().map_or_default(HeadPreset::models);
    LoadedPreset { edits, morph, models }
}

/// The .mor the made head is written over (core's morph::Write takes any of the game's: they share one set of
/// templates): character creation's own base head, face.erf's.
const HEAD_FILE_BASE: &str = "hm_pcc_b01.mor";

/// The name the engine gives the hero's head when it writes it as a morph file into the hero (0x00803000: the paper
/// creature's head written by GraphicsStructures::Morph, 0x0056FA20, as "Head_Morph", its bytes put in the player
/// character's SavegamePlayerMorph, 16950, as the appearance and voice page is left, 0x00736EDA), as a save of the
/// original holds it.
const HERO_MORPH_NAME: &str = "Head_Morph";

/// One slider target set as SetSliderTargetWeight (0x00807F10) sets it, with keep false (0x00807F94 tests it): the
/// mesh's base target (UH_UEM_BASa_0 for a UEM_ target, UH_ULM_BASa_0 for ULM_, else UH_UHM_BASa_0: the mesh argument
/// 1, 2, 0 of 0x00807F9D to 0x00807FE1) takes the target's old weight back (the add at 0x00807FC6), then minus the new
/// weight (the add at 0x00808001), and the target is set (0x00808024).
fn slider_target(p: &mut HeadPreset, name: &str, weight: f32) {
    let base = slider_base_of(name);
    let weight_of = |p: &mut HeadPreset, name: &str| {
        p.models()
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map_or(0.0, |(_, w)| *w)
    };
    let old = weight_of(p, name);
    let held = weight_of(p, base);
    p.set_model(base, slider_base_weight(held, old, weight));
    p.set_model(name, weight);
}

/// The head the editor makes (CommandCreateMorph's copy of it, 0x00809980), composed by core, and the same head as the
/// morph file the engine keeps in the hero and its saves.
pub(crate) fn compose(install: &Index, head: &HeadOf) -> Result<(Morph, Vec<u8>), String> {
    let rg = race_gender(head.race, head.gender);
    let male = head.gender == 1;
    let config = head.config;
    let mut p = HeadPreset::parse(head.preset).map_err(|e| e.to_string())?;
    for edit in head.loaded {
        apply_edit(edit, &mut p);
    }
    let tattoos = tattoo_list(head.race, head.background, config.list("tattoos", rg));
    let moved = |id: u8| head.moved.iter().find(|(i, _)| *i == id).map(|(_, v)| *v);
    let first = |id: u8| head.sliders.iter().find(|s| s.id == id);
    // The value a slider stands at (the editor's): the movie's made the editor's, else the one read back. A beard's
    // zeroing of the thirteen mouth, cheek, chin and jaw sliders comes after the head's sliders are applied
    // (`BuildMorphRecipe` 0x00809980: `ApplySliderValues` at 0x008099BC first, the setters at 0x00809B1D onward store
    // the zero in the slider and queue an update, not rewriting the targets), so the head is composed from the values
    // the sliders stand at, and only the eighteen targets below are taken out of it.
    let stored = |id: u8| -> Option<f32> {
        match moved(id) {
            Some(v) if is_weight(id) => Some(weight(rg, id, v)),
            Some(v) => Some(v),
            None => first(id).map(|s| s.stored),
        }
    };
    let entry = |kind: &str, at: f32| entry_of(config.list(kind, rg), at);
    // The sliders' own targets out (0x0080AB30), then weighed from the values (core's apply_slider_values, 0x00808510),
    // each through SetSliderTargetWeight (0x00807F10), which keeps the mesh's base target at minus the sum of the
    // targets.
    for (name, w) in apply_slider_values(rg, stored) {
        slider_target(&mut p, name, w);
    }
    // The list sliders the movie moved, by their setters (DAOLib dev/CHARGEN.md, "Choices and colours").
    let face = "FaceM1";
    let hair_weights = "g_vFacialHairWeights";
    let mask = "mml_vTintMaskColours";
    let mut beard = first(0x2A).map_or(String::new(), |s| entry("beards", s.stored));
    for &(id, v) in head.moved {
        match id {
            // The hair: its model into part 2, and its cut c (not 0) as HairM1's g_vFacialHairWeights component c + 3,
            // the old hair's set back to 0.
            0x29 => {
                p.set_part(2, &entry("hairs", v));
                let cut = |at: f32| entry("hair_cuts", at).parse::<i32>().unwrap_or(0);
                if let Some(old) = first(0x29).map(|s| cut(s.stored)).filter(|c| *c != 0) {
                    p.set_value("HairM1", hair_weights, old + 3, 0.0);
                }
                let new = cut(v);
                if new != 0 {
                    p.set_value("HairM1", hair_weights, new + 3, 1.0);
                }
            }
            0x2A => {
                beard = entry("beards", v);
                p.set_part(3, &beard);
            }
            0x2B => {
                p.set_tint(3, &entry("hair_colors", v));
                p.set_tint(11, &entry("crew_cut_colors", v));
            }
            // The eyebrows: component n of FaceM1's g_vFacialHairWeights, the others of 0 to 3 cleared; -1 none.
            0x25 => {
                for c in 0..4 {
                    p.set_value(face, hair_weights, c, if c == v.round() as i32 { 1.0 } else { 0.0 });
                }
            }
            // The stubble: components 4 to 7 by the value's bits 0 to 3.
            0x26 => {
                let bits = v.round() as i32;
                for b in 0..4 {
                    p.set_value(face, hair_weights, 4 + b, if bits & (1 << b) != 0 { 1.0 } else { 0.0 });
                }
            }
            0x27 => p.set_tint(10, &entry("brow_stubble_colors", v)),
            7 => p.set_tint(2, &entry("eyes_colors", v)),
            // The skin: the diffuse texture, and the normal map of the same name with its last letter made `n`.
            0x2C => {
                let skin = entry("skins", v);
                let bare = skin.rsplit_once('.').map_or(skin.as_str(), |(b, _)| b);
                p.set_texture(face, "mml_tDiffuse", bare);
                if let Some(stem) = bare.get(..bare.len().saturating_sub(1)) {
                    p.set_texture(face, "mml_tNormalMap", &format!("{stem}n"));
                }
            }
            0x2D => p.set_tint(0, &entry("skin_colors", v)),
            // The make-up: a colour into its tint slot and its intensity into its component of mml_vTintMaskColours (0
            // where the colour is none); an intensity into its component.
            8 | 0x2E | 0x30 => {
                let (kind, slot, component, intensity) = match id {
                    8 => ("eyes_makeup_colors", 4, 1, 9),
                    0x2E => ("blush_makeup_colors", 5, 2, 0x2F),
                    _ => ("lip_makeup_colors", 1, 0, 0x31),
                };
                let colour = entry(kind, v);
                p.set_tint(slot, &colour);
                p.set_value(face, mask, component, makeup_strength(&colour, stored(intensity)));
            }
            9 => p.set_value(face, mask, 1, v),
            0x2F => p.set_value(face, mask, 2, v),
            0x31 => p.set_value(face, mask, 0, v),
            // The tattoo colour: its entry of `tattoo_colors`, the value cut not rounded, into four tint slots (core's
            // set_tattoo_color, SetTattooColor 0x00804F60).
            0x23 => {
                let colour = set_tattoo_color(v, config.list("tattoo_colors", rg));
                for slot in TATTOO_TINT_SLOTS {
                    p.set_tint(slot, colour);
                }
            }
            _ => {}
        }
    }
    // The tattoo: a moved Tattoo slider through core's set_tattoo (SetTattoo 0x008039B0), with the intensity it stands
    // at; an intensity alone goes to the standing tattoo's component where the Tattoo slider stands at a tattoo (core's
    // set_tattoo_intensity, SetTattooIntensity 0x00803C80).
    let was = first(0x22).map_or(RESET_TATTOO, |s| s.stored);
    let intensity = moved(0x24)
        .or_else(|| first(0x24).map(|s| s.stored))
        .unwrap_or(RESET_TATTOO_INTENSITY);
    if let Some(now) = moved(0x22) {
        for edit in set_tattoo(was, now, intensity, &tattoos) {
            apply_edit(&edit, &mut p);
        }
    } else if moved(0x24).is_some()
        && let Some(component) = set_tattoo_intensity(was, &tattoos)
    {
        p.set_value(face, TATTOO_PARAMETERS, component, intensity);
    }
    // What the build takes out of the recipe and sets in it (core's build_morph_recipe, 0x00809980): a beard's jaw and
    // chin targets through `SetSliderTargetWeight` with keep false ([`slider_target`]), then the gender's setters.
    let models = p.models();
    let held = |name: &str| {
        models
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map_or(0.0, |(_, w)| *w)
    };
    let (taken_out, edits) = build_morph_recipe(&beard, held, male, head.race, &lists(config, rg), stored);
    for name in taken_out {
        slider_target(&mut p, name, 0.0);
    }
    for edit in &edits {
        apply_edit(edit, &mut p);
    }
    let base = install
        .read(HEAD_FILE_BASE)
        .map_err(|e| format!("{HEAD_FILE_BASE}: {e}"))?;
    p.compose_file(install, &base, HERO_MORPH_NAME)
        .map_err(|e| e.to_string())
}
