use crate::convert;
use crate::creature::character::WeaponPart;
use crate::world::level::loader::Loader;
use crate::world::level::model_tree::{Assembly, ItemTint, morph_node_parameters};
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::animation::character::tint_slot;
use paragon_core::rendering::model_node::LodUndrawn;
use paragon_core::world::area::{height_from_apr_base, size_from_apr_base};
use paragon_data::tables::{Cell, Tables};

/// A creature's size as its appearance object keeps it (CAppearance +0x68):
/// `paragon_core::world::area::size_from_apr_base` (0x00748A40) of its apr_base row (the columns by their names'
/// hashes: CRC-32 of the UTF-16 names), its height the one its sizing stored where `height` gives it (core's
/// `appearance::height`), else the row's at `gender`.
pub fn appearance_size(install: &Index, appearance: i32, gender: i32, height: Option<f32>) -> f32 {
    let number = |column: &str| {
        install
            .worksheet_cell(paragon_core::tables::apr_base::ID, appearance, column)
            .ok()
            .and_then(|c| c.number())
            .map(|v| v as f32)
    };
    let mut size = size_from_apr_base(number, gender);
    if let Some(height) = height {
        size.height = height;
    }
    size.size()
}

/// A creature's height as its appearance object keeps it (CAppearance +0x64, set by 0x007484E0 from 0x00748A40):
/// `height_from_apr_base` of its merged apr_ row.
pub fn appearance_height(install: &Index, appearance: i32, gender: i32) -> f32 {
    let number = |column: &str| {
        install
            .worksheet_cell(2, appearance, column)
            .ok()
            .and_then(|c| c.number())
            .map(|h| h as f32)
    };
    height_from_apr_base(number, gender)
}

/// The looks a creature is drawn from where they are not its template's alone: its appearance as the scripts set it,
/// where that is not its template's (a shape taken), else its template in what it wears now (a loaded game's: Anora in
/// her disguise; a scaled item's material), nothing included (Alistair stripped in Fort Drakon's cell): the
/// appearance's slots are its items' whoever it is (0x006C16E0 -> 0x00748DA0).
pub fn creature_look(install: &Index, world: &paragon_core::world::World, id: u32) -> Option<paragon_assets::Look> {
    let object = world.get(id)?;
    let creature = world.creature(id);
    let appearance = world.model_state(id).map_or(0, |m| m.appearance);
    creature_look_from_parts(install, object, creature, appearance, world.holdings(id), || {
        crate::creature::character::worn_items(world, id)
    })
}

/// Typed-ECS counterpart to [`creature_look`] so systems can build a creature's look without borrowing `&World`.
pub fn creature_look_from_parts(
    install: &Index,
    object: &paragon_core::world::state::object::Object,
    creature: Option<&paragon_core::game::combat::CreatureData>,
    appearance: i32,
    holdings: Option<&paragon_core::game::items::list_item_location::Holdings>,
    worn: impl FnOnce() -> Vec<paragon_assets::LookItem>,
) -> Option<paragon_assets::Look> {
    // Compare the template's appearance row before resolving any equipment. An unreadable
    // piece of starting gear says nothing about whether the creature changed shape.
    let live = holdings.is_some() || creature.is_some_and(|c| c.cut_worn.is_some());
    if !live && appearance <= 0 {
        return None;
    }
    let template = crate::creature::character::template_look(install, &object.resref, Some(Vec::new()));
    let appearance_changed = appearance > 0 && template.as_ref().map(|look| look.appearance) != Some(appearance);
    // LoadEquipItemList has already run for a live creature. Empty hands are
    // intentional, for example after capture at Fort Drakon.
    if !live && !appearance_changed {
        return None;
    }
    let mut look = match template {
        Some(mut look) => {
            if appearance_changed {
                // `SetAppearanceType` (0x00674C80) copies the full `CAppearance` (`CopyFrom` 0x0074A610), preserving
                // tints, head part variations, and equipment while clearing `morphRef` on an override appearance.
                look.appearance = appearance;
                look.head_morph.clear();
            }
            if let Some(c) = creature {
                let g = paragon_core::world::creature::appearance::gender(Some(c));
                if g > 0 {
                    look.gender = g;
                }
            }
            look
        }
        None if appearance > 0 => paragon_assets::Look {
            appearance,
            gender: paragon_core::world::creature::appearance::gender(creature),
            head_morph: String::new(),
            player_form: false,
            hair_color: 0,
            skin_tint: 0,
            eyes_color: 0,
            body_tint: 0,
            body_tint_mask: 0,
            tattoo_tint: 0,
            tattoo: 0,
            head_rows: [0xFF; 6],
            equipment: Vec::new(),
        },
        None => return None,
    };
    if live {
        look.equipment = worn();
        crate::creature::character::worn_in_cut(creature, &mut look.equipment);
    }
    Some(look)
}

