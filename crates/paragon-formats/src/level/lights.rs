//! A room's lights (`<level>_<room>_ll.mmh`, and `_lc.mmh` beside 1,448 of them, in the room's `.rim`): a model whose
//! nodes are the room's point lights, its ambient light and its light probes.
//!
//! Sources: the game's files (DAOLib read all 2,581 `_ll.mmh` and 1,448 `_lc.mmh` the game takes, DAOLib #152);
//! DAOLib's reading (`level::LayoutOf`, `src/dao/core/Level.cpp` at daa5266), whose fields and defaults this follows;
//! and the exe's probe loader it cites (0x0058E70D to 0x0058E850, the inline irradiance read where the probe has it).
//!
//! # The file
//!
//! A GFF4 model hierarchy. Every layout of the install is a node `"GOB "` at the origin, unturned, whose children are
//! its point lights (`"nplt"`), at most one ambient light (`"nalt"`, in 1,083) and its light probes (`"nlpr"`, up to
//! seven, in 918). A node's children are its list 6999; a light's place and turn are children of it, a `"trsl"` with
//! its translation (6047) and a `"rota"` with its rotation (6048), as a mesh node's are, and each light is placed
//! through the nodes above it. A node of another kind that has children is walked into, at
//! most [`NODES_DEEP`] deep.
//!
//! A light's fields: its name (6000, String), its colour (6007 for a point light, 6010 for the ambient light, three
//! floats, linear and above 1 at times), its radius (6008, F32), static (6009, U8), its flicker as the engine's
//! RandomWaveController takes it (variation 6249, period 6250, period's spread 6251, F32; a variation of 0 is steady),
//! the domain it lights (6296, U8: 2 the level, a `_ll` layout's; 1 figures alone, a `_lc` layout's), whether it can be
//! occluded (6339, U8), whether it takes the variation's tint (6340, U8) and its blueprint's version (6345, U8). A
//! probe's children are its reflection cube (`"nrfl"`, the cube's file 3104) and its irradiance (`"nirr"`, the `.mtx`
//! it was exported to 6253, and a 4x4 matrix each for red, green and blue, 6336 to 6338). 26 probes' irradiance is all
//! 0 in the file.

use crate::bytes::ReadError;
use crate::gff4;
use crate::level::{NO_TURN, Point, Quaternion, exactly, point, quaternion, then, turned};

const NODE_NAME: u32 = 6000;
const LAMP_COLOUR: u32 = 6007;
const LAMP_RADIUS: u32 = 6008;
const LAMP_STATIC: u32 = 6009;
const AMBIENT_COLOUR: u32 = 6010;
const TRANSLATION: u32 = 6047;
const ROTATION: u32 = 6048;
const LAMP_VARIATION: u32 = 6249;
const LAMP_PERIOD: u32 = 6250;
const LAMP_PERIOD_DELTA: u32 = 6251;
const IRRADIANCE_FILE: u32 = 6253;
const LAMP_DOMAIN: u32 = 6296;
/// The red irradiance matrix; green and blue follow it.
const IRRADIANCE_RED: u32 = 6336;
const LAMP_OCCLUDED: u32 = 6339;
const VARIATION_TINT: u32 = 6340;
const LAMP_VERSION: u32 = 6345;
const PROBE_CUBE: u32 = 3104;
const CHILDREN: u32 = 6999;

/// How deep a layout's nodes are walked: a tree deeper than this is not one (DAOLib's bound).
pub const NODES_DEEP: usize = 64;
/// Total nodes visited in a single light layout, bounding non-cyclic DAG fan-out.
const MAX_VISITED: usize = 65_536;
/// The irradiance's colour channels: red, green, blue.
const CHANNELS: usize = 3;
/// A channel's irradiance matrix: 4 by 4.
const MATRIX_FLOATS: usize = 16;

/// Linear red, green, blue; a lamp's may be above 1.
pub type Colour = [f32; 3];

