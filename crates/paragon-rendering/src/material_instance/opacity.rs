//! Model and tile opacity and cut-away mesh behavior.

/// The opacity below which `AnimBase::ApplyModelOpacity` raises it (the FLDZ at 0x00A612D3, stored over it at
/// 0x00A612E0).
pub const MODEL_OPACITY_FLOOR: f32 = 0.0;

/// The opacity from which `AnimBase::ApplyModelOpacity` ends the fade instead (the FLD1 at 0x00A61344).
pub const MODEL_OPACITY_FULL: f32 = 1.0;

/// What a model's opacity does to each of its meshes' materials (a model's, [`apply_model_opacity`], or a chunk tile's,
/// [`set_model_opacity`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ModelOpacity {
    /// A model's below 1, a tile's away from 1: mml_fOpacityMultiplier is the opacity itself (`SetMaterialOpacity`
    /// 0x004F4900 -> `SetOpacity` 0x004F43C0 writes it over the instance's own), the pass blended under mode 4
    /// (`FadeMode::Model`) or mode 5 (`FadeMode::Tile`).
    Faded(f32),
    /// A model's at 1 or more, or NaN; a tile's within 0.001 of 1: `MaterialStateOverride::End` (0x004F3200): the
    /// pass's own state again, the multiplier `ENDED_MULTIPLIER`.
    Ended,
}

/// `AnimBase::ApplyModelOpacity` (0x00A61280): a model given an opacity. Below 0 it is 0 (0x00A612D5-0x00A612E0; a NaN
/// is kept, the FCOM being unordered); below 1 every mesh is faded to it, else every mesh's fade ends (the FCOMP at
/// 0x00A61346, whose JNZ at 0x00A6134F takes the end for 1, more, or a NaN). A mesh is faded only from idle or from
/// mode 4 already (`IsIdle` 0x004F25B0, `SetMaterialOpacity`'s mode test 0x004F4907): Paragon's model fades and its
/// roof cutoff never share a mesh. Not drawn here: the nodes' flag 0x10 (Umbra's occluder property, 0x0053AD40) and the
/// caller's 0x80000, the object's flag 0x4000 (slots 0x9C and 0xA0, its Umbra proxy) and the last opacity kept at
/// 0x00C4C150, none of which Paragon has a reader of.
pub fn apply_model_opacity(opacity: f32) -> ModelOpacity {
    let opacity = if opacity < MODEL_OPACITY_FLOOR {
        MODEL_OPACITY_FLOOR
    } else {
        opacity
    };
    if opacity < MODEL_OPACITY_FULL {
        ModelOpacity::Faded(opacity)
    } else {
        ModelOpacity::Ended
    }
}

/// The opacity `ChunkTile::SetModelOpacity` ends a tile model's fade at, within [`TILE_OPACITY_TOLERANCE`] (the double
/// 1.0 at 0x00ADE218, subtracted at 0x005CC804).
pub const TILE_OPACITY_FULL: f64 = 1.0;

/// How near [`TILE_OPACITY_FULL`] `ChunkTile::SetModelOpacity` takes an opacity as full (the float 0.001 at 0x00AE7110,
/// compared at 0x005CC81E).
pub const TILE_OPACITY_TOLERANCE: f32 = 0.001;

