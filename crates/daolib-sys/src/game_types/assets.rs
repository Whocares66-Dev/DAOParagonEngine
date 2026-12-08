//! The level's walk grid and a placeable's patches, the animation clips, the wind, a clip's root motion and a cutscene
//! curve's samplers, and the effect types' script names: `paragon_formats`' `walk_grid`, `clip` and `wind`, and DAOLib's
//! samplers (`gad::PositionAt`, `gad::OrientationAt`, `cutscene::ValueAt`) ported.

use crate::{Result, profile};
use paragon_formats::{clip, walk_grid, wind};

/// An entrance of a block of the pathfinder's coarse grid: its cell, and its edges to entrances of
/// neighbouring blocks, each (block, entrance).
#[derive(Clone, Debug)]
pub struct Entrance {
    pub column: i32,
    pub row: i32,
    pub edges: Vec<(u32, u8)>,
    /// On the first level of a two-level grid, the index of the covering second-level entrance within its parent block
    /// (the block (column / 2) + second level's columns * (row / 2)); -1 otherwise (DAOLib #215).
    pub parent: i32,
}

/// A coarse level of the pathfinder's: blocks of `block_cells` cells a side, `columns` by `rows`
/// of them, each with its entrances (blocks row by row).
#[derive(Clone, Debug)]
pub struct GridLevel {
    pub block_cells: i32,
    pub columns: i32,
    pub rows: i32,
    pub blocks: Vec<Vec<Entrance>>,
}

/// A level's walk grid (core's navigation::GridOf, from its .arl): cells row by row.
#[derive(Clone, Debug)]
pub struct Grid {
    pub columns: i32,
    pub rows: i32,
    pub cell_size: f32,
    /// Cell (0, 0)'s corner in the level's space; its z is not the floor's.
    pub base: [f32; 3],
    /// A byte a cell: its kind the low four bits.
    pub cells: Vec<u8>,
    /// A height a cell, in `height_unit` metres above z = 0.
    pub heights: Vec<i16>,
    pub height_unit: f32,
    /// AreaGridClearance (3089) as written, 0 where the file has none: the engine's grid +0x34 (the load 0x00A48900 at
    /// 0x00A48AC9), the climb WalkLine (0x00685920) allows a segment; 1.0 for a grid without positive columns and rows
    /// ([`get_clearance`]).
    pub clearance: f32,
    /// AreaGridCellPadding (3120): a cell's point from its corner, across and up; half a cell where the file has none.
    pub padding: f32,
    /// AreaGridSoundData, a byte a cell (-1 at the edges): the low nibble the footstep surface's
    /// row, the high the vegetation's (DAOLib #187: not a room, as xoreos had it).
    pub sounds: Vec<i8>,
    /// A cell's light subset, an index into the layout's [`LevelLayout::light_subsets`], one a cell:
    /// AreaGridLightSubsetData8 where the file has it, else AreaGridLightSubsetData16, as
    /// `Pathfinding::Grid::GetLightSubset` (0x00A49010) reads the 8-bit list when there is one and the 16-bit one
    /// otherwise. 255 is none in both: the exe compares a 16-bit entry with 0xFF too (0x00A49056), so 0xFFFF is an
    /// index. Empty where the file has neither.
    ///
    /// [`LevelLayout::light_subsets`]: crate::LevelLayout::light_subsets
    pub light_subsets: Vec<u16>,
    /// EnvStatPhysData as written: the level's static physics, the same collection as its `.opf`
    /// (NXU's binary form; DAOLib #197), for [`Collision::add_level`]. Empty where it has none.
    ///
    /// [`Collision::add_level`]: crate::Collision::add_level
    pub collision: Vec<u8>,
    /// The pathfinder's coarse levels: the first, and the second where the file has one.
    pub levels: Vec<GridLevel>,
}

/// `Pathfinding::Grid::GetClearance`'s result before anything is read: `FLD1` at 0x00A46830.
const DEFAULT_CLEARANCE: f32 = 1.0;

