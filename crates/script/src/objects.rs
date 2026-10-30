//! Script functions of objects in space and of their kinds (dev/plan.md, workstream 3): place,
//! facing and orientation, objects by tag, team, area and shape, creating and destroying them,
//! names and tags; placeables, traps and areas of effect; the plot actions control; plots'
//! summaries; conversations; locals of type resource, location, player and item property; the
//! data tables' rows.
//!
//! An object's and a location's facing is kept as the engine angle, in degrees: its direction in the game's axes (z up,
//! y north) is (-sin, cos), 0 along +y (`Vector::FromAngle` 0x004EAE30, `ToAngle` 0x004EE570). The script's facing
//! (script.ldf's DIRECTION_*: south 0, west 90, north 180, east 270) is 180 minus it, which `GetFacing`, `SetFacing`,
//! `Location` and their kin map at the boundary ([`crate::commands::mirror_facing`], DAOLib
//! dev/script_commands/posorient.md).

use std::collections::HashMap;
use std::sync::Arc;

use crate::commands::Location;
use crate::effects::EFFECT;
use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::{Engine, OBJECT_INVALID, Value};
use crate::world::{EngineData, ObjectType};

/// The type byte of an object array.
const OBJECTS: u8 = 0x43;

/// The type bytes of an item property's handle and a player's (ENGINE_STRUCTURE_4 and 5).
const ITEM_PROPERTY: u8 = 0x14;
const PLAYER: u8 = 0x15;

/// How near a creature's position another stands for the place to be taken (`IsLocationSafe`):
/// a creature's personal space, apr_base's PERSPACE, is not read; half a metre.
const PERSONAL_SPACE: f32 = 0.5;

/// How far a safe SetPosition searches for a safe spot (0xAE7308).
const SAFE_POSITION_REACH: f32 = 5.0;
/// The move a creature's body is put back on the ground after (0xAF70B0).
const SNAP_MOVE: f32 = 0.05;
/// script.ldf's `GM_LOADING`: the game mode in which a move keeps its z (0x006B5F76).
const GM_LOADING: i32 = 9;

/// script.ldf's `SHAPE_*`.
const SHAPE_SPHERE: i32 = 1;
const SHAPE_CONE: i32 = 2;

/// A placeable's state as its controller numbers it (`GetPlaceableState`), and the one it was in
/// before the last change, for the host's transition animation: the keys in `Object.state`.
pub const PLACEABLE_STATE: &str = "placeable_state";
pub const PLACEABLE_STATE_BEFORE: &str = "placeable_state_before";
/// The use action under way (`GetPlaceableAction`), which the host sets as a use begins and
/// `SetPlaceableActionResult` clears.
pub const PLACEABLE_ACTION: &str = "placeable_action";
/// A placeable's maximum health (+0x670), as SetMaxHealth keeps it (combat.rs); its health is
/// "health" (+0x66C).
pub const MAX_HEALTH: &str = "max_health";

/// A placeable's or trap's int field by its getter's number (and setter's, 0 for none), its key
/// in the object's state and its default: the template's where the host gives it, else as
/// scripts set it.
const FIELDS: &[(u16, u16, &str, i32)] = &[
    (286, 287, PLACEABLE_STATE, 0),
    // The use action under way (PLACEABLE_ACTION_*), which the host sets as it sends
    // EVENT_TYPE_USE.
    (152, 0, PLACEABLE_ACTION, 0),
    (818, 0, "treasure_rank", 0),
    (817, 0, "treasure_category", 0),
    (154, 0, "auto_remove_key", 0),
    (157, 0, "pick_lock_level", 0),
    (155, 0, "key_required", 0),
    (413, 0, "trap_disarm_difficulty", 0),
    (411, 0, "trap_detection_difficulty", 0),
    (0, 416, "trap_detected", 0),
    (0, 751, "plot_giver", 0),
    (0, 234, "health", 0),
    // Whether a conversation is set on it (the template's, which the host says).
    (444, 0, "has_conversation", 0),
    // Its name's string id; -1 where the host gives none.
    (838, 0, "name_strref", -1),
];

/// The fields a placeable alone has: the getters answer 0 and the setter does nothing for
/// anything else. The trap's (GetTrapDetectionDifficulty, GetTrapDisarmDifficulty,
/// SetTrapDetected), a trigger's trap too (DAOLib dev/script_commands/inventory.md, 0x00668A20 and
/// 0x0074FBD0; SetTrapDetected's walk-grid patch for the pathfinder, 0x0074E5E0, is not made);
/// and the placeable's own (placeables.md, each by `GetPlaceableById`): its state (-1 for anything
/// else, `NOT_PLACEABLE`), base type, AutoRemoveKey, KeyRequired, KeyName, PickLock, Rank,
/// TreasureCategory and LocPopupText.
const PLACEABLE_ONLY: &[u16] = &[411, 413, 416, 286, 153, 154, 155, 156, 157, 818, 817, 356];

/// The fields whose getters answer 0 for anything not a `CCObject` (HasConversation,
/// GetNameStrref).
const OBJECT_ONLY: &[u16] = &[444, 838];

/// What `GetPlaceableState` (0x0065F590, placeables.md) answers for an object that is not a
/// placeable.
const NOT_PLACEABLE: i32 = -1;

/// The radius of an ability's area (`GetClusterCenter`, effect_access.md): persistent.gda's (96)
/// Radius at its AOE_Idx where that is not 0, else its AOE_Param1; doubled for an AOE_Type of 1.
/// 0 with no tables at hand.
fn ability_radius(data: Option<&dyn crate::game::Data>, ability: i32) -> f32 {
    let Some(d) = data else { return 0.0 };
    let index = d.m2da_int(1, "AOE_Idx", ability, "").unwrap_or(0);
    let radius = if index != 0 {
        d.m2da_float(96, "Radius", index, "").unwrap_or(0.0)
    } else {
        d.m2da_float(1, "AOE_Param1", ability, "").unwrap_or(0.0)
    };
    if d.m2da_int(1, "AOE_Type", ability, "") == Some(1) {
        radius * 2.0
    } else {
        radius
    }
}

/// A placeable's text field by its getter's number and its key in the object's `strings`.
const TEXTS: &[(u16, &str)] = &[(356, "popup_text"), (156, "key_tag")];

/// The plot actions control (ArmyControl, 0x006FD5C2): which set it shows (0 hides it), whether the player can use it
/// (`Enabled`, true until a script says otherwise: the constructor's bool at +0x48 is made 1), each action's state and
/// count as scripts set them, and the list shown (five slots, the bar's buttons).
#[derive(Clone, Debug)]
pub struct PlotActions {
    pub set: i32,
    pub enabled: bool,
    pub states: HashMap<i32, i32>,
    pub counts: HashMap<i32, i32>,
    /// The actions flagged Updated (ArmyInfo +0x8C): a state raised to 1 from 0 or 2 (ForScript_SetPlotActionState
    /// 0x006FD150), or saved so; the bar clears it when the player rolls over the button.
    pub updated: std::collections::HashSet<i32>,
    /// `NewActionSet` (+0x58): SetPlotActionSet made it 1 (0x006FDB40); the bar plays its intro and clears it.
    pub new_set: bool,
    /// The shown list: an action's id in each slot, 0 for an empty slot. Empty while the set is 0.
    pub shown: Vec<i32>,
    /// The engine's actions (ArmyInfo, one per plotactiondefines row) in their order: (id, ActionSet). Loaded from the
    /// data tables once (the order of the rows is inferred: ascending id, #169).
    pub table: Vec<(i32, i32)>,
    /// A saved set whose list is not yet built (the load calls SetPlotActionSet, 0x006FDCF0, needing the table).
    pub stale: bool,
}

impl Default for PlotActions {
    fn default() -> Self {
        PlotActions {
            set: 0,
            enabled: true,
            states: HashMap::new(),
            counts: HashMap::new(),
            updated: Default::default(),
            new_set: false,
            shown: Vec::new(),
            table: Vec::new(),
            stale: false,
        }
    }
}

/// The number of slots the set's list is padded to (ForScript_SetPlotActionSet 0x006FDB40: `5 - size` empty entries).
pub const PLOT_ACTION_SLOTS: usize = 5;

impl PlotActions {
    /// The engine's action list from the table of plotactiondefines (ID and ActionSet).
    pub fn load_table(&mut self, set_of: impl Fn(i32) -> Option<i32>) {
        self.table = (1..=255).filter_map(|id| set_of(id).map(|s| (id, s))).collect();
    }

    /// SetPlotActionSet (ForScript_SetPlotActionSet 0x006FDB40): the set becomes current; 0 empties the list; else
    /// NewActionSet is 1 and the list holds each action whose state is not 0 and whose ActionSet is the set, in the
    /// action list's order, padded to five slots.
    pub fn set_set(&mut self, set: i32) {
        self.set = set;
        self.stale = false;
        self.shown.clear();
        if set == 0 {
            return;
        }
        self.new_set = true;
        for &(id, of) in &self.table {
            if of == set && self.states.get(&id).copied().unwrap_or(0) != 0 {
                self.shown.push(id);
            }
        }
        while self.shown.len() < PLOT_ACTION_SLOTS {
            self.shown.push(0);
        }
    }

    /// SetPlotActionState (ForScript_SetPlotActionState 0x006FD150): the state is stored; from 0 or 2 to 1 the action is
    /// flagged Updated; to 0 it leaves its slot (the slot empties, the rest do not close up); from 0 to anything else it
    /// takes the first empty slot, whatever its set (no test of the set is read there), where the list has any.
    pub fn set_state(&mut self, id: i32, state: i32) {
        let old = self.states.insert(id, state).unwrap_or(0);
        if !self.table.iter().any(|&(i, _)| i == id) {
            return;
        }
        if matches!(old, 0 | 2) && state == 1 {
            self.updated.insert(id);
        }
        if state == 0 {
            if let Some(slot) = self.shown.iter_mut().find(|s| **s == id) {
                *slot = 0;
            }
        } else if old == 0
            && !self.shown.contains(&id)
            && let Some(slot) = self.shown.iter_mut().find(|s| **s == 0)
        {
            *slot = id;
        }
    }
}

/// An engine angle's direction on the ground: the orientation (-sin a, cos a), `Vector::FromAngle` 0x004EAE30.
pub(crate) fn direction(facing: f32) -> [f32; 2] {
    let (s, c) = facing.to_radians().sin_cos();
    [-s, c]
}

/// The engine angle along a direction on the ground, -180 to 180: `Vector::ToAngle` 0x004EE570, atan2(-x, y).
fn facing_along(x: f32, y: f32) -> f32 {
    (-x).atan2(y).to_degrees()
}

/// Whether an object at `at` with personal space `space` is in a shape at a location (`FilterOrGetObjectsInShape`,
/// 0x00670EB0, its test at 0x00671101; DAOLib dev/script_commands/get_nearest.md, 8cc56dc): a sphere (0x004EB340, the
/// object's slot 39 its space) or a cone (0x004EB3B0); any other shape holds nothing. Measured on the ground alone: z
/// is not read. Whether the object is active, of the type and (with bExcludeDead) living is the caller's.
fn in_shape(at: [f32; 3], space: f32, shape: i32, l: &Location, a: f32, b: f32) -> bool {
    match shape {
        SHAPE_SPHERE => within(at, space, l.position, a),
        SHAPE_CONE => in_cone(at, space, l, a, b),
        _ => false,
    }
}

/// 0x004EB340: the ground distance between centres squared at most (`space` + `reach`) squared.
fn within(at: [f32; 3], space: f32, centre: [f32; 3], reach: f32) -> bool {
    let (dx, dy) = (at[0] - centre[0], at[1] - centre[1]);
    let reach = space + reach;
    dy * dy + dx * dx <= reach * reach
}

/// The cone (0x004EB3B0): `angle` its whole width in degrees, refused outside 0 to 180 (the float 180 at 0x00AF14D0),
/// `length` its reach from the location's position, along the location's orientation (`Vector::ToAngle`, 0x004EE570).
/// The object is in when it is within `length` plus its space of the apex (0x004EB340) and either its centre lies
/// strictly between the two edges, or its space touches an edge (0x004EB240): the edges run `length` from the apex at
/// the orientation's angle plus and minus half the width (`Vector::FromAngle`, 0x004EAE30; the half by the double 0.5
/// at 0x00AE70F8).
fn in_cone(q: [f32; 3], space: f32, l: &Location, angle: f32, length: f32) -> bool {
    if !(0.0..=180.0).contains(&angle) || !within(q, space, l.position, length) {
        return false;
    }
    let p = l.position;
    let heading = match l.orientation {
        Some(o) => facing_along(o[0], o[1]),
        None => l.facing,
    };
    let half = angle * 0.5;
    let edge = |a: f32| {
        let d = direction(a);
        [p[0] + length * d[0], p[1] + length * d[1]]
    };
    // The edges by get_nearest.md's names: Lft at the angle plus the half, Rgt minus.
    let (left, right) = (edge(heading + half), edge(heading - half));
    if (p[1] - right[1]) * (q[0] - right[0]) - (p[0] - right[0]) * (q[1] - right[1]) > 0.0
        && (left[1] - p[1]) * (q[0] - p[0]) - (left[0] - p[0]) * (q[1] - p[1]) > 0.0
    {
        return true;
    }
    touches_edge(p, left, q, space) || touches_edge(p, right, q, space)
}

/// 0x004EB240: whether a circle of `radius` at `q` touches the segment from `p` to `end`: either end strictly inside it,
/// or the foot of `q` on the segment (0x004EAF10: its share of the way from 0 to the whole, both ends kept) at most
/// `radius` from it. On the ground (the segment's z is the apex's, so the dot product's z term is nothing).
fn touches_edge(p: [f32; 3], end: [f32; 2], q: [f32; 3], radius: f32) -> bool {
    let r2 = radius * radius;
    let (wx, wy) = (q[0] - p[0], q[1] - p[1]);
    let (dx, dy) = (end[0] - p[0], end[1] - p[1]);
    if wx * wx + wy * wy < r2 || (end[0] - q[0]).powi(2) + (end[1] - q[1]).powi(2) < r2 {
        return true;
    }
    let whole = dx * dx + dy * dy;
    let along = wx * dx + wy * dy;
    let (fx, fy) = ((along / whole) * dx - wx, (along / whole) * dy - wy);
    along >= 0.0 && along <= whole && fx * fx + fy * fy <= r2
}

/// An object type's `OBJECT_TYPE_*` bit back to its kind, for `CreateObject`.
fn kind_of(bit: i32) -> Option<ObjectType> {
    use ObjectType::*;
    [
        Module, Area, Store, Creature, Item, Trigger, Placeable, Waypoint, Sound, Party,
    ]
    .into_iter()
    .find(|k| k.bit() == bit)
}