/// A point light.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lamp {
    pub name: String,
    /// In the layout's space.
    pub at: Point,
    pub colour: Colour,
    /// Metres.
    pub radius: f32,
    pub is_static: bool,
    /// Its flicker as the file has it: a variation of 0 is steady.
    pub variation: f32,
    /// Seconds.
    pub period: f32,
    /// Seconds: the period's spread.
    pub period_delta: f32,
    /// 2 the level, 1 figures alone.
    pub affect_domain: u8,
    pub can_be_occluded: bool,
    pub use_variation_tint: bool,
    /// The blueprint's version: 0 for most (38 of the install's 9,024 lamps of the room layouts are not).
    pub version: u8,
}

/// The ambient light.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ambient {
    pub name: String,
    pub at: Point,
    pub colour: Colour,
    pub use_variation_tint: bool,
}

/// A light probe.
#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    pub name: String,
    pub at: Point,
    /// Its reflection cube's file, `lak303d_probe_2zz.dds`; empty for none.
    pub cube: String,
    /// The `.mtx` its irradiance was exported to.
    pub irradiance_file: String,
    /// A 4x4 matrix each for red, green and blue, one after another; all 0 where the probe has none, or has one that is
    /// not 16 floats, or was never baked. The engine takes these over the `.mtx` whenever the probe has them.
    pub irradiance: [f32; CHANNELS * MATRIX_FLOATS],
}

/// A room's lights.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lights {
    /// In the file's order.
    pub lamps: Vec<Lamp>,
    /// The first ambient light, where there is one.
    pub ambient: Option<Ambient>,
    pub probes: Vec<Probe>,
}

/// A room's lights, each at its place in the layout's space. An error for bytes that are no GFF4; a file with no top
/// struct, or no lights, has none.
pub fn read(bytes: &[u8]) -> Result<Lights, ReadError> {
    let file = gff4::File::parse(bytes)?;
    let mut out = Lights::default();
    if let Some(root) = file.root() {
        let mut walk = Walk {
            out: &mut out,
            ancestors: Vec::new(),
            visited: 0,
        };
        walk.lights_under(&root, [0.0; 3], NO_TURN, 0);
    }
    Ok(out)
}

/// A node's own translation and rotation: its children of those kinds, the last of each.
fn place_of(node: &gff4::Struct<'_>) -> (Point, Quaternion) {
    let (mut at, mut turn) = ([0.0; 3], NO_TURN);
    for child in node.structs_iter(CHILDREN) {
        match child.label() {
            "trsl" => at = point(&child, TRANSLATION),
            "rota" => turn = quaternion(&child, ROTATION),
            _ => {}
        }
    }
    (at, turn)
}

struct Walk<'a> {
    out: &'a mut Lights,
    ancestors: Vec<usize>,
    visited: usize,
}

impl Walk<'_> {
    /// The lights under a node, each placed through the nodes above it.
    fn lights_under(&mut self, node: &gff4::Struct<'_>, parent_at: Point, parent_turn: Quaternion, deep: usize) {
        let at = node.offset();
        if deep > NODES_DEEP || self.visited >= MAX_VISITED || self.ancestors.contains(&at) {
            return;
        }
        self.visited += 1;
        self.ancestors.push(at);
        for child in node.structs_iter(CHILDREN) {
            if self.visited >= MAX_VISITED {
                break;
            }
            let (own, own_turn) = place_of(&child);
            let t = turned(parent_turn, own);
            let at = [parent_at[0] + t[0], parent_at[1] + t[1], parent_at[2] + t[2]];
            match child.label() {
                "nplt" => self.out.lamps.push(lamp(&child, at)),
                "nalt" => {
                    if self.out.ambient.is_none() {
                        self.out.ambient = Some(Ambient {
                            name: child.string(NODE_NAME).unwrap_or_default(),
                            at,
                            colour: colour(&child, AMBIENT_COLOUR),
                            use_variation_tint: flag(&child, VARIATION_TINT),
                        });
                    }
                }
                "nlpr" => self.out.probes.push(probe(&child, at)),
                _ if child.has(CHILDREN) => self.lights_under(&child, at, then(own_turn, parent_turn), deep + 1),
                _ => {}
            }
        }
        self.ancestors.pop();
    }
}