/// `Pathfinding::Grid::GetClearance` (0x00A46830): the grid entry's +0x34 only when its columns (+0x20) and rows
/// (+0x24) are both above 0 (the compares at 0x00A46852 on), else the 1.0 the result starts as (`FLD1`, 0x00A46830).
pub fn get_clearance(columns: i32, rows: i32, stored: f32) -> f32 {
    if columns > 0 && rows > 0 {
        stored
    } else {
        DEFAULT_CLEARANCE
    }
}

/// A list of a value a cell cut to the grid's cells, columns by rows (none where either is not above 0).
fn per_cell<T: Clone>(mut list: Vec<T>, columns: i32, rows: i32) -> Vec<T> {
    let count = usize::try_from(columns.max(0)).unwrap_or(0) * usize::try_from(rows.max(0)).unwrap_or(0);
    list.truncate(count);
    list
}

impl Grid {
    /// Reads the walk grid of a level's layout (`<level>.arl`).
    pub fn parse(arl: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Grid::parse");
        let g = walk_grid::read(arl).map_err(|e| super::error(format!("the level layout's walk grid: {e}")))?;
        let (columns, rows) = (g.columns, g.rows);
        // The 8-bit list when the file has one (the grid's +0x48, which GetLightSubset 0x00A49010 tests first), else
        // the 16-bit one (+0x4C).
        let light_subsets: Vec<u16> = if g.light_subsets.is_empty() {
            g.light_subsets16
        } else {
            g.light_subsets.iter().map(|&s| u16::from(s)).collect()
        };
        let levels = g
            .levels
            .into_iter()
            .map(|l| GridLevel {
                block_cells: l.block_cells,
                columns: l.columns,
                rows: l.rows,
                blocks: l
                    .blocks
                    .into_iter()
                    .map(|block| {
                        block
                            .into_iter()
                            .map(|e| Entrance {
                                column: e.column,
                                row: e.row,
                                edges: e.edges.iter().map(|edge| (edge.block, edge.entrance)).collect(),
                                parent: e.parent.map_or(-1, i32::from),
                            })
                            .collect()
                    })
                    .collect(),
            })
            .collect();
        Ok(Self {
            columns,
            rows,
            cell_size: g.cell_size,
            base: g.base,
            cells: per_cell(g.cells, columns, rows),
            heights: per_cell(g.heights, columns, rows),
            height_unit: walk_grid::HEIGHT_UNIT,
            clearance: get_clearance(columns, rows, g.clearance), // CALL 0x0067C96B
            padding: g.padding,
            sounds: per_cell(g.sounds, columns, rows),
            light_subsets,
            collision: g.collision,
            levels,
        })
    }
}

/// A channel of an animation clip: the node it drives (lower case), what of it, and its keys, each
/// (seconds, value): a rotation's x, y, z, w, a vector's x, y, z and 0, a float and 0s.
#[derive(Clone, Debug)]
pub struct ClipChannel {
    pub node: String,
    pub what: String,
    pub is_rotation: bool,
    pub keys: Vec<(f32, [f32; 4])>,
}

/// An animation clip (`.ani`): its length in seconds, whether it adds to what plays (AnimationIsAdditive, 4011) or
/// overrides it (AnimationIsOverride, 4012), whether its translation keys are played unscaled by the figure's animation
/// scale (AnimationIgnoreScale, 4040), its channels.
#[derive(Clone, Debug)]
pub struct Clip {
    pub length: f32,
    pub additive: bool,
    pub is_override: bool,
    pub ignore_scale: bool,
    pub channels: Vec<ClipChannel>,
}

impl Clip {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Clip::parse");
        let c = clip::read(bytes).map_err(|e| super::error(format!("not an animation clip: {e}")))?;
        Ok(Self {
            length: c.length,
            additive: c.additive,
            is_override: c.is_override,
            ignore_scale: c.ignore_scale,
            channels: c
                .channels
                .into_iter()
                .map(|channel| ClipChannel {
                    is_rotation: channel.is_rotation(),
                    keys: channel.keys.iter().map(|k| (k.time, k.value)).collect(),
                    node: channel.node,
                    what: channel.what,
                })
                .collect(),
        })
    }
}

/// A wind file's wind, as core's wind::WindOf takes it: none for bytes that are no GFF4 of type `"WND"` with a struct,
/// or of more than 4 GB (the shim took the size in 32 bits).
fn wind_of(bytes: &[u8]) -> Option<wind::Wind> {
    u32::try_from(bytes.len()).ok()?;
    wind::read(bytes).ok()
}

