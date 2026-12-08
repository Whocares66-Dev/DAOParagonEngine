use crate::world::level::loader::{DrawModel, Loader};
use crate::world::level::model_tree::drawable_lod;
use bevy::prelude::*;
use paragon_core::rendering::model_node::{LodUndrawn, level_bit};

/// Draw each distinct lower file once, assigning an unavailable variant's level to the base file.
pub(super) fn draw_lower_lods(
    loader: &mut Loader,
    undrawn: &LodUndrawn,
    model: &str,
    base: std::ops::Range<usize>,
    lods: &mut Vec<(Entity, u8)>,
    mut draw: impl FnMut(&mut Loader, &str, &DrawModel, &mut Vec<(Entity, u8)>),
) {
    let mut lower: [Option<(String, std::ops::Range<usize>)>; 2] = [None, None];
    for lod in [2, 3, 0] {
        let Some(file) = crate::creature::character::lod_file(loader.install, undrawn, model, lod) else {
            continue;
        };
        let meshes = if let Some((_, meshes)) = lower.iter().flatten().find(|(f, _)| *f == file) {
            meshes.clone()
        } else if lod != 0
            && file != model
            && let Some(drawable) = drawable_lod(loader, &file)
        {
            let start = lods.len();
            draw(loader, &file, &drawable, lods);
            let meshes = start..lods.len();
            lower[lod - 2] = Some((file, meshes.clone()));
            meshes
        } else {
            base.clone()
        };
        for (_, levels) in &mut lods[meshes] {
            *levels |= level_bit(lod);
        }
    }
}
