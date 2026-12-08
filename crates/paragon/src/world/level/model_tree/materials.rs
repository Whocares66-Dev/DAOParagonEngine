use super::{Assembly, MorphNodeParameters, MorphValue};
use crate::convert;
use crate::render::frame_space::{srgb_to_linear_rgb, vanilla_gamma_enabled};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::world::level::figure_materials::tint_mask_in_mode;
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::{Loader, ascii_lowercase};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use paragon_core::animation::character::{
    HEAD_PART_NAMES, TINT_BLOCK_DEFAULT_COLOUR, TINT_MASK_SKIN_LABELS, TintColours,
    copy_tint_block_to_tint_mask_colors, takes_morph_skin, tint_mask_colour_nodes,
};
use paragon_core::rendering::material_instance::ParameterKind;
use std::borrow::Cow;

pub(super) struct ModelMaterials<'a> {
    nodes: &'a [paragon_assets::Node],
    part_tint: Option<&'a [Vec4; 10]>,
    item_tint: Option<&'a [Vec4; 10]>,
    item_slot: Option<usize>,
    parameters: &'a HashMap<String, MorphNodeParameters>,
    head_masks: &'a [(&'static str, String)],
    head_colours: HashMap<String, &'a TintColours>,
    morphless_parts: HashSet<String>,
    facial_hair: &'a HashMap<String, Vec3>,
    tattoo_colours: Option<[[f32; 4]; 4]>,
    skin: Option<[Vec4; 10]>,
    morph_skin: Option<[Vec4; 10]>,
    weapon_tint: Option<&'a [Vec4; 10]>,
    heraldry: Option<&'a str>,
}

impl<'a> ModelMaterials<'a> {
    pub(super) fn new(assembly: &'a Assembly, file: &str, nodes: &'a [paragon_assets::Node]) -> Self {
        let file_key = ascii_lowercase(file);
        let part_tint = assembly.tints.get(file_key.as_ref());
        let item = assembly.item_tints.get(file_key.as_ref());

        let has_node = |name: &str| nodes.iter().any(|node| node.name.eq_ignore_ascii_case(name));
        // Resolve numbered runs once per model. Later colour blocks overwrite earlier blocks.
        let head_colours = assembly
            .head_setup
            .colours
            .iter()
            .flat_map(|(name, block)| {
                tint_mask_colour_nodes(name, has_node).into_iter().map(move |mut node| {
                    node.make_ascii_lowercase();
                    (node, block)
                })
            })
            .collect();
        let morphless_parts = if assembly.morphless_head {
            HEAD_PART_NAMES
                .iter()
                .flat_map(|part| tint_mask_colour_nodes(part, has_node))
                .map(|mut node| {
                    node.make_ascii_lowercase();
                    node
                })
                .collect()
        } else {
            HashSet::default()
        };

        Self {
            nodes,
            part_tint,
            item_tint: item.map(|tint| &tint.colours),
            item_slot: item.and_then(|tint| tint.slot),
            parameters: &assembly.parameters,
            head_masks: &assembly.head_setup.masks,
            head_colours,
            morphless_parts,
            facial_hair: &assembly.facial_hair,
            tattoo_colours: assembly.tattoo_colours,
            skin: assembly.skin,
            morph_skin: assembly.morph_skin,
            weapon_tint: assembly.weapon_tint.as_ref(),
            heraldry: assembly.heraldry,
        }
    }

