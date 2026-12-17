/// The head-morph name `CAppearance::SaveToStruct` (0x00748E90) does not write (the wide string at 0x00B1BB38, pushed
/// at 0x00748FEB): the name `GUIPaperdoll::CommitHeadMorph` (0x00803000) gives the morph file it puts in the save's own
/// field for the hero (SavegamePlayerMorph 16950), which is not a resource to load by name.
pub const UNSAVED_MORPH_NAME: &str = "Head_Morph";

/// `CAppearance::SetMorphName` (0x00747BA0): the name an appearance keeps for its head morph (+0x1C8) is the one given,
/// cut before its first '.' where that is past the first character (`std::wstring::find('.', 0)` at 0x00747BD7, `JG`
/// at 0x00747BDE, `ECString::Left` at 0x00747BEC), so a template's `dm_camp_bodahn.mor` is kept as `dm_camp_bodahn`.
/// The template's read (`CAppearance::ReadFromGff3` 0x00748AE0, its HeadMorph at 0x00748CB9), a save's
/// (`LoadFromStruct` 0x0074A890) and the head's reset (`ResetHead` 0x0074BA60, with "") all store through it.
pub fn set_morph_name(name: &str) -> &str {
    match name.find('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    }
}

/// The head-morph name `CAppearance::SaveToStruct` (0x00748E90) writes (GFF4 0x3FC8, 0x00748FD5 to 0x00749003): the
/// appearance's (+0x1C8), none where it is [`UNSAVED_MORPH_NAME`] exactly, in that case (0x004C0E80 at 0x00748FF2 is
/// `std::wstring::compare` over the whole of both, answering whether they differ), which leaves the field as the
/// save's making left it.
pub fn saved_morph_name(name: &str) -> Option<&str> {
    (name != UNSAVED_MORPH_NAME).then_some(name)
}

/// A figure's animation scale, from its appearance's row of apr_base (CAppearance::ApplyModelScale 0x006A13C0, called
/// at the end of SetupHeadParts 0x006BFCD0, where it gets there: [`super::HeadPartsSetup::built`]): ModelScaleX,
/// ModelScaleY and ModelScaleZ (0xA3977767, 0xBA8C4626, 0x91A115E5), all three or none: the first column the row cannot
/// give leaves the figure's scale as it was, (1, 1, 1) (CRules::GetFloat false). `cell` reads a column of the row by
/// name.
///
/// It is not a scale of the model. The exe hands the three to slot 0x7C of the creature's AnimBase (the call at
/// 0x006A1444; the slot is 0x00A5D330, the vftable's entry at 0x00B59618), which forwards them to slot 0x30 of the
/// current model's animatable side, `Object::SetAnimationScaleVector` 0x0054F7C0: that only stores them at the object's
/// +0x290. No node is scaled: the meshes, the nodes' rest places, the hooks, weapons and effects stay as the model's
/// file has them, and so do the walk capsule and personal space, which read other columns. What the stored vector does
/// is [`clip_translation_scale`].
pub fn model_scale(cell: impl Fn(&str) -> Option<f32>) -> Option<[f32; 3]> {
    Some([cell("ModelScaleX")?, cell("ModelScaleY")?, cell("ModelScaleZ")?])
}

/// A figure with no animation scale stored: the object's +0x290 as its constructor leaves it (`animationScale(1.0f,
/// 1.0f, 1.0f)`, 0x0054F990's initialiser list).
pub const UNIT_ANIMATION_SCALE: [f32; 3] = [1.0, 1.0, 1.0];

/// What a clip's translation keys are multiplied by, axis by axis, on a figure whose animation scale is `figure`
/// ([`model_scale`], [`UNIT_ANIMATION_SCALE`] where none was stored), `ignore_scale` being the clip file's
/// AnimationIgnoreScale (4040, read by `ModelAnimation::Load` 0x00815FB0 into the clip's +0x2F).
///
/// `ModelAnimationTree::CollectActiveClips` (0x008149D0) gives each clip it lists, on the normal, the override and the
/// additive list alike, the object's animation scale, or (1, 1, 1) where the clip's +0x2F is 1 (the test at
/// 0x00814AC6). The vector3 sampler `SampleVector3Track` (0x00811A60) ends by multiplying the key it blended by that
/// vector, x by x, y by y, z by z (`FMUL` at 0x00811AFE, 0x00811B05 and 0x00811B10), before the clips are blended with
/// one another. The rotation, float and vector4 samplers (0x008118D0, 0x00811330, 0x00811B20) are handed the same
/// vector and never read it.
///
/// So the scale is on the sampled key alone, a delta from the node's rest: the node goes to its rest plus the scaled
/// key. Every vector3 track the model's nodes export is one (its nodes' translations, the root's among them); a
/// rotation is not, and neither is the creature's own travel, which is the `.gad`'s gob channels read by
/// `AnimClip::GetRootTranslation` (0x00A39260) under the root motion's own scale (`ai::movement::root_motion`).
pub fn clip_translation_scale(figure: [f32; 3], ignore_scale: bool) -> [f32; 3] {
    if ignore_scale { UNIT_ANIMATION_SCALE } else { figure }
}

/// The model kinds `CAppearance::GetModelKind` (0x007490D0) answers by the first letter of apr_base's `ModelType`,
/// lowered (its switch from 0x00749177: `s` 1 at 0x0074918D, `w` 2 at 0x00749194, `h` 4 at 0x0074919B, `p` 8 at
/// 0x007491A2). `s` and `w` take the row's `ModelName` whole, `h` is a hybrid, `p` a humanoid built from parts
/// (`BuildAppearanceModel` 0x006C0DE0).
pub const MODEL_KIND_S: u32 = 1;
pub const MODEL_KIND_W: u32 = 2;
pub const MODEL_KIND_H: u32 = 4;
pub const MODEL_KIND_P: u32 = 8;

/// `CAppearance::GetModelKind(original)` (0x007490D0) for the apr_base row `row` (the appearance's +0x58, or its +0x5A
/// with `original`; the caller picks the row): row 0 is [`MODEL_KIND_S`] (0x00749117) without the table being read;
/// else the row's `ModelType` (0x5D092182) lowered (`String::ToLowerAscii` 0x004C3970), its first letter's kind, and 0
/// for another letter, an empty cell or none (0x00749148).
pub fn get_model_kind(data: &dyn crate::world::game::Data, row: i32) -> u32 {
    model_kind_of_row(row, || crate::tables::apr_base::model_type(data, row))
}

/// [`get_model_kind`] for a caller that reads apr_base itself: `model_type` gives the row's `ModelType` cell, none
/// where the table has none, and is not asked for row 0.
pub fn model_kind_of_row(row: i32, model_type: impl FnOnce() -> Option<String>) -> u32 {
    // The row is the appearance's word, tested as one at 0x00749113.
    if row as u16 == 0 {
        return MODEL_KIND_S;
    }
    let Some(model_type) = model_type() else {
        return 0;
    };
    match model_type.chars().next().map(|c| c.to_ascii_lowercase()) {
        Some('s') => MODEL_KIND_S,
        Some('w') => MODEL_KIND_W,
        Some('h') => MODEL_KIND_H,
        Some('p') => MODEL_KIND_P,
        _ => 0,
    }
}

/// Part of `BuildAppearanceModel` (0x006C0DE0), whose model the host assembles: whether a creature of model `kind`
/// ([`get_model_kind`]) is given a head of parts. Its switch on the kind (0x006C1013, the table at 0x006C12EC) asks
/// `CAppearance::HeadModels` (0x0074B010) and lists the head's eyes and lashes for the lower levels
/// (`model_node::LOD_UNDRAWN_HEAD_SLOTS`) for [`MODEL_KIND_H`] (0x006C10E5) and [`MODEL_KIND_P`] (0x006C11BD) alone;
/// [`MODEL_KIND_S`] and [`MODEL_KIND_W`] (0x006C101A) load the row's one model and nothing over it, and
/// `SetupHeadParts` (0x006BFCD0) only tints that model's `mesh1` for them; any other kind loads nothing.
pub fn build_appearance_model_takes_head(kind: u32) -> bool {
    matches!(kind, MODEL_KIND_H | MODEL_KIND_P)
}

/// Part of `BuildAppearanceModel` (0x006C0DE0), whose model the host assembles: whether the player character without a
/// head morph of its own takes the morph its save holds (the save's player struct's SavegamePlayerMorph, field 16950
/// `PUSH 0x4236` at 0x006C0EBC, loaded into the appearance's head morph at 0x006C0F96): only while its appearance
/// (+0x58) is its original one (+0x5A), the two words compared at 0x006C0E93, so a shape the scripts gave it (the
/// Fade's forms) has no saved head over it. `original` is none for a creature whose original row was never set apart,
/// which is its row itself.
pub fn build_appearance_model_takes_player_morph(appearance: i32, original: Option<i32>) -> bool {
    original.is_none_or(|original| original as u16 == appearance as u16)
}

/// The hero's head morph by name, as `BuildAppearanceModel` (0x006C0DE0) leaves it on the hero's appearance: first
/// the appearance's named morph (`named`), which its `GetHeadMorph(true)` (0x0074A7C0) loads where the name is not
/// empty; only where that loads none, and only in the hero's own appearance
/// ([`build_appearance_model_takes_player_morph`]), the morph its save holds (`embedded`). With neither the head is the
/// model's own (`HeadModels` 0x0074B010), empty here. In a shape the scripts gave the hero, `SETAPPEARANCETYPE`
/// (0x00674C80) keeps the name (`CopyFrom`, then an empty `morphRef`), so only the named morph, and with none the head
/// is the shape's own, of its head rows in its worksheets (`PartModelName` 0x0074AB40, kind `h`: the Fade's spirit
/// form is an arcane horror with the arcane horror's head).
///
/// Left: a named morph the install lacks loads none in the exe, which then takes the save's; here the name is kept
/// and the host finds no such morph.
pub fn hero_head_morph(own_appearance: bool, embedded: Option<String>, named: Option<String>) -> String {
    named
        .filter(|name| !name.is_empty())
        .or_else(|| embedded.filter(|_| own_appearance))
        .unwrap_or_default()
}

/// The first head preset of a race (1 dwarf, 2 elf, 3 human) and gender (1 male, 2 female); empty for another: the
/// paperdoll's figure's head where the hero has none of its own, as `GUIPaperdoll::Refresh` (0x007B8470) with its
/// second argument set loads entry 0 of the race and gender's `heads` list (chargenmorphcfg.xml) and builds the
/// figure's head from it. The name is read as `<race><gender>_cps_p01.mop`, not from the list (`inferred`).
pub fn hero_preset(race: Option<i32>, gender: Option<i32>) -> String {
    let race = match race {
        Some(1) => 'd',
        Some(2) => 'e',
        Some(3) => 'h',
        _ => return String::new(),
    };
    let gender = if gender == Some(2) { 'f' } else { 'm' };
    format!("{race}{gender}_cps_p01.mop")
}
