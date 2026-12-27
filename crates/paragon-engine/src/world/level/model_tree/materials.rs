use super::{Assembly, MorphNodeParameters, MorphValue};
use crate::convert;
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::world::level::lights::ObjectLighting;
use crate::world::level::live_material::FigureOverrides;
use crate::world::level::loader::Loader;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use paragon_core::animation::character::{
    HEAD_PART_NAMES, TINT_BLOCK_DEFAULT_COLOUR, TINT_MASK_SKIN_LABELS, TintColours,
    copy_tint_block_to_tint_mask_colors, takes_morph_skin, tint_mask_colour_nodes,
};
use paragon_core::rendering::material_instance::ParameterKind;
use paragon_formats::ascii_lowercase;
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
    held_item: Option<&'a str>,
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
            held_item: assembly.held_item,
        }
    }

    pub(super) fn for_mesh(
        &self,
        loader: &mut Loader,
        material: &str,
        node: &str,
        node_key: &str,
    ) -> Option<Box<FigureOverrides>> {
        let held_item = self.held_item.filter(|item| loader.has_item_maps(item));
        self.for_mesh_with(node, node_key, held_item, || loader.object_tint(material))
    }

    fn for_mesh_with(
        &self,
        node: &str,
        node_key: &str,
        held_item: Option<&str>,
        object_tint: impl FnOnce() -> Option<[Vec4; 10]>,
    ) -> Option<Box<FigureOverrides>> {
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
            let own = own.to_mut();
            // `AnimBase::AddModelByName` (0x00A5D070) -> `AnimBase::SetTintMaskColors` (0x00A604A0) writes all ten
            // vectors of `mml_vTintMaskColours`, overwriting any baked morph array (including 8-element hair/lash/beard
            // arrays) or 1-element `Vector4` entry so baked morph values cannot beat `SetupHeadParts` (0x006BFCD0) or
            // `ApplyHeadMorph` (0x006BD700).
            own.remove(&(ParameterKind::Vector4, "mml_vtintmaskcolours".to_owned()));
            own.insert(
                (ParameterKind::Vector4Array, "mml_vtintmaskcolours".to_owned()),
                MorphValue::Vectors(block.to_vec()),
            );
        }
        // `mml_vTintMaskColours` in `own` (with `setup_colours` already applied over any baked morph entry) comes
        // first, followed by `part_tint` and `morphless_parts` for meshes without an `own` tint array.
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
                (self.morphless_parts.contains(node_key)).then(object_tint).flatten()
            });
        let face = tint.map(|tint| convert::FaceLook {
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
                    paragon_core::animation::character::apply_tattoo_tint_parameters(&mut parameters[..len], block);
                }
                parameters.map(Vec4::from_array)
            },
        });
        let item = self
            .item_tint
            .filter(|_| tint_block_names(self.item_slot, self.nodes, node))
            .or(self.weapon_tint);
        // `ApplySkinTintToParts` (0x007494D0) applies `self.skin` to equipment parts alone, never to head nodes
        // overwritten by `AddModelByName` -> `SetTintMaskColors` (0x00A604A0, `setup_colours`).
        let skin = self
            .morph_skin
            .filter(|_| takes_morph_skin(node, has_node))
            .or_else(|| self.skin.filter(|_| setup_colours.is_none()))
            .map(|skin| {
                TINT_MASK_SKIN_LABELS
                    .map(|label| convert::tint_label(&skin, label).map_or(TINT_BLOCK_DEFAULT_COLOUR, |v| v.to_array()))
            });
        let tint = tint.filter(|_| setup_colours.is_some()).or(item.copied());
        if face.is_none()
            && setup_mask.is_none()
            && tint.is_none()
            && skin.is_none()
            && self.heraldry.is_none()
            && held_item.is_none()
        {
            return None;
        }
        Some(Box::new(FigureOverrides {
            face,
            own: own.into_owned(),
            mask: setup_mask.cloned(),
            tint,
            skin,
            heraldry: self.heraldry.map(str::to_owned),
            held_item: held_item.map(str::to_owned),
        }))
    }
}

