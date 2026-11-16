//! A mesh node's material as its model places it: the lightmap a room model's node takes, and the values an instance's
//! own parameters put over its material object's.

use super::{LIGHTMAP_PARAMETER, ParameterKind, TextureRequest, apply_declared_textures};

/// The offset and scale a lightmap the variant names is laid by: the material's default, `mml_vLightmapOffsetAndScale`
/// Default = "0 0 1 1" in Static.mat (materials.erf). The variant sets none (`ApplyTextureVariant` 0x0055AB10 only calls
/// `ApplyDeclaredTextures` 0x004F6310; `SetLightmapOffsetAndScale` is not reached).
pub const DEFAULT_LIGHTMAP_OFFSET_SCALE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// The lightmap a room model's mesh node takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lightmap {
    /// The model's atlas record of this index: its file on `mml_tLightmap` with its four floats.
    Record(usize),
    /// The file the texture variant names, laid by [`DEFAULT_LIGHTMAP_OFFSET_SCALE`].
    Variant(String),
}

/// The lightmap a room model's mesh node takes: `ApplyLightmapsOrTextureVariant` (0x00573380, DAOLib dev/MATERIALS.md,
/// "The atlas against the variant"). A model whose atlas list is not empty takes the atlas, whatever its variant: the
/// first record naming the node (`records`, each record's node name in list order; `Object::ApplyLightmapRecords`
/// 0x00548860, the name compared with case), and a node no record names is left alone. A node whose material object
/// declares no texture (`textured` false: `HasTextureParameters` 0x004F2990 is false, JZ 0x00548980 at 0x00548903) is left
/// alone whatever the records name: its record is not looked for. Only with the list empty does `EnvModelInstanceID`
/// apply (`SetTextureVariant` 0x005459E0, name 0x0055AB10): the node's declared textures (`requests`, its material
/// object's `AddTextureRequest` 0x00500DF0 records) are bound with the id + its MMHID as the variant
/// ([`apply_declared_textures`]: `LM` + the id + its MMHID + `.dds` for the shipped `LM.dds`). Never both. A node left
/// alone keeps what its instantiation bound (`ObjectNodeMeshBlueprint::Instantiate` 0x0057D23E, the empty variant): the
/// substitute of a declaration that has one, the missing texture for `LM.dds`. The lightmap is what is bound to
/// [`LIGHTMAP_PARAMETER`], a declaration named "lightmap" included, the last such where there are several; none where
/// nothing is.
pub fn choose_lightmap<'a>(
    records: impl IntoIterator<Item = &'a str>,
    instance_id: &str,
    mmhid: &str,
    requests: &[TextureRequest],
) -> Option<Lightmap> {
    // Each binding replaces the one its parameter held (`SetTextureParameter` 0x004F5CE0 assigns the map's entry,
    // 0x004F5D51), so the last declaration bound to the parameter is the one the node has.
    let declared = |infix: &str| {
        apply_declared_textures(requests, infix)
            .into_iter()
            .rfind(|(parameter, _)| parameter.eq_ignore_ascii_case(LIGHTMAP_PARAMETER))
            .map(|(_, texture)| Lightmap::Variant(texture))
    };
    let mut records = records.into_iter().peekable();
    if records.peek().is_some() {
        // `MaterialObjectInstance::HasTextureParameters` (0x004F2990): the object declares a texture, its declarations
        // (`GetDeclaredTextures` 0x004FE910, the vector at +0x10C) not empty (0x004F29A6 to 0x004F29AA).
        let textured = !requests.is_empty();
        return match records.position(|part| textured && part == mmhid) {
            Some(record) => Some(Lightmap::Record(record)),
            None => declared(""),
        };
    }
    // An empty id is not given to the object (0x005733A6): the node keeps its instantiation's empty variant.
    if instance_id.is_empty() {
        declared("")
    } else {
        declared(&format!("{instance_id}{mmhid}"))
    }
}