/// The wind a `.wnd` gives the trees (core's wind::WindOf; DAOLib dev/TREES.md 5): what the exe hands each tree
/// CSpeedWind (`LoadWinds` 0x005369C0): strength, direction, the gusts' strengths and durations, the frequency a
/// second.
pub fn wind_read(bytes: &[u8]) -> Option<[f32; 9]> {
    let w = wind_of(bytes)?;
    // The file's frequency is per minute.
    Some([
        w.strength,
        w.direction[0],
        w.direction[1],
        w.direction[2],
        w.gust_min_strength,
        w.gust_max_strength,
        w.gust_frequency / 60.0,
        w.gust_min_duration,
        w.gust_max_duration,
    ])
}

/// A `.wnd`'s cloth block and the wind's own strength and direction (core's wind::Wind), the numbers a cloth's first
/// update takes from the level (`SampleWorldWind` 0x005865F0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClothWindBlock {
    pub response: f32,
    pub response_limit: f32,
    pub strength: f32,
    pub gust_strength: [f32; 2],
    pub gust_duration: [f32; 2],
    pub gust_interval: [f32; 2],
    pub gust_direction_change: f32,
    pub gust_axis_ratio: [f32; 3],
    /// The wind's own strength (WndStrength) and direction.
    pub world_strength: f32,
    pub world_direction: [f32; 3],
}

pub fn wind_cloth_read(bytes: &[u8]) -> Option<ClothWindBlock> {
    let w = wind_of(bytes)?;
    let c = w.cloth;
    Some(ClothWindBlock {
        response: c.response,
        response_limit: c.response_limit,
        strength: c.strength,
        gust_strength: [c.gust_strength_min, c.gust_strength_max],
        gust_duration: [c.gust_duration_min, c.gust_duration_max],
        gust_interval: [c.gust_interval_min, c.gust_interval_max],
        gust_direction_change: c.gust_direction_change,
        gust_axis_ratio: c.gust_axis_ratio,
        world_strength: w.strength,
        world_direction: w.direction,
    })
}

/// An effect type's script constant, "EFFECT_TYPE_STUN" (DAOLib's generated ScriptConstants.h, from script.ldf and
/// effect_constants_h.nss, as Eluvian names them); none for a type no constant names.
pub fn effect_type_name(kind: i32) -> Option<String> {
    EFFECT_TYPES
        .binary_search_by_key(&kind, |&(value, _)| value)
        .ok()
        .map(|at| EFFECT_TYPES[at].1.to_owned())
}

/// One state's walk-grid patch of a placeable: its cells (row by row, a byte each, the kind the
/// low four bits) in the placeable's own space, a cell's point base + index * cell + padding.
#[derive(Clone, Debug, Default)]
pub struct WalkPatch {
    pub columns: i32,
    pub rows: i32,
    pub cell: f32,
    pub base: [f32; 2],
    pub padding: f32,
    pub cells: Vec<u8>,
}

/// A placeable's walk-grid patches (core's navigation::PatchesOf, a .pwk), one a state, in the
/// engine's order.
pub fn walk_patches(bytes: &[u8]) -> Result<Vec<WalkPatch>> {
    let patches = walk_grid::patches(bytes).map_err(|e| super::error(format!("walk patches: {e}")))?;
    Ok(patches
        .into_iter()
        .map(|g| WalkPatch {
            columns: g.columns,
            rows: g.rows,
            cell: g.cell_size,
            base: [g.base[0], g.base[1]],
            padding: g.padding,
            cells: per_cell(g.cells, g.columns, g.rows),
        })
        .collect())
}

/// How near a vertex's time a sample takes the vertex's own value: 1e-4 s, a double (0x00B10B98).
const AT_VERTEX: f64 = 1e-4;
/// How near the curve's time a Bezier's bisection stops (0x00B23124).
const BEZIER_TOLERANCE: f32 = 1e-5;
/// The most halvings a Bezier's bisection makes (0x007CCDF0).
const BEZIER_HALVINGS: usize = 20;
/// A transition's kinds (`Curve::ValueAt` 0x007D2440, 0x007D25C3 on).
const BEZIER: u8 = 0;
const LINEAR: u8 = 1;
const STEP: u8 = 2;