impl Functions<'_> {
    /// The plot actions' list loaded from plotactiondefines (table 142) the first time it is needed.
    fn plot_action_table(&mut self) {
        if self.world.plot_actions.table.is_empty()
            && let Some(d) = self.data
        {
            self.world
                .plot_actions
                .load_table(|id| d.m2da_int(142, "ActionSet", id, ""));
        }
    }

    /// The objects of a type in a shape, in id order: of `among` if given, else of the world.
    #[allow(clippy::too_many_arguments)]
    fn in_shape(
        &self,
        among: Option<Vec<u32>>,
        kind: i32,
        shape: i32,
        l: &Location,
        a: f32,
        b: f32,
        exclude_dead: bool,
    ) -> Vec<Value> {
        // GetObjectsInShape walks the location's area's objects (area +0x690); FilterObjectsInShape the array given,
        // whatever area each is in (0x00670EB0: GetAreaById is asked only without an array).
        let any_area = among.is_some();
        let mut ids = among.unwrap_or_else(|| {
            let mut ids = self.world.ids();
            ids.sort_unstable();
            ids
        });
        ids.retain(|&id| {
            self.world.get(id).is_some_and(|o| {
                (any_area || o.area == l.area)
                    && o.active
                    && o.kind.bit() & kind != 0
                    && !(exclude_dead && self.world.creature_dead(id))
                    && in_shape(o.position, crate::attack::space_of_target(self, id), shape, l, a, b)
            })
        });
        ids.into_iter().map(Value::Object).collect()
    }

    /// An object array's ids.
    fn pop_objects(m: &mut Machine) -> Result<Vec<u32>, String> {
        match m.pop()? {
            Value::Array(_, elements) => Ok(elements.iter().filter_map(Value::object).collect()),
            v => Err(format!("an array wanted, {v:?} found")),
        }
    }

    /// An object's state by key, or its default.
    /// A placeable's state controller row for a state (its current one by default): none where
    /// the data tables or its appearance's controller are not at hand.
    fn placeable_row(&self, o: u32, state: Option<i32>) -> Option<[i32; 7]> {
        let p = self.world.get(o)?;
        let state = state.unwrap_or_else(|| p.state.get(PLACEABLE_STATE).copied().unwrap_or(0));
        self.data?.placeable_state(p.appearance, state)
    }

    /// SetPlaceableState (0x0074F9D0, lib-agent-2's reading): the state stored, the one it left kept
    /// for the host (which plays the controller's transition [old][new], then the idle [new][new],
    /// and swaps the walk-grid patch); a state that offers no action makes the placeable not
    /// interactive (SetObjectInteractive(0), 0x0069BA70: still drawn, no longer usable), as a dead
    /// door is. A dead placeable (health below 1) whose type is removed when dead goes (#296):
    /// [`remove_when_dead_due`].
    pub(crate) fn set_placeable_state(&mut self, o: u32, state: i32) {
        let row = self.placeable_row(o, Some(state));
        let removed = remove_when_dead_due(self.world, self.data, o);
        let Some(p) = self.world.get_mut(o) else { return };
        let old = p.state.insert(PLACEABLE_STATE, state).unwrap_or(0);
        p.state.insert(PLACEABLE_STATE_BEFORE, old);
        if row.is_some_and(|r| r[0] == 0 && r[3] == 0) {
            p.state.insert("interactive", 0);
        }
        if let Some(at) = removed
            && p.destroy_at.is_none()
        {
            p.destroy_at = Some(at);
        }
    }

    fn state_of(&self, o: u32, key: &str, default: i32) -> i32 {
        self.world
            .get(o)
            .and_then(|o| o.state.get(key))
            .copied()
            .unwrap_or(default)
    }

    /// `GetClusterCenter` (0x00671980, DAOLib dev/script_commands/effect_access.md): the middle of
    /// the best cluster of the creator's enemies an ability's area would take. The candidates are
    /// the creatures of the creator's area whose 3D squared distance (0x0045B080) from it is within the radius
    /// squared, the radius the float at +0x68 of the SmartData attribute on creature+0x7C4 (read; that it is the
    /// perception range is [I]; the entry flags, bit 2 set and bit 0 clear, are not read). The exe takes them in the
    /// area tree's walk order (0x00685B50: the child on the centre's side of a split first, then the other where the
    /// split is within the radius), not sorted by distance; Paragon has no such area tree, so they are in the order of
    /// their distance from it, [I] for the tree order (the order decides which seed and which later one wins ties).
    /// A stealthed one the exe keeps only within a distance it reads at +0x7F4, not read: left out. Each
    /// living hostile candidate seeds a cluster; every living candidate in order joins when within
    /// the radius of the seed and of each member already in. Score is enemies less allies; one
    /// with at least `size` enemies and a score at least the best so far (ties to the later) is
    /// then refused when `Random(100) < allies * ally_fail`. The location is the mean of the best
    /// cluster's enemies' positions, facing 0, in the creator's area; the default (area none) where
    /// there is none, or, as the exe has it, when the best was seeded by the first candidate.
    fn cluster_center(&mut self, creator: u32, ability: i32, size: i32, ally_fail: i32) -> Location {
        let none = Location {
            area: OBJECT_INVALID,
            ..Location::default()
        };
        let Some(me) = self.world.get(creator).filter(|o| o.kind == ObjectType::Creature) else {
            return none;
        };
        if self.world.get(me.area).is_none() {
            return none;
        }
        let (area, at) = (me.area, me.position);
        let range = match me.creature.perception_range {
            r if r > 0.0 => r,
            _ => crate::perception::DEFAULT_RANGE,
        };
        let radius = ability_radius(self.data, ability);
        let d2 = |a: [f32; 3], b: [f32; 3]| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>();
        let mut found: Vec<(f32, u32, [f32; 3], bool, bool)> = self
            .world
            .ids()
            .into_iter()
            .filter_map(|id| self.world.get(id).map(|o| (id, o)))
            .filter(|(_, o)| o.kind == ObjectType::Creature && o.active && o.area == area)
            .filter(|(_, o)| o.state.get("stealth").copied().unwrap_or(0) == 0)
            .map(|(id, o)| {
                (
                    d2(at, o.position),
                    id,
                    o.position,
                    !self.world.creature_dead(id),
                    crate::combat::hostile_to(self.world, creator, id),
                )
            })
            .filter(|c| c.0 <= range * range)
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let r2 = radius * radius;
        let mut best: Option<(usize, i32, Vec<usize>)> = None;
        for (seed, s) in found.iter().enumerate() {
            if !(s.3 && s.4) {
                continue;
            }
            let mut members: Vec<usize> = Vec::new();
            for (j, c) in found.iter().enumerate() {
                if c.3 && d2(s.2, c.2) <= r2 && members.iter().all(|&k| d2(found[k].2, c.2) <= r2) {
                    members.push(j);
                }
            }
            let enemies = members.iter().filter(|&&k| found[k].4).count() as i32;
            let allies = members.len() as i32 - enemies;
            let score = enemies - allies;
            if enemies >= size && best.as_ref().is_none_or(|b| score >= b.1) {
                if self.random(100) < allies.saturating_mul(ally_fail) {
                    continue;
                }
                best = Some((seed, score, members));
            }
        }
        match best {
            Some((seed, _, members)) if seed > 0 => {
                let enemies: Vec<[f32; 3]> = members.iter().filter(|&&k| found[k].4).map(|&k| found[k].2).collect();
                let n = enemies.len().max(1) as f32;
                let sum = enemies
                    .iter()
                    .fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]]);
                Location {
                    area,
                    position: sum.map(|c| c / n),
                    facing: 0.0,
                    orientation: None,
                }
            }
            _ => none,
        }
    }

    /// An object, place and space function by its number (one `arity` lists).
    pub(crate) fn object_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let refused = |w: &crate::world::World, o: u32| {
            PLACEABLE_ONLY.contains(&command) && w.get(o).is_none_or(|o| o.kind != ObjectType::Placeable)
        };
        if command == 751 {
            // SetPlotGiver (0x00663E90, the object's slot 98, 0x0074E6A0; DAOLib
            // dev/script_commands/plotman.md): a creature's or placeable's flag (+0x25A, saved as
            // SavegameIsPlotGiver), any non-zero as 1; anything else nothing. The journal's list of
            // plot givers and the overhead icon (PlotGiver, or PlotDestination for one the party
            // counts a destination, with the PlotAssist option on), refreshed when the flag
            // changes, are the host's to draw from the flag.
            let o = m.pop_object()?;
            let giver = m.pop_int()? != 0;
            if let Some(o) = self
                .world
                .get_mut(o)
                .filter(|o| matches!(o.kind, ObjectType::Creature | ObjectType::Placeable))
            {
                o.state.insert("plot_giver", giver.into());
            }
            return Ok(());
        }
        if let Some(&(_, _, key, default)) = FIELDS.iter().find(|f| f.0 != 0 && f.0 == command) {
            let o = m.pop_object()?;
            // HasConversation (0x0065DB60, DAOLib dev/script_commands/dialog.md) and
            // GetNameStrref (0x00669370, objects.md) find the object with `GetObjectById`: an
            // object not there, an area, the module or the party answers 0 (the name's strref
            // too, not -1).
            let unread = OBJECT_ONLY.contains(&command) && self.world.object(o).is_none();
            let v = if unread {
                0
            } else if refused(self.world, o) {
                if command == 286 { NOT_PLACEABLE } else { 0 }
            } else {
                self.state_of(o, key, default)
            };
            m.push(Value::Int(v));
            return Ok(());
        }
        if let Some(&(_, _, key, _)) = FIELDS.iter().find(|f| f.1 != 0 && f.1 == command) {
            let o = m.pop_object()?;
            let v = m.pop_int()?;
            if refused(self.world, o) {
                return Ok(());
            }
            if key == PLACEABLE_STATE {
                self.set_placeable_state(o, v);
            } else if let Some(o) = self.world.get_mut(o) {
                o.state.insert(key, v);
            }
            return Ok(());
        }
        if let Some(&(_, key)) = TEXTS.iter().find(|t| t.0 == command) {
            let o = m.pop_object()?;
            let s = self
                .world
                .get(o)
                .filter(|_| !refused(self.world, o))
                .and_then(|o| o.strings.get(key))
                .cloned();
            m.push(Value::String(Arc::from(s.unwrap_or_default())));
            return Ok(());
        }
        match command {
            // Objects.
            360 => {
                // UT_GetNearestObjectByTag: of any type, in the object's area, inactive ones too:
                // the exe's search filter (0x0067FEC0) leaves out an inactive object only when no
                // tag is given (lib-agent-2, DAOLib dev/PARTY.md). bhm000pt_tranquility's
                // MOVED_BOOKCASE finds the inactive bookcase_2 this way to show it.
                let from = m.pop_object()?;
                let tag = m.pop_string()?;
                let include_self = m.pop_int()? != 0;
                let found = self.world.get(from).and_then(|f| {
                    let mut ids = self.world.ids();
                    ids.sort_unstable();
                    ids.into_iter()
                        .filter_map(|id| self.world.get(id))
                        .filter(|o| o.area == f.area && (o.is_active() || !tag.is_empty()))
                        .filter(|o| o.tag.eq_ignore_ascii_case(&tag))
                        .filter(|o| include_self || o.id != from)
                        .map(|o| {
                            let d = (0..3).map(|i| (o.position[i] - f.position[i]).powi(2)).sum::<f32>();
                            (d, o.id)
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, id)| id)
                });
                m.push(Value::Object(found.unwrap_or(OBJECT_INVALID)));
            }
            140 => {
                // A disabled object's commands are cleared, as script.ldf says. Activating a creature with an animation
                // (0x006618B0, DAOLib dev/PARTY.md "Activating with an animation queues a Wait"): the clip is for the host to
                // play at once (`World::appear_clips`), and a STATIC Wait of 80 % of its length is queued at the front, which
                // holds the creature's AI (the Harrowing's wisps wait 2.64 s, the demon 3.33 s). nVFX is a visual effect for
                // the clip's length, holding nothing.
                let o = m.pop_object()?;
                let active = m.pop_int()? != 0;
                let animation = m.pop_int()?;
                let vfx = m.pop_int()?;
                let appears = active
                    && animation != 0
                    && self
                        .world
                        .get(o)
                        .is_some_and(|x| x.kind == ObjectType::Creature && !x.active);
                if appears {
                    let (appearance, gender) = self
                        .world
                        .get(o)
                        .map_or((0, 1), |x| (x.appearance, x.state.get("gender").copied().unwrap_or(1)));
                    let length = self
                        .data
                        .and_then(|d| d.animation_length(appearance, gender, animation));
                    let id = self.world.next_command_id();
                    self.world.appear_clips.push((o, animation));
                    if let Some(length) = length {
                        if let Some(x) = self.world.get_mut(o) {
                            x.commands.push_front(crate::commands::CommandData {
                                id,
                                kind: crate::commands::WAIT,
                                floats: vec![length * 0.8],
                                is_static: true,
                                ..crate::commands::CommandData::default()
                            });
                        }
                        if vfx > 0 {
                            crate::effects::apply_visual_effect(self, o, vfx, 2, length, 0);
                        }
                    }
                }
                // A creature in the active party is not deactivated: CCCreature's SetActive(false) (0x006B5D90) only clears
                // its +0x421 when IsFollower (0x00631830) holds it (0x006B5D9C-0x006B5DC6, DAOLib dev/PARTY.md), so it stays
                // active with its commands.
                let kept = !active && crate::party::in_party(self.world, o);
                if let Some(x) = self.world.get_mut(o) {
                    // SetActive clears a deactivation pending either way (0x00698CD0, dev/PARTY.md).
                    x.deactivating = false;
                    if !kept {
                        x.active = active;
                    }
                    if !active && !kept {
                        x.commands.clear();
                        x.current = None;
                    }
                }
                // Its ClearAllCommands(1, 1) ends a static command under way too (ClearCurrentCommand 0x0073C730), the
                // death's ExecuteEffect among them: a death not yet finished raises no DEATH of the engine's. The active
                // party's member keeps its death, which raises the engine's DEATH too.
                if !active && !kept {
                    self.world.dying.retain(|d| d.0 != o);
                }
            }
            808 => {
                // GetTeam: the objects of a type (creatures or placeables) with the team.
                let team = m.pop_int()?;
                let kind = m.pop_int()?;
                let mut ids: Vec<u32> = self
                    .world
                    .ids()
                    .into_iter()
                    .filter(|&id| {
                        self.world.get(id).is_some_and(|o| {
                            o.kind.bit() & kind != 0 && o.state.get("team").copied().unwrap_or(-1) == team
                        })
                    })
                    .collect();
                ids.sort_unstable();
                m.push(Value::Array(OBJECTS, ids.into_iter().map(Value::Object).collect()));
            }
            468 => {
                // By their groups, as GetGroupHostility, unless the target's reaction is
                // overridden (SetReactionOverride): the same answer perception takes.
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                let hostile = self.world.get(a).is_some()
                    && self.world.get(b).is_some()
                    && crate::combat::hostile_to(self.world, a, b);
                m.push(Value::Int(hostile.into()));
            }
            214 => {
                // DestroyObject (0x006599E0, DAOLib dev/script_commands/objects.md): never inside
                // the calling script. Its slot +0x198 (0x00696A60) sets the destroy pending
                // (+0x2BD) and queues the engine event 0xB nDelay milliseconds on, which the
                // world's next events deliver (World::destroy_due: destroyable objects only, never
                // the hero); with one already pending it does nothing, so the first delay wins.
                // An item with no delay first leaves its holder at once, destroyable or not
                // (CCItem's slot, 0x00752C90). Not for an area, the module or the party. Plot and
                // immortal are not consulted. A negative delay is due at once (AddEventDeltaTime 0x0064ACE0 compares
                // the milliseconds UNSIGNED against 0, objects.md, so a negative one is a huge delay queued by 0x0064A740;
                // the sum 0x00A35B90 makes of it a time in the past, [C] by the arithmetic: due at once; the exe's
                // due time is in the past).
                let o = m.pop_object()?;
                let delay = m.pop_int()?;
                let Some(x) = self.world.object(o) else {
                    return Ok(());
                };
                if x.destroy_at.is_some() {
                    return Ok(());
                }
                if delay == 0 && x.kind == ObjectType::Item {
                    self.take_item(o);
                }
                let at = self.world.now + f64::from(delay.max(0)) / 1000.0;
                if let Some(x) = self.world.get_mut(o) {
                    x.destroy_at = Some(at);
                }
            }
            215 => {
                // IsDestroyable (0x00659A50): the flag +0x2BC, as SetDestroyable or the template
                // set it, TRUE by default (Object::destroyable); FALSE for no object, an area, the
                // module or the party.
                let o = m.pop_object()?;
                let yes = self.world.get(o).is_some_and(|o| o.destroyable());
                m.push(Value::Int(yes.into()));
            }
            216 => {
                // SetDestroyable (0x00659AB0): `bDestroyable != 0` into +0x2BC, which the destroy
                // event reads as it arrives (World::destroy_due); an object whose destroy is
                // already pending is not destroyed by a later DestroyObject all the same. Nothing
                // for an area, the module or the party.
                let o = m.pop_object()?;
                let v = m.pop_int()?;
                if let Some(o) = self.world.object_mut(o) {
                    o.state.insert("destroyable", (v != 0).into());
                }
            }
            306 => {
                // CreateObject(nType, rTemplate, lLocation, sOverrideScript, bSpawnActive,
                // bNoPermDeath): the object made from its template as an area's spawn makes a
                // placed one (level.rs): its tag, script, VarTable, state, abilities, perception
                // range and appearance (Data::object_template), a creature's items equipped and in
                // its backpack, then a creature's or placeable's EVENT_TYPE_SPAWN queued. The override script, where
                // given, is its script in the template's place. A template that does not load, or a type other than a
                // creature or a placeable, makes nothing (create_object).
                // The exe's handler is 0x00669550 over CCArea::CreateObject 0x00687830 (objects.md, CreateObject): the
                // object is made at the location's position in the area of the CONTROLLED creature (the location's own
                // area is ignored; here it is the location's, [I] the difference), its orientation from the location,
                // SetActive(bSpawnActive), the override script when not empty; the order of construction, template
                // load, SPAWN, orientation, active flag and override script is LOAD_EVENTS.md's "EVENT_TYPE_SPAWN (3)".
                // That the items come before SPAWN is [I].
                let kind = m.pop_int()?;
                let template = m.pop_string()?;
                let l = self.pop_location(m)?;
                let script = m.pop_string()?;
                let active = m.pop_int()? != 0;
                m.pop_int()?; // bNoPermDeath: pools are not kept
                let made = self.create_object(kind, &template, l, &script, active);
                m.push(Value::Object(made));
            }
            707 => {
                let area = m.pop_object()?;
                let tag = m.pop_string()?;
                let mut ids: Vec<u32> = self
                    .world
                    .ids()
                    .into_iter()
                    .filter(|&id| {
                        self.world
                            .get(id)
                            .is_some_and(|o| o.area == area && (tag.is_empty() || o.tag.eq_ignore_ascii_case(&tag)))
                    })
                    .collect();
                ids.sort_unstable();
                m.push(Value::Array(OBJECTS, ids.into_iter().map(Value::Object).collect()));
            }
            276 => {
                let o = m.pop_object()?;
                let name = m.pop_string()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.strings.insert("name", name.to_string());
                }
            }
            210 => {
                // SetTag (0x006693E0, objects.md): the object out of the module's tag index and
                // back in with the tag as given (World::retag, which registers it again). An empty tag does nothing, so a
                // tag cannot be cleared; nor does an area, the module or the party. The tag
                // "player" is kept by the hero alone: any other object keeps its old tag, put
                // back in the index all the same.
                let o = m.pop_object()?;
                let tag = m.pop_string()?;
                let Some(x) = self.world.object(o) else {
                    return Ok(());
                };
                if tag.is_empty() {
                    return Ok(());
                }
                let tag = if &*tag == "player" && o != self.world.hero() {
                    x.tag.clone()
                } else {
                    tag.to_string()
                };
                self.world.retag(o, &tag);
            }
            235 => {
                // Deprecated_GetMaxHealth (0x0065A2C0, the object's slot +0x128; DAOLib
                // dev/script_commands/stats.md): a creature's health's total, truncated; a
                // placeable's maximum (+0x670, as SetMaxHealth keeps it); every other object, a
                // waypoint too, and no object, -1.
                let o = m.pop_object()?;
                let v = match self.world.get(o).map(|o| o.kind) {
                    Some(ObjectType::Creature) => self
                        .property(o, crate::combat::HEALTH, crate::properties::TOTAL)
                        .map_or(0, |v| v as i32),
                    Some(ObjectType::Placeable) => self
                        .world
                        .get(o)
                        .map_or(0, |o| o.state.get(MAX_HEALTH).copied().unwrap_or(0)),
                    _ => -1,
                };
                m.push(Value::Int(v));
            }
            // Place and facing.
            // SetPosition (0x006554B0; lib-agent-2-jumpz.md). Anything not a creature is put where it
            // is asked, its z as given. A creature asked for a safe position takes GetSafeLocation's
            // within 5 m (reachable, on the ground), and stays where it is if there is none. Any other
            // move of a creature ends with its body on the ground (the snap 0x006B1790: z =
            // GroundHeight, and at the nearest safe place where its capsule overlaps a shape or a creature
            // there: placement.rs), but in game mode 9 (loading) or for a move of 0.05 m or less. Not ported:
            // a party member sent onto the controlled creature's own spot takes its formation spot
            // (0x006AA440).
            22 => {
                let o = m.pop_object()?;
                let mut p = m.pop_vector()?;
                let safe = m.pop_int()? != 0;
                let Some((kind, was)) = self.world.get(o).map(|x| (x.kind, x.position)) else {
                    return Ok(());
                };
                if kind == ObjectType::Creature {
                    let found = safe
                        .then(|| {
                            self.data
                                .and_then(|d| d.safe_location(p, SAFE_POSITION_REACH, &self.safe_probe(o, true)))
                        })
                        .flatten();
                    match found {
                        Some(Some(spot)) => p = spot,
                        Some(None) => return Ok(()),
                        None => {}
                    }
                    // The snap (0x006B1790, placement.rs): the ground's z, and the nearest safe place where the
                    // capsule would overlap a shape or a creature's controller there.
                    let moved = (0..3).map(|i| (p[i] - was[i]).powi(2)).sum::<f32>().sqrt() > SNAP_MOVE;
                    if (safe || moved) && self.world.interface.game_mode != GM_LOADING || (safe && found.is_none()) {
                        p = self.snap_placement(o, p);
                    }
                }
                if let Some(o) = self.world.get_mut(o) {
                    o.position = p;
                }
                self.world.place(o);
            }
            656 => {
                let o = m.pop_object()?;
                let v = self.world.get(o).map_or([0.0; 3], |o| {
                    let [x, y] = direction(o.facing);
                    [x, y, 0.0]
                });
                m.push_vector(v);
            }
            657 => {
                let o = m.pop_object()?;
                let [x, y, _] = m.pop_vector()?;
                if let Some(o) = self.world.get_mut(o)
                    && (x != 0.0 || y != 0.0)
                {
                    o.facing = facing_along(x, y);
                }
                self.world.place(o);
            }
            464 => {
                // GetOrientationFromLocation (0x0065B7B0, locations.md): the orientation vector, raw; a default location's
                // is (0, 0, 0), a normalized one's keeps its z.
                let l = self.pop_location(m)?;
                let [x, y] = direction(l.facing);
                m.push_vector(l.orientation.unwrap_or([x, y, 0.0]));
            }
            161 => {
                // The angle from A's facing to B, counterclockwise: 0 ahead, 90 left, 180
                // behind, 270 right.
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                let angle = match (self.world.get(a), self.world.get(b)) {
                    (Some(a), Some(b)) => {
                        let f = direction(a.facing);
                        let d = [b.position[0] - a.position[0], b.position[1] - a.position[1]];
                        let cross = f[0] * d[1] - f[1] * d[0];
                        let dot = f[0] * d[0] + f[1] * d[1];
                        cross.atan2(dot).to_degrees().rem_euclid(360.0)
                    }
                    _ => 0.0,
                };
                m.push(Value::Float(angle));
            }
            23 => {
                let o = m.pop_object()?;
                let p = m.pop_vector()?;
                if let Some(o) = self.world.get_mut(o) {
                    let (x, y) = (p[0] - o.position[0], p[1] - o.position[1]);
                    if x != 0.0 || y != 0.0 {
                        o.facing = facing_along(x, y);
                    }
                }
                self.world.place(o);
            }
            24 => {
                // bInvert TRUE (the default) faces the target; FALSE turns the other way, as the
                // ballista's script (cli220ip_ballista_top) uses it for a model built backwards.
                let o = m.pop_object()?;
                let target = m.pop_object()?;
                let toward = m.pop_int()? != 0;
                let at = self.world.get(target).map(|t| t.position);
                if let (Some(at), Some(o)) = (at, self.world.get_mut(o)) {
                    let (x, y) = (at[0] - o.position[0], at[1] - o.position[1]);
                    if x != 0.0 || y != 0.0 {
                        o.facing = if toward {
                            facing_along(x, y)
                        } else {
                            facing_along(-x, -y)
                        };
                    }
                }
                self.world.place(o);
            }
            460 => {
                let mut l = self.pop_location(m)?;
                l.position = m.pop_vector()?;
                let v = self.keep_location(l);
                m.push(v);
            }
            658 => {
                let mut l = self.pop_location(m)?;
                // SetLocationFacing: the orientation from a script facing (locations.md), kept as the engine angle.
                l.facing = crate::commands::mirror_facing(m.pop_float()?);
                l.orientation = None; // (-sin a, -cos a, 0): z is lost
                let v = self.keep_location(l);
                m.push(v);
            }
            462 => {
                let mut l = self.pop_location(m)?;
                l.area = m.pop_object()?;
                let v = self.keep_location(l);
                m.push(v);
            }
            465 => {
                // SetLocationOrientation (0x0065B860, DAOLib dev/script_commands/locations.md): the
                // vector stored normalized, and an empty or tiny one (|v|² ≤ 1e-6) as (1, 0, 0),
                // a facing of -90. A location keeps a facing here, the facing along the vector on
                // the ground (a vertical one -180, as the exe reads (0, 0, 1) back); a z is kept in
                // `orientation` (the vector normalized), the length is not.
                let mut l = self.pop_location(m)?;
                let [x, y, z] = m.pop_vector()?;
                let length = (x * x + y * y + z * z).sqrt();
                l.orientation = None;
                l.facing = if x * x + y * y + z * z <= 1e-6 {
                    -90.0
                } else {
                    // The vector normalized with its z kept, where it has one (locations.md).
                    if z != 0.0 {
                        l.orientation = Some([x / length, y / length, z / length]);
                    }
                    facing_along(x, y)
                };
                let v = self.keep_location(l);
                m.push(v);
            }
            456 => {
                // IsLocationSafe: in an area, and no living creature standing there. The walkmesh
                // is not here (the walk grid is the host's), so walkable is not asked.
                let l = self.pop_location(m)?;
                let safe = self.world.get(l.area).is_some_and(|a| a.kind == ObjectType::Area)
                    && !self.world.ids().into_iter().filter_map(|o| self.world.get(o)).any(|o| {
                        o.kind == ObjectType::Creature
                            && !self.world.creature_dead(o.id)
                            && o.area == l.area
                            && (o.position[0] - l.position[0]).hypot(o.position[1] - l.position[1]) < PERSONAL_SPACE
                    });
                m.push(Value::Int(safe.into()));
            }
            659 => {
                // No walkmesh to search: the location is taken as safe, on the ground (the found
                // point is put on it, 0x0073E75B).
                let mut l = self.pop_location(m)?;
                if let Some(z) = self.data.and_then(|d| d.ground_height(l.position)) {
                    l.position[2] = z;
                }
                let v = self.keep_location(l);
                m.push(v);
            }
            606 => {
                // GetMeleeRingPosition (0x0066CAC0, objects.md): the centre of the creature's ring
                // nRingIndex, (0, 0, 0) for anything not a creature or an index not below its
                // ring count (compared unsigned, so a negative one too). The rings are melee_ring.rs's:
                // ring 0 the creature's own, rings 1 to 9 where its appearance has meleering1 to 9 rows.
                let o = m.pop_object()?;
                let ring = m.pop_int()?;
                let v = self
                    .world
                    .get(o)
                    .filter(|o| o.kind == ObjectType::Creature)
                    .and_then(|_| {
                        crate::melee_ring::ring_geoms(self, o)
                            .get(ring as u32 as usize)
                            .map(|g| g.centre)
                    })
                    .unwrap_or([0.0; 3]);
                m.push_vector(v);
            }
            186 => {
                // GetVisualEffectLocation (0x006646B0, DAOLib dev/script_commands/
                // effect_access.md): for a visual effect (type 4) alone, by its object 0, which its
                // start makes its holder: an area gives the effect's vectors 0 and 1 (applied at a
                // location), any other object where it is now, in an area. Anything else, an
                // effect never applied, or a holder gone: the default location (area none).
                let e = match m.pop()? {
                    Value::Engine(Engine { kind: EFFECT, id }) => match self.world.engine(id) {
                        Some(EngineData::Effect(e)) => e.clone(),
                        _ => crate::effects::EffectData::default(),
                    },
                    v => return Err(format!("an effect wanted, {v:?} found")),
                };
                let none = Location {
                    area: OBJECT_INVALID,
                    ..Location::default()
                };
                let holder = e.objects.first().copied().unwrap_or(OBJECT_INVALID);
                let l = match self.world.get(holder) {
                    _ if e.kind != 4 => none,
                    Some(a) if a.kind == ObjectType::Area => Location {
                        area: holder,
                        position: e.vectors.first().copied().unwrap_or_default(),
                        facing: e.vectors.get(1).map_or(0.0, |v| v[0]),
                        orientation: None,
                    },
                    Some(o) if o.area != 0 && o.area != OBJECT_INVALID => Location {
                        area: o.area,
                        position: o.position,
                        facing: o.facing,
                        orientation: None,
                    },
                    _ => none,
                };
                let v = self.keep_location(l);
                m.push(v);
            }
            445 => {
                let creator = m.pop_object()?;
                let ability = m.pop_int()?;
                let size = m.pop_int()?;
                let ally_fail = m.pop_int()?;
                m.pop_int()?; // bReturnFirstMatch: popped and never read by the exe
                let l = self.cluster_center(creator, ability, size, ally_fail);
                let v = self.keep_location(l);
                m.push(v);
            }
            // Space.
            673 | 197 => {
                let among = if command == 197 {
                    Some(Self::pop_objects(m)?)
                } else {
                    None
                };
                let kind = m.pop_int()?;
                let shape = m.pop_int()?;
                let l = self.pop_location(m)?;
                let a = m.pop_float()?;
                let b = m.pop_float()?;
                m.pop_float()?; // fC: no shape here uses it
                let exclude_dead = m.pop_int()? != 0;
                let found = self.in_shape(among, kind, shape, &l, a, b, exclude_dead);
                m.push(Value::Array(OBJECTS, found));
            }
            46 => {
                // CheckLineOfSightObject (0x00668DB0, math.md): FALSE for an object missing or in another area;
                // else the ray from the source's position to the target's, each 1.8 m up (`EYE_HEIGHT`), over
                // the level (`Data::line_of_sight`, 0x0067C3F0). Where the host has no collision, seen.
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                let seen = match (self.world.get(a), self.world.get(b)) {
                    (Some(a), Some(b)) if a.area == b.area => {
                        let eye = |p: [f32; 3]| [p[0], p[1], p[2] + crate::perception::EYE_HEIGHT];
                        self.data
                            .and_then(|d| d.line_of_sight(eye(a.position), eye(b.position)))
                            .unwrap_or(true)
                    }
                    _ => false,
                };
                m.push(Value::Int(seen.into()));
            }
            47 => {
                // CheckLineOfSightVector (0x00655CA0, math.md): the same ray between two ground points, 1.8 m
                // added to each z, in OBJECT_SELF's area; FALSE for a caller in no area.
                let from = m.pop_vector()?;
                let to = m.pop_vector()?;
                let eye = |p: [f32; 3]| [p[0], p[1], p[2] + crate::perception::EYE_HEIGHT];
                let in_area = self
                    .world
                    .get(m.caller)
                    .is_some_and(|o| self.world.get(o.area).is_some());
                let seen = in_area
                    && self
                        .data
                        .and_then(|d| d.line_of_sight(eye(from), eye(to)))
                        .unwrap_or(true);
                m.push(Value::Int(seen.into()));
            }
            39 => {
                // IsInTrigger: triggers' shapes are not read; in none.
                m.pop_object()?;
                m.pop_object()?;
                m.push(Value::Int(0));
            }
            334 => {
                // GetAOEFlags (0x00668A20, the AOE cast's block at 0x00668CA7, aoe.md): the area of effect's +0x4DC;
                // 0 for anything else.
                let o = m.pop_object()?;
                let flags = self.world.get(o).and_then(|o| o.aoe.as_ref()).map_or(0, |a| a.flags);
                m.push(Value::Int(flags));
            }
            335 => {
                // SetAOEFlags (0x0066BE50, at 0x0066C0EE): the int whole into +0x4DC; nothing for anything else.
                let o = m.pop_object()?;
                let flags = m.pop_int()?;
                if let Some(a) = self.world.get_mut(o).and_then(|o| o.aoe.as_mut()) {
                    a.flags = flags;
                }
            }
            337 => {
                // GetCreaturesInAOE (0x00672CC0 → 0x007E5E60): the area's creatures listed in the area of effect.
                let aoe = m.pop_object()?;
                let creatures = crate::aoe::creatures_in(self.world, aoe);
                m.push(Value::Array(
                    OBJECTS,
                    creatures.into_iter().map(Value::Object).collect(),
                ));
            }
            336 => {
                // IsInAOE (0x0066E040, aoe.md): whether the creature's list of the areas of effect
                // it has entered, as their scans keep it (+0xBA8, 0x006AE2B0), holds the id; FALSE for
                // anything not a creature, and for an id that is no area of effect (not looked up).
                let creature = m.pop_object()?;
                let aoe = m.pop_object()?;
                m.push(Value::Int(crate::aoe::listed(self.world, creature, aoe).into()));
            }
            745 => {
                // DoAreaTransition: kept for the host, which loads the area and places the party.
                let area = m.pop_string()?;
                let waypoint = m.pop_string()?;
                // CCModule::ForScript_DoAreaTransition (0x00600A40) looks the tag up in the module's areas (map +0x2D0,
                // then each area list +0x300) and returns false at 0x00600B66 for a tag none has: no request, no
                // loading mode, the waypoint never read; command 745's wrapper (0x0065F5F0) answers the script 0
                // (DAOLib dev/LOAD_EVENTS.md:207, lib-agent-2). The bhm200 stair's "none" ends here.
                let known = self.data.and_then(|d| d.area_known(&area)).unwrap_or(true);
                let ok = !area.is_empty() && known;
                if ok {
                    self.world.area_transition = Some((area.to_string(), waypoint.to_string()));
                }
                m.push(Value::Int(ok.into()));
            }
            // Placeables.
            151 => {
                // SetPlaceableActionResult (0x0074FC10, lib-agent-2's reading): on success, the
                // state its controller's row gives the action (SuccessN, or SuccessNa with the
                // variation) set as SetPlaceableState does; -1 changes nothing. The action under
                // way (GetPlaceableAction) is cleared either way.
                let o = m.pop_object()?;
                let action = m.pop_int()?;
                let success = m.pop_int()? != 0;
                let variation = m.pop_int()? != 0;
                let row = self.placeable_row(o, None);
                if let Some(p) = self.world.get_mut(o) {
                    p.state.remove(PLACEABLE_ACTION);
                }
                let to = row.and_then(|r| {
                    let n = [0, 3].into_iter().find(|&n| r[n] == action && action != 0)?;
                    Some(if variation { r[n + 2] } else { r[n + 1] })
                });
                if let Some(to) = to.filter(|&to| success && to != -1) {
                    self.set_placeable_state(o, to);
                }
            }
            153 => {
                // GetPlaceableBaseType (0x0065EFC0, placeables.md): placeable_types' (93) BaseType
                // at its Appearance's row, read at its template's load into a byte (so its low 8
                // bits); 0 where the row or the tables are missing (the constructor's default, not
                // read), and for anything not a placeable. "base_type" where the host gives one.
                let o = m.pop_object()?;
                let v = match self.world.get(o).filter(|_| !refused(self.world, o)) {
                    None => 0,
                    Some(p) => p.state.get("base_type").copied().unwrap_or_else(|| {
                        self.data
                            .and_then(|d| d.m2da_int(93, "BaseType", p.appearance, ""))
                            .map_or(0, |t| t & 0xFF)
                    }),
                };
                m.push(Value::Int(v));
            }
            // The plot actions control.
            796 => {
                let id = m.pop_int()?;
                let state = m.pop_int()?;
                self.plot_action_table();
                self.world.plot_actions.set_state(id, state);
            }
            797 => {
                let id = m.pop_int()?;
                m.push(Value::Int(
                    self.world.plot_actions.states.get(&id).copied().unwrap_or(0),
                ));
            }
            798 => {
                let id = m.pop_int()?;
                let count = m.pop_int()?;
                self.world.plot_actions.counts.insert(id, count);
            }
            799 => {
                let id = m.pop_int()?;
                m.push(Value::Int(
                    self.world.plot_actions.counts.get(&id).copied().unwrap_or(0),
                ));
            }
            810 => {
                let set = m.pop_int()?;
                self.plot_action_table();
                self.world.plot_actions.set_set(set);
            }
            795 => self.world.plot_actions.enabled = m.pop_int()? != 0,
            // Plots, by their files (plots.rs).
            381 => {
                // GetPlotSummary: the flag's journal text; "" for none.
                let plot = m.pop_string()?;
                let flag = m.pop_int()?;
                let journal = self.plot(&plot).and_then(|p| p.flag(flag).map(|f| f.journal));
                let text = journal
                    .filter(|&j| j != u32::MAX)
                    .and_then(|j| self.data.and_then(|d| d.string(j as i32)))
                    .unwrap_or_default();
                m.push(Value::String(Arc::from(text)));
            }
            853 => {
                // GetPlotGUID: the plot's GUID by its resref; "" for none.
                let plot = m.pop_string()?;
                let guid = self.plot(&plot).map(|p| p.guid.clone()).unwrap_or_default();
                m.push(Value::String(Arc::from(guid)));
            }
            181 => {
                // GetPlotFlagRewardId: the flag's reward (a row of the rewards table); 0 for none.
                let plot = m.pop_string()?;
                let flag = m.pop_int()?;
                let reward = self.plot(&plot).and_then(|p| p.flag(flag).map(|f| f.reward));
                m.push(Value::Int(reward.unwrap_or(0)));
            }
            // Conversations: not played yet.
            344 => m.push(Value::Int(0)),
            // GetPCSpeaker (0x00661870, DAOLib dev/script_commands/dialog.md): the creature the
            // player controls, whatever conversation runs or none; no conversation state is read,
            // so a controlled follower is answered rather than the hero.
            438 => m.push(Value::Object(crate::party::controlled(self.world))),
            440 => {
                // BeginConversation(oInitiator, oTarget, rDialogFile): asked of the host, which
                // plays the target's conversation (or the one named) and says so (dialogue.rs).
                let initiator = m.pop_object()?;
                let target = m.pop_object()?;
                let file = m.pop_string()?.to_string();
                self.log
                    .push(format!("BeginConversation {initiator} {target} {file:?}"));
                self.world.conversations.push((initiator, target, file));
                m.push(Value::Int(1));
            }
            626 => {
                // None are playing, so clearing them succeeds.
                m.pop_object()?;
                m.push(Value::Int(1));
            }
            // Locals of type resource.
            736 => {
                let o = m.pop_object()?;
                let name = m.pop_string()?;
                let r = self.world.get(o).and_then(|o| o.locals.resources.get(&*name)).cloned();
                m.push(Value::Resource(Arc::from(r.unwrap_or_default())));
            }
            737 => {
                let o = m.pop_object()?;
                let name = m.pop_string()?.to_string();
                let r = m.pop_string()?.to_string();
                if let Some(o) = self.world.get_mut(o) {
                    o.locals.resources.insert(name, r);
                }
            }
            // Locals of type location, player and item property.
            75 => {
                let o = m.pop_object()?;
                let name = m.pop_string()?;
                let l = self.world.get(o).and_then(|o| o.locals.locations.get(&*name)).copied();
                let v = self.keep_location(l.unwrap_or(Location {
                    area: OBJECT_INVALID,
                    ..Location::default()
                }));
                m.push(v);
            }
            76 => {
                let o = m.pop_object()?;
                let name = m.pop_string()?.to_string();
                let l = self.pop_location(m)?;
                if let Some(o) = self.world.get_mut(o) {
                    o.locals.locations.insert(name, l);
                }
            }
            // A player and an item property are kept as the handles given (no player or item
            // property structure is made here yet), the null handle where none was set. The exe
            // registers no implementation of 93 and 94 (DAOLib dev/script_commands.csv).
            78 | 93 => {
                let o = m.pop_object()?;
                let name = m.pop_string()?;
                let locals = self.world.get(o).map(|o| &o.locals);
                let (kept, kind) = if command == 78 {
                    (locals.and_then(|l| l.players.get(&*name)), PLAYER)
                } else {
                    (locals.and_then(|l| l.item_properties.get(&*name)), ITEM_PROPERTY)
                };
                m.push(kept.cloned().unwrap_or(Value::Engine(Engine { kind, id: 0 })));
            }
            79 | 94 => {
                let o = m.pop_object()?;
                let name = m.pop_string()?.to_string();
                let kind = if command == 79 { PLAYER } else { ITEM_PROPERTY };
                let v = m.pop()?;
                if !matches!(v, Value::Engine(e) if e.kind == kind) {
                    return Err(format!("SetLocal ({command}) given {v:?}"));
                }
                if let Some(o) = self.world.get_mut(o) {
                    let locals = &mut o.locals;
                    let map = if command == 79 {
                        &mut locals.players
                    } else {
                        &mut locals.item_properties
                    };
                    map.insert(name, v);
                }
            }
            // The data tables.
            11 => {
                let table = m.pop_int()?;
                let file = m.pop_string()?;
                let rows = self.data.and_then(|d| d.m2da_rows(table, &file));
                m.push(Value::Int(rows.unwrap_or(0)));
            }
            856 => {
                let table = m.pop_int()?;
                let index = m.pop_int()?;
                let file = m.pop_string()?;
                let id = self.data.and_then(|d| d.m2da_row_id(table, index, &file));
                m.push(Value::Int(id.unwrap_or(-1)));
            }
            841 => {
                let table = m.pop_int()?;
                let hash = m.pop_int()?;
                let row = m.pop_int()?;
                let v = self.data.and_then(|d| d.m2da_int_hashed(table, hash, row));
                m.push(Value::Int(v.unwrap_or(0)));
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

/// The arguments the object, place and space functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    // A 0 in FIELDS is no function (0 is PrintInteger).
    if command == 0 {
        return None;
    }
    if FIELDS.iter().any(|f| f.0 == command) || TEXTS.iter().any(|t| t.0 == command) {
        return Some(1);
    }
    if FIELDS.iter().any(|f| f.1 == command) {
        return Some(2);
    }
    Some(match command {
        344 | 438 => 0,                                           // DialogIsAmbient, GetPCSpeaker
        215 | 235 | 656 | 464 | 659 | 186 | 337 | 153 | 626 => 1, // IsDestroyable, ..., ClearAmbientDialogs
        797 | 799 | 810 | 795 | 853 => 1,                         // GetPlotActionState, ..., GetPlotGUID
        808 | 468 | 214 | 707 | 276 | 210 | 657 | 161 | 23 => 2,  // GetTeam, ..., SetFacingPosition
        460 | 658 | 606 | 46 | 39 | 336 | 745 | 796 | 798 => 2,   // SetLocationPosition, ..., SetPlotActionCount
        381 | 181 | 736 | 11 => 2,                                // GetPlotSummary, ..., GetM2DARows
        216 => 2,                                                 // SetDestroyable
        334 => 1,                                                 // GetAOEFlags
        335 => 2,                                                 // SetAOEFlags
        456 => 1,                                                 // IsLocationSafe
        462 | 465 | 47 => 2,                                      // SetLocationArea, ..., CheckLineOfSightVector
        75 | 78 | 93 => 2,                                        // GetLocalLocation, Player, ItemProperty
        76 | 79 | 94 => 3,                                        // SetLocalLocation, Player, ItemProperty
        360 | 22 | 24 | 440 | 737 | 856 | 841 => 3,               // UT_GetNearestObjectByTag, ..., GetHashedM2DAInt
        140 | 151 => 4,                                           // SetObjectActive, SetPlaceableActionResult
        445 => 5,                                                 // GetClusterCenter
        306 => 6,                                                 // CreateObject
        673 => 7,                                                 // GetObjectsInShape
        197 => 8,                                                 // FilterObjectsInShape
        _ => return None,
    })
}

