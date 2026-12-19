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
pub const TILE_OPACITY_FULL: f32 = 1.0;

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
    if (opacity - TILE_OPACITY_FULL).abs() < TILE_OPACITY_TOLERANCE {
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

/// Duration (in seconds) of a smooth `EC::TileFade::Begin` (`0x005CBC20`, `s_fadeSeconds` at `0x00AFFE84`).
pub const TILE_FADE_SECONDS: f32 = 0.1;
/// Duration (in seconds) when `s_activeCount` exceeds [`MAX_SMOOTH_TILE_FADES`] (`0x005CBC20`).
pub const TILE_FADE_CROWDED_SECONDS: f32 = 0.0001;
/// Maximum concurrent smooth tile fades before new fades switch to [`TILE_FADE_CROWDED_SECONDS`] (`0x005CBC20`).
pub const MAX_SMOOTH_TILE_FADES: usize = 5;
/// Default bounding radius (in metres) `EC::CExteriorChunk::LoadTileLevel` (`0x005CF030`) assigns a named tile model
/// whose record carries `0.0`.
pub const DEFAULT_TILE_BOUNDS_RADIUS: f32 = 40.0;

/// A chunk tile's bounding sphere and detail-switch distances (`EC::ChunkTile::SetBounds` `0x005CBD00`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileBounds {
    pub center: [f32; 3],
    pub switch_distance: f32,
    pub hysteresis: f32,
}

impl TileBounds {
    /// Computes `detailSwitchDistance` (`max(80.0, radius / 0.7770000100135803)`) and `detailSwitchHysteresis`
    /// (`min(10.0, radius * 0.10000000149011612)`) as `EC::ChunkTile::SetBounds` (`0x005CBD00`) does.
    pub fn of(center: [f32; 3], radius: f32) -> Self {
        let switch_distance = (radius / 0.777).max(80.0);
        let hysteresis = (radius * 0.1).min(10.0);
        Self {
            center,
            switch_distance,
            hysteresis,
        }
    }
}

/// Outcome of one `EC::ChunkTile::Update` (`0x005CD180`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TileStep {
    /// Detail level and fade state did not change this tick.
    Unchanged,
    /// Began a cross-fade (`EC::TileFade::Begin` `0x005CBC20`); opacity steps follow on subsequent `update` ticks.
    StartedFade,
    /// Mid-fade step (`0x005CD1F0-0x005CD258`): `(detail, opacity, depth_bias)` for `current` (`biased = true`) and
    /// `previous` (`biased = false`).
    CrossFade {
        current: (u8, f32, bool),
        previous: (u8, f32, bool),
    },
    /// Settled on `active_detail` (`0` fine or `1` coarse) at full opacity (`1.0`, `biased = false`), with the other
    /// detail removed/hidden (`PlaceModel` `0x005CCB94` / `Update` `0x005CD1C9`).
    Settled { active_detail: u8 },
}

/// Per-tile LOD and fade state (`EC::ChunkTile`: `ChooseDetail` `0x005CCFE0`, `SetDetail` `0x005CCBC0`, `Update`
/// `0x005CD180`).
///
/// Left: `ChunkManager::forceFullDetail` (`SetDetail` 0x005CCBC0, `-capturemovie` forcing detail 0),
/// `ChunkManager::useLodPosition` / `lodPosition` (`ChooseDetail` 0x005CCFE0, cutscene secondary LOD anchor), and
/// model flag `0x400`'s `chunkDiagonal` switch-distance override and `blockingDetailDistanceSq` sync-load threshold
/// (`PlaceModel` 0x005CC9E0, `ChooseDetail` 0x005CCFE0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileFadeState {
    pub bounds: TileBounds,
    pub has_detail: [bool; 2],
    pub current_detail: i8,
    pub previous_detail: i8,
    pub fade_duration: f32,
    pub fade_elapsed: f32,
    pub fading: bool,
}

impl TileFadeState {
    /// A fine-detail-only tile (`records[0]` non-empty, `records[1]` empty), the exterior-chunk case where
    /// `ChunkTile::SetDetail` (`0x005CCBC0` at `0x005CCC5E`) runs `TileFade::Begin` when switching `0 -> 1`.
    pub fn fine_only(center: [f32; 3], radius: f32) -> Self {
        let effective_radius = if radius == 0.0 {
            DEFAULT_TILE_BOUNDS_RADIUS
        } else {
            radius
        };
        Self {
            bounds: TileBounds::of(center, effective_radius),
            has_detail: [true, false],
            current_detail: -1,
            previous_detail: -1,
            fade_duration: 0.0,
            fade_elapsed: 0.0,
            fading: false,
        }
    }

    fn dist_sq(&self, viewer: [f32; 3]) -> f32 {
        let dx = viewer[0] - self.bounds.center[0];
        let dy = viewer[1] - self.bounds.center[1];
        let dz = viewer[2] - self.bounds.center[2];
        dx * dx + dy * dy + dz * dz
    }

    /// `EC::ChunkTile::ChooseDetail` (`0x005CCFE0`).
    ///
    /// Left: `ChunkManager::forceFullDetail` (`SetDetail` 0x005CCBC0), `ChunkManager::useLodPosition` / `lodPosition`
    /// fallback check, and model flag `0x400`'s `chunkDiagonal` override / `blockingDetailDistanceSq` blocking-load
    /// flag (Paragon does not queue async tile construction tasks).
    pub fn choose_detail(&self, viewer: [f32; 3]) -> u8 {
        let dist = self.dist_sq(viewer);
        let switch = self.bounds.switch_distance;
        let hyst = self.bounds.hysteresis;
        let sq = |v: f32| v * v;
        match self.current_detail {
            -1 if dist < sq(switch) => 0,
            -1 => 1,
            0 if sq(hyst + switch) < dist => 1,
            0 => 0,
            1 if dist < sq(switch - hyst) => 0,
            _ => 1,
        }
    }

    /// One frame of `EC::ChunkTile::Update` (`0x005CD180`).
    pub fn update(&mut self, dt: f32, viewer: [f32; 3], active_fades: &mut usize) -> TileStep {
        if self.fading {
            let fraction = if self.fade_duration > 0.0 {
                self.fade_elapsed = (self.fade_elapsed + dt).min(self.fade_duration);
                (self.fade_elapsed / self.fade_duration).min(1.0)
            } else {
                1.0
            };
            if fraction >= 1.0 {
                self.fading = false;
                *active_fades = active_fades.saturating_sub(1);
                return TileStep::Settled {
                    active_detail: self.current_detail as u8,
                };
            }
            let (t, opacity) = if fraction < 0.5 {
                (fraction + fraction, 1.0)
            } else {
                let rem = 1.0 - fraction;
                (1.0, rem + rem)
            };
            return TileStep::CrossFade {
                current: (self.current_detail as u8, t, true),
                previous: (self.previous_detail as u8, opacity, false),
            };
        }

        let wanted = self.choose_detail(viewer) as i8;
        if wanted == self.current_detail {
            return TileStep::Unchanged;
        }
        self.previous_detail = self.current_detail;
        self.current_detail = wanted;
        if !self.has_detail[wanted as usize] && self.previous_detail != -1 {
            *active_fades += 1;
            self.fade_duration = if *active_fades > MAX_SMOOTH_TILE_FADES {
                TILE_FADE_CROWDED_SECONDS
            } else {
                TILE_FADE_SECONDS
            };
            self.fade_elapsed = 0.0;
            self.fading = true;
            return TileStep::StartedFade;
        }
        TileStep::Settled {
            active_detail: wanted as u8,
        }
    }
}

#[cfg(test)]
mod tests;