/// A cubic Bezier's value at `s` (0x007CCEF0).
fn bezier(p0: f32, p1: f32, p2: f32, p3: f32, s: f32) -> f32 {
    let r = 1.0 - s;
    (r * r * r * p0) + (3.0 * r * r * s * p1) + (3.0 * r * s * s * p2) + (s * s * s * p3)
}

/// A Bezier segment's value at a time: its parameter found by bisection (0x007CCDF0), then the values' curve at it.
fn bezier_value(from: &CurveVertex, to: &CurveVertex, time: f32) -> f32 {
    let (mut low, mut high, mut s) = (0.0f32, 1.0f32, 0.0f32);
    for _ in 0..BEZIER_HALVINGS {
        s = low + ((high - low) * 0.5);
        let error = bezier(from.time, from.control1[0], from.control2[0], to.time, s) - time;
        if error.abs() <= BEZIER_TOLERANCE {
            break;
        }
        if error > 0.0 {
            high = s;
        } else {
            low = s;
        }
    }
    bezier(from.value, from.control1[1], from.control2[1], to.value, s)
}

/// A cutscene curve's value at a time on the cut's clock, as the engine samples it (core's cutscene::ValueAt, DAOLib
/// #184; `Curve::ValueAt` 0x007D2440): its base where it has no vertices, the vertices' own transitions between them
/// (the last one's goes unused).
pub fn curve_value_at(base: f32, vertices: impl IntoIterator<Item = CurveVertex>, time: f32) -> f32 {
    let vertices: Vec<CurveVertex> = vertices.into_iter().collect();
    let (Some(first), Some(last)) = (vertices.first(), vertices.last()) else {
        return base;
    };
    if time <= first.time {
        return first.value;
    }
    if last.time <= time {
        return last.value;
    }
    let mut k = 0;
    for next in 1..vertices.len() {
        let at = f64::from(vertices[next].time);
        if at > f64::from(time) - AT_VERTEX && at < f64::from(time) + AT_VERTEX {
            return vertices[next].value;
        }
        if time < vertices[next].time {
            k = next - 1;
            break;
        }
    }
    // The last vertex's transition is not one (DAOLib keeps a transition for each segment only).
    if k + 1 >= vertices.len() {
        return base;
    }
    let (from, to) = (&vertices[k], &vertices[k + 1]);
    match from.transition {
        BEZIER => bezier_value(from, to, time),
        LINEAR => from.value + ((to.value - from.value) * ((time - from.time) / (to.time - from.time))),
        STEP => from.value,
        _ => base,
    }
}

/// The two keys about a time and how far between them it is, as the readers find them (0x00A38DE0, 0x00A38D20): the
/// first key until its time, the last from its, and otherwise the last key at or before the time and the next. None
/// for no keys.
fn keys_around<K>(keys: &[K], time_of: impl Fn(&K) -> f32, time: f32) -> Option<(&K, &K, f32)> {
    let (first, last) = (keys.first()?, keys.last()?);
    if time <= time_of(first) {
        return Some((first, first, 0.0));
    }
    for next in 1..keys.len() {
        let to_time = time_of(&keys[next]);
        if to_time > time {
            let from = &keys[next - 1];
            let from_time = time_of(from);
            return Some((from, &keys[next], (time - from_time) / (to_time - from_time)));
        }
    }
    Some((last, last, 0.0))
}

/// The slerp's own cut-off (0x004CBAA0): two keys this close are blended straight.
const NEARLY_ONE: f32 = 1e-6;

/// Two rotations' blend (0x00A38BF0, core's gad::Slerp): the second turned round where they are more than half a turn
/// apart, then slerped (0x004CBC10 -> 0x004CBAA0), straight where they are all but one.
fn slerp(a: [f32; 4], mut b: [f32; 4], fraction: f32) -> [f32; 4] {
    let mut dot = (a[0] * b[0]) + (a[1] * b[1]) + (a[2] * b[2]) + (a[3] * b[3]);
    if dot < 0.0 {
        for part in &mut b {
            *part = -*part;
        }
        dot = -dot;
    }
    let (mut first, mut second) = (1.0 - fraction, fraction);
    if 1.0 - dot > NEARLY_ONE {
        let sine = (1.0 - (dot * dot)).sqrt();
        let angle = sine.atan2(dot);
        first = (first * angle).sin() / sine;
        second = (second * angle).sin() / sine;
    }
    std::array::from_fn(|i| (first * a[i]) + (second * b[i]))
}