/// The numbers an instance's own parameter (`own`, its floats in order) puts in place of its material object's
/// (`theirs`), none where it does not apply. The object's parameters are text with no kind, so a kind is told by its
/// count: a float is not put over more than one number, nor one vector over more than a vector's four. An array shorter
/// than the object's keeps the object's further vectors (`MaterialObjectInstance::SetVector4ArrayParameter` 0x004F4780,
/// which makes the instance's as long as the object's and copies those in). A texture has no numbers.
pub fn own_values(kind: ParameterKind, theirs: &[f32], own: &[f32]) -> Option<Vec<f32>> {
    match kind {
        ParameterKind::Float | ParameterKind::Vector4 => (theirs.len() <= own.len()).then(|| own.to_vec()),
        ParameterKind::Vector4Array => {
            let mut values = own.to_vec();
            if let Some(further) = theirs.get(values.len()..) {
                values.extend_from_slice(further);
            }
            Some(values)
        }
        ParameterKind::Texture => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::add_texture_request;
    use super::*;

    /// The shipped objects' lightmap request: `mml_tLightmap`, `LM.dds`.
    fn lm() -> TextureRequest {
        let mut requests = Vec::new();
        add_texture_request(&mut requests, "mml_tLightmap", "LM.dds", true, "missing");
        requests.remove(0)
    }

    /// A declared texture that is no lightmap and has no substitute: it makes the object textured
    /// (`HasTextureParameters` 0x004F2990) without binding a lightmap under the empty variant.
    fn other() -> TextureRequest {
        let mut requests = Vec::new();
        add_texture_request(&mut requests, "mml_tDiffuse", "d.dds", true, "missing");
        requests.remove(0)
    }

    /// The lightmap instantiation binds with the empty variant (0x0057D23E): [`lm`]'s substitute.
    fn kept() -> Option<Lightmap> {
        Some(Lightmap::Variant("missing".into()))
    }

    #[test]
    fn a_models_atlas_wins_over_its_variant() {
        assert_eq!(
            choose_lightmap(["a", "b"], "Inst_0", "b", &[lm()]),
            Some(Lightmap::Record(1))
        );
    }

    /// A node the atlas does not name is not given the variant (0x00573380 gives the id only with no records). It keeps
    /// the substitute its instantiation bound (`ApplyDeclaredTextures` 0x004F6310 with the empty variant, 0x0057D23E).
    #[test]
    fn a_node_no_atlas_record_names_keeps_its_instantiations_substitute() {
        assert_eq!(choose_lightmap(["a"], "Inst_0", "other", &[lm()]), kept());
    }

    #[test]
    fn the_variant_names_its_file_from_the_id_and_the_node() {
        assert_eq!(
            choose_lightmap([], "Brc201d_ri_0", "_z", &[lm()]),
            Some(Lightmap::Variant("LMBrc201d_ri_0_z.dds".into()))
        );
    }

    /// With no id the node keeps the substitute (0x004F63F8). A material that declares no lightmap has none either way.
    #[test]
    fn with_no_id_the_substitute_and_with_no_lightmap_declared_nothing() {
        assert_eq!(choose_lightmap([], "", "_z", &[lm()]), kept());
        assert_eq!(choose_lightmap([], "Brc201d_ri_0", "_z", &[]), None);
        assert_eq!(choose_lightmap([], "Brc201d_ri_0", "_z", &[other()]), None);
    }

    /// `ApplyLightmapRecords` 0x00548860 does nothing with no records (0x00548878). With no variant either, the node keeps
    /// what its instantiation bound: the substitute.
    #[test]
    fn apply_lightmap_records_0x00548860_no_records_keep_the_instantiations_binding() {
        assert_eq!(choose_lightmap([], "", "a", &[lm()]), kept());
    }

    /// A mesh node whose material object declares no texture (`HasTextureParameters` 0x004F2990 false) takes no record,
    /// even one of its exact name (JZ at 0x00548903).
    #[test]
    fn apply_lightmap_records_0x00548860_a_material_that_declares_no_texture_takes_no_record() {
        assert_eq!(choose_lightmap(["a"], "", "a", &[]), None);
        assert_eq!(choose_lightmap(["a"], "Inst_0", "a", &[]), None);
    }

    /// The first record of the mesh's name, in list order, is the one taken; a later one of that name is not (the walk
    /// from begin, 0x00548920 to 0x00548959).
    #[test]
    fn apply_lightmap_records_0x00548860_the_first_record_of_the_name_is_taken() {
        assert_eq!(
            choose_lightmap(["b", "a", "a"], "", "a", &[other()]),
            Some(Lightmap::Record(1))
        );
    }

    /// The name is compared with case (`std::operator==` 0x004C0DE0): a record that differs only in case is not the node's.
    #[test]
    fn apply_lightmap_records_0x00548860_a_name_differing_in_case_does_not_match() {
        assert_eq!(choose_lightmap(["Mesh_A"], "", "mesh_a", &[other()]), None);
        assert_eq!(
            choose_lightmap(["Mesh_A"], "", "Mesh_A", &[other()]),
            Some(Lightmap::Record(0))
        );
    }

    /// A mesh node that no record names takes no record, even when the model has an id: the records win over the
    /// variant. It keeps what its instantiation bound, which is nothing for a material with no substitute.
    #[test]
    fn apply_lightmap_records_0x00548860_a_node_no_record_names_takes_none() {
        assert_eq!(choose_lightmap(["a"], "", "b", &[other()]), None);
        assert_eq!(choose_lightmap(["a"], "Inst_0", "b", &[lm()]), kept());
    }

    /// Each mesh node is matched on its own against the whole list (the record walk restarts at begin, 0x0054890C).
    #[test]
    fn apply_lightmap_records_0x00548860_each_node_takes_its_own_record() {
        assert_eq!(
            choose_lightmap(["a", "b"], "", "b", &[other()]),
            Some(Lightmap::Record(1))
        );
        assert_eq!(
            choose_lightmap(["a", "b"], "", "a", &[other()]),
            Some(Lightmap::Record(0))
        );
    }

    /// A declaration named "lightmap" is bound to mml_tLightmap (`ApplyDeclaredTextures` 0x004F6438), so it is the node's
    /// lightmap, as one named mml_tLightmap is.
    #[test]
    fn apply_declared_textures_0x004f6310_a_lightmap_declaration_is_the_nodes_lightmap() {
        let mut requests = Vec::new();
        add_texture_request(&mut requests, "lightmap", "LM.dds", true, "missing");
        assert_eq!(
            choose_lightmap([], "Inst_0", "_a", &requests),
            Some(Lightmap::Variant("LMInst_0_a.dds".into()))
        );
    }

    /// Each binding replaces what its parameter held (`SetTextureParameter` 0x004F5CE0 assigns the map's entry,
    /// 0x004F5D51): of two declarations `ApplyDeclaredTextures` binds to mml_tLightmap, the later is the node's
    /// lightmap, under a variant and under the empty one.
    #[test]
    fn apply_declared_textures_0x004f6310_the_last_binding_of_the_lightmap_is_the_nodes() {
        let mut requests = Vec::new();
        add_texture_request(&mut requests, "mml_tLightmap", "first.dds", true, "missing");
        add_texture_request(&mut requests, "lightmap", "LM.dds", true, "missing");
        assert_eq!(
            choose_lightmap([], "Inst_0", "_a", &requests),
            Some(Lightmap::Variant("LMInst_0_a.dds".into()))
        );
        requests.reverse();
        assert_eq!(
            choose_lightmap([], "Inst_0", "_a", &requests),
            Some(Lightmap::Variant("firstInst_0_a.dds".into()))
        );
        let mut both = Vec::new();
        add_texture_request(&mut both, "lightmap", "lm.dds", true, "one");
        add_texture_request(&mut both, "mml_tLightmap", "lm.dds", true, "two");
        assert_eq!(
            choose_lightmap([], "", "_a", &both),
            Some(Lightmap::Variant("two".into()))
        );
    }

    /// `SetVector4ArrayParameter` 0x004F4780: the instance's array is made as long as the object's, whose further vectors
    /// it keeps; a float or a vector is told from the object's text by its count.
    #[test]
    fn an_instances_own_values_go_over_the_objects_by_their_kind() {
        let object = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
        assert_eq!(
            own_values(ParameterKind::Vector4Array, &object, &[9.0, 9.0, 9.0, 9.0]),
            Some(vec![9.0, 9.0, 9.0, 9.0, 5.0, 6.0, 7.0, 8.0])
        );
        assert_eq!(
            own_values(ParameterKind::Vector4, &object, &[9.0; 4]),
            None,
            "not one vector over two"
        );
        assert_eq!(
            own_values(ParameterKind::Vector4, &object[..4], &[9.0; 4]),
            Some(vec![9.0; 4])
        );
        assert_eq!(
            own_values(ParameterKind::Float, &object[..2], &[9.0]),
            None,
            "not a float over two numbers"
        );
        assert_eq!(own_values(ParameterKind::Float, &[], &[9.0]), Some(vec![9.0]));
        assert_eq!(own_values(ParameterKind::Texture, &[], &[9.0]), None);
    }
}