    pub(super) fn for_mesh(
        &self,
        loader: &mut Loader,
        material: &str,
        node: &str,
        node_key: &str,
        lighting: &ObjectLighting,
    ) -> PathMaterials {
        let has_node = |name: &str| self.nodes.iter().any(|x| x.name.eq_ignore_ascii_case(name));
        let mut own = self.parameters.get(node_key).map_or_else(Cow::default, Cow::Borrowed);
        let setup_mask = self
            .head_masks
            .iter()
            .rfind(|(name, _)| name.eq_ignore_ascii_case(node))
            .map(|(_, file)| file);
        let setup_colours = self.head_colours.get(node_key);
        if let Some(file) = setup_mask {
            own.to_mut().insert(
                (ParameterKind::Texture, "mml_ttintmask".to_owned()),
                MorphValue::Texture(file.clone()),
            );
        }
        if let Some(block) = setup_colours {
            own.to_mut().insert(
                (ParameterKind::Vector4Array, "mml_vtintmaskcolours".to_owned()),
                MorphValue::Vectors(block.to_vec()),
            );
        }
        let mut materials = loader.materials(material, None, lighting);
        // A part's tint, on its face- and hair-shader surfaces: their colour baked into a texture
        // for the stand-in material both paths draw them with, until those families are ported.
        // The morph's own parameters for the mesh node (`own`, above) come first (its tint array is the toolset's
        // baking of the tint files, alpha's pair the skin's), the part's tint file after.
        // The map visits Vector4Array before Vector4, so the array wins when both have this name.
        let vector = |name: &str| {
            own.iter().find_map(|((kind, key), value)| match value {
                MorphValue::Vectors(v)
                    if matches!(kind, ParameterKind::Vector4Array | ParameterKind::Vector4) && key == name =>
                {
                    Some(v.as_slice())
                }
                _ => None,
            })
        };
        let tint = vector("mml_vtintmaskcolours")
            .map(convert::tint_of)
            .or(self.part_tint.copied())
            .or_else(|| {
                // A morph-less head's part the setup wrote no colours on (a kind H's face with no tattoo): its
                // material's own.
                (self.morphless_parts.contains(node_key))
                    .then(|| loader.object_tint(material))
                    .flatten()
            });
        if let Some(tint) = tint
            && let Some(tinted) = loader.tinted_material(
                material,
                &convert::FaceLook {
                    tint,
                    facial_hair_colour: self
                        .facial_hair
                        .get(node_key)
                        .copied()
                        .or_else(|| {
                            vector("g_vfacialhaircolour")
                                .and_then(|v| v.first())
                                .map(|v| Vec3::new(v[0], v[1], v[2]))
                        })
                        .unwrap_or(Vec3::ZERO),
                    facial_hair_weights: {
                        let weights = vector("g_vfacialhairweights").unwrap_or_default();
                        std::array::from_fn(|i| weights.get(i).map_or(Vec4::ZERO, |v| Vec4::from_array(*v)))
                    },
                    age: {
                        let weights = vector("mml_fageblendweight").unwrap_or_default();
                        std::array::from_fn(|i| weights.get(i).map_or(Vec4::ZERO, |v| Vec4::from_array(*v)))
                    },
                    tattoo: {
                        let vectors = vector("mml_vtattooparameters").unwrap_or_default();
                        let mut parameters = [[0.0; 4]; 5];
                        let len = vectors.len().min(parameters.len());
                        parameters[..len].copy_from_slice(&vectors[..len]);
                        if let Some(block) = self.tattoo_colours
                            && node.eq_ignore_ascii_case("facem1")
                        {
                            paragon_core::animation::character::apply_tattoo_tint_parameters(
                                &mut parameters[..len],
                                block,
                            );
                        }
                        parameters.map(Vec4::from_array)
                    },
                },
                &own,
                lighting,
            )
        {
            materials.vanilla = Vanilla::Character(tinted);
        } else if let Vanilla::Character(made) = &materials.vanilla
            && let item = self.item_tint.filter(|_| tint_block_names(self.item_slot, self.nodes, node)).or(self.weapon_tint)
            && let skin = self.morph_skin.filter(|_| takes_morph_skin(node, has_node)).or(self.skin)
            // The colours the head's setup gave the node (a whole model's `mesh1`, its body's block), set after any
            // item's block (the slot 0x18 call follows ApplyMaterialOverrides').
            && let setup_tint = tint.filter(|_| setup_colours.is_some())
            && (item.is_some()
                || skin.is_some()
                || self.heraldry.is_some()
                || setup_tint.is_some()
                || setup_mask.is_some())
            && let Some(mut tinted) = loader.characters.get(made).cloned()
        {
            // The tint mask the setup gave the node (AnimBase::SetTintMask 0x00A5D210); a file the install lacks
            // leaves the material's.
            if let Some(mask) = setup_mask
                && let Some(image) = loader.material_texture(material, "mml_ttintmask", mask)
            {
                tinted.tint_mask = image;
            }
            let skin = skin.map(|skin| {
                TINT_MASK_SKIN_LABELS
                    .map(|label| convert::tint_label(&skin, label).map_or(TINT_BLOCK_DEFAULT_COLOUR, |v| v.to_array()))
            });
            tinted.params.tint_mask = equipment_tint_mask(
                tinted.params.tint_mask,
                setup_tint.or(item.copied()),
                skin,
                vanilla_gamma_enabled(),
            );
            // Read by Weapon1.psh alone (`character_material`); a heraldry row with no texture leaves the material's.
            if let Some(name) = self.heraldry
                && let Some(map) = loader.material_texture(material, "mml_theraldrymap", name)
            {
                tinted.noise = map;
            }
            materials.vanilla = Vanilla::Character(loader.characters.add(tinted));
        }

        materials
    }
}

/// Equipment and skin blocks carry authored colours. The inherited mask is already in draw space.
fn equipment_tint_mask(
    inherited: [Vec4; 10],
    authored: Option<[Vec4; 10]>,
    skin: Option<[[f32; 4]; 4]>,
    vanilla_gamma: bool,
) -> [Vec4; 10] {
    let mut tint = authored.map_or(inherited, |tint| tint_mask_in_mode(tint, vanilla_gamma));
    if let Some(mut block) = skin {
        if !vanilla_gamma {
            for value in &mut block[2..] {
                let colour = Vec4::from_array(*value);
                *value = srgb_to_linear_rgb(colour.truncate()).extend(colour.w).to_array();
            }
        }
        let mut colours = tint.map(|value| value.to_array());
        copy_tint_block_to_tint_mask_colors(&mut colours, block);
        tint = colours.map(Vec4::from_array);
    }
    tint
}