/// A clip's travel keys of (time, x, y, z), cumulative from its start, sampled at a time into the clip by core's
/// `gad::PositionAt` (the sampler a clip's .gad uses, `Gad::position_at`; the engine's 0x00A38DE0): the first key
/// before the first and the last after the last. None for no keys.
pub fn gad_keys_position_at(keys: &[[f32; 4]], time: f32) -> Option<[f32; 3]> {
    let (from, to, fraction) = keys_around(keys, |k| k[0], time)?;
    // The interpolator 0x00A38C60: each value weighted by the time to the other key.
    Some(std::array::from_fn(|i| {
        from[i + 1] + ((to[i + 1] - from[i + 1]) * fraction)
    }))
}

/// A clip's turn keys of (time, x, y, z, w), sampled at a time into the clip by core's `gad::OrientationAt` (the
/// engine's 0x00A38D20), as [`gad_keys_position_at`]. None for no keys.
pub fn gad_keys_orientation_at(keys: &[[f32; 5]], time: f32) -> Option<[f32; 4]> {
    let (from, to, fraction) = keys_around(keys, |k| k[0], time)?;
    let rotation = |k: &[f32; 5]| [k[1], k[2], k[3], k[4]];
    Some(slerp(rotation(from), rotation(to), fraction))
}

/// A curve's vertex as DAOLib's sampler takes it: its (time, value) and the transition from it to the next: 0 a 2-D
/// cubic Bezier whose controls are absolute (time, value) points, 1 linear, 2 step.
#[derive(Clone, Copy, Debug, Default)]
pub struct CurveVertex {
    pub time: f32,
    pub value: f32,
    pub transition: u8,
    pub control1: [f32; 2],
    pub control2: [f32; 2],
}