pub(super) struct Appearance {
    pub(super) models: Vec<String>,
    pub(super) appearance: Option<i32>,
    pub(super) gender: i32,
    pub(super) hand_bases: [Option<i32>; 2],
    pub(super) weapons: Vec<WeaponPart>,
    pub(super) body: usize,
    pub(super) lod_undrawn: LodUndrawn,
    pub(super) animation_scale: Vec3,
}

pub(super) fn load_appearance(
    loader: &mut Loader,
    file: &str,
    look: Option<&paragon_assets::Look>,
    assembly: &mut Assembly,
) -> Appearance {
    let install = loader.install;
    // A creature's template (PARAGON_CHARACTER naming a .utc) is assembled from its parts; any
    // other name is one model.
    let mut appearance = None;
    // Whether the head's setup reached its tail (core's `HeadPartsSetup::built`), where the model is scaled.
    let mut head_built = false;
    let mut gender = 1;
    let mut hand_bases = [None; 2];
    let mut weapons: Vec<WeaponPart> = Vec::new();
    let mut models = None;
    // How many of the models are the body's; the head's parts follow.
    let mut body = usize::MAX;
    // The names its holder draws nothing for at a level (the head's eyes and lashes at 2 and 3); a weapon's own holder
    // has none.
    let mut lod_undrawn = LodUndrawn::default();
    // Or, given its looks as the scripts left them, from those.
    let parts = match loader.prepared_parts(file, look) {
        Some(parts) => parts,
        None => match look {
            Some(look) => Some(crate::creature::character::assemble_look(
                install,
                look,
                loader.hero_morphs,
            )),
            None => crate::creature::character::has_template(install, file).then(|| {
                let _phase = paragon_assets::profile::phase("character::assemble");
                crate::creature::character::assemble(install, file)
            }),
        },
    };
    if let Some(parts) = parts {
        match parts {
            Ok(parts) => {
                debug!(
                    "{file}: appearance={:?}, gender={}, skeleton={:?}, pieces={}, weapons={}, head_parts={}",
                    parts.appearance,
                    parts.gender,
                    parts.skeleton.as_deref(),
                    parts.pieces.len(),
                    parts.weapons.len(),
                    parts.head.as_ref().map_or(0, |head| head.parts.len()),
                );
                lod_undrawn = parts.lod_undrawn;
                for (mut model, tint, slot) in parts.tints {
                    if let Ok(read) = install.read(&tint).and_then(|b| convert::tint(&b)) {
                        model.make_ascii_lowercase();
                        assembly
                            .item_tints
                            .entry(model)
                            .and_modify(|current| {
                                current.colours = read;
                                current.slot = slot.or(current.slot);
                            })
                            .or_insert(ItemTint { colours: read, slot });
                    }
                }
                appearance = parts.appearance;
                gender = parts.gender;
                hand_bases = parts.hand_bases;
                weapons = parts.weapons;
                let head_parts = parts.head.as_ref().map_or(0, |head| head.parts.len());
                let mut parts_models =
                    Vec::with_capacity(usize::from(parts.skeleton.is_some()) + parts.pieces.len() + head_parts);
                parts_models.extend(parts.skeleton);
                parts_models.extend(parts.pieces);
                let read_tint = |file: &str| install.read(file).and_then(|b| convert::tint(&b)).ok();
                let skin_of = |name: &str| {
                    if name.is_empty() {
                        None
                    } else if name.contains('.') {
                        read_tint(name)
                    } else {
                        read_tint(&format!("{name}.tnt"))
                    }
                };
                assembly.morph_skin = parts.head.as_ref().and_then(|h| skin_of(h.tints.first()?));
                // The head's setup once the model is loaded (CAppearance::SetupHeadParts 0x006BFCD0): the tint files
                // of the template's rows, and what they are written on by the model's kind.
                {
                    use paragon_core::animation::character::{
                        HeadTintFiles, MODEL_KIND_S, MODEL_KIND_W, model_kind_of_row, setup_head_parts,
                    };
                    let [skin, hair, eyes, tattoo, tattoo_mask, body_tint, body_mask] = &parts.head_tints;
                    let colours = |name: &str| skin_of(name).map(|t| t.map(|v| v.to_array()));
                    let files = HeadTintFiles {
                        body: colours(body_tint),
                        skin: colours(skin),
                        eyes: colours(eyes),
                        hair: colours(hair),
                        tattoo: colours(tattoo),
                    };
                    let kind = appearance.map_or(0, |row| {
                        model_kind_of_row(row, || {
                            install
                                .worksheet_cell(2, row, "ModelType")
                                .ok()
                                .and_then(|cell| match cell {
                                    Cell::Text(text) => Some(text),
                                    Cell::Number(_) => None,
                                })
                        })
                    });
                    // The one model's nodes, which a whole model's setup looks its body's mesh up in.
                    let nodes = if matches!(kind, MODEL_KIND_S | MODEL_KIND_W) {
                        parts_models
                            .first()
                            .and_then(|m| loader.model(m))
                            .map_or_default(|m| m.nodes())
                    } else {
                        Vec::new()
                    };
                    let setup = setup_head_parts(kind, parts.head.is_some(), &files, body_mask, tattoo_mask, |node| {
                        nodes.iter().any(|n| n.name.eq_ignore_ascii_case(node))
                    });
                    head_built = setup.built;
                    // Which nodes carry a part's block is BodyModels' (0x0074B7E0): where no file gave the body's block
                    // a skin, the parts are left with their own.
                    assembly.skin = setup
                        .parts_skin
                        .filter(|_| files.body.is_some() || files.skin.is_some())
                        .map(|block| block.map(Vec4::from_array));
                    assembly.morphless_head = setup.built && parts.head.is_none();
                    assembly.head_setup = setup;
                }
                if let Some(head) = parts.head {
                    // The morph's tints by the part they colour: by the part's name, as lib-agent read
                    // the slots (0 skin for the head, 2 eyes, 3 hair). The neck piece (apr_base's
                    // Neck_Model) is loaded and tinted as the head's, but its meshes are spawned
                    // hidden (`is_stump`).
                    let necks = parts_models
                        .iter()
                        .filter(|m| m.as_bytes().windows(5).any(|part| part.eq_ignore_ascii_case(b"_hed_")));
                    let mut file = String::new();
                    let mut slot_tints = [None; 12];
                    if head.tints.first().is_some_and(|name| !name.contains('.')) {
                        slot_tints[0] = Some(assembly.morph_skin);
                    }
                    let mut slot_tint = |slot: usize| {
                        *slot_tints[slot].get_or_insert_with(|| {
                            let name = head.tints.get(slot).filter(|t| !t.is_empty())?;
                            name.as_str().clone_into(&mut file);
                            file.push_str(".tnt");
                            read_tint(&file)
                        })
                    };
                    let mut lower = String::new();
                    for part in head.parts.iter().filter(|p| !p.is_empty()).chain(necks) {
                        part.as_str().clone_into(&mut lower);
                        lower.make_ascii_lowercase();
                        if let Some(tint) = tint_slot(&lower).and_then(&mut slot_tint) {
                            assembly.tints.entry_ref(lower.as_str()).insert(tint);
                        }
                    }
                    // A tint slot with no file leaves the tattoo's four colours at the tint block's default white.
                    // The tattoo's tint block is block 6 itself (`ApplyTattooTintParameters` 0x006AB170 at 0x006BDB06,
                    // DAOLib dev/CHARACTERS.md, "The tattoo's block"): its +0x4C, +0x5C, +0x6C and +0x3C, the file's
                    // labels 14000, 14001, 14002 and 14006 (`TintFile::Load` 0x00749600), go into elements 1 to 4 of
                    // `mml_vTattooParameters`.
                    let white = paragon_core::animation::character::TINT_BLOCK_DEFAULT_COLOUR;
                    assembly.tattoo_colours = Some(slot_tint(6).map_or([white; 4], |t| {
                        paragon_core::animation::character::TATTOO_TINT_LABELS
                            .map(|label| convert::tint_label(&t, label).map_or(white, |v| v.to_array()))
                    }));
                    // Each facial-hair mesh's colour (`ApplyFacialHairColor` 0x006A0FA0): its block's +0x4C, the file's
                    // label 14000 (the tint's vector 2 here), white where the slot names no file; set over the morph's
                    // own.
                    for (node, slot) in paragon_core::animation::character::FACIAL_HAIR_SLOTS {
                        let colour = paragon_core::animation::character::apply_facial_hair_color(
                            slot_tint(slot).map(|t| t[2].to_array()),
                        );
                        assembly
                            .facial_hair
                            .insert(node.to_owned(), Vec4::from_array(colour).truncate());
                    }
                    assembly.offsets = head
                        .bones
                        .into_iter()
                        .map(|(mut name, at)| {
                            name.make_ascii_lowercase();
                            (name, Vec3::from_array(at))
                        })
                        .collect();
                    assembly.parameters = head
                        .parameters
                        .into_iter()
                        .map(|(mut name, p)| {
                            name.make_ascii_lowercase();
                            (name, morph_node_parameters(p))
                        })
                        .collect();
                    body = parts_models.len();
                    parts_models.extend(head.parts.into_iter().filter(|p| !p.is_empty()));
                    assembly.places = head
                        .meshes
                        .into_iter()
                        .map(|(mut name, places)| {
                            name.make_ascii_lowercase();
                            (name, places)
                        })
                        .collect();
                }
                models = Some(parts_models);
            }
            Err(e) => warn!("{file}: {e}"),
        }
    }
    // The models hang from a body node, which the tilt turns (tilt.rs): the creature's own
    // transform stays its place and facing.
    //
    // The appearance's ModelScaleX/Y/Z (apr_base) are the figure's animation scale, not a scale of this node or of any
    // other: CAppearance::ApplyModelScale 0x006A13C0 stores them on the model (Object::SetAnimationScaleVector
    // 0x0054F7C0) and the clips' translation keys are multiplied by them as they are sampled (core's
    // `clip_translation_scale`). The meshes, hook nodes, weapons and effects under the body are as their files have
    // them. SetupHeadParts calls it only where it reaches its tail (0x006BFCD0, core's `HeadPartsSetup::built`): the
    // model kinds h and p, and s and w with a `mesh1` node.
    let animation_scale = appearance
        .filter(|_| head_built)
        .and_then(|row| {
            paragon_core::animation::character::model_scale(|column| {
                install
                    .worksheet_cell(2, row, column)
                    .ok()
                    .and_then(|c| c.number())
                    .map(|n| n as f32)
            })
        })
        .map_or(Vec3::ONE, Vec3::from_array);

    Appearance {
        models: models.unwrap_or_else(|| vec![file.to_owned()]),
        appearance,
        gender,
        hand_bases,
        weapons,
        body,
        lod_undrawn,
        animation_scale,
    }
}

