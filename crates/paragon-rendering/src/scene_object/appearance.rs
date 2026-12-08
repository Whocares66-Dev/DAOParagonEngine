//! Tint and texture variant changes for an object's meshes.

/// An object's tint, as the colour and alpha `ApplyTintColor` (0x005452C0) is given: each setter keeps the other half.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectTint {
    pub rgb: [f32; 3],
    pub alpha: f32,
}

impl ObjectTint {
    /// `SetTintColor` (0x00546920): the colour from the caller, the alpha the object's. Returns the four floats
    /// applied.
    pub fn set_tint_color(&mut self, rgb: [f32; 3]) -> [f32; 4] {
        self.rgb = rgb;
        self.applied()
    }

    /// `SetTintAlpha` (0x00546970): the alpha from the caller, the colour the object's. Returns the four floats
    /// applied.
    pub fn set_tint_alpha(&mut self, alpha: f32) -> [f32; 4] {
        self.alpha = alpha;
        self.applied()
    }

    /// `AnimBase::SetTintColor` (0x00A5D730), the model's slot 0x24, unforced (every caller pushes 0:
    /// `CCPlaceable::SetGlow` 0x0074BD00, `CCCreature::SetGlow` 0x006A1B80): a colour equal to the one held, in each of
    /// x, y and z exactly (`Vector3::NotEquals` 0x004D4EF0), changes nothing and gives none; another is kept and handed
    /// on to [`Self::set_tint_color`] (slot 0x10c, 0x00546920), the four floats applied returned.
    pub fn anim_base_set_tint_color(&mut self, rgb: [f32; 3]) -> Option<[f32; 4]> {
        (self.rgb != rgb).then(|| self.set_tint_color(rgb))
    }

    fn applied(&self) -> [f32; 4] {
        [self.rgb[0], self.rgb[1], self.rgb[2], self.alpha]
    }
}

/// `GraphicsStructures::Object::SetTextureVariant` (0x005459E0): the object is given the name of its texture variant.
/// `variant` is the name the object holds (the wide string at +0x158 from the `this` the function is given, which
/// `Object::Object` 0x0054F990 makes empty, 0x0054FB9B), `mesh_nodes` the object's node list in order (+0x5C), true
/// for a node whose kind (its slot +0x1C) is a mesh's, 1 (0x00545A48).
///
/// A name equal to the one held changes nothing and tells no node (`FUN_004c0e50`, the strings' exact compare, case
/// included; the `JZ` at 0x005459F9). Else the name is held first (0x00545A02), and the answer is the nodes then told
/// of it, by their index in the list, first to last and each once (the loop 0x00545A20 to 0x00545A84): every mesh node,
/// each to run `ObjectNodeMesh::ApplyTextureVariant` 0x0055AB10 with the new name. Any other node is passed over
/// (the `JNZ` at 0x00545A4B). A name is held even when no node is a mesh's.
///
/// Left to the vector's accessor: its out-of-range default (0x00545A3A, and 0x00545A65 for the second read of the same
/// element), which a loop up to the vector's own size (0x00545A12) never takes. Left as the compiler's: the null test
/// and the move of the node pointer back to its `ObjectNodeMesh` base (0x00545A6C, 0x00545A70), and the loop's signed
/// compares (0x00545A1E, 0x00545A84), which differ from unsigned ones only past 2^31 nodes.
pub fn set_texture_variant(variant: &mut String, name: &str, mesh_nodes: &[bool]) -> Vec<usize> {
    if *variant == name {
        return Vec::new();
    }
    name.clone_into(variant);
    mesh_nodes
        .iter()
        .enumerate()
        .filter_map(|(at, &mesh)| mesh.then_some(at))
        .collect()
}

#[cfg(test)]
mod tests;
