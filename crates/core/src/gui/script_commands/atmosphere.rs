use crate::world::World;

/// SetAtmosphereRGB's sun colour (`SUB ECX, 0x14; JZ` at 0x00664DE5: the case at 0x00664E4C).
pub const SUN_COLOUR: i32 = 20;
/// SetAtmosphereRGB's cloud colour (`SUB ECX, 1; JZ` at 0x00664DEA: the case at 0x00664E25).
pub const CLOUD_COLOUR: i32 = 21;
/// SetAtmosphereRGB's fog colour (`SUB ECX, 2; JZ` at 0x00664DEF: the case at 0x00664DFF).
pub use paragon_types::FOG_COLOUR;
/// The SetAtmosphere ids whose floats the sun colour writes: block +0x28, +0x2C, +0x30 (0x00664E50..0x00664E5E), the
/// offsets SetAtmosphere's cases 0, 1 and 2 write (0x00664A8B, 0x00664AA3, 0x00664ABB).
pub const SUN_COLOUR_FLOATS: [i32; 3] = [0, 1, 2];
/// The SetAtmosphere ids whose floats the cloud colour writes: block +0x68, +0x6C, +0x70 (0x00664E29..0x00664E37), the
/// offsets SetAtmosphere's cases 11, 12 and 13 write (0x00664B7B, 0x00664B93, 0x00664BAB).
pub const CLOUD_COLOUR_FLOATS: [i32; 3] = [11, 12, 13];

/// A sky parameter set on the controlled creature's area (SetAtmosphere, SetAtmosphereRGB): one entry per float of
/// the block (a colour that shares SetAtmosphere's floats is set as those ids, [`SUN_COLOUR_FLOATS`]), kept for the
/// host to apply over the area's sky; the last value of a parameter wins. The area is
/// `ScriptBackend::GetControlledArea` (0x0062FD10, called by the handlers at 0x00664A52, 0x00664DCA and
/// 0x00664E8D): the controlled creature's, 0 with an empty party list, no such creature or a creature in no area,
/// and the handlers then do nothing.
pub(crate) fn set_atmosphere(world: &mut World, param: i32, value: [f32; 3]) {
    let area = crate::game::party::selection::get_controlled_area(world); // GetControlledArea's call, 0x00664A52
    if area.is_none() {
        return;
    }
    // The block written is that area's chunk manager's (`area->chunkManager_658->liveAtmosphere`, 0x00664A5B): a
    // set on another area than the last begins from that area's own layout.
    let ui = world.interface_mut();
    if ui.atmosphere_area != area {
        ui.atmosphere.clear();
        ui.atmosphere_area = area;
    }
    let sky = &mut ui.atmosphere;
    match sky.iter_mut().find(|(p, _)| *p == param) {
        Some(entry) => entry.1 = value,
        None => sky.push((param, value)),
    }
}

/// The atmosphere commands (`ScriptCommand::SETATMOSPHERE` 0x00664A10, `SETATMOSPHERE_RGB` 0x00664D60,
/// `RESETATMOSPHERE` 0x00664E80): the controlled creature's area is looked up before anything else.
#[cfg(test)]
mod tests;