#[cfg(test)]
mod tests {
    use super::creature_look_from_parts;
    use crate::test_support::fixture::{F, gff3};
    use paragon_assets::{Index, LookItem};
    use paragon_core::game::combat::CreatureData;
    use paragon_core::game::items::list_item_location::Holdings;
    use paragon_core::world::state::object::{Object, ObjectType};

    /// `SetAppearanceType` (0x00674C80 -> `CAppearance::CopyFrom` 0x0074A610) preserves template tints, head part
    /// variations, and live equipment while updating appearance, overriding gender from `CreatureData::identity`, and
    /// clearing `head_morph` only when appearance differs from the template.
    #[test]
    fn creature_look_preserves_tints_equipment_and_live_gender_across_appearance_changes() {
        let dir = std::env::temp_dir().join(format!("paragon-look-parts-{}", std::process::id()));
        let install = Index::build(&dir, None, None).unwrap();
        let utc = gff3(
            *b"UTC ",
            vec![(
                "Appearance Data",
                F::Struct(vec![
                    ("Appearance_Type", F::Int(1)),
                    ("Gender", F::Byte(1)),
                    ("HeadMorph", F::Str("hm_orig")),
                    ("HairColor", F::Int(5)),
                    ("SkinTint", F::Int(3)),
                    ("EyesColor", F::Int(4)),
                ]),
            )],
        );
        install.add_virtual_file("fixture", "npc.utc", utc);
        let object = Object {
            id: 1,
            kind: ObjectType::Creature,
            tag: "npc".into(),
            resref: "npc".into(),
            list: String::new(),
            name: Default::default(),
            dialog: Default::default(),
        };
        let mut creature = CreatureData::default();
        creature.identity.gender = 2;
        let holdings = Holdings::default();
        let armour = LookItem::of_template(4, "gen_im_arm_cht");

        // Same appearance: keeps head_morph, updates gender from CreatureData, keeps equipment.
        let same = creature_look_from_parts(&install, &object, Some(&creature), 1, Some(&holdings), || {
            vec![armour.clone()]
        })
        .expect("same appearance look");
        assert_eq!(same.appearance, 1);
        assert_eq!(same.gender, 2);
        assert_eq!(same.head_morph, "hm_orig");
        assert_eq!((same.hair_color, same.skin_tint, same.eyes_color), (5, 3, 4));
        assert_eq!(same.equipment, std::slice::from_ref(&armour));

        // Overridden appearance: keeps tints, live gender, and equipment; clears head_morph.
        let changed = creature_look_from_parts(&install, &object, Some(&creature), 2, Some(&holdings), || {
            vec![armour.clone()]
        })
        .expect("changed appearance look");
        assert_eq!(changed.appearance, 2);
        assert_eq!(changed.gender, 2);
        assert!(changed.head_morph.is_empty());
        assert_eq!((changed.hair_color, changed.skin_tint, changed.eyes_color), (5, 3, 4));
        assert_eq!(changed.equipment, [armour]);
    }
}
