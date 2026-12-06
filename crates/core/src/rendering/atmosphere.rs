//! An area's live atmosphere: the layout's values with a script's sets written over them.
//!
//! The area's chunk manager holds two blocks of the same floats (`AtmosphereConstants`): the area's own, filled from
//! its layout's atmosphere and cloud fields when the area loads (0x005D00B0, which ends by copying the live block to
//! the area's own), and the live one the sky, the clouds and the fog are drawn from. `SetAtmosphere` (0x00664A10)
//! writes one float of the live block by its id, `SetAtmosphereRGB` (0x00664D60) three, each marking the block changed
//! (+0x84), and `ResetAtmosphere` (0x00664E80) copies the area's own block back over it (`ChunkManager::SetAtmosphere`
//! 0x005CFB70). The script's values are the floats the layout's fields fill, in the same units: nothing converts them
//! on the way in.
//!
//! The install's and the add-ins' scripts call SetAtmosphere 265 times in 24 scripts and SetAtmosphereRGB 48 times in
//! 22 (a scan of the 2,766 compiled scripts, 2026-12-04): the king's camp at night and the Korcari wilds in the
//! campaign, the rest in the add-ins. The ids they give are 3 to 7, 9, 14 to 18, 22 and 24 to 28, and the colours 20,
//! 21 and 23.

use crate::gui::script_commands::FOG_COLOUR;

/// The layout value a `SetAtmosphere` id writes and which of its floats: the block's offset each case of 0x00664A10
/// stores to (its jump table at 0x00664CE4), named by the layout field the area's load (0x005D00B0) reads into the same
/// offset. None for an id the handler refuses (8, 19 to 21, 23, above 29) and for id 10, whose float (+0x50) no layout
/// field fills (Left: what reads it is not known).
pub fn float_of(param: i32) -> Option<(&'static str, usize)> {
    Some(match param {
        // +0x28, +0x2C, +0x30: the sun's colour (field 22519), which SetAtmosphereRGB's 20 writes whole.
        0..=2 => ("AtmoSunColor", param as usize),
        3 => ("AtmoSunIntensity", 0),       // +0x34, field 22520
        4 => ("AtmoTurbidity", 0),          // +0x38, 22521
        5 => ("AtmoEarthReflectance", 0),   // +0x3C, 22522
        6 => ("AtmoMieMultiplier", 0),      // +0x40, 22523
        7 => ("AtmoRayleighMultiplier", 0), // +0x44, 22524
        9 => ("AtmoDistanceMultiplier", 0), // +0x48, 22526
        // +0x68, +0x6C, +0x70: the clouds' colour (22625), which SetAtmosphereRGB's 21 writes whole.
        11..=13 => ("CloudColor", (param - 11) as usize),
        14 => ("CloudDensity", 0),          // +0x54, 22620
        15 => ("CloudSharpness", 0),        // +0x58, 22621
        16 => ("CloudDepth", 0),            // +0x5C, 22622
        17 => ("CloudRangeMultiplier1", 0), // +0x60, 22623
        18 => ("CloudRangeMultiplier2", 0), // +0x64, 22624
        22 => ("AtmoAlpha", 0),             // +0x4C, 22528
        24 => ("AtmoFogIntensity", 0),      // +0x0C, 22530
        25 => ("AtmoFogCap", 0),            // +0x10, 22531
        26 => ("AtmoFogZenith", 0),         // +0x14, 22532
        27 => ("MoonScale", 0),             // +0x74, 22700
        28 => ("MoonAlpha", 0),             // +0x78, 22701
        29 => ("MoonRotation", 0),          // +0x7C, 22703
        _ => return None,
    })
}

/// The layout value `SetAtmosphereRGB`'s fog colour (23) writes whole: the block's +0x00, +0x04 and +0x08 (0x00664E03),
/// the layout's AtmoFogColor (22529), which no `SetAtmosphere` id reaches.
pub const FOG_COLOUR_VALUE: &str = "AtmoFogColor";

/// The live value of the atmosphere's field `name`: `area`, the layout's own (none where the layout lacks the field),
/// with each of the script's `sets` on that field written over its float, in the order set
/// ([`crate::gui::Interface::atmosphere_of`] gives the sets of an area; a reset has emptied them).
///
/// The fog's water intensity and cap are floats of their own (+0x1C, +0x20) that take the fog's intensity and cap only
/// at the area's load, where the layout lacks them (0x005D00B0): a script's fog intensity does not reach them, so the
/// host asks for those two from the layout alone.
///
/// Left: a float of a colour the layout lacks, where a script set another of its floats but not this one, is 0 here;
/// the exe has the block's default there (`AtmosphereSky::SetDefaults` 0x0055C910, whose values are not ported).
pub fn live_value(name: &str, area: Option<&[f32]>, sets: &[(i32, [f32; 3])]) -> Option<Vec<f32>> {
    let mut value = area.map(<[f32]>::to_vec);
    let mut write = |at: usize, given: f32| {
        let floats = value.get_or_insert_with(Vec::new);
        if floats.len() <= at {
            floats.resize(at + 1, 0.0);
        }
        floats[at] = given;
    };
    for &(param, given) in sets {
        if param == FOG_COLOUR {
            if name.eq_ignore_ascii_case(FOG_COLOUR_VALUE) {
                for (at, channel) in given.into_iter().enumerate() {
                    write(at, channel);
                }
            }
        } else if let Some((field, at)) = float_of(param)
            && field.eq_ignore_ascii_case(name)
        {
            write(at, given[0]);
        }
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a script gives SetAtmosphere an id, the value written shall be the float of the area's atmosphere that id
    /// names: the sun's and the clouds' colours by channel, the sky's, the clouds', the fog's and the moon's values
    /// each by its own id, and nothing for an id with no float. [SETATMOSPHERE 0x00664A10: the cases' stores, by the
    /// offsets the area's load 0x005D00B0 fills from the layout's fields]
    #[test]
    fn each_atmosphere_id_names_one_float_of_the_areas_atmosphere() {
        #[rustfmt::skip]
        let rows: [(i32, Option<(&str, usize)>); 12] = [
            (1, Some(("AtmoSunColor", 1))),
            (3, Some(("AtmoSunIntensity", 0))),
            (9, Some(("AtmoDistanceMultiplier", 0))),
            (13, Some(("CloudColor", 2))),
            (14, Some(("CloudDensity", 0))),
            (22, Some(("AtmoAlpha", 0))),
            (24, Some(("AtmoFogIntensity", 0))),
            (26, Some(("AtmoFogZenith", 0))),
            (29, Some(("MoonRotation", 0))),
            (8, None),
            (23, None),
            (30, None),
        ];
        for (id, float) in rows {
            assert_eq!(float_of(id), float, "id {id}");
        }
    }
}