/// The EFFECT_TYPE_* constants (script.ldf) by value, in order of value: DAOLib's generated ScriptConstants.h
/// (`dao::script::Name(EffectType)`), one name a value.
const EFFECT_TYPES: &[(i32, &str)] = &[
    (0, "EFFECT_TYPE_INVALID"),
    (4, "EFFECT_TYPE_VISUAL_EFFECT"),
    (5, "EFFECT_TYPE_AOE"),
    (6, "EFFECT_TYPE_CAMERA_SHAKE"),
    (7, "EFFECT_TYPE_DEATH"),
    (8, "EFFECT_TYPE_PARALYZE"),
    (9, "EFFECT_TYPE_MOVEMENT_RATE"),
    (10, "EFFECT_TYPE_ALPHA"),
    (11, "EFFECT_TYPE_MOVEMENT_RATE_DEBUFF"),
    (1001, "EFFECT_TYPE_HEARTBEAT"),
    (1002, "EFFECT_TYPE_WALKING_BOMB"),
    (1003, "EFFECT_TYPE_ROOT"),
    (1004, "EFFECT_TYPE_SHAPECHANGE"),
    (1005, "EFFECT_TYPE_RESURRECTION"),
    (1006, "EFFECT_TYPE_ENCHANTMENT"),
    (1007, "EFFECT_TYPE_LOCK_INVENTORY"),
    (1008, "EFFECT_TYPE_MODIFYMANASTAMINA"),
    (1009, "EFFECT_TYPE_SUMMON"),
    (1010, "EFFECT_TYPE_HEALHEALTH"),
    (1011, "EFFECT_TYPE_DISEASE"),
    (1012, "EFFECT_TYPE_MODIFY_PROPERTY"),
    (1013, "EFFECT_TYPE_DAMAGE"),
    (1014, "EFFECT_TYPE_KNOCKDOWN"),
    (1015, "EFFECT_TYPE_MODIFYATTRIBUTE"),
    (1016, "EFFECT_TYPE_UPKEEP"),
    (1017, "EFFECT_TYPE_DOT"),
    (1018, "EFFECT_TYPE_DISPEL_MAGIC"),
    (1020, "EFFECT_TYPE_DAZE"),
    (1021, "EFFECT_TYPE_STEALTH"),
    (1022, "EFFECT_TYPE_MODIFY_CRITCHANCE"),
    (1023, "EFFECT_TYPE_AI_MODIFIER"),
    (1024, "EFFECT_TYPE_IMPACT"),
    (1026, "EFFECT_TYPE_REGENERATION"),
    (1027, "EFFECT_TYPE_STUN"),
    (1028, "EFFECT_TYPE_GRABBED"),
    (1029, "EFFECT_TYPE_GRABBING"),
    (1030, "EFFECT_TYPE_CONECASTING"),
    (1031, "EFFECT_TYPE_ADDABILITY"),
    (1032, "EFFECT_TYPE_HEAVY_IMPACT"),
    (1033, "EFFECT_TYPE_SLEEP"),
    (1034, "EFFECT_TYPE_CHARM"),
    (1035, "EFFECT_TYPE_CONFUSION"),
    (1036, "EFFECT_TYPE_FEAR"),
    (1037, "EFFECT_TYPE_SLEEP_PLOT"),
    (1038, "EFFECT_TYPE_LOCK_QUICKBAR"),
    (1039, "EFFECT_TYPE_LOCK_CHARACTER"),
    (1040, "EFFECT_TYPE_LIFE_WARD"),
    (1041, "EFFECT_TYPE_FEIGN_DEATH"),
    (1042, "EFFECT_TYPE_OVERWHELMED"),
    (1043, "EFFECT_TYPE_OVERWHELMING"),
    (1044, "EFFECT_TYPE_MARK_OF_DEATH"),
    (1045, "EFFECT_TYPE_SIMULATE_DEATH"),
    (1046, "EFFECT_TYPE_CURSE_OF_MORTALITY"),
    (1047, "EFFECT_TYPE_ROOTING"),
    (1048, "EFFECT_TYPE_MISDIRECTION_HEX"),
    (1049, "EFFECT_TYPE_DEATH_HEX"),
    (1050, "EFFECT_TYPE_FLANK_IMMUNITY"),
    (1051, "EFFECT_TYPE_SLIP"),
    (1052, "EFFECT_TYPE_PETRIFY"),
    (1053, "EFFECT_TYPE_SPELL_WARD"),
    (1054, "EFFECT_TYPE_DAMAGE_WARD"),
    (1056, "EFFECT_TYPE_WYNNE_REMOVAL"),
    (1057, "EFFECT_TYPE_KNOCKBACK"),
    (1058, "EFFECT_TYPE_DECREASE_PROPERTY"),
    (1059, "EFFECT_TYPE_SWARM"),
    (1060, "EFFECT_TYPE_SINGING"),
    (1061, "EFFECT_TYPE_DRAINING"),
    (1062, "EFFECT_TYPE_RECENTLY_STUNNED"),
    (1063, "EFFECT_TYPE_DUMMY"),
    (1064, "EFFECT_TYPE_LUCK"),
    (1065, "EFFECT_TYPE_REWARD_BONUS"),
    (1066, "EFFECT_TYPE_TRAP_DETECTION_BONUS"),
    (1067, "EFFECT_TYPE_BLOOD_MAGIC_BONUS"),
    (1068, "EFFECT_TYPE_MABARI_DOMINANCE"),
    (1069, "EFFECT_TYPE_MANA_SHIELD"),
    (1070, "EFFECT_TYPE_DUMMY_HOSTILE"),
    (1071, "EFFECT_TYPE_AUTOCRIT"),
    (2000, "EFFECT_TYPE_TEST"),
    (2001, "EFFECT_TYPE_RECURRING_KNOCKDOWN"),
    (10000, "EFFECT_TYPE_NULL"),
];

#[cfg(test)]
mod oracle {
    use super::*;