/// Whether an item's tint block tints the mesh node `node`: a block names one mesh. `slot` is the appearance slot of an
/// item that names its block so; an item with none (a weapon's tint) is the whole part's.
fn tint_block_names(slot: Option<usize>, nodes: &[paragon_assets::Node], node: &str) -> bool {
    let Some(slot) = slot else { return true };
    let has = |n: &str| nodes.iter().any(|x| x.name.eq_ignore_ascii_case(n));
    // ApplyMaterialOverrides 0x00A5DEC0 looks the block's name up among the part's nodes (`<chest>` is the first of
    // ArmorM1, RobeM1 and ClothesM1 the model has, the loop 0x00A5DF39..0x00A5DF5E) and tints that node alone, none
    // where it finds none.
    let named = paragon_core::animation::character::tinted_node(slot, has); // 0x00A5DEC0
    named.is_some_and(|n| n.eq_ignore_ascii_case(node))
}

#[cfg(test)]
mod tint_block_tests {
    use super::{equipment_tint_mask, tint_block_names};
    use bevy::prelude::*;

    #[test]
    fn equipment_tint_decodes_authored_rgb_only_in_hdr() {
        let colour = Vec4::new(0.5, 0.25, 1.5, -0.0);
        let authored = [colour; 10];
        let legacy = equipment_tint_mask([Vec4::ZERO; 10], Some(authored), None, true);
        for (actual, authored) in legacy.into_iter().zip(authored) {
            assert_eq!(
                actual.to_array().map(f32::to_bits),
                authored.to_array().map(f32::to_bits)
            );
        }
        let hdr = equipment_tint_mask([Vec4::ZERO; 10], Some(authored), None, false);
        assert_eq!(hdr[..2], authored[..2]);
        for value in &hdr[2..] {
            assert!(
                value
                    .truncate()
                    .abs_diff_eq(Vec3::new(0.21404114, 0.05087609, 2.5371552), 1e-6)
            );
            assert_eq!(value.w.to_bits(), colour.w.to_bits());
        }
    }

    #[test]
    fn skin_tint_decodes_new_colours_without_decoding_the_inherited_mask_again() {
        let inherited = [Vec4::new(0.21404114, 0.25, 0.5, 1.0); 10];
        let skin = [
            [0.0, 0.0, 0.0, -0.0],
            [0.0, 0.0, 0.0, 0.75],
            [0.5, 0.25, 1.0, 0.4],
            [0.25, 0.5, 1.0, 0.8],
        ];
        for vanilla_gamma in [true, false] {
            let tint = equipment_tint_mask(inherited, None, Some(skin), vanilla_gamma);
            assert_eq!(tint[2..8], inherited[2..8]);
            assert_eq!(tint[0].truncate(), inherited[0].truncate());
            assert_eq!(tint[0].w.to_bits(), (-0.0_f32).to_bits());
            assert_eq!(tint[1].w, 0.75);
            let expected = if vanilla_gamma {
                Vec4::from_array(skin[2])
            } else {
                Vec4::new(0.21404114, 0.05087609, 1.0, 0.4)
            };
            assert!(tint[8].abs_diff_eq(expected, 1e-6));
            assert_eq!(tint[9].w, 0.8);
        }
    }

    fn node(name: &str) -> paragon_assets::Node {
        paragon_assets::Node {
            name: name.to_owned(),
            kind: String::new(),
            parent: None,
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            bone: None,
            mesh: None,
            trail: None,
        }
    }

    /// ApplyMaterialOverrides (0x00A5DEC0): `<chest>` is the first of ArmorM1, RobeM1 and ClothesM1 the model has.
    #[test]
    fn a_chest_block_tints_the_first_chest_node_the_model_has() {
        let nodes = [node("RobeM1"), node("ClothesM1"), node("GlovesM1")];
        assert!(tint_block_names(Some(0), &nodes, "robem1"));
        assert!(!tint_block_names(Some(0), &nodes, "ClothesM1"));
        assert!(!tint_block_names(Some(0), &nodes, "GlovesM1"));
    }

    /// The exe's lookup finds no node and the block is applied to none: the part is not tinted as a whole.
    #[test]
    fn a_block_whose_node_the_model_lacks_tints_nothing() {
        let nodes = [node("ArmorM1")];
        assert!(!tint_block_names(Some(1), &nodes, "ArmorM1"));
        assert!(!tint_block_names(Some(5), &nodes, "ArmorM1"));
    }

    #[test]
    fn an_item_with_no_slot_tints_the_whole_part() {
        assert!(tint_block_names(None, &[node("Any")], "Any"));
    }
}