impl Functions<'_> {
    /// `CreateObject`'s work (and the remote's spawn): the object made from its template.
    pub fn create_object(&mut self, kind: i32, template: &str, l: Location, script: &str, active: bool) -> u32 {
        let name = template.strip_suffix(".utc").or_else(|| template.strip_suffix(".utp"));
        let name = name.unwrap_or(template).to_ascii_lowercase();
        match kind_of(kind) {
            Some(k) if self.world.get(l.area).is_some() => {
                // The factory (0x006861F0) makes only a creature (type 6) and a placeable (10), and nothing when the
                // template does not load (its loaders 0x006A2900 and 0x0074BB30 answering 0): the script then gets
                // OBJECT_INVALID (objects.md, CreateObject).
                let extension = match k {
                    ObjectType::Creature => "utc",
                    ObjectType::Placeable => "utp",
                    _ => return OBJECT_INVALID,
                };
                let read = self.data.map(|d| d.object_template(&format!("{name}.{extension}")));
                if read.as_ref().is_some_and(Option::is_none) {
                    return OBJECT_INVALID;
                }
                let read = read.flatten();
                let tag = read.as_ref().map_or(name.as_str(), |t| {
                    if t.tag.is_empty() {
                        name.as_str()
                    } else {
                        t.tag.as_str()
                    }
                });
                // The factory (0x006861F0) takes only the location's x and y: its z is the
                // ground's (GroundHeight, 0x00685430).
                let mut position = l.position;
                if let Some(z) = self.data.and_then(|d| d.ground_height(position)) {
                    position[2] = z;
                }
                let id = self.world.add(k, tag, &name, l.area, position);
                // The template load's sound set (0x006C06F0): its default and its set.
                if let Some(t) = read.as_ref().filter(|_| k == ObjectType::Creature) {
                    crate::creature::load_sound_set(self.world, id, &t.sound_set);
                }
                let o = self.world.get_mut(id).expect("just added");
                o.facing = l.facing;
                o.active = active;
                if let Some(t) = read {
                    o.script = t.script;
                    o.locals = t.locals;
                    o.state.extend(t.state);
                    o.abilities.extend(t.abilities);
                    o.appearance = t.appearance;
                    if let Some(range) = t.perception_range {
                        o.creature.perception_range = range;
                    }
                    if !t.dialog.is_empty() {
                        o.strings.insert("dialog", t.dialog);
                        o.state.insert("has_conversation", 1);
                    }
                }
                if !script.is_empty() {
                    o.script = script.to_string();
                }
                if k == ObjectType::Creature && self.data.is_some() {
                    self.load_items_from_template(id, &name, true);
                }
                // Added to the area (0x006861F0 → the class's add-to-area), which queues a creature's or a placeable's
                // SPAWN on its first entry (DAOLib dev/LOAD_EVENTS.md "SPAWN at the first entry").
                self.world.add_to_area(id);
                id
            }
            _ => OBJECT_INVALID,
        }
    }
}

