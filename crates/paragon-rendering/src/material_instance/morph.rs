//! Material parameter overrides and vertex changes from mesh morphs.

use super::Parameters;

/// `GraphicsStructures::Morph::NodeInfo::ApplyMaterialParams` (0x005696E0): a morph node's material parameters put
/// on a mesh node's material object instance, or taken off it. Nothing is done for a node with no material object
/// (`node`, 0x005696E9: `Morph::ReadNode` 0x00588A60 makes one only for a node that lists a texture, a vector or a
/// float) or where there is no instance (0x005696F6). Otherwise every parameter the node's object holds is, by its
/// kind and name, removed from the instance's own when `remove` is set (0x0056976D, 0x0056987E, 0x0056995D,
/// 0x00569A3C: the instance's pass then has the material object's value again) and else set there to a copy of the
/// node's value, in place of one the instance had (0x005697CB, 0x005698B6, 0x00569995, 0x00569A74; a texture by the
/// name of the node's, 0x005697C0). What the instance has under other names and kinds stays.
///
/// Not here: a texture parameter whose texture is null is removed rather than set (0x00569794), which no node has
/// (`ReadNode` skips an empty name at 0x0058905E, and `TextureManager::Load` 0x00845D80 answers a name it does not
/// find with the missing texture); and the object's matrix parameters (+0xF8, 0x00569ABF), which neither writer of a
/// node's object sets (`ReadNode`, `Morph::ApplyMaterialParameters` 0x00570B30).
pub fn apply_material_params<P: Clone>(
    node: Option<&Parameters<P>>,
    instance: Option<&mut Parameters<P>>,
    remove: bool,
) {
    let (Some(node), Some(instance)) = (node, instance) else {
        return;
    };
    for (parameter, value) in node {
        if remove {
            instance.remove(parameter);
        } else {
            instance.insert(parameter.clone(), value.clone());
        }
    }
}

/// The mode [`apply_morph`] puts a morph on in: its parameters set, its vertices taken (the `SUB EAX, 0x0` at
/// 0x0055B585).
pub const MORPH_MODE_APPLY: i32 = 0;
/// The mode that sets the morph's parameters and takes no vertices (the `SUB EAX, 0x1` at 0x0055B58E).
pub const MORPH_MODE_PARAMETERS: i32 = 1;
/// The mode that takes the morph's parameters off and its vertices again: one past [`MORPH_MODE_PARAMETERS`], the
/// second `SUB EAX, 0x1` (0x0055B593) after the first's.
pub const MORPH_MODE_REMOVE: i32 = MORPH_MODE_PARAMETERS + 1;

/// `GraphicsStructures::ObjectNodeMesh::ApplyMorph` (0x0055B540), its own part after `ObjectNode::ApplyMorph`
/// (0x0055EC80, the node's translation and the morph node's offset, which it calls first and whose answer it returns):
/// the morph node of the mesh node's name (`morph_node`, the default node of `FindOrDefault` 0x00680000 where the morph
/// has none: no parameters, no vertices) is applied to the mesh node's material instance (`instance`, slot +0x18 of
/// the node's renderable at +0x180) by `mode`, and the answer is whether the mesh node then takes the morph's vertices
/// (`ObjectNodeMesh::ApplyMorphVertices` 0x0057D430, called on the node's mesh resource at +0x174).
///
/// Nothing is done for a mesh node with no chunk (`has_chunk`, the resource's +0x14C, 0x0055B560) or a mode other than
/// the three (0x0055B596). [`MORPH_MODE_APPLY`] and [`MORPH_MODE_PARAMETERS`] set the node's parameters
/// ([`apply_material_params`] with remove clear, 0x0055B622, 0x0055B5FC), [`MORPH_MODE_REMOVE`] takes them off (remove
/// set, 0x0055B5AB). [`MORPH_MODE_APPLY`] and [`MORPH_MODE_REMOVE`] then take the vertices where the morph node has
/// some (`morph_has_vertices`, its +0x10, 0x0055B62E and 0x0055B5B7) and the caller's byte argument (`skip_vertices`,
/// 0x0055B634 and 0x0055B5C1) is clear; [`MORPH_MODE_PARAMETERS`] never does.
pub fn apply_morph<P: Clone>(
    has_chunk: bool,
    morph_node: Option<&Parameters<P>>,
    morph_has_vertices: bool,
    instance: Option<&mut Parameters<P>>,
    skip_vertices: bool,
    mode: i32,
) -> bool {
    if !has_chunk {
        return false;
    }
    let takes_vertices = match mode {
        MORPH_MODE_APPLY => {
            apply_material_params(morph_node, instance, false);
            true
        }
        MORPH_MODE_PARAMETERS => {
            apply_material_params(morph_node, instance, false);
            false
        }
        MORPH_MODE_REMOVE => {
            apply_material_params(morph_node, instance, true);
            true
        }
        _ => false,
    };
    takes_vertices && morph_has_vertices && !skip_vertices
}