/// `EC::ChunkTile::SetModelOpacity` (0x005CC7D0): a chunk tile's detail model given an opacity, as its two cross-faded
/// details are (`ChunkTile::Update` 0x005CD180, `ChunkTile::PlaceModel` 0x005CC9E0). The opacity less 1, as a float, is
/// taken within [`TILE_OPACITY_TOLERANCE`] of none (the FCOMP at 0x005CC81E, whose JNP at 0x005CC829 takes the end only
/// for a strict less; a NaN is unordered and fades): there every mesh's mode-5 fade ends (`MaterialStateOverride::End`
/// 0x004F3200, called only on an override in mode 5, 0x005CC9A8: a mesh never faded, or faded by another mode, is left
/// as it is); else every mesh is faded to the opacity itself under mode 5 ([`ModelOpacity::Faded`], the opacity
/// unclamped), entered from idle (`IsIdle` 0x004F25B0, then `Reset` and the states 0x005CC8BC-0x005CC906) or rewritten
/// in mode 5 already (`SetMaterialOpacity` 0x004F4900), a mesh in another mode left as it is (0x005CC8BA). The callers
/// give it 0 to 1 only: 0 and 1 (0x005CCA90, 0x005CCB94), 1 (0x005CD1C9), and the sine fade's twice its progress or
/// twice what is left of it (0x005CD207, 0x005CD219), so `SetMaterialOpacity`'s skip of a negative's write (0x004F4911)
/// is never taken. Not drawn here: the nodes' flag 0x20, set while faded and cleared at the end (0x005CC917-0x005CC929,
/// 0x005CC9B4-0x005CC9C6) for Umbra (`SyncUmbraProperties` 0x0053AD40), which Paragon has no reader of.
pub fn set_model_opacity(opacity: f32) -> ModelOpacity {
    if ((f64::from(opacity) - TILE_OPACITY_FULL) as f32).abs() < TILE_OPACITY_TOLERANCE {
        ModelOpacity::Ended
    } else {
        ModelOpacity::Faded(opacity)
    }
}

/// The cutoff from which `EclipseUmbraScene::ApplyCutoffToMesh` leaves a mesh as it is (the FLD1 at 0x0046696B).
pub const CUTOFF_FULL: f32 = 1.0;

/// The cutoff at or below which `EclipseUmbraScene::ApplyCutoffToMesh` hides the mesh (the FLDZ at 0x0046697B).
pub const CUTOFF_HIDDEN: f32 = 0.0;

/// What the roofs' cutoff does to a cut-away mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CutoffToMesh {
    /// At 1 or more: nothing is done to its material, which keeps the last fade it was given (no `End` is called, and
    /// the override stays on: `MaterialObjectInstance::Render` 0x004F58B4 applies it while its +0x1C is set, which only
    /// `Reset` 0x004F44C0 and `End` 0x004F3200 clear, neither called on a cut-away mesh). The mesh is shown.
    Kept,
    /// At 0 or less: the mesh is hidden (the caller, 0x00467169, sets the node's flag 0x100 on the true returned) and
    /// its material left as it is.
    Hidden,
    /// Between: mml_fOpacityMultiplier is the cutoff itself (`SetMaterialOpacity` 0x004F4900 -> `SetOpacity` 0x004F43C0
    /// writes it over the instance's own), the pass blended under mode 0 (entered from idle, 0x004669C5-0x004669F6).
    /// The mesh is shown.
    Faded(f32),
}

/// `EclipseUmbraScene::ApplyCutoffToMesh` (0x00466930): a cut-away mesh given the scene's cutoff. The FCOMP at
/// 0x0046696D passes only a cutoff below 1 (JNP at 0x00466975: 1 or more returns at once); below it, the FCOMP at
/// 0x0046697D hides one at 0 or less (0x00466985) and fades the rest. The roofs' fade
/// (`paragon_core::game_modes::roof_fade::RoofFade`) runs between 0 and 1, never a NaN (which the exe takes to the
/// fade, where `SetMaterialOpacity`'s FCOM at 0x004F4911 skips the write). Not drawn here: the node's flag bit 0
/// (cleared at 0x0046695E, set again at 0x00466991 and 0x00466A09 for a mesh hidden or faded), which only Umbra reads
/// (`SetCutoff` 0x004670C0 makes a node with it or 0x10 no occluder; `SyncUmbraProperties` 0x0053AD40 looks at 0x400,
/// 0x100, 0x200 and 0x10), and the mesh whose override is in another mode (0x004669C3, left as it is): a cut-away mesh
/// is a room's level mesh, which the model's, the tile's and the trees' fades never reach.
pub fn apply_cutoff_to_mesh(cutoff: f32) -> CutoffToMesh {
    if cutoff >= CUTOFF_FULL {
        CutoffToMesh::Kept
    } else if cutoff <= CUTOFF_HIDDEN {
        CutoffToMesh::Hidden
    } else {
        CutoffToMesh::Faded(cutoff)
    }
}

#[cfg(test)]
mod tests;