    fn index() -> Option<crate::Index> {
        let game = std::path::PathBuf::from(std::env::var("PARAGON_GAME").ok()?);
        Some(crate::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index"))
    }

    fn of(index: &crate::Index, ext: &str) -> Vec<String> {
        let mut v: Vec<String> = index.names().filter(|n| n.to_ascii_lowercase().ends_with(ext)).collect();
        v.sort();
        v
    }

    fn bits(v: &[f32]) -> Vec<u32> {
        v.iter().map(|f| f.to_bits()).collect()
    }

    #[test]
    fn grids_match() {
        let Some(index) = index() else { return };
        let (mut n, mut bad) = (0, 0);
        for name in of(&index, ".arl") {
            let bytes = index.read(&name).unwrap();
            let (old, new) = (crate::Grid::parse(&bytes), Grid::parse(&bytes));
            match (old, new) {
                (Ok(o), Ok(g)) => {
                    n += 1;
                    let same = o.columns == g.columns
                        && o.rows == g.rows
                        && o.cell_size.to_bits() == g.cell_size.to_bits()
                        && bits(&o.base) == bits(&g.base)
                        && o.cells == g.cells
                        && o.heights == g.heights
                        && o.height_unit == g.height_unit
                        && o.clearance.to_bits() == g.clearance.to_bits()
                        && o.padding.to_bits() == g.padding.to_bits()
                        && o.sounds == g.sounds
                        && o.light_subsets == g.light_subsets
                        && o.collision == g.collision
                        && format!("{:?}", o.levels) == format!("{:?}", g.levels);
                    if !same {
                        bad += 1;
                        println!("grid mismatch {name}");
                    }
                }
                (Err(_), Err(_)) => {}
                (o, g) => {
                    bad += 1;
                    println!("grid ok/err mismatch {name}: {:?} {:?}", o.is_ok(), g.is_ok());
                }
            }
        }
        println!("grids {n} bad {bad}");
        assert_eq!(bad, 0);
    }

    #[test]
    fn patches_match() {
        let Some(index) = index() else { return };
        let (mut n, mut bad) = (0, 0);
        for name in of(&index, ".pwk") {
            let bytes = index.read(&name).unwrap();
            match (crate::walk_patches(&bytes), walk_patches(&bytes)) {
                (Ok(o), Ok(g)) => {
                    n += 1;
                    let same = o.len() == g.len()
                        && o.iter().zip(&g).all(|(a, b)| {
                            a.columns == b.columns
                                && a.rows == b.rows
                                && a.cell.to_bits() == b.cell.to_bits()
                                && bits(&a.base) == bits(&b.base)
                                && a.padding.to_bits() == b.padding.to_bits()
                                && a.cells == b.cells
                        });
                    if !same {
                        bad += 1;
                        println!("patch mismatch {name}");
                    }
                }
                (Err(_), Err(_)) => {}
                (o, g) => {
                    bad += 1;
                    println!("patch ok/err mismatch {name}: {:?} {:?}", o.is_ok(), g.is_ok());
                }
            }
        }
        println!("patches {n} bad {bad}");
        assert_eq!(bad, 0);
    }

    #[test]
    fn clips_match() {
        let Some(index) = index() else { return };
        let (mut n, mut bad, mut keys_off, mut max) = (0, 0, 0usize, 0f32);
        for name in of(&index, ".ani") {
            let bytes = index.read(&name).unwrap();
            match (crate::Clip::parse(&bytes), Clip::parse(&bytes)) {
                (Ok(o), Ok(c)) => {
                    n += 1;
                    let mut same = o.length.to_bits() == c.length.to_bits()
                        && o.additive == c.additive
                        && o.is_override == c.is_override
                        && o.ignore_scale == c.ignore_scale
                        && o.channels.len() == c.channels.len();
                    for (a, b) in o.channels.iter().zip(&c.channels) {
                        same &= a.node == b.node
                            && a.what == b.what
                            && a.is_rotation == b.is_rotation
                            && a.keys.len() == b.keys.len();
                        for (x, y) in a.keys.iter().zip(&b.keys) {
                            same &= x.0.to_bits() == y.0.to_bits();
                            if bits(&x.1) != bits(&y.1) {
                                keys_off += 1;
                                for i in 0..4 {
                                    max = max.max((x.1[i] - y.1[i]).abs());
                                }
                            }
                        }
                    }
                    if !same {
                        bad += 1;
                        println!("clip mismatch {name}");
                    }
                }
                (Err(_), Err(_)) => {}
                (o, c) => {
                    bad += 1;
                    println!("clip ok/err mismatch {name}: {:?} {:?}", o.is_ok(), c.is_ok());
                }
            }
        }
        println!("clips {n} bad {bad} keys differing {keys_off} max diff {max}");
        assert_eq!(bad, 0);
    }

    #[test]
    fn winds_match() {
        let Some(index) = index() else { return };
        let mut n = 0;
        for name in of(&index, ".wnd") {
            let bytes = index.read(&name).unwrap();
            assert_eq!(
                crate::wind_read(&bytes).map(|w| bits(&w)),
                wind_read(&bytes).map(|w| bits(&w)),
                "{name}"
            );
            assert_eq!(
                format!("{:?}", crate::wind_cloth_read(&bytes)),
                format!("{:?}", wind_cloth_read(&bytes)),
                "{name}"
            );
            n += 1;
        }
        assert!(crate::wind_read(b"junk").is_none() && wind_read(b"junk").is_none());
        println!("winds {n}");
    }

    #[test]
    fn effect_names_match() {
        for kind in -10..12000 {
            assert_eq!(crate::effect_type_name(kind), effect_type_name(kind), "{kind}");
        }
    }

    /// A small xorshift for random inputs.
    fn rng(state: &mut u64) -> f32 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        (*state >> 40) as f32 / (1u64 << 24) as f32
    }

