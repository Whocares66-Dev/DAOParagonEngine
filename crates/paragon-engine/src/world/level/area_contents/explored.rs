//! An area's explored map made as the area is loaded, and the minimap's rectangle it lies over.

use crate::save::savegame::SaveTree;
use crate::world::area::Area;
use crate::world::level::Install;
use paragon_assets::Index;
use paragon_core::gui::panels::fog::Grid;
use paragon_core::gui::panels::map::{
    AreaMap, MMI_LOWER_LEFT, MMI_TEXTURE_COORDS, MMI_UPPER_RIGHT, MiniMapInfo, area_load_minimap,
};
use paragon_formats::gff4;

/// The `.arl` root's field of the minimap's lower left corner, `EnvMinimapLowerLeftPoint`.
const ARL_MINIMAP_LOWER_LEFT: u32 = 3138;
/// The `.arl` root's field of the minimap's upper right corner, `EnvMinimapUpperRightPoint`.
const ARL_MINIMAP_UPPER_RIGHT: u32 = 3139;

/// Reads `.arl` root `EnvMinimapLowerLeftPoint` (3138) and `EnvMinimapUpperRightPoint` (3139),
/// defaulting missing coordinates to 0.0.
fn arl_minimap_bounds(bytes: &[u8]) -> Option<(f32, f32, f32, f32)> {
    let file = gff4::File::parse(bytes).ok()?;
    let root = file.root()?;
    let lo = root.floats(ARL_MINIMAP_LOWER_LEFT);
    let hi = root.floats(ARL_MINIMAP_UPPER_RIGHT);
    let axis =
        |corner: &Option<gff4::Floats>, at: usize| corner.as_deref().and_then(|c| c.get(at)).copied().unwrap_or(0.0);
    Some((axis(&lo, 0), axis(&lo, 1), axis(&hi, 0), axis(&hi, 1)))
}

/// A level's map as the area's load sets it (core's `area_load_minimap`, `CCArea::Load` 0x0068B1B0): the level's
/// `<layout>_mmi.gff` read, or the layout's own minimap corners where it has none. The picture's size is left for the
/// map's screen to read (`pixels` 0 by 0): the area's load reads no picture.
pub(crate) fn area_minimap(install: &Index, layout: &str, resref: &str) -> Option<AreaMap> {
    let fields = install.read(&format!("{layout}_mmi.gff")).ok().and_then(|b| {
        let file = gff4::File::parse(&b).ok()?;
        let r = file.root()?;
        Some((
            r.floats(MMI_TEXTURE_COORDS),
            r.floats(MMI_LOWER_LEFT),
            r.floats(MMI_UPPER_RIGHT),
        ))
    });
    let info = fields.as_ref().map(|(c, lo, hi)| MiniMapInfo {
        texture_coords: c.as_deref().unwrap_or_default(),
        lower_left: lo.as_deref().unwrap_or_default(),
        upper_right: hi.as_deref().unwrap_or_default(),
    });
    let bounds = || {
        let bytes = install.read(&format!("{layout}.arl")).ok()?;
        arl_minimap_bounds(&bytes)
    };
    area_load_minimap(layout, resref, info, |name| install.has(name), bounds)
}

/// The explored map of an area made with the area, every area of a list alike, shown or not (`CCArea::Load`
/// 0x0068B1B0, 0x0068BACF to 0x0068BDC0; core's `Grid::of_area`): the grid over the minimap's rectangle, the bits the
/// save tree's struct of the area holds taken where they are as many as the grid's own, and those of each area
/// `LinkAreaMiniMaps` joined to it OR-ed in from that area's struct. Its bytes are the area's own from then on
/// (`Interface::explored`, by the tag in lower case), the ones the map's fog marks and `CCArea::WriteToSave`
/// (0x00683C80) writes for each loaded area: an area of the list the party never enters is written with what the tree
/// held of it, not with nothing.
///
/// None is kept where the map has no rectangle (`Grid::of_area`), nor in a world that has no install to read the map
/// from.
pub(super) fn load_explored_map(world: &mut paragon_core::world::World, area_object: u32, area: &Area) {
    let Some(install) = world.ecs().get_resource::<Install>().map(|install| install.0.clone()) else {
        return;
    };
    let resref = world.get(area_object).map_or_default(|a| a.resref.clone());
    let Some(map) = area_minimap(&install, &area.layout.to_ascii_lowercase(), &resref) else {
        return;
    };
    let saves = world.ecs().get_resource::<SaveTree>();
    let saved = |tag: &str| saves.and_then(|tree| tree.area(tag)).map(|a| a.explored);
    let Some(grid) = Grid::of_area(world, saved, &area.tag, &map) else {
        return;
    };
    world
        .interface_mut()
        .explored
        .insert(area.tag.to_ascii_lowercase(), grid.bytes().to_vec());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arl_minimap_bounds_reads_root_3138_and_3139_ignoring_room_corners() {
        use paragon_formats::gff4::Type;
        use paragon_formats::gff4_writer::{FieldSpec, Writer};

        let mut writer = Writer::new("ARL ", "V0.1");
        let room = writer.add_template(
            "ROOM",
            &[
                FieldSpec::scalar(3140, Type::Vector3),
                FieldSpec::scalar(3141, Type::Vector3),
            ],
        );
        let root = writer.root(
            "ARLT",
            &[
                FieldSpec::of_struct(3016, room, gff4::LIST),
                FieldSpec::scalar(ARL_MINIMAP_LOWER_LEFT, Type::Vector3),
                FieldSpec::scalar(ARL_MINIMAP_UPPER_RIGHT, Type::Vector3),
            ],
        );
        writer.vector3(root, ARL_MINIMAP_LOWER_LEFT, [-12.5, -24.0, 0.0]);
        writer.vector3(root, ARL_MINIMAP_UPPER_RIGHT, [48.5, 96.0, 10.0]);
        let rooms = writer.structs(root, 3016, 1);
        writer.vector3(rooms[0], 3140, [-999.0, -999.0, 0.0]);
        writer.vector3(rooms[0], 3141, [999.0, 999.0, 0.0]);

        assert_eq!(arl_minimap_bounds(&writer.save()), Some((-12.5, -24.0, 48.5, 96.0)));

        // Missing root 3138/3139 defaults to 0.0 per IAreaLayout::Load.
        let mut bare = Writer::new("ARL ", "V0.1");
        let _ = bare.root("ARLT", &[]);
        assert_eq!(arl_minimap_bounds(&bare.save()), Some((0.0, 0.0, 0.0, 0.0)));
    }
}
