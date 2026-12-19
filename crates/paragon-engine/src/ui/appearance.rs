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
use paragon_formats::{gff4, head_preset};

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

trait RecipeMut {
    fn set_part(&mut self, slot: u32, model: &str);
    fn set_tint(&mut self, slot: u32, tint: &str);
    fn set_value(&mut self, node: &str, parameter: &str, index: i32, value: f32);
    fn set_texture(&mut self, node: &str, parameter: &str, texture: &str);
    fn set_model(&mut self, model: &str, weight: f32);
    fn model_weight(&mut self, model: &str) -> f32;
    fn models_snapshot(&mut self) -> Vec<(String, f32)>;
}

impl RecipeMut for HeadPreset {
    fn set_part(&mut self, slot: u32, model: &str) {
        Self::set_part(self, slot, model);
    }

    fn set_tint(&mut self, slot: u32, tint: &str) {
        Self::set_tint(self, slot, tint);
    }

    fn set_value(&mut self, node: &str, parameter: &str, index: i32, value: f32) {
        Self::set_value(self, node, parameter, index, value);
    }

    fn set_texture(&mut self, node: &str, parameter: &str, texture: &str) {
        Self::set_texture(self, node, parameter, texture);
    }

    fn set_model(&mut self, model: &str, weight: f32) {
        Self::set_model(self, model, weight);
    }

    fn model_weight(&mut self, model: &str) -> f32 {
        self.models()
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(model))
            .map_or(0.0, |(_, w)| *w)
    }

    fn models_snapshot(&mut self) -> Vec<(String, f32)> {
        self.models()
    }
}

impl RecipeMut for head_preset::Preset {
    fn set_part(&mut self, slot: u32, model: &str) {
        let slot = slot as usize;
        if self.parts.len() <= slot {
            self.parts.resize(slot + 1, String::new());
        }
        model.clone_into(&mut self.parts[slot]);
    }

    fn set_tint(&mut self, slot: u32, tint: &str) {
        let slot = slot as usize;
        if self.tints.len() <= slot {
            self.tints.resize(slot + 1, String::new());
        }
        tint.clone_into(&mut self.tints[slot]);
    }

    fn set_value(&mut self, node: &str, parameter: &str, index: i32, value: f32) {
        if let Some(existing) = self
            .values
            .iter_mut()
            .find(|v| v.node == node && v.parameter == parameter && v.index == index)
        {
            existing.value = value;
        } else {
            self.values.push(head_preset::MaterialValue {
                node: node.to_owned(),
                parameter: parameter.to_owned(),
                index,
                value,
            });
        }
    }

    fn set_texture(&mut self, node: &str, parameter: &str, texture: &str) {
        if let Some(existing) = self
            .textures
            .iter_mut()
            .find(|t| t.node == node && t.parameter == parameter)
        {
            texture.clone_into(&mut existing.texture);
        } else {
            self.textures.push(head_preset::Texture {
                node: node.to_owned(),
                parameter: parameter.to_owned(),
                texture: texture.to_owned(),
            });
        }
    }

    fn set_model(&mut self, model: &str, weight: f32) {
        self.models.retain(|m| !m.model.eq_ignore_ascii_case(model));
        if weight.abs() > 0.001 {
            self.models.push(head_preset::ModelWeight {
                model: model.to_owned(),
                weight,
            });
        }
    }

    fn model_weight(&mut self, model: &str) -> f32 {
        self.models
            .iter()
            .find(|m| m.model.eq_ignore_ascii_case(model))
            .map_or(0.0, |m| m.weight)
    }

    fn models_snapshot(&mut self) -> Vec<(String, f32)> {
        self.models.iter().map(|m| (m.model.clone(), m.weight)).collect()
    }
}

fn apply_edit_mut(edit: &Edit, p: &mut impl RecipeMut) {
    match edit {
        Edit::Part(slot, name) => p.set_part(*slot, name),
        Edit::Tint(slot, name) => p.set_tint(*slot, name),
        Edit::Value(node, parameter, index, value) => p.set_value(node, parameter, *index, *value),
        Edit::Texture(node, parameter, name) => p.set_texture(node, parameter, name),
    }
}