    #[test]
    fn samplers_match() {
        let mut s = 0x1234_5678_9abc_def1u64;
        let mut off = 0;
        for _ in 0..20000 {
            let count = (rng(&mut s) * 6.0) as usize;
            let mut t = rng(&mut s) * 2.0 - 0.5;
            let vertices: Vec<CurveVertex> = (0..count)
                .map(|_| {
                    t += rng(&mut s) * 2.0;
                    CurveVertex {
                        time: t,
                        value: rng(&mut s) * 10.0 - 5.0,
                        transition: (rng(&mut s) * 3.5) as u8,
                        control1: [t + rng(&mut s), rng(&mut s) * 10.0],
                        control2: [t + rng(&mut s) * 1.5, rng(&mut s) * 10.0],
                    }
                })
                .collect();
            let time = rng(&mut s) * (t + 1.0) - 0.5;
            let time = if count > 1 && rng(&mut s) < 0.1 { vertices[1].time } else { time };
            let base = rng(&mut s);
            let (o, n) = (
                crate::curve_value_at(
                    base,
                    vertices.iter().map(|v| crate::CurveVertex {
                        time: v.time,
                        value: v.value,
                        transition: v.transition,
                        control1: v.control1,
                        control2: v.control2,
                    }),
                    time,
                ),
                curve_value_at(base, vertices.clone(), time),
            );
            if o.to_bits() != n.to_bits() {
                off += 1;
                if off < 5 {
                    println!("curve {o} {n} {vertices:?} {time}");
                }
            }
            let mut kt = 0.0;
            let pos: Vec<[f32; 4]> = (0..count)
                .map(|_| {
                    kt += rng(&mut s);
                    [kt, rng(&mut s), rng(&mut s), rng(&mut s)]
                })
                .collect();
            let ori: Vec<[f32; 5]> = (0..count)
                .map(|_| {
                    let q = [rng(&mut s) - 0.5, rng(&mut s) - 0.5, rng(&mut s) - 0.5, rng(&mut s) - 0.5];
                    let l = q.iter().map(|v| v * v).sum::<f32>().sqrt();
                    [pos.get(0).map_or(0.0, |p| p[0]) + rng(&mut s), q[0] / l, q[1] / l, q[2] / l, q[3] / l]
                })
                .collect();
            let gt = rng(&mut s) * (kt + 1.0) - 0.5;
            assert_eq!(
                crate::gad_keys_position_at(&pos, gt).map(|v| bits(&v)),
                gad_keys_position_at(&pos, gt).map(|v| bits(&v))
            );
            let (a, b) = (crate::gad_keys_orientation_at(&ori, gt), gad_keys_orientation_at(&ori, gt));
            if a.map(|v| bits(&v)) != b.map(|v| bits(&v)) {
                off += 1;
                if off < 5 {
                    println!("orientation {a:?} {b:?}");
                }
            }
        }
        assert_eq!(off, 0);
    }
}