#[cfg(test)]
mod apply_material_params_tests {
    use super::{Parameters, apply_material_params};
    use crate::material_instance::ParameterKind;

    fn key(kind: ParameterKind, name: &str) -> (ParameterKind, String) {
        (kind, name.to_owned())
    }

    /// A node's object with one parameter of each kind.
    fn node() -> Parameters<&'static str> {
        Parameters::from([
            (key(ParameterKind::Texture, "diffuse"), "skin"),
            (key(ParameterKind::Vector4Array, "tints"), "ten vectors"),
            (key(ParameterKind::Vector4, "colour"), "one vector"),
            (key(ParameterKind::Float, "rim"), "2.5"),
        ])
    }

    #[test]
    fn a_node_without_a_material_object_changes_nothing() {
        let had = Parameters::from([(key(ParameterKind::Float, "rim"), "1")]);
        for remove in [false, true] {
            let mut instance = had.clone();
            apply_material_params(None, Some(&mut instance), remove);
            assert_eq!(instance, had);
        }
    }

    #[test]
    fn no_instance_is_no_work() {
        let node = node();
        for remove in [false, true] {
            apply_material_params(Some(&node), None, remove);
        }
        assert_eq!(node.len(), 4);
    }

    #[test]
    fn every_parameter_of_the_node_is_set_by_kind_and_name() {
        let mut instance = Parameters::new();
        apply_material_params(Some(&node()), Some(&mut instance), false);
        assert_eq!(instance, node());
    }

    #[test]
    fn a_set_replaces_what_the_instance_had() {
        let mut instance = Parameters::from([
            (key(ParameterKind::Texture, "diffuse"), "old skin"),
            (key(ParameterKind::Float, "rim"), "1"),
        ]);
        apply_material_params(Some(&node()), Some(&mut instance), false);
        assert_eq!(instance[&key(ParameterKind::Texture, "diffuse")], "skin");
        assert_eq!(instance[&key(ParameterKind::Float, "rim")], "2.5");
    }

    #[test]
    fn a_remove_takes_off_every_parameter_of_the_node() {
        let mut instance = node();
        apply_material_params(Some(&node()), Some(&mut instance), true);
        assert!(instance.is_empty());
        // One the instance does not have is no harm.
        apply_material_params(Some(&node()), Some(&mut instance), true);
        assert!(instance.is_empty());
    }

    #[test]
    fn other_names_stay_on_set_and_on_remove() {
        let other = key(ParameterKind::Float, "opacity");
        for remove in [false, true] {
            let mut instance = Parameters::from([(other.clone(), "0.5")]);
            apply_material_params(Some(&node()), Some(&mut instance), remove);
            assert_eq!(instance[&other], "0.5");
            assert_eq!(instance.len(), if remove { 1 } else { 5 });
        }
    }

    #[test]
    fn a_kind_does_not_touch_the_same_name_in_another_kind() {
        // The node's "colour" is a Vector4; the instance's "colour" array is another parameter.
        let array = key(ParameterKind::Vector4Array, "colour");
        for remove in [false, true] {
            let mut instance = Parameters::from([(array.clone(), "its own array")]);
            apply_material_params(Some(&node()), Some(&mut instance), remove);
            assert_eq!(instance[&array], "its own array");
            assert_eq!(instance.contains_key(&key(ParameterKind::Vector4, "colour")), !remove);
        }
    }

    #[test]
    fn a_morph_put_on_and_taken_off_leaves_the_instance_as_it_was() {
        // ObjectNodeMesh::ApplyMorph (0x0055B540) sets with modes 0 and 1 and removes with mode 2.
        let had = Parameters::from([(key(ParameterKind::Float, "opacity"), "0.5")]);
        let mut instance = had.clone();
        apply_material_params(Some(&node()), Some(&mut instance), false);
        apply_material_params(Some(&node()), Some(&mut instance), true);
        assert_eq!(instance, had);
    }
}