impl FigureOverrides {
    pub(in crate::world::level) fn apply(
        &self,
        loader: &mut Loader,
        material: &str,
        lighting: &ObjectLighting,
        mut materials: PathMaterials,
    ) -> PathMaterials {
        if let Some(item) = &self.held_item
            && let Vanilla::Character(_) = &materials.vanilla
            && let Some(own) = loader.item_material(material, item, lighting)
        {
            materials.vanilla = Vanilla::Character(own);
        }
        if let Some(face) = &self.face
            && let Some(tinted) = loader.tinted_material(material, face, &self.own, lighting)
        {
            materials.vanilla = Vanilla::Character(tinted);
        } else if let Vanilla::Character(made) = &materials.vanilla
            && (self.tint.is_some() || self.skin.is_some() || self.heraldry.is_some() || self.mask.is_some())
            && let Some(mut tinted) = loader.characters.get(made).cloned()
        {
            if let Some(mask) = &self.mask
                && let Some(image) = loader.material_texture(material, "mml_ttintmask", mask)
            {
                tinted.tint_mask = image;
            }
            tinted.params.tint_mask = equipment_tint_mask(tinted.params.tint_mask, self.tint, self.skin);
            if let Some(name) = &self.heraldry
                && let Some(map) = loader.material_texture(material, "mml_theraldrymap", name)
            {
                tinted.noise = map;
            }
            materials.vanilla = Vanilla::Character(loader.characters.add(tinted));
        }
        materials
    }
}