/// `placeable_types.RemoveWhenDead` (hash 0x1DEAA1EA, read by `CCPlaceable` 0x0074D1B0, ID 17872) for a placeable's
/// appearance: such a type is destroyed once it is dead.
pub(crate) fn removed_when_dead(data: Option<&dyn crate::game::Data>, appearance: i32) -> bool {
    data.and_then(|d| d.m2da_int(93, "RemoveWhenDead", appearance, ""))
        .unwrap_or(0)
        != 0
}

/// When a placeable whose state is being set goes, if it does (#296; DAOLib dev/PLACEABLES.md, "A dead placeable is
/// removed only by its type"): `SetPlaceableState` (`CCPlaceable::ForScript_SetPlaceableState` 0x0074F9D0) on a
/// placeable with health (+0x66C) below 1 and a type removed when dead (0x0074D1B0) destroys it (slot +0x198,
/// `CCObject::ForScript_DestroyObject` 0x00696A60): at once with its instant flag (0x0074FAB2), else through slot 52
/// (0x0074D200, ID 17873), which fades it (0x00695C00(0)) and destroys it 3000 ms on. The script command passes no flag,
/// so 3 s. INFERRED (#169): slot 52 is taken as running at the state's set; when the engine calls it (the transition's
/// end) is not read.
pub(crate) fn remove_when_dead_due(
    world: &crate::world::World,
    data: Option<&dyn crate::game::Data>,
    o: u32,
) -> Option<f64> {
    let p = world.get(o).filter(|p| p.kind == ObjectType::Placeable)?;
    (crate::properties::health_of(world, o) < 1 && removed_when_dead(data, p.appearance)).then_some(world.now + 3.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::{Op, Script};
    use crate::world::World;

    fn s(text: &str) -> Op {
        Op::Const(Value::String(Arc::from(text)))
    }

    fn int(i: i32) -> Op {
        Op::Const(Value::Int(i))
    }

    fn float(f: f32) -> Op {
        Op::Const(Value::Float(f))
    }

    fn object(o: u32) -> Op {
        Op::Const(Value::Object(o))
    }

    /// Runs the instructions for `caller` and gives what they left on the stack.
    fn run(world: &mut World, caller: u32, mut ops: Vec<Op>) -> Vec<Value> {
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        let mut functions = Functions::new(world);
        machine.run(&script, &mut functions).unwrap();
        machine.stack().to_vec()
    }

    /// Appearance 27's clip for row 648 is 4.1667 s (c_ragedemon.appr.ani), the wisps' row 1 3.3 s.
    struct AppearClips;

    impl crate::game::Data for AppearClips {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn animation_length(&self, _appearance: i32, _gender: i32, row: i32) -> Option<f32> {
            match row {
                648 => Some(4.1667),
                1 => Some(3.3),
                _ => None,
            }
        }
    }

    /// SetObjectActive (140) deactivating with no animation is SetActive(false) at once, whose ClearAllCommands(1, 1)
    /// (0x0073C930 -> 0x0073C730) ends a static command under way: a death not yet finished (a ghost's, deactivated by its
    /// own DEATH handler) raises no DEATH of the engine's; another creature's death is left, and so is the death of one in
    /// the active party, which SetActive(false) does not deactivate (0x006B5D90).
    #[test]
    fn deactivating_ends_a_death_under_way() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let ghost = world.add(ObjectType::Creature, "ghost", "g", area, [0.0; 3]);
        let other = world.add(ObjectType::Creature, "other", "o", area, [0.0; 3]);
        world.dying.push((ghost, other, 0.0));
        world.dying.push((other, ghost, 0.0));
        let ops = vec![
            int(0),
            int(0),
            int(0),
            object(ghost),
            Op::Action { command: 140, args: 4 },
            Op::Retn,
        ];
        run(&mut world, ghost, ops);
        assert!(!world.get(ghost).unwrap().active);
        assert_eq!(world.dying, [(other, ghost, 0.0)]);
        // In the active party: the death goes on.
        world.get_mut(other).unwrap().state.insert("follower_state", 1);
        let ops = vec![
            int(0),
            int(0),
            int(0),
            object(other),
            Op::Action { command: 140, args: 4 },
            Op::Retn,
        ];
        run(&mut world, other, ops);
        assert_eq!(world.dying, [(other, ghost, 0.0)]);
        // And it stays active with its commands (0x006B5D90 only clears +0x421).
        let o = world.get(other).unwrap();
        assert!(o.active && !o.deactivating);
    }

    /// SetObjectActive (140, 0x006618B0) activating a creature with an animation: the clip is handed to the host, a STATIC
    /// Wait of 80 % of its length is queued at the front (the demon's 3.33 s, the wisps' 2.64 s), and the visual effect for
    /// nVFX runs for the clip's length; a hard ClearAllCommands leaves the Wait; no animation, no Wait.
    #[test]
    fn activating_with_an_animation_queues_a_static_wait() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let wisp = world.add(ObjectType::Creature, "wisp", "w", area, [0.0; 3]);
        let demon = world.add(ObjectType::Creature, "demon", "d", area, [0.0; 3]);
        let plain = world.add(ObjectType::Creature, "plain", "p", area, [0.0; 3]);
        for c in [wisp, demon, plain] {
            world.get_mut(c).unwrap().active = false;
        }
        let rows = AppearClips;
        let set = |world: &mut World, o: u32, animation: i32, vfx: i32| {
            let ops = vec![
                int(vfx),
                int(animation),
                int(1),
                object(o),
                Op::Action { command: 140, args: 4 },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            let mut functions = Functions::new(world);
            functions.data = Some(&rows);
            machine.run(&script, &mut functions).unwrap();
        };
        set(&mut world, wisp, 1, 1533);
        set(&mut world, demon, 648, 0);
        set(&mut world, plain, 0, 0);
        assert_eq!(world.appear_clips, [(wisp, 1), (demon, 648)]);
        let wait = |world: &World, o: u32| world.get(o).unwrap().commands.front().cloned();
        let w = wait(&world, wisp).unwrap();
        assert_eq!((w.kind, w.is_static), (crate::commands::WAIT, true));
        assert!((w.floats[0] - 2.64).abs() < 1e-4);
        assert!((wait(&world, demon).unwrap().floats[0] - 3.33336).abs() < 1e-3);
        assert!(wait(&world, plain).is_none());
        assert!(world.get(wisp).unwrap().active && world.get(plain).unwrap().active);
        // The visual effect of nVFX, for the clip's length.
        let vfx = &world.get(wisp).unwrap().effects;
        assert_eq!(vfx.len(), 1);
        assert_eq!(vfx[0].ints, [1533]);
        assert!(vfx[0].ends.is_some_and(|t| (t - 3.3).abs() < 1e-4));
        // Already active: nothing more.
        set(&mut world, wisp, 1, 1533);
        assert_eq!(world.appear_clips.len(), 2);
    }

    fn area_with(world: &mut World) -> u32 {
        world.add(ObjectType::Area, "area", "area", world.module(), [0.0; 3])
    }

    /// Ground at 7 m everywhere; a safe search that finds (1, 1) within its reach, or nothing.
    struct Terrain {
        finds: bool,
    }

    impl crate::game::Data for Terrain {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn ground_height(&self, _: [f32; 3]) -> Option<f32> {
            Some(7.0)
        }
        fn safe_location(&self, _: [f32; 3], reach: f32, _: &crate::SafeProbe) -> Option<Option<[f32; 3]>> {
            assert_eq!(reach, SAFE_POSITION_REACH);
            Some(self.finds.then_some([1.0, 1.0, 7.0]))
        }
    }

    /// SetPosition(o, [x, y, z], safe) with `data` as the host.
    fn set_position(world: &mut World, data: &Terrain, o: u32, to: [f32; 3], safe: bool) {
        let ops = vec![
            int(safe.into()),
            float(to[0]),
            float(to[1]),
            float(to[2]),
            object(o),
            Op::Action { command: 22, args: 3 },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut functions = Functions::new(world);
        functions.data = Some(data);
        Machine::default().run(&script, &mut functions).unwrap();
    }

    /// A host whose ray answers by the height of its start, and keeps the points it was asked.
    struct Rays(std::cell::RefCell<Vec<([f32; 3], [f32; 3])>>);

    impl crate::game::Data for Rays {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn line_of_sight(&self, from: [f32; 3], to: [f32; 3]) -> Option<bool> {
            self.0.borrow_mut().push((from, to));
            Some(from[0] < 5.0)
        }
    }

    /// CheckLineOfSightObject (46) and CheckLineOfSightVector (47) cast eye to eye (1.8 m up) through the host's ray;
    /// the Object form is FALSE across areas, the Vector form for a caller in no area.
    #[test]
    fn line_of_sight_commands_cast_from_eye_to_eye() {
        let mut w = World::default();
        let area = area_with(&mut w);
        let other = w.add(ObjectType::Area, "o", "o", w.module(), [0.0; 3]);
        let a = w.add(ObjectType::Creature, "a", "a", area, [1.0, 2.0, 0.5]);
        let b = w.add(ObjectType::Creature, "b", "b", area, [8.0, 9.0, 0.5]);
        let far = w.add(ObjectType::Creature, "f", "f", other, [1.0, 2.0, 0.5]);
        let rays = Rays(Default::default());
        let run = |w: &mut World, caller: u32, ops: Vec<Op>| {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = caller;
            let mut f = Functions::new(w);
            f.data = Some(&rays);
            machine.run(&script, &mut f).unwrap();
            machine.stack().to_vec()
        };
        let los = |x: u32, y: u32| vec![object(y), object(x), Op::Action { command: 46, args: 2 }, Op::Retn];
        assert_eq!(run(&mut w, a, los(a, b)), [Value::Int(1)]);
        assert_eq!(
            rays.0.borrow().last().copied(),
            Some(([1.0, 2.0, 2.3], [8.0, 9.0, 2.3]))
        );
        assert_eq!(run(&mut w, a, los(b, a)), [Value::Int(0)]);
        let asked = rays.0.borrow().len();
        assert_eq!(run(&mut w, a, los(a, far)), [Value::Int(0)]);
        assert_eq!(rays.0.borrow().len(), asked);
        // The Vector form: ground points, 1.8 m added, in OBJECT_SELF's area.
        let vector = |from: [f32; 3], to: [f32; 3]| {
            let mut ops = Vec::new();
            for v in [to, from] {
                ops.extend(v.map(float));
            }
            ops.push(Op::Action { command: 47, args: 2 });
            ops.push(Op::Retn);
            ops
        };
        let r = run(&mut w, a, vector([1.0, 2.0, 0.0], [3.0, 4.0, 0.0]));
        assert_eq!(r, [Value::Int(1)]);
        let (from, to) = rays.0.borrow().last().copied().unwrap();
        assert_eq!((from[2], to[2]), (1.8, 1.8));
        assert_eq!(
            run(&mut w, a, vector([9.0, 2.0, 0.0], [3.0, 4.0, 0.0])),
            [Value::Int(0)]
        );
        // A caller in no area: FALSE, with no ray cast.
        let lost = w.add(ObjectType::Creature, "l", "l", OBJECT_INVALID, [0.0; 3]);
        let asked = rays.0.borrow().len();
        assert_eq!(
            run(&mut w, lost, vector([1.0, 2.0, 0.0], [3.0, 4.0, 0.0])),
            [Value::Int(0)]
        );
        assert_eq!(rays.0.borrow().len(), asked);
    }

    #[test]
    fn set_position_puts_a_creature_on_the_ground() {
        let mut w = World::default();
        let area = area_with(&mut w);
        let c = w.add(ObjectType::Creature, "c", "c", area, [0.0; 3]);
        let p = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
        let finds = Terrain { finds: true };
        // A plain move: the script's z of 0 is the ground's.
        set_position(&mut w, &finds, c, [5.0, 5.0, 0.0], false);
        assert_eq!(w.get(c).unwrap().position, [5.0, 5.0, 7.0]);
        // Within 0.05 m: kept as given.
        set_position(&mut w, &finds, c, [5.0, 5.0, 7.04], false);
        assert_eq!(w.get(c).unwrap().position, [5.0, 5.0, 7.04]);
        // Loading: kept as given.
        w.interface.game_mode = GM_LOADING;
        set_position(&mut w, &finds, c, [6.0, 6.0, 0.0], false);
        assert_eq!(w.get(c).unwrap().position, [6.0, 6.0, 0.0]);
        w.interface.game_mode = 0;
        // Safe: GetSafeLocation's point; none found, not moved.
        set_position(&mut w, &finds, c, [9.0, 9.0, 0.0], true);
        assert_eq!(w.get(c).unwrap().position, [1.0, 1.0, 7.0]);
        set_position(&mut w, &Terrain { finds: false }, c, [9.0, 9.0, 0.0], true);
        assert_eq!(w.get(c).unwrap().position, [1.0, 1.0, 7.0]);
        // Not a creature: as given, safe or not.
        set_position(&mut w, &finds, p, [3.0, 3.0, 0.0], true);
        assert_eq!(w.get(p).unwrap().position, [3.0, 3.0, 0.0]);
    }

    /// Ground at 7 m, a crate 2 m square about (5, 0) that a capsule inside overlaps, and a snap's search (reachable 0,
    /// 10 m) that finds the point just outside it, (6.5, 0).
    struct Crate;

    impl crate::game::Data for Crate {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn ground_height(&self, _: [f32; 3]) -> Option<f32> {
            Some(7.0)
        }
        fn capsule_overlaps(&self, feet: [f32; 3], radius: f32, _: f32, _: f32) -> Option<bool> {
            Some((feet[0] - 5.0).abs() < 1.0 + radius && feet[1].abs() < 1.0 + radius)
        }
        fn snap_location(
            &self,
            _: [f32; 3],
            reach: f32,
            toward: Option<[f32; 2]>,
            _: &crate::SafeProbe,
        ) -> Option<Option<[f32; 3]>> {
            // A walker's search is NearestFree, along the way it goes; a creature standing, GetSafeLocation.
            if toward.is_some() {
                return Some(Some([8.5, 0.0, 7.0]));
            }
            assert_eq!(reach, crate::placement::SNAP_REACH);
            Some(Some([6.5, 0.0, 7.0]))
        }
    }

    /// SetPosition's snap (0x006B1790, issue #144): a creature put inside a shape lands at the nearest safe place, one put
    /// clear of it takes the ground's z only, and in loading mode neither.
    #[test]
    fn a_creature_put_inside_a_shape_lands_at_the_nearest_safe_place() {
        let mut w = World::default();
        let area = area_with(&mut w);
        let c = w.add(ObjectType::Creature, "c", "c", area, [20.0, 20.0, 0.0]);
        let run = |w: &mut World, to: [f32; 3]| {
            let ops = vec![
                int(0),
                float(to[0]),
                float(to[1]),
                float(to[2]),
                object(c),
                Op::Action { command: 22, args: 3 },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut f = Functions::new(w);
            f.data = Some(&Crate);
            Machine::default().run(&script, &mut f).unwrap();
        };
        run(&mut w, [5.0, 0.0, 0.0]);
        assert_eq!(w.get(c).unwrap().position, [6.5, 0.0, 7.0]);
        run(&mut w, [15.0, 0.0, 0.0]);
        assert_eq!(w.get(c).unwrap().position, [15.0, 0.0, 7.0]);
        // A short move onto free ground: the mover's own controller, where it stood, never counts (0x006B1600 excludes
        // its id), so no search runs and the ground's z alone is taken.
        run(&mut w, [15.2, 0.0, 0.0]);
        assert_eq!(w.get(c).unwrap().position, [15.2, 0.0, 7.0]);
        // Another creature's controller is in the mask too: put onto it, the creature takes the search's point.
        w.add(ObjectType::Creature, "o", "o", area, [30.0, 0.0, 7.0]);
        run(&mut w, [30.1, 0.0, 0.0]);
        assert_eq!(w.get(c).unwrap().position, [6.5, 0.0, 7.0]);
        // A moving creature's search is NearestFree (0x00A630E0), a standing one's GetSafeLocation, and one held by a scene
        // (frozen) counts as standing.
        w.moving.insert(c);
        run(&mut w, [5.0, 0.0, 0.0]);
        assert_eq!(w.get(c).unwrap().position, [8.5, 0.0, 7.0]);
        w.frozen.insert(c);
        run(&mut w, [5.0, 0.0, 0.0]);
        assert_eq!(w.get(c).unwrap().position, [6.5, 0.0, 7.0]);
        w.frozen.clear();
        w.moving.clear();
        // Loading: as given.
        w.interface.game_mode = GM_LOADING;
        run(&mut w, [5.0, 0.0, 0.0]);
        assert_eq!(w.get(c).unwrap().position, [5.0, 0.0, 0.0]);
    }

    #[test]
    fn nearest_by_tag() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let me = world.add(ObjectType::Creature, "guard", "guard", area, [0.0; 3]);
        let far = world.add(ObjectType::Placeable, "guard", "guard", area, [9.0, 0.0, 0.0]);
        let near = world.add(ObjectType::Creature, "GUARD", "guard", area, [2.0, 0.0, 0.0]);
        world.add(ObjectType::Creature, "guard", "guard", world.module(), [1.0, 0.0, 0.0]);
        let ops = |include| {
            vec![
                int(include),
                s("guard"),
                object(0),
                Op::Action { command: 360, args: 3 },
            ]
        };
        assert_eq!(run(&mut world, me, ops(0)), [Value::Object(near)]);
        assert_eq!(run(&mut world, me, ops(1)), [Value::Object(me)]);
        // An inactive one is found as well (the exe's filter: inactive only fails with no tag).
        world.get_mut(near).unwrap().active = false;
        assert_eq!(run(&mut world, me, ops(0)), [Value::Object(near)]);
        world.get_mut(near).unwrap().tag = "other".into();
        assert_eq!(run(&mut world, me, ops(0)), [Value::Object(far)]);
    }

    #[test]
    fn facing_orientation_and_angles() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let a = world.add(ObjectType::Creature, "a", "a", area, [0.0; 3]);
        let b = world.add(ObjectType::Creature, "b", "b", area, [0.0, 5.0, 0.0]);
        // SetFacingObject(a, b): b is north, the engine angle 0 (the script's 180).
        run(
            &mut world,
            a,
            vec![int(1), object(b), object(a), Op::Action { command: 24, args: 3 }],
        );
        assert!(world.get(a).unwrap().facing.abs() < 1e-3);
        // GetAngleBetweenObjects: ahead. Then b moved west, to a's left when facing north.
        let angle = |world: &mut World| {
            run(
                world,
                a,
                vec![object(b), object(a), Op::Action { command: 161, args: 2 }],
            )
        };
        assert!(matches!(angle(&mut world)[..], [Value::Float(f)] if f.abs() < 1e-3 || (f - 360.0).abs() < 1e-3));
        world.get_mut(b).unwrap().position = [-5.0, 0.0, 0.0];
        assert!(matches!(angle(&mut world)[..], [Value::Float(f)] if (f - 90.0).abs() < 1e-3));
        // SetFacingPosition toward the east (270, read back as -90), and its orientation.
        run(
            &mut world,
            a,
            vec![
                float(3.0),
                float(0.0),
                float(0.0),
                object(a),
                Op::Action { command: 23, args: 2 },
            ],
        );
        assert!((world.get(a).unwrap().facing + 90.0).abs() < 1e-3);
        let o = run(&mut world, a, vec![object(a), Op::Action { command: 656, args: 1 }]);
        assert!(matches!(o[..], [Value::Float(x), Value::Float(y), _] if (x - 1.0).abs() < 1e-5 && y.abs() < 1e-5));
        // SetOrientation to the south: the engine angle 180 (the script's 0).
        run(
            &mut world,
            a,
            vec![
                float(0.0),
                float(-1.0),
                float(0.0),
                object(a),
                Op::Action { command: 657, args: 2 },
            ],
        );
        assert!((world.get(a).unwrap().facing.abs() - 180.0).abs() < 1e-3);
        // Each kept for the host to move what shows it (a once); then SetPosition(b, ...).
        assert_eq!(world.placed, [a]);
        run(
            &mut world,
            a,
            vec![
                int(1),
                float(1.0),
                float(2.0),
                float(3.0),
                object(b),
                Op::Action { command: 22, args: 3 },
            ],
        );
        assert_eq!(world.get(b).unwrap().position, [1.0, 2.0, 3.0]);
        assert_eq!(world.placed, [a, b]);
    }

    /// The exe's shape tests (0x004EB340, 0x004EB3B0, 0x004EB240): on the ground, the object's personal space added; a
    /// cone's centre strictly between its edges, or its space touching one.
    #[test]
    fn the_shapes_as_the_exe_measures_them() {
        let l = Location {
            area: 1,
            position: [0.0; 3],
            facing: 0.0,
            orientation: None,
        };
        // A sphere: z is not read, the space is added, the bound kept.
        assert!(in_shape([0.0, 5.0, 40.0], 0.0, SHAPE_SPHERE, &l, 5.0, 0.0));
        assert!(in_shape([0.0, 5.3, 0.0], 0.35, SHAPE_SPHERE, &l, 5.0, 0.0));
        assert!(!in_shape([0.0, 5.4, 0.0], 0.35, SHAPE_SPHERE, &l, 5.0, 0.0));
        // A cone along facing 0 (+y), 60 degrees wide, 10 long.
        assert!(in_shape([0.0, 10.3, 0.0], 0.35, SHAPE_CONE, &l, 60.0, 10.0));
        assert!(!in_shape([0.0, -1.0, 0.0], 0.35, SHAPE_CONE, &l, 60.0, 10.0));
        // Just outside the 30-degree edge, at 5 m: in by its space, out without one.
        let (s, c) = 32.0f32.to_radians().sin_cos();
        let beside = [5.0 * s, 5.0 * c, 0.0];
        assert!(in_shape(beside, 0.35, SHAPE_CONE, &l, 60.0, 10.0));
        assert!(!in_shape(beside, 0.0, SHAPE_CONE, &l, 60.0, 10.0));
        // At the apex: in, with a space or without (the foot on an edge is the point itself, 0 from it).
        assert!(in_shape([0.0; 3], 0.35, SHAPE_CONE, &l, 60.0, 10.0));
        assert!(in_shape([0.0; 3], 0.0, SHAPE_CONE, &l, 60.0, 10.0));
        // Behind the apex, by more than a space: out.
        assert!(!in_shape([0.0, -0.5, 0.0], 0.35, SHAPE_CONE, &l, 60.0, 10.0));
        // Wider than 180 holds nothing; the location's orientation vector turns it (along +x is the angle -90).
        assert!(!in_shape([0.0, 5.0, 0.0], 0.35, SHAPE_CONE, &l, 200.0, 10.0));
        let east = Location {
            orientation: Some([1.0, 0.0, 0.0]),
            ..l
        };
        assert!(in_shape([5.0, 0.0, 0.0], 0.0, SHAPE_CONE, &east, 60.0, 10.0));
        assert!(!in_shape([0.0, 5.0, 0.0], 0.0, SHAPE_CONE, &east, 60.0, 10.0));
        assert!(!in_shape([0.0, 5.0, 0.0], 0.0, 3, &l, 60.0, 10.0));
    }

    #[test]
    fn shapes() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let at = world.add(ObjectType::Creature, "c", "c", area, [0.0; 3]);
        let south = world.add(ObjectType::Creature, "s", "s", area, [0.0, -4.0, 0.0]);
        let north = world.add(ObjectType::Creature, "n", "n", area, [0.0, 4.0, 0.0]);
        let far = world.add(ObjectType::Creature, "f", "f", area, [0.0, -20.0, 0.0]);
        let thing = world.add(ObjectType::Placeable, "p", "p", area, [1.0, 0.0, 0.0]);
        world.set_dead_for_test(north, true);
        // Facing south: the engine angle 180.
        world.get_mut(at).unwrap().facing = 180.0;
        let shape = |shape, a, b, dead| {
            vec![
                int(dead),
                float(0.0),
                float(b),
                float(a),
                // GetLocation(OBJECT_SELF), facing 0: the south.
                object(0),
                Op::Action { command: 457, args: 1 },
                int(shape),
                int(32),
                Op::Action { command: 673, args: 7 },
            ]
        };
        let ids = |v: Vec<Value>| match &v[..] {
            [Value::Array(_, e)] => e.iter().filter_map(Value::object).collect::<Vec<_>>(),
            _ => panic!("{v:?}"),
        };
        assert_eq!(
            ids(run(&mut world, at, shape(SHAPE_SPHERE, 5.0, 0.0, 0))),
            [at, south, north]
        );
        assert_eq!(ids(run(&mut world, at, shape(SHAPE_SPHERE, 5.0, 0.0, 1))), [at, south]);
        assert_eq!(
            ids(run(&mut world, at, shape(SHAPE_CONE, 60.0, 30.0, 0))),
            [at, south, far]
        );
        assert_eq!(ids(run(&mut world, at, shape(SHAPE_CONE, 60.0, 10.0, 0))), [at, south]);
        // FilterObjectsInShape over the area's objects (GetObjectsInArea), of placeables.
        let filter = vec![
            int(0),
            float(0.0),
            float(0.0),
            float(2.0),
            object(0),
            Op::Action { command: 457, args: 1 },
            int(SHAPE_SPHERE),
            int(512),
            s(""),
            object(area),
            Op::Action { command: 707, args: 2 },
            Op::Action { command: 197, args: 8 },
        ];
        assert_eq!(ids(run(&mut world, at, filter)), [thing]);
    }

    /// DestroyObject (objects.md): never inside the script, the event delivered with the world's
    /// next events; a non-destroyable object or the hero left with its destroy pending, so a later
    /// call does nothing; the first delay wins; an area is not destroyed.
    #[test]
    fn destroy_by_its_event() {
        use crate::combat::tests::call;
        use Value::{Int as I, Object as O};
        let mut world = World::default();
        let area = area_with(&mut world);
        let a = world.add(ObjectType::Placeable, "a", "a", area, [0.0; 3]);
        let b = world.add(ObjectType::Placeable, "b", "b", area, [0.0; 3]);
        // Still valid in the script that destroyed it.
        let got = run(
            &mut world,
            a,
            vec![
                object(a),
                Op::Action { command: 206, args: 1 },
                int(0),
                object(a),
                Op::Action { command: 214, args: 2 },
            ],
        );
        assert_eq!(got, [I(1)]);
        assert_eq!(world.get(a).map(|o| o.destroy_at), Some(Some(0.0)));
        run(
            &mut world,
            b,
            vec![int(1500), object(b), Op::Action { command: 214, args: 2 }],
        );
        world.next_due();
        assert!(world.get(a).is_none());
        assert_eq!(world.destroyed, [a]);
        world.now = 1.0;
        world.next_due();
        assert!(world.get(b).is_some());
        world.now = 2.0;
        world.next_due();
        assert!(world.get(b).is_none());
        assert_eq!(world.destroyed, [a, b]);

        // Not destroyable: the event is dropped and the destroy stays pending.
        let c = world.add(ObjectType::Placeable, "c", "c", area, [0.0; 3]);
        assert_eq!(call(&mut world, c, 215, &[O(c)]), [I(1)]);
        call(&mut world, c, 216, &[O(c), I(7)]);
        assert_eq!(world.get(c).unwrap().state["destroyable"], 1);
        call(&mut world, c, 216, &[O(c), I(0)]);
        assert_eq!(call(&mut world, c, 215, &[O(c)]), [I(0)]);
        call(&mut world, c, 214, &[O(c), I(0)]);
        world.next_due();
        assert!(world.get(c).is_some());
        call(&mut world, c, 216, &[O(c), I(1)]);
        call(&mut world, c, 214, &[O(c), I(0)]);
        world.next_due();
        assert!(world.get(c).is_some());

        // The hero: destroyable by its flag, but never destroyed.
        let hero = world.hero();
        assert_eq!(call(&mut world, c, 215, &[O(hero)]), [I(1)]);
        call(&mut world, c, 214, &[O(hero), I(0)]);
        world.next_due();
        assert!(world.get(hero).is_some());

        // The first delay wins.
        let d = world.add(ObjectType::Placeable, "d", "d", area, [0.0; 3]);
        call(&mut world, d, 214, &[O(d), I(5000)]);
        call(&mut world, d, 214, &[O(d), I(0)]);
        world.next_due();
        assert!(world.get(d).is_some());
        world.now = 7.0;
        world.next_due();
        assert!(world.get(d).is_none());

        // An area, the module and the party: not destroyable, not destroyed, not set.
        for o in [area, world.module(), world.party()] {
            call(&mut world, c, 216, &[O(o), I(1)]);
            assert_eq!(call(&mut world, c, 215, &[O(o)]), [I(0)]);
            call(&mut world, c, 214, &[O(o), I(0)]);
            world.next_due();
            assert!(world.get(o).is_some_and(|x| x.destroy_at.is_none()));
        }
    }

    /// A creature destroyed takes its body bag with it.
    #[test]
    fn a_creature_destroyed_takes_its_body_bag() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let c = world.add(ObjectType::Creature, "c", "c", area, [0.0; 3]);
        let bag = world.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, [0.0; 3]);
        world.get_mut(c).unwrap().state.insert("body_bag", bag as i32);
        world.destroy(c);
        assert!(world.get(bag).is_none());
    }

    /// SetTag and GetObjectByTag (objects.md): an empty tag and an area refused, "player" kept by
    /// the hero alone; the tag compared exactly, cut at 64; the latest tagged first.
    #[test]
    fn tags_by_the_modules_index() {
        use crate::combat::tests::call;
        use Value::{Int as I, Object as O};
        let mut world = World::default();
        let area = area_with(&mut world);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        let a = world.add(ObjectType::Creature, "guard", "a", area, [0.0; 3]);
        let b = world.add(ObjectType::Creature, "guard", "b", area, [0.0; 3]);
        let tag = |t: &str| Value::String(Arc::from(t));
        // The latest made first.
        assert_eq!(call(&mut world, a, 211, &[tag("guard"), I(0)]), [O(b)]);
        assert_eq!(call(&mut world, a, 211, &[tag("guard"), I(1)]), [O(a)]);
        assert_eq!(call(&mut world, a, 211, &[tag("guard"), I(-1)]), [O(OBJECT_INVALID)]);
        assert_eq!(call(&mut world, a, 211, &[tag("GUARD"), I(0)]), [O(OBJECT_INVALID)]);
        // Retagged with its own tag: now the latest.
        call(&mut world, a, 210, &[O(a), tag("guard")]);
        assert_eq!(call(&mut world, a, 211, &[tag("guard"), I(0)]), [O(a)]);
        // An empty tag and an area: nothing.
        call(&mut world, a, 210, &[O(a), tag("")]);
        assert_eq!(world.get(a).unwrap().tag, "guard");
        call(&mut world, a, 210, &[O(area), tag("elsewhere")]);
        assert_eq!(world.get(area).unwrap().tag, "area");
        // "player" refused but for the hero; the old tag put back as the latest.
        call(&mut world, b, 210, &[O(b), tag("player")]);
        assert_eq!(world.get(b).unwrap().tag, "guard");
        assert_eq!(call(&mut world, a, 211, &[tag("guard"), I(0)]), [O(b)]);
        call(&mut world, hero, 210, &[O(hero), tag("player")]);
        assert_eq!(world.get(hero).unwrap().tag, "player");
        // Cut at 64 characters on both sides.
        let long = "x".repeat(64);
        let c = world.add(ObjectType::Placeable, &format!("{long}a"), "c", area, [0.0; 3]);
        assert_eq!(call(&mut world, a, 211, &[tag(&format!("{long}b")), I(0)]), [O(c)]);
    }

    /// GetArea, GetNameStrref and HasConversation look the object up with GetObjectById: an area
    /// or the module answers none; IsObjectValid takes an area but not the party.
    #[test]
    fn areas_are_not_objects_to_these() {
        use crate::combat::tests::call;
        use Value::{Int as I, Object as O};
        let mut world = World::default();
        let area = area_with(&mut world);
        let c = world.add(ObjectType::Creature, "c", "c", area, [0.0; 3]);
        assert_eq!(call(&mut world, c, 223, &[O(c)]), [O(area)]);
        assert_eq!(call(&mut world, c, 223, &[O(area)]), [O(OBJECT_INVALID)]);
        assert_eq!(call(&mut world, c, 838, &[O(c)]), [I(-1)]);
        assert_eq!(call(&mut world, c, 838, &[O(area)]), [I(0)]);
        assert_eq!(call(&mut world, c, 838, &[O(OBJECT_INVALID)]), [I(0)]);
        world.get_mut(area).unwrap().state.insert("has_conversation", 1);
        assert_eq!(call(&mut world, c, 444, &[O(area)]), [I(0)]);
        assert_eq!(call(&mut world, c, 206, &[O(area)]), [I(1)]);
        let (module, party) = (world.module(), world.party());
        assert_eq!(call(&mut world, c, 206, &[O(module)]), [I(1)]);
        assert_eq!(call(&mut world, c, 206, &[O(party)]), [I(0)]);
    }

    /// GetMeleeRingPosition: a creature's ring centre while the index is below its ring count,
    /// else (0, 0, 0).
    #[test]
    fn melee_ring_centres() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let c = world.add(ObjectType::Creature, "c", "c", area, [1.0, 2.0, 3.0]);
        let p = world.add(ObjectType::Placeable, "p", "p", area, [4.0, 5.0, 6.0]);
        let ring =
            |w: &mut World, o: u32, i: i32| run(w, c, vec![int(i), object(o), Op::Action { command: 606, args: 2 }]);
        let v = |x: f32, y: f32, z: f32| vec![Value::Float(x), Value::Float(y), Value::Float(z)];
        assert_eq!(ring(&mut world, c, 0), v(1.0, 2.0, 3.0));
        assert_eq!(ring(&mut world, c, 1), v(0.0, 0.0, 0.0));
        assert_eq!(ring(&mut world, c, -1), v(0.0, 0.0, 0.0));
        assert_eq!(ring(&mut world, p, 0), v(0.0, 0.0, 0.0));
    }

    /// GetPCSpeaker: the controlled creature, a conversation or none.
    #[test]
    fn the_pc_speaker_is_the_controlled_creature() {
        let mut world = World::default();
        let hero = world.hero();
        let got = run(&mut world, hero, vec![Op::Action { command: 438, args: 0 }]);
        assert_eq!(got, [Value::Object(hero)]);
    }

    /// Templates for CreateObject: a demon's.
    struct Templates;

    impl crate::game::Data for Templates {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn object_template(&self, resref: &str) -> Option<crate::game::ObjectTemplate> {
            (resref == "bhm600cr_demon.utc").then(|| {
                let mut locals = crate::world::Locals::default();
                locals.ints.insert("CREATURE_SPAWNED".into(), 0);
                crate::game::ObjectTemplate {
                    tag: "the_demon".into(),
                    script: "bhm600cr_demon".into(),
                    locals,
                    state: vec![("group", 3), ("team", 2), ("rank", 3)],
                    abilities: vec![90081, 90102],
                    perception_range: Some(30.0),
                    appearance: 27,
                    dialog: "bhm600_demon_new".into(),
                    sound_set: "ss_monster_demon_rage".into(),
                }
            })
        }
    }

    fn create(world: &mut World, area: u32, template: &str, script: &str, active: i32) -> u32 {
        let ops = vec![
            int(0),
            int(active),
            s(script),
            float(0.0),
            float(1.0),
            float(2.0),
            float(0.0),
            object(area),
            Op::Action { command: 454, args: 3 },
            Op::Const(Value::Resource(Arc::from(template))),
            int(32),
            Op::Action { command: 306, args: 6 },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = area;
        let mut functions = Functions::new(world);
        functions.data = Some(&Templates);
        machine.run(&script, &mut functions).unwrap();
        let [Value::Object(made)] = machine.stack()[..] else {
            panic!("{:?}", machine.stack())
        };
        made
    }

    #[test]
    fn create_reads_its_template_and_spawns() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let waiting = world.waiting();
        let demon = create(&mut world, area, "bhm600cr_demon.utc", "", 0);
        let o = world.get(demon).unwrap();
        assert_eq!((o.tag.as_str(), o.resref.as_str()), ("the_demon", "bhm600cr_demon"));
        assert_eq!(
            (o.script.as_str(), o.appearance, o.active),
            ("bhm600cr_demon", 27, false)
        );
        assert_eq!((o.state["group"], o.state["team"], o.state["rank"]), (3, 2, 3));
        assert!(o.abilities.contains(&90081) && o.abilities.contains(&90102));
        assert_eq!(o.creature.perception_range, 30.0);
        assert_eq!(o.locals.ints.get("CREATURE_SPAWNED"), Some(&0));
        assert_eq!(o.strings.get("dialog").map(String::as_str), Some("bhm600_demon_new"));
        assert_eq!(o.state.get("has_conversation"), Some(&1));
        // Its template's sound set, as its set and its default (0x006C06F0).
        assert_eq!(
            o.strings.get(crate::creature::SOUND_SET).map(String::as_str),
            Some("ss_monster_demon_rage")
        );
        assert_eq!(
            o.strings.get(crate::creature::DEFAULT_SOUND_SET).map(String::as_str),
            Some("ss_monster_demon_rage")
        );
        // Its EVENT_TYPE_SPAWN waits.
        assert_eq!(world.waiting(), waiting + 1);
        // An override script takes the template's place; a template that does not load makes nothing (0x006861F0).
        let other = create(&mut world, area, "bhm600cr_demon.utc", "my_script", 1);
        assert_eq!(world.get(other).unwrap().script, "my_script");
        assert_eq!(create(&mut world, area, "nobody.utc", "", 1), OBJECT_INVALID);
    }

    /// SPAWN on the first entry to an area (LOAD_EVENTS.md "SPAWN at the first entry"): a creature, placeable or trigger
    /// added gets it once, creator and target itself; the flag is set even when SPAWN is switched off, and an object
    /// restored from save data, or of another kind, gets none.
    #[test]
    fn spawn_on_the_first_entry_alone() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let c = world.add(ObjectType::Creature, "c", "c", area, [0.0; 3]);
        let waiting = world.waiting();
        world.add_to_area(c);
        world.add_to_area(c);
        assert_eq!(world.waiting(), waiting + 1);
        let spawns: Vec<_> = world
            .take_due_for_test()
            .into_iter()
            .filter(|(_, e)| e.kind == 3)
            .collect();
        assert_eq!(spawns.len(), 1);
        assert_eq!((spawns[0].1.target, spawns[0].1.creator), (c, c));
        let off = world.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
        world.get_mut(off).unwrap().disabled_events.insert(3);
        world.add_to_area(off);
        world.get_mut(off).unwrap().disabled_events.clear();
        world.add_to_area(off);
        let restored = world.add(ObjectType::Trigger, "t", "t", area, [0.0; 3]);
        world.mark_spawned(restored);
        world.add_to_area(restored);
        let item = world.add(ObjectType::Item, "i", "i", area, [0.0; 3]);
        world.add_to_area(item);
        assert!(world.take_due_for_test().iter().all(|(_, e)| e.kind != 3));
        assert_eq!(world.get(off).unwrap().state.get(crate::world::SPAWNED), Some(&1));
    }

    #[test]
    fn create_name_tag_and_resources() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let ops = vec![
            int(0),
            int(1),
            s(""),
            float(90.0),
            float(1.0),
            float(2.0),
            float(0.0),
            object(area),
            Op::Action { command: 454, args: 3 },
            Op::Const(Value::Resource(Arc::from("gen00fl_dog.utc"))),
            int(32),
            Op::Action { command: 306, args: 6 },
        ];
        let made = run(&mut world, area, ops);
        let [Value::Object(dog)] = made[..] else {
            panic!("{made:?}")
        };
        let o = world.get(dog).unwrap();
        assert_eq!(
            (o.kind, o.tag.as_str(), o.position, o.facing),
            (ObjectType::Creature, "gen00fl_dog", [1.0, 2.0, 0.0], 90.0)
        );
        run(
            &mut world,
            dog,
            vec![s("Hound"), object(0), Op::Action { command: 276, args: 2 }],
        );
        run(
            &mut world,
            dog,
            vec![s("dog"), object(0), Op::Action { command: 210, args: 2 }],
        );
        let got = run(&mut world, dog, vec![object(0), Op::Action { command: 275, args: 1 }]);
        assert_eq!(got, [Value::String(Arc::from("Hound"))]);
        assert_eq!(world.get(dog).unwrap().tag, "dog");
        let r = Op::Const(Value::Resource(Arc::from("bark.ncs")));
        run(
            &mut world,
            dog,
            vec![r, s("SCRIPT"), object(0), Op::Action { command: 737, args: 3 }],
        );
        let got = run(
            &mut world,
            dog,
            vec![s("SCRIPT"), object(0), Op::Action { command: 736, args: 2 }],
        );
        assert_eq!(got, [Value::Resource(Arc::from("bark.ncs"))]);
    }

    /// ForScript_SetPlotActionSet 0x006FDB40 and ForScript_SetPlotActionState 0x006FD150: the list is the set's actions
    /// that have a state, padded to five; a state raised puts an action in the first empty slot, lowered empties it.
    #[test]
    fn the_shown_plot_actions() {
        let mut p = PlotActions::default();
        assert!(p.enabled);
        p.load_table(|id| (1..=12).contains(&id).then_some(if id >= 9 { 2 } else { 1 }));
        p.set_state(12, 1);
        p.set_state(10, 2);
        p.set_state(3, 1);
        assert!(p.shown.is_empty() && p.updated.contains(&12) && !p.updated.contains(&10));
        p.set_set(2);
        assert_eq!(p.shown, [10, 12, 0, 0, 0]);
        assert!(p.new_set);
        p.set_state(9, 1);
        assert_eq!(p.shown, [10, 12, 9, 0, 0]);
        p.set_state(10, 0);
        assert_eq!(p.shown, [0, 12, 9, 0, 0]);
        p.set_state(11, 3);
        assert_eq!(p.shown, [11, 12, 9, 0, 0]);
        p.set_set(0);
        assert!(p.shown.is_empty());
    }

    #[test]
    fn placeables_teams_and_plot_actions() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let door = world.add(ObjectType::Placeable, "door", "door", area, [0.0; 3]);
        let c = world.add(ObjectType::Creature, "c", "c", area, [0.0; 3]);
        world.get_mut(c).unwrap().state.insert("team", 7);
        run(
            &mut world,
            door,
            vec![int(2), object(0), Op::Action { command: 287, args: 2 }],
        );
        let got = run(&mut world, door, vec![object(0), Op::Action { command: 286, args: 1 }]);
        assert_eq!(got, [Value::Int(2)]);
        let got = run(
            &mut world,
            door,
            vec![int(32), int(7), Op::Action { command: 808, args: 2 }],
        );
        assert_eq!(got, [Value::Array(OBJECTS, vec![Value::Object(c)])]);
        run(
            &mut world,
            door,
            vec![int(3), int(4), Op::Action { command: 796, args: 2 }],
        );
        let got = run(&mut world, door, vec![int(4), Op::Action { command: 797, args: 1 }]);
        assert_eq!(got, [Value::Int(3)]);
        // Hostile by groups: group 1 against the player's, 0.
        world.get_mut(c).unwrap().state.insert("group", 1);
        let hero = world.hero();
        let got = run(
            &mut world,
            c,
            vec![object(hero), object(c), Op::Action { command: 468, args: 2 }],
        );
        assert_eq!(got, [Value::Int(1)]);
    }

    /// The location a handle on a stack stands for.
    fn location_of(world: &World, v: &Value) -> Location {
        match v {
            Value::Engine(Engine { id, .. }) => match world.engine(*id) {
                Some(EngineData::Location(l)) => *l,
                d => panic!("{d:?}"),
            },
            v => panic!("{v:?}"),
        }
    }

    /// Location(area, [x, y, 0], facing).
    fn location(area: u32, x: f32, y: f32, facing: f32) -> Vec<Op> {
        vec![
            float(facing),
            float(x),
            float(y),
            float(0.0),
            object(area),
            Op::Action { command: 454, args: 3 },
        ]
    }

    #[test]
    fn locations_kept_in_locals_and_changed() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let other = world.add(ObjectType::Area, "other", "other", world.module(), [0.0; 3]);
        let c = world.add(ObjectType::Creature, "c", "c", area, [5.0, 5.0, 0.0]);
        // SetLocalLocation(c, "L", Location(area, [1, 2, 0], 90)).
        let mut ops = location(area, 1.0, 2.0, 90.0);
        ops.extend([s("L"), object(c), Op::Action { command: 76, args: 3 }]);
        run(&mut world, c, ops);
        assert_eq!(world.get(c).unwrap().locals.locations["L"].position, [1.0, 2.0, 0.0]);
        // SetLocationOrientation(SetLocationArea(GetLocalLocation(c, "L"), other), east), and a
        // local never set.
        let got = run(
            &mut world,
            c,
            vec![
                float(1.0),
                float(0.0),
                float(0.0),
                object(other),
                s("L"),
                object(c),
                Op::Action { command: 75, args: 2 },
                Op::Action { command: 462, args: 2 },
                Op::Action { command: 465, args: 2 },
                s("NONE"),
                object(c),
                Op::Action { command: 75, args: 2 },
            ],
        );
        let l = location_of(&world, &got[0]);
        assert_eq!((l.area, l.position, l.facing), (other, [1.0, 2.0, 0.0], -90.0));
        assert_eq!(location_of(&world, &got[1]).area, OBJECT_INVALID);
        // The local itself is unchanged: a location is a value.
        assert_eq!(world.get(c).unwrap().locals.locations["L"].area, area);
    }

    #[test]
    fn a_location_is_safe_where_no_creature_stands() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let c = world.add(ObjectType::Creature, "c", "c", area, [5.0, 5.0, 0.0]);
        let mut ops = Vec::new();
        for (a, x, y) in [(area, 5.2, 5.0), (area, 1.0, 2.0), (OBJECT_INVALID, 1.0, 2.0)] {
            ops.extend(location(a, x, y, 0.0));
            ops.push(Op::Action { command: 456, args: 1 });
        }
        let got = run(&mut world, c, ops.clone());
        assert_eq!(got, [Value::Int(0), Value::Int(1), Value::Int(0)]);
        // A dead one does not take the place.
        world.set_dead_for_test(c, true);
        let got = run(&mut world, c, ops);
        assert_eq!(got, [Value::Int(1), Value::Int(1), Value::Int(0)]);
    }

    #[test]
    fn players_and_item_properties_kept_in_locals() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let c = world.add(ObjectType::Creature, "c", "c", area, [0.0; 3]);
        let player = Value::Engine(Engine { kind: PLAYER, id: 9 });
        let property = Value::Engine(Engine {
            kind: ITEM_PROPERTY,
            id: 4,
        });
        let got = run(
            &mut world,
            c,
            vec![
                Op::Const(player.clone()),
                s("P"),
                object(c),
                Op::Action { command: 79, args: 3 },
                Op::Const(property.clone()),
                s("I"),
                object(c),
                Op::Action { command: 94, args: 3 },
                s("P"),
                object(c),
                Op::Action { command: 78, args: 2 },
                s("I"),
                object(c),
                Op::Action { command: 93, args: 2 },
                s("X"),
                object(c),
                Op::Action { command: 78, args: 2 },
            ],
        );
        assert_eq!(got, [player, property, Value::Engine(Engine { kind: PLAYER, id: 0 })]);
    }

    /// statecnt_door's rows: Closed_Unlocked (0) OPEN to 2 or 4, Closed_Locked (1) UNLOCK to 0,
    /// Open (2) and Open_2 (4) CLOSE to 0, Dead (3) no action.
    struct Door;

    impl crate::game::Data for Door {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
            (appearance == 1).then_some(())?;
            Some(match state {
                0 => [1, 2, 4, 0, 0, 0, 1],
                1 => [3, 0, 0, 0, 0, 0, 1],
                2 | 4 => [2, 0, 0, 0, 0, 0, 0],
                _ => [0; 7],
            })
        }
    }

    /// Appearance 404 ("Gate, Large, Closed, Destructible") is removed when dead, 1 is not.
    struct Gate;

    impl crate::game::Data for Gate {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == 93 && column == "RemoveWhenDead").then_some(i32::from(row == 404))
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// #296: the Alienage's gate, bashed to death by the ogre, goes 3 s after its dead state is set
    /// (0x0074F9D0, slot 52 0x0074D200), and its blocker with it; a living one, or a type kept when dead, stays.
    #[test]
    fn a_dead_placeable_of_a_type_removed_when_dead_goes() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let gate = world.add(ObjectType::Placeable, "gate", "cli600ip_closed_gate", area, [0.0; 3]);
        let kept = world.add(ObjectType::Placeable, "door", "genip_door", area, [0.0; 3]);
        world.get_mut(gate).unwrap().appearance = 404;
        world.get_mut(kept).unwrap().appearance = 1;
        world.now = 10.0;
        let set = |world: &mut World, o: u32, state: i32| {
            let mut f = Functions::new(world);
            f.data = Some(&Gate);
            f.set_placeable_state(o, state);
        };
        world.get_mut(gate).unwrap().state.insert("health", 150);
        set(&mut world, gate, 1);
        assert_eq!(world.get(gate).unwrap().destroy_at, None, "alive");
        world.get_mut(gate).unwrap().state.insert("health", 0);
        world.get_mut(kept).unwrap().state.insert("health", 0);
        set(&mut world, gate, 1);
        set(&mut world, kept, 1);
        assert_eq!(world.get(gate).unwrap().destroy_at, Some(13.0));
        assert_eq!(world.get(kept).unwrap().destroy_at, None, "a type kept when dead");
    }

    #[test]
    fn a_door_opens_and_closes_by_its_state_controller() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let door = world.add(ObjectType::Placeable, "door", "genip_door", area, [0.0; 3]);
        world.get_mut(door).unwrap().appearance = 1;
        world.get_mut(door).unwrap().state.insert(PLACEABLE_STATE, 0);
        let result = |world: &mut World, action: i32, success: i32, variation: i32| {
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(Value::Int(variation)),
                    Op::Const(Value::Int(success)),
                    Op::Const(Value::Int(action)),
                    Op::Const(Value::Object(door)),
                    Op::Action { command: 151, args: 4 },
                    Op::Retn,
                ],
            ));
            let mut f = Functions::new(world);
            f.data = Some(&Door);
            Machine::default().run(&script, &mut f).unwrap();
        };
        let state = |world: &World| world.get(door).unwrap().state[PLACEABLE_STATE];
        // OPEN, the variation: the other way (4); the action under way cleared.
        world.get_mut(door).unwrap().state.insert(PLACEABLE_ACTION, 1);
        result(&mut world, 1, 1, 1);
        assert_eq!(state(&world), 4);
        assert_eq!(world.get(door).unwrap().state[PLACEABLE_STATE_BEFORE], 0);
        assert!(!world.get(door).unwrap().state.contains_key(PLACEABLE_ACTION));
        // CLOSE from Open_2 back to 0; a failed OPEN changes nothing; an action the state does not
        // offer neither.
        result(&mut world, 2, 1, 0);
        assert_eq!(state(&world), 0);
        result(&mut world, 1, 0, 0);
        assert_eq!(state(&world), 0);
        result(&mut world, 3, 1, 0);
        assert_eq!(state(&world), 0);
        result(&mut world, 1, 1, 0);
        assert_eq!(state(&world), 2);
        assert!(world.get(door).unwrap().active);
        // A state with no action (Dead, 3): still drawn, no longer interactive.
        let mut f = Functions::new(&mut world);
        f.data = Some(&Door);
        f.set_placeable_state(door, 3);
        let d = world.get(door).unwrap();
        assert!(d.active);
        assert_eq!(d.state.get("interactive"), Some(&0));
    }

    /// abi_base's area for one ability (10), a circle of radius 3 (AOE_Param1).
    struct Areas;

    impl crate::game::Data for Areas {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == 1 && row == 10 && matches!(column, "AOE_Idx" | "AOE_Type")).then_some(0)
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            (table == 1 && row == 10 && column == "AOE_Param1").then_some(3.0)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    #[test]
    fn the_cluster_of_enemies_an_area_takes() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let me = world.add(ObjectType::Creature, "me", "me", area, [0.0; 3]);
        let mut add = |at: [f32; 3], group: i32| {
            let o = world.add(ObjectType::Creature, "c", "c", area, at);
            world.get_mut(o).unwrap().state.insert("group", group);
            o
        };
        add([10.0, 0.0, 0.0], 1);
        add([10.5, 1.0, 0.0], 0);
        add([11.0, 0.0, 0.0], 1);
        // Far off and out of the perception range: no cluster of its own counts.
        add([50.0, 0.0, 0.0], 1);
        let cluster = |world: &mut World, size: i32, fail: i32| {
            let mut f = Functions::new(world);
            f.data = Some(&Areas);
            f.cluster_center(me, 10, size, fail)
        };
        // Two enemies and an ally between them; no ally fails it.
        let l = cluster(&mut world, 2, 0);
        assert_eq!((l.area, l.position, l.facing), (area, [10.5, 0.0, 0.0], 0.0));
        // Three enemies wanted: none.
        assert_eq!(cluster(&mut world, 3, 0).area, OBJECT_INVALID);
        // An ally with a fail chance of 100: always refused.
        assert_eq!(cluster(&mut world, 2, 100).area, OBJECT_INVALID);
        // A placeable asks for none.
        let p = world.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Areas);
        assert_eq!(f.cluster_center(p, 10, 1, 0).area, OBJECT_INVALID);
    }

    #[test]
    fn a_visual_effects_location_and_the_traps() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let me = world.add(ObjectType::Creature, "me", "me", area, [1.0, 2.0, 0.0]);
        // ApplyEffectVisualEffect(me, me, 77, PERMANENT, 0.0, 0); then where it is, with the
        // effect GetEffects finds on it.
        run(
            &mut world,
            me,
            vec![
                int(0),
                float(0.0),
                int(3),
                int(77),
                object(me),
                object(me),
                Op::Action { command: 635, args: 6 },
            ],
        );
        let e = world.get(me).unwrap().effects[0].clone();
        let handle = Value::Engine(Engine {
            kind: EFFECT,
            id: world.keep(EngineData::Effect(e.clone())),
        });
        let at = run(
            &mut world,
            me,
            vec![Op::Const(handle), Op::Action { command: 186, args: 1 }],
        );
        let l = location_of(&world, &at[0]);
        assert_eq!((l.area, l.position), (area, [1.0, 2.0, 0.0]));
        // Not a visual effect: the default location.
        let other = Value::Engine(Engine {
            kind: EFFECT,
            id: world.keep(EngineData::Effect(crate::effects::EffectData { kind: 1013, ..e })),
        });
        let at = run(
            &mut world,
            me,
            vec![Op::Const(other), Op::Action { command: 186, args: 1 }],
        );
        assert_eq!(location_of(&world, &at[0]).area, OBJECT_INVALID);
        // The trap fields are a placeable's alone.
        let trap = world.add(ObjectType::Placeable, "t", "t", area, [0.0; 3]);
        let trigger = world.add(ObjectType::Trigger, "g", "g", area, [0.0; 3]);
        for o in [trap, trigger] {
            world.get_mut(o).unwrap().state.insert("trap_detection_difficulty", 12);
            run(
                &mut world,
                me,
                vec![int(3), object(o), Op::Action { command: 416, args: 2 }],
            );
        }
        let get = |w: &mut World, o: u32| run(w, me, vec![object(o), Op::Action { command: 411, args: 1 }]);
        assert_eq!(get(&mut world, trap), [Value::Int(12)]);
        assert_eq!(get(&mut world, trigger), [Value::Int(0)]);
        assert_eq!(world.get(trap).unwrap().state["trap_detected"], 3);
        assert!(!world.get(trigger).unwrap().state.contains_key("trap_detected"));
    }

    /// placeable_types' BaseType 220 for appearance 7.
    struct BaseTypes;

    impl crate::game::Data for BaseTypes {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == 93 && column == "BaseType" && row == 7).then_some(220)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// The placeables' getters answer a placeable alone (-1 for GetPlaceableState, else 0 or "");
    /// GetAOEFlags and SetAOEFlags an area of effect alone (DAOLib dev/script_commands/placeables.md, aoe.md).
    #[test]
    fn placeable_and_aoe_fields_by_the_objects_kind() {
        use crate::combat::tests::call;
        use Value::{Int as I, Object as O};
        let mut world = World::default();
        let area = area_with(&mut world);
        let chest = world.add(ObjectType::Placeable, "chest", "chest", area, [0.0; 3]);
        let c = world.add(ObjectType::Creature, "c", "c", area, [0.0; 3]);
        for o in [chest, c] {
            let w = world.get_mut(o).unwrap();
            w.state.insert("pick_lock_level", 30);
            w.strings.insert("key_tag", "key".into());
            w.appearance = 7;
        }
        assert_eq!(call(&mut world, c, 286, &[O(chest)]), [I(0)]);
        assert_eq!(call(&mut world, c, 286, &[O(c)]), [I(-1)]);
        assert_eq!(call(&mut world, c, 286, &[O(OBJECT_INVALID)]), [I(-1)]);
        assert_eq!(call(&mut world, c, 157, &[O(chest)]), [I(30)]);
        assert_eq!(call(&mut world, c, 157, &[O(c)]), [I(0)]);
        assert_eq!(call(&mut world, c, 156, &[O(chest)]), [Value::String("key".into())]);
        assert_eq!(call(&mut world, c, 156, &[O(c)]), [Value::String("".into())]);
        // The base type is placeable_types', not the appearance; 0 with no tables.
        assert_eq!(call(&mut world, c, 153, &[O(chest)]), [I(0)]);
        let ops = vec![object(chest), Op::Action { command: 153, args: 1 }, Op::Retn];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = Functions::new(&mut world);
        functions.data = Some(&BaseTypes);
        machine.run(&script, &mut functions).unwrap();
        assert_eq!(machine.stack(), [I(220)]);
        // SetAOEFlags on what is not an area of effect: nothing.
        call(&mut world, c, 335, &[O(chest), I(1)]);
        assert_eq!(call(&mut world, c, 334, &[O(chest)]), [I(0)]);
    }

    /// SetLocationOrientation stores an empty vector as (1, 0, 0): facing -90 (locations.md).
    #[test]
    fn an_empty_orientation_faces_minus_90() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let mut ops = vec![float(0.0), float(0.0), float(0.0)];
        ops.extend(location(area, 1.0, 1.0, 45.0));
        ops.push(Op::Action { command: 465, args: 2 });
        let got = run(&mut world, area, ops);
        assert_eq!(location_of(&world, &got[0]).facing, -90.0);
        let mut ops = vec![float(0.0), float(0.0), float(1.0)];
        ops.extend(location(area, 1.0, 1.0, 45.0));
        ops.push(Op::Action { command: 465, args: 2 });
        let got = run(&mut world, area, ops);
        // The exe reads (0, 0, 1) back as -180 through the sign of a zero; here it is 180.
        assert_eq!(location_of(&world, &got[0]).facing, 0.0);
        assert_eq!(
            crate::commands::mirror_facing(location_of(&world, &got[0]).facing),
            180.0
        );
    }

    /// Location(area, v, 0.0) is the script facing 0, south: the engine angle 180 kept; SetLocationFacing likewise.
    #[test]
    fn a_location_keeps_the_engine_angle_of_a_script_facing() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let got = run(&mut world, area, location(area, 1.0, 1.0, 0.0));
        assert_eq!(location_of(&world, &got[0]).facing, 180.0);
        let mut ops = vec![float(90.0)];
        ops.extend(location(area, 1.0, 1.0, 0.0));
        ops.push(Op::Action { command: 658, args: 2 });
        let got = run(&mut world, area, ops);
        assert_eq!(location_of(&world, &got[0]).facing, 90.0);
    }
}