#[cfg(test)]
mod apply_morph_tests {
    use super::{MORPH_MODE_APPLY, MORPH_MODE_PARAMETERS, MORPH_MODE_REMOVE, Parameters, apply_morph};
    use crate::material_instance::ParameterKind;

    fn key(name: &str) -> (ParameterKind, String) {
        (ParameterKind::Float, name.to_owned())
    }

    fn node() -> Parameters<&'static str> {
        Parameters::from([(key("rim"), "2.5")])
    }

    fn had() -> Parameters<&'static str> {
        Parameters::from([(key("opacity"), "0.5")])
    }

    /// [`apply_morph`] of [`node`] on a mesh node with a chunk and the byte clear; `vertices` whether the morph has
    /// some.
    fn morph(instance: &mut Parameters<&'static str>, vertices: bool, mode: i32) -> bool {
        apply_morph(true, Some(&node()), vertices, Some(instance), false, mode)
    }

    const MODES: [i32; 3] = [MORPH_MODE_APPLY, MORPH_MODE_PARAMETERS, MORPH_MODE_REMOVE];

    #[test]
    fn a_mesh_node_without_a_chunk_takes_nothing() {
        for mode in MODES {
            let mut instance = Parameters::from([(key("rim"), "1")]);
            let takes = apply_morph(false, Some(&node()), true, Some(&mut instance), false, mode);
            assert!(!takes);
            assert_eq!(instance[&key("rim")], "1");
        }
    }

    #[test]
    fn mode_0_sets_the_parameters() {
        let mut instance = had();
        morph(&mut instance, true, MORPH_MODE_APPLY);
        assert_eq!(instance[&key("rim")], "2.5");
        assert_eq!(instance[&key("opacity")], "0.5");
    }

    #[test]
    fn mode_1_sets_the_parameters_and_never_takes_vertices() {
        let mut instance = had();
        assert!(!morph(&mut instance, true, MORPH_MODE_PARAMETERS));
        assert_eq!(instance[&key("rim")], "2.5");
    }

    #[test]
    fn mode_2_takes_the_parameters_off() {
        let mut instance = had();
        instance.insert(key("rim"), "2.5");
        morph(&mut instance, true, MORPH_MODE_REMOVE);
        assert_eq!(instance, had());
    }

    #[test]
    fn modes_0_and_2_take_vertices_only_where_the_morph_has_some_and_the_byte_is_clear() {
        for mode in [MORPH_MODE_APPLY, MORPH_MODE_REMOVE] {
            for (has_vertices, skip) in [(true, false), (true, true), (false, false), (false, true)] {
                let mut instance = had();
                let takes = apply_morph(true, Some(&node()), has_vertices, Some(&mut instance), skip, mode);
                assert_eq!(takes, has_vertices && !skip, "mode {mode}, {has_vertices}, {skip}");
            }
        }
    }

    #[test]
    fn another_mode_does_nothing() {
        for mode in [-1, 3, 7] {
            let mut instance = had();
            assert!(!morph(&mut instance, true, mode));
            assert_eq!(instance, had());
        }
    }

    #[test]
    fn a_node_the_morph_does_not_have_changes_nothing() {
        for mode in MODES {
            let mut instance = had();
            assert!(!apply_morph(true, None, false, Some(&mut instance), false, mode));
            assert_eq!(instance, had());
        }
    }

    #[test]
    fn a_morph_put_on_in_mode_0_and_off_in_mode_2_leaves_the_instance_as_it_was() {
        let mut instance = had();
        morph(&mut instance, false, MORPH_MODE_APPLY);
        morph(&mut instance, false, MORPH_MODE_REMOVE);
        assert_eq!(instance, had());
    }

    #[test]
    fn no_instance_still_answers_the_vertices() {
        // The instance's absence is ApplyMaterialParams's business (0x005696F6); the vertices are still taken.
        assert!(apply_morph(true, Some(&node()), true, None, false, MORPH_MODE_APPLY));
    }
}