/// Equipment and skin tint blocks remain in authored sRGB space so `dao_character.wesl` can
/// composite `Ch1ArmTnt`/`Ch1`/`Ch1MulTnt` in authored space and decode the final albedo once to linear HDR.
fn equipment_tint_mask(inherited: [Vec4; 10], authored: Option<[Vec4; 10]>, skin: Option<[[f32; 4]; 4]>) -> [Vec4; 10] {
    let mut tint = authored.unwrap_or(inherited);
    if let Some(block) = skin {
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
    fn installed_iron_and_silverite_preserve_specular_weights_and_overbright_colours() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let tint = |file| {
            let authored = crate::convert::tint(&install.read(file).unwrap()).unwrap();
            equipment_tint_mask([Vec4::ZERO; 10], Some(authored), None)
        };
        assert!((tint("t3_arm_irn.tnt")[1].x - 1.35).abs() < 1e-5);
        assert!((tint("t3_arm_hst.tnt")[3].z - 5.22).abs() < 1e-5);
    }

    #[test]
    fn equipment_tint_preserves_authored_srgb_colours_including_overbright_tnt_values() {
        let colour = Vec4::new(1.9462, 1.4728, 1.2624, -0.0);
        let authored = [colour; 10];
        let uniform = equipment_tint_mask([Vec4::ZERO; 10], Some(authored), None);
        assert_eq!(uniform[..2], authored[..2]);
        for value in &uniform[2..] {
            assert_eq!(value.truncate(), colour.truncate());
            assert_eq!(value.w.to_bits(), colour.w.to_bits());
        }
    }

    #[test]
    fn skin_tint_writes_authored_skin_slot_without_mutating_other_channels() {
        let inherited = [Vec4::new(0.5, 0.25, 0.5, 1.0); 10];
        let skin = [
            [0.0, 0.0, 0.0, -0.0],
            [0.0, 0.0, 0.0, 0.75],
            [0.91, 0.79, 0.75, 0.4],
            [0.25, 0.5, 1.0, 0.8],
        ];
        let tint = equipment_tint_mask(inherited, None, Some(skin));
        assert_eq!(tint[2..8], inherited[2..8]);
        assert_eq!(tint[0].truncate(), inherited[0].truncate());
        assert_eq!(tint[0].w.to_bits(), (-0.0_f32).to_bits());
        assert_eq!(tint[1].w, 0.75);
        assert_eq!(tint[8], Vec4::new(0.91, 0.79, 0.75, 0.4));
        assert_eq!(tint[9].w, 0.8);
    }

    fn node(name: &str) -> paragon_assets::Node {
        paragon_assets::Node {
            name: name.to_owned(),
            kind: paragon_assets::NodeKind::Node,
            parent: None,
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            bone: None,
            crust_hook: None,
            mesh: None,
            trail: None,
            anim_target: None,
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

    /// `CCCreature::ApplyHeadMorph` (0x006BD700) -> `AnimBase::AddModelByName` (0x00A5D070) -> `SetTintMaskColors`
    /// (0x00A604A0): head morph tint blocks in `assembly.head_setup.colours` overwrite baked morph `mml_vTintMaskColours`
    /// (10-element arrays on `FaceM1`, 8-element arrays on `HairM1`/`HairM2`, and 1-element `Vector4` entries on
    /// `BeardM1`), and `assembly.skin` does not overwrite `NeckM1`'s morph skin block.
    #[test]
    fn head_setup_colours_override_baked_morph_arrays_and_vector4_entries() {
        use super::super::{Assembly, MorphValue, morph_node_parameters};
        use super::ModelMaterials;
        use paragon_assets::MorphParameters;
        use paragon_core::animation::character::{TINT_BLOCK_DEFAULT, apply_head_morph};
        use paragon_core::rendering::material_instance::ParameterKind;

        let new_skin = [0.24, 0.36, 0.48, 1.0];
        let mut slot0 = TINT_BLOCK_DEFAULT;
        slot0[0][3] = 0.88;
        slot0[8] = new_skin;
        let mut slot3 = TINT_BLOCK_DEFAULT;
        slot3[2] = [0.6, 0.2, 0.1, 1.0];
        let mut files = [None; 12];
        files[0] = Some(slot0);
        files[3] = Some(slot3);

        let mut assembly = Assembly {
            skin: Some([Vec4::splat(0.99); 10]),
            ..Assembly::default()
        };
        assembly
            .head_setup
            .colours
            .extend(apply_head_morph(files, Some([0.3, 0.4, 0.31])));
        assembly.parameters.insert(
            "facem1".to_owned(),
            morph_node_parameters(MorphParameters {
                textures: Vec::new(),
                vectors: vec![("mml_vTintMaskColours".to_owned(), vec![[0.95; 4]; 10])],
                floats: Vec::new(),
            }),
        );
        assembly.parameters.insert(
            "hairm1".to_owned(),
            morph_node_parameters(MorphParameters {
                textures: Vec::new(),
                vectors: vec![("mml_vTintMaskColours".to_owned(), vec![[0.5; 4]; 8])],
                floats: Vec::new(),
            }),
        );
        assembly.parameters.insert(
            "beardm1".to_owned(),
            morph_node_parameters(MorphParameters {
                textures: Vec::new(),
                vectors: vec![("mml_vTintMaskColours".to_owned(), vec![[0.1; 4]])],
                floats: Vec::new(),
            }),
        );

        let nodes = [
            node("FaceM1"),
            node("HairM1"),
            node("HairM2"),
            node("BeardM1"),
            node("NeckM1"),
        ];
        let materials = ModelMaterials::new(&assembly, "hero_head", &nodes);

        let face = materials
            .for_mesh_with("FaceM1", "facem1", None, || None)
            .expect("FaceM1 overrides");
        assert_eq!(face.face.as_ref().unwrap().tint[0], Vec4::new(0.3, 0.4, 0.31, 0.88));
        assert_eq!(face.face.as_ref().unwrap().tint[8], Vec4::from_array(new_skin));

        for (mesh_node, key) in [("HairM1", "hairm1"), ("HairM2", "hairm2")] {
            let hair = materials
                .for_mesh_with(mesh_node, key, None, || None)
                .expect("Hair overrides");
            assert_eq!(hair.face.as_ref().unwrap().tint[2], Vec4::new(0.6, 0.2, 0.1, 1.0));
            assert_eq!(hair.face.as_ref().unwrap().tint[8], Vec4::from_array(new_skin));
        }

        let beard = materials
            .for_mesh_with("BeardM1", "beardm1", None, || None)
            .expect("BeardM1 overrides");
        assert!(
            !beard
                .own
                .contains_key(&(ParameterKind::Vector4, "mml_vtintmaskcolours".to_owned())),
            "stale 1-element Vector4 entry must be removed so MaterialObject::with_own cannot overwrite Vector4Array"
        );
        assert_eq!(
            beard
                .own
                .get(&(ParameterKind::Vector4Array, "mml_vtintmaskcolours".to_owned())),
            Some(&MorphValue::Vectors(
                assembly
                    .head_setup
                    .colours
                    .iter()
                    .find(|(n, _)| *n == "BeardM1")
                    .unwrap()
                    .1
                    .to_vec()
            ))
        );
        assert_eq!(beard.face.as_ref().unwrap().tint[8], Vec4::from_array(new_skin));

        let neck = materials
            .for_mesh_with("NeckM1", "neckm1", None, || None)
            .expect("NeckM1 overrides");
        assert_eq!(neck.tint.unwrap()[8], Vec4::from_array(new_skin));
        assert_eq!(
            neck.skin, None,
            "assembly.skin must not clobber ApplyHeadMorph's NeckM1 block"
        );
    }
}