/// A field's first three floats as a colour; black where it has fewer.
fn colour(s: &gff4::Struct<'_>, label: u32) -> Colour {
    point(s, label)
}

/// A byte field tested against 0; false where the field is missing.
fn flag(s: &gff4::Struct<'_>, label: u32) -> bool {
    s.u8(label).unwrap_or(0) != 0
}

fn lamp(node: &gff4::Struct<'_>, at: Point) -> Lamp {
    let float = |label| node.f32(label).unwrap_or(0.0);
    Lamp {
        name: node.string(NODE_NAME).unwrap_or_default(),
        at,
        colour: colour(node, LAMP_COLOUR),
        radius: float(LAMP_RADIUS),
        is_static: flag(node, LAMP_STATIC),
        variation: float(LAMP_VARIATION),
        period: float(LAMP_PERIOD),
        period_delta: float(LAMP_PERIOD_DELTA),
        affect_domain: node.u8(LAMP_DOMAIN).unwrap_or(0),
        can_be_occluded: flag(node, LAMP_OCCLUDED),
        use_variation_tint: flag(node, VARIATION_TINT),
        version: node.u8(LAMP_VERSION).unwrap_or(0),
    }
}

fn probe(node: &gff4::Struct<'_>, at: Point) -> Probe {
    let mut probe = Probe {
        name: node.string(NODE_NAME).unwrap_or_default(),
        at,
        cube: String::new(),
        irradiance_file: String::new(),
        irradiance: [0.0; CHANNELS * MATRIX_FLOATS],
    };
    for part in node.structs(CHILDREN) {
        match part.label() {
            "nrfl" => probe.cube = part.string(PROBE_CUBE).unwrap_or_default(),
            "nirr" => {
                probe.irradiance_file = part.string(IRRADIANCE_FILE).unwrap_or_default();
                for (channel, label) in (IRRADIANCE_RED..).take(CHANNELS).enumerate() {
                    if let Some(matrix) = exactly::<MATRIX_FLOATS>(&part, label) {
                        let start = channel * MATRIX_FLOATS;
                        probe.irradiance[start..start + MATRIX_FLOATS].copy_from_slice(&matrix);
                    }
                }
            }
            _ => {}
        }
    }
    probe
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::test_file::{At, COLOR, F32, GENERIC_REFS, Gff4, QUATERNION, STRING, U8, VECTOR3};
    use crate::gff4::{GENERIC, Type};

    const MATRIX: u16 = Type::Matrix as u16;
    const CHILD_LIST: (u32, u16, u16) = (CHILDREN, GENERIC, GENERIC_REFS);

    /// The templates of a layout's nodes, each kind its own as in the game's files.
    struct Kinds {
        gob: u16,
        lamp: u16,
        ambient: u16,
        probe: u16,
        cube: u16,
        irradiance: u16,
        trsl: u16,
        rota: u16,
        group: u16,
    }

    fn kinds(b: &mut Gff4) -> Kinds {
        Kinds {
            gob: b.template(*b"GOB ", &[CHILD_LIST]),
            lamp: b.template(
                *b"nplt",
                &[
                    CHILD_LIST,
                    (NODE_NAME, STRING, 0),
                    (LAMP_COLOUR, VECTOR3, 0),
                    (LAMP_RADIUS, F32, 0),
                    (LAMP_STATIC, U8, 0),
                    (LAMP_DOMAIN, U8, 0),
                ],
            ),
            ambient: b.template(
                *b"nalt",
                &[CHILD_LIST, (NODE_NAME, STRING, 0), (AMBIENT_COLOUR, COLOR, 0)],
            ),
            probe: b.template(*b"nlpr", &[CHILD_LIST, (NODE_NAME, STRING, 0)]),
            cube: b.template(*b"nrfl", &[(PROBE_CUBE, STRING, 0)]),
            irradiance: b.template(
                *b"nirr",
                &[
                    (IRRADIANCE_FILE, STRING, 0),
                    (IRRADIANCE_RED, MATRIX, 0),
                    (IRRADIANCE_RED + 2, MATRIX, 0),
                ],
            ),
            trsl: b.template(*b"trsl", &[(TRANSLATION, VECTOR3, 0)]),
            rota: b.template(*b"rota", &[(ROTATION, QUATERNION, 0)]),
            group: b.template(*b"grup", &[CHILD_LIST]),
        }
    }

    fn translation(b: &mut Gff4, k: &Kinds, at: [f32; 3]) -> At {
        let t = b.add_unset(k.trsl);
        b.floats(t, TRANSLATION, &at);
        t
    }

    /// A layout: a `"GOB "` holding a lamp at (1, 2, 3), two ambient lights, a probe with its cube and its red and blue
    /// irradiance, and a group at (10, 0, 0) turned a half turn about z holding a second lamp at (1, 0, 0) of it.
    fn layout() -> Vec<u8> {
        let mut b = Gff4::new(*b"MMH ", *b"V1.0");
        let k = kinds(&mut b);
        let gob = b.add_unset(k.gob);
        let lamp = b.add_unset(k.lamp);
        b.string(lamp, NODE_NAME, "light0");
        b.floats(lamp, LAMP_COLOUR, &[2.0, 1.0, 0.5]);
        b.f32(lamp, LAMP_RADIUS, 8.0);
        b.u8(lamp, LAMP_STATIC, 1);
        b.u8(lamp, LAMP_DOMAIN, 2);
        let place = translation(&mut b, &k, [1.0, 2.0, 3.0]);
        b.generic_structs(lamp, CHILDREN, &[place]);
        let first = b.add_unset(k.ambient);
        b.string(first, NODE_NAME, "ambient0");
        b.floats(first, AMBIENT_COLOUR, &[0.1, 0.2, 0.3, 1.0]);
        let second = b.add_unset(k.ambient);
        b.string(second, NODE_NAME, "ambient1");
        let probe = b.add_unset(k.probe);
        b.string(probe, NODE_NAME, "probe0");
        let cube = b.add_unset(k.cube);
        b.string(cube, PROBE_CUBE, "lak303d_probe_2zz.dds");
        let irradiance = b.add_unset(k.irradiance);
        b.string(irradiance, IRRADIANCE_FILE, "probe0.mtx");
        let red: Vec<f32> = (0u8..16).map(f32::from).collect();
        b.floats(irradiance, IRRADIANCE_RED, &red);
        b.floats(irradiance, IRRADIANCE_RED + 2, &[2.0; 16]);
        let place = translation(&mut b, &k, [5.0, 5.0, 5.0]);
        b.generic_structs(probe, CHILDREN, &[place, cube, irradiance]);
        let group = b.add_unset(k.group);
        let place = translation(&mut b, &k, [10.0, 0.0, 0.0]);
        let half_turn = b.add_unset(k.rota);
        b.floats(half_turn, ROTATION, &[0.0, 0.0, 1.0, 0.0]);
        let inner = b.add_unset(k.lamp);
        b.string(inner, NODE_NAME, "light1");
        let inner_place = translation(&mut b, &k, [1.0, 0.0, 0.0]);
        b.generic_structs(inner, CHILDREN, &[inner_place]);
        b.generic_structs(group, CHILDREN, &[place, half_turn, inner]);
        b.generic_structs(gob, CHILDREN, &[lamp, first, second, probe, group]);
        b.bytes()
    }

    /// A lamp shall read its fields as written, a field it lacks as 0 or false, at its translation.
    #[test]
    fn a_lamp_reads_at_its_place() {
        let l = read(&layout()).expect("lights");
        assert_eq!(
            l.lamps[0],
            Lamp {
                name: "light0".into(),
                at: [1.0, 2.0, 3.0],
                colour: [2.0, 1.0, 0.5],
                radius: 8.0,
                is_static: true,
                affect_domain: 2,
                ..Lamp::default()
            }
        );
    }

    /// A lamp under a turned and moved node shall be placed through it: (1, 0, 0) of a node at (10, 0, 0) turned a
    /// half turn about z is (9, 0, 0).
    #[test]
    fn a_lamp_is_placed_through_the_nodes_above_it() {
        let l = read(&layout()).expect("lights");
        assert_eq!(l.lamps.len(), 2);
        assert_eq!(l.lamps[1].name, "light1");
        assert_eq!(l.lamps[1].at, [9.0, 0.0, 0.0]);
    }

    /// The first ambient light shall be the layout's, its colour the first three floats; a second is left out.
    #[test]
    fn the_first_ambient_light_is_taken() {
        let l = read(&layout()).expect("lights");
        assert_eq!(
            l.ambient,
            Some(Ambient {
                name: "ambient0".into(),
                at: [0.0; 3],
                colour: [0.1, 0.2, 0.3],
                use_variation_tint: false,
            })
        );
    }

    /// A probe shall read its cube and its irradiance file, each channel's matrix in its place, a channel it lacks 0.
    #[test]
    fn a_probe_reads_its_cube_and_irradiance() {
        let l = read(&layout()).expect("lights");
        let p = &l.probes[0];
        assert_eq!(p.name, "probe0");
        assert_eq!(p.at, [5.0, 5.0, 5.0]);
        assert_eq!(p.cube, "lak303d_probe_2zz.dds");
        assert_eq!(p.irradiance_file, "probe0.mtx");
        assert_eq!(
            p.irradiance[..MATRIX_FLOATS],
            (0u8..16).map(f32::from).collect::<Vec<_>>()[..]
        );
        assert_eq!(p.irradiance[MATRIX_FLOATS..2 * MATRIX_FLOATS], [0.0; MATRIX_FLOATS]);
        assert_eq!(p.irradiance[2 * MATRIX_FLOATS..], [2.0; MATRIX_FLOATS]);
    }

    /// A node that holds itself (even twice) stops at the cycle instead of re-walking it.
    #[test]
    fn a_node_that_holds_itself_stops_at_the_cycle() {
        let mut b = Gff4::new(*b"MMH ", *b"V1.0");
        let k = kinds(&mut b);
        let gob = b.add_unset(k.gob);
        let group = b.add_unset(k.group);
        let lamp = b.add_unset(k.lamp);
        b.generic_structs(group, CHILDREN, &[lamp, group, group]);
        b.generic_structs(gob, CHILDREN, &[group]);
        let l = read(&b.bytes()).expect("lights");
        assert_eq!(l.lamps.len(), 1);
    }

    /// A chain of distinct groups deeper than [`NODES_DEEP`] is walked no deeper than that bound.
    #[test]
    fn a_deep_chain_is_walked_to_a_bound() {
        let mut b = Gff4::new(*b"MMH ", *b"V1.0");
        let k = kinds(&mut b);
        let gob = b.add_unset(k.gob);
        let lamp = b.add_unset(k.lamp);
        let groups: Vec<At> = (0..NODES_DEEP + 5).map(|_| b.add_unset(k.group)).collect();
        for pair in groups.windows(2) {
            b.generic_structs(pair[0], CHILDREN, &[lamp, pair[1]]);
        }
        b.generic_structs(groups[groups.len() - 1], CHILDREN, &[lamp]);
        b.generic_structs(gob, CHILDREN, &[groups[0]]);
        let l = read(&b.bytes()).expect("lights");
        assert_eq!(l.lamps.len(), NODES_DEEP);
    }

    /// Bytes cut short shall be refused; a GFF4 with no lights has none.
    #[test]
    fn a_short_file_is_refused() {
        assert!(read(&layout()[..40]).is_err());
        let mut b = Gff4::new(*b"MMH ", *b"V1.0");
        let k = kinds(&mut b);
        b.add_unset(k.gob);
        assert_eq!(read(&b.bytes()).expect("lights"), Lights::default());
    }
}