/// An edit of core's (the editor's reset and a preset's load, [`load_preset`]) made on a parsed preset.
pub(crate) fn apply_edit(edit: &Edit, p: &mut HeadPreset) {
    apply_edit_mut(edit, p);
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
fn slider_target(p: &mut impl RecipeMut, name: &str, weight: f32) {
    let base = slider_base_of(name);
    let old = p.model_weight(name);
    let held = p.model_weight(base);
    p.set_model(base, slider_base_weight(held, old, weight));
    p.set_model(name, weight);
}

fn apply_head_recipe(p: &mut impl RecipeMut, head: &HeadOf) {
    let rg = race_gender(head.race, head.gender);
    let male = head.gender == 1;
    let config = head.config;
    for edit in head.loaded {
        apply_edit_mut(edit, p);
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
    // A list slider's entry: the value cut to its whole part, as each list setter of the editor's converts it
    // (`SetHair` 0x008052C0, `SetBeard` 0x008055C0, `SetHairColor` 0x008056A0, `SetEyebrowColor` 0x008051E0,
    // `SetEyeColor` 0x00804C60, `SetSkinComplexion` 0x00805800, `SetSkinTone` 0x00805A00, `SetEyeShadowColor`
    // 0x00804D40, `SetBlushColor` 0x00805AE0, `SetLipColor` 0x00805D00: a chop-mode FISTP each).
    let entry = |kind: &str, at: f32| entry_of(config.list(kind, rg), at.trunc());
    // The sliders' own targets out (0x0080AB30), then weighed from the values (core's apply_slider_values, 0x00808510),
    // each through SetSliderTargetWeight (0x00807F10), which keeps the mesh's base target at minus the sum of the
    // targets.
    for (name, w) in apply_slider_values(rg, stored) {
        slider_target(p, name, w);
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
            // The eyebrows: component n of FaceM1's g_vFacialHairWeights, the others of 0 to 3 cleared; a value below 0
            // none. n is the value cut to its whole part (`SetEyebrows` 0x00803DC0: the test at 0x00803E9F, the
            // chop-mode FISTP at 0x00803F05).
            0x25 => {
                let brow = (v >= 0.0).then_some(v as i32);
                for c in 0..4 {
                    p.set_value(face, hair_weights, c, if brow == Some(c) { 1.0 } else { 0.0 });
                }
            }
            // The stubble: components 4 to 7 by bits 0 to 3 of the value cut to its whole part (`SetStubble`
            // 0x00803F60, the chop-mode FISTP at 0x00803FB7).
            0x26 => {
                let bits = v as i32;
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
            apply_edit_mut(&edit, p);
        }
    } else if moved(0x24).is_some()
        && let Some(component) = set_tattoo_intensity(was, &tattoos)
    {
        p.set_value(face, TATTOO_PARAMETERS, component, intensity);
    }
    // What the build takes out of the recipe and sets in it (core's build_morph_recipe, 0x00809980): a beard's jaw and
    // chin targets through `SetSliderTargetWeight` with keep false ([`slider_target`]), then the gender's setters.
    let models = p.models_snapshot();
    let held = |name: &str| {
        models
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map_or(0.0, |(_, w)| *w)
    };
    let (taken_out, edits) = build_morph_recipe(&beard, held, male, head.race, &lists(config, rg), stored);
    for name in taken_out {
        slider_target(p, name, 0.0);
    }
    for edit in &edits {
        apply_edit_mut(edit, p);
    }
}

/// Builds the full editable head preset recipe (parts, tints, models, material values/vectors, textures) for `.chr`
/// serialization.
pub(crate) fn build_preset(head: &HeadOf) -> Result<head_preset::Preset, String> {
    let file = gff4::File::parse(head.preset).map_err(|e| format!("not a head preset: {e}"))?;
    let mut preset = file
        .root()
        .and_then(|root| root.child(0x3D0F4))
        .map(|embedded| head_preset::Preset::of(&embedded))
        .or_else(|| head_preset::from_file(&file))
        .ok_or_else(|| "missing head preset".to_owned())?;
    apply_head_recipe(&mut preset, head);
    Ok(preset)
}

/// The head the editor makes (CommandCreateMorph's copy of it, 0x00809980), composed by core, and the same head as the
/// morph file the engine keeps in the hero and its saves.
pub(crate) fn compose(install: &Index, head: &HeadOf) -> Result<(Morph, Vec<u8>), String> {
    let mut p = HeadPreset::parse(head.preset).map_err(|e| e.to_string())?;
    apply_head_recipe(&mut p, head);
    let base = install
        .read(HEAD_FILE_BASE)
        .map_err(|e| format!("{HEAD_FILE_BASE}: {e}"))?;
    p.compose_file(install, &base, HERO_MORPH_NAME)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A human man's recipe (race 3, gender 1) after the movie moved `moved`, on an empty preset.
    fn recipe(moved: &[(u8, f32)]) -> head_preset::Preset {
        let names = |prefix: &str| (0..4).map(|n| format!("{prefix}{n}")).collect::<Vec<_>>();
        let config = MorphConfig {
            lists: vec![
                ("beards".to_owned(), Some(0), names("beard")),
                ("skin_colors".to_owned(), None, names("skin")),
            ],
        };
        let mut preset = head_preset::Preset::default();
        let head = HeadOf {
            config: &config,
            race: 3,
            gender: 1,
            background: 0,
            preset: &[],
            loaded: &[],
            sliders: &[],
            moved,
        };
        apply_head_recipe(&mut preset, &head);
        preset
    }

    fn facial_hair(preset: &head_preset::Preset, index: i32) -> Option<f32> {
        preset
            .values
            .iter()
            .find(|v| v.node == "FaceM1" && v.parameter == "g_vFacialHairWeights" && v.index == index)
            .map(|v| v.value)
    }

    /// `SetEyebrows` (0x00803DC0) weighs the component the value cuts to: 1.6 is eyebrow 1, not the 2 it rounds to.
    #[test]
    fn eyebrows_take_the_component_the_value_cuts_to() {
        let preset = recipe(&[(0x25, 1.6)]);
        assert_eq!(
            [0, 1, 2, 3].map(|c| facial_hair(&preset, c)),
            [Some(0.0), Some(1.0), Some(0.0), Some(0.0)]
        );
    }

    /// `SetEyebrows` (0x00803DC0) weighs no component for a value below 0, though such a value cuts to 0.
    #[test]
    fn eyebrows_below_zero_weigh_no_component() {
        let preset = recipe(&[(0x25, -0.5)]);
        assert_eq!([0, 1, 2, 3].map(|c| facial_hair(&preset, c)), [Some(0.0); 4]);
    }

    /// `SetStubble` (0x00803F60) reads the bits of the value cut to its whole part: 5.9 is bits 0 and 2 (5), not the
    /// bits 1 and 2 of the 6 it rounds to.
    #[test]
    fn stubble_bits_are_those_of_the_cut_value() {
        let preset = recipe(&[(0x26, 5.9)]);
        assert_eq!(
            [4, 5, 6, 7].map(|c| facial_hair(&preset, c)),
            [Some(1.0), Some(0.0), Some(1.0), Some(0.0)]
        );
    }

    /// The list setters index their list by the value cut to its whole part (`SetBeard` 0x008055C0, `SetSkinTone`
    /// 0x00805A00): 1.7 is entry 1 and 2.9 entry 2, not the entries 2 and 3 they round to.
    #[test]
    fn list_sliders_take_the_entry_the_value_cuts_to() {
        let preset = recipe(&[(0x2A, 1.7), (0x2D, 2.9)]);
        assert_eq!(preset.parts.get(3).map(String::as_str), Some("beard1"));
        assert_eq!(preset.tints.first().map(String::as_str), Some("skin2"));
    }
}
