//! Script functions of objects in space and of their kinds (dev/plan.md, workstream 3): place,
//! facing and orientation, objects by tag, team, area and shape, creating and destroying them,
//! names and tags; placeables, traps and areas of effect; the plot actions control; plots'
//! summaries; conversations; locals of type resource, location, player and item property; the
//! data tables' rows.
//!
//! A facing is in degrees, clockwise from the south (script.ldf's DIRECTION_*: south 0, west 90,
//! north 180, east 270), as `GetFacing` gives it; its direction in the game's axes (z up, y
//! north) is (-sin, -cos), as the exe's VectorToAngle (0x004EE570) reads the orientation back.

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

/// script.ldf's `SHAPE_*`.
const SHAPE_SPHERE: i32 = 1;
const SHAPE_CONE: i32 = 2;

/// A placeable's or trap's int field by its getter's number (and setter's, 0 for none), its key
/// in the object's state and its default: the template's where the host gives it, else as
/// scripts set it.
const FIELDS: &[(u16, u16, &str, i32)] = &[
    (286, 287, "placeable_state", 0),
    // The use action under way (PLACEABLE_ACTION_*), which the host sets as it sends
    // EVENT_TYPE_USE.
    (152, 0, "placeable_action", 0),
    (818, 0, "treasure_rank", 0),
    (817, 0, "treasure_category", 0),
    (154, 0, "auto_remove_key", 0),
    (157, 0, "pick_lock_level", 0),
    (155, 0, "key_required", 0),
    (413, 0, "trap_disarm_difficulty", 0),
    (411, 0, "trap_detection_difficulty", 0),
    (0, 416, "trap_detected", 0),
    (334, 335, "aoe_flags", 0),
    (0, 751, "plot_giver", 0),
    (0, 234, "health", 0),
    // Whether a conversation is set on it (the template's, which the host says).
    (444, 0, "has_conversation", 0),
    // Its name's string id; -1 where the host gives none.
    (838, 0, "name_strref", -1),
];

/// A placeable's text field by its getter's number and its key in the object's `strings`.
const TEXTS: &[(u16, &str)] = &[(356, "popup_text"), (156, "key_tag")];

/// The plot actions control (plotactions.gda): which set it shows (0 hides it), whether the
/// player can use it, and each action's state and count as scripts set them.
#[derive(Clone, Debug, Default)]
pub struct PlotActions {
    pub set: i32,
    pub enabled: bool,
    pub states: HashMap<i32, i32>,
    pub counts: HashMap<i32, i32>,
}

/// A facing's direction on the ground.
fn direction(facing: f32) -> [f32; 2] {
    let (s, c) = facing.to_radians().sin_cos();
    [-s, -c]
}

/// The facing along a direction on the ground, -180 to 180 as `GetFacing` gives it.
fn facing_along(x: f32, y: f32) -> f32 {
    (-x).atan2(-y).to_degrees()
}

/// Whether a point is in a shape at a location: a sphere of radius `a`, or a cone along the
/// location's facing `a` degrees wide and `b` long.
fn in_shape(at: [f32; 3], shape: i32, l: &Location, a: f32, b: f32) -> bool {
    let d = [at[0] - l.position[0], at[1] - l.position[1], at[2] - l.position[2]];
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    match shape {
        SHAPE_SPHERE => length <= a,
        SHAPE_CONE => {
            if length > b {
                return false;
            }
            let flat = (d[0] * d[0] + d[1] * d[1]).sqrt();
            if flat < 1e-4 {
                return true;
            }
            let f = direction(l.facing);
            let cos = (f[0] * d[0] + f[1] * d[1]) / flat;
            cos >= (a * 0.5).to_radians().cos()
        }
        // SHAPE_INVALID, and the cylinder FilterObjectsInShape's comment names but script.ldf
        // gives no number for: nothing is in them.
        _ => false,
    }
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
        let mut ids = among.unwrap_or_else(|| {
            let mut ids = self.world.ids();
            ids.sort_unstable();
            ids
        });
        ids.retain(|&id| {
            self.world.get(id).is_some_and(|o| {
                o.area == l.area
                    && o.active
                    && o.kind.bit() & kind != 0
                    && !(exclude_dead && o.dead)
                    && in_shape(o.position, shape, l, a, b)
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
    fn state_of(&self, o: u32, key: &str, default: i32) -> i32 {
        self.world
            .get(o)
            .and_then(|o| o.state.get(key))
            .copied()
            .unwrap_or(default)
    }

    /// An object, place and space function by its number (one `arity` lists).
    pub(crate) fn object_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        if let Some(&(_, _, key, default)) = FIELDS.iter().find(|f| f.0 != 0 && f.0 == command) {
            let o = m.pop_object()?;
            m.push(Value::Int(self.state_of(o, key, default)));
            return Ok(());
        }
        if let Some(&(_, _, key, _)) = FIELDS.iter().find(|f| f.1 != 0 && f.1 == command) {
            let o = m.pop_object()?;
            let v = m.pop_int()?;
            if let Some(o) = self.world.get_mut(o) {
                o.state.insert(key, v);
            }
            return Ok(());
        }
        if let Some(&(_, key)) = TEXTS.iter().find(|t| t.0 == command) {
            let o = m.pop_object()?;
            let s = self.world.get(o).and_then(|o| o.strings.get(key)).cloned();
            m.push(Value::String(Arc::from(s.unwrap_or_default())));
            return Ok(());
        }
        match command {
            // Objects.
            360 => {
                // UT_GetNearestObjectByTag: of any type, in the object's area.
                let from = m.pop_object()?;
                let tag = m.pop_string()?;
                let include_self = m.pop_int()? != 0;
                let found = self.world.get(from).and_then(|f| {
                    let mut ids = self.world.ids();
                    ids.sort_unstable();
                    ids.into_iter()
                        .filter_map(|id| self.world.get(id))
                        .filter(|o| o.area == f.area && o.active && o.tag.eq_ignore_ascii_case(&tag))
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
                // The appear or disappear animation and its effect are not played; a disabled
                // object's commands are cleared, as script.ldf says.
                let o = m.pop_object()?;
                let active = m.pop_int()? != 0;
                m.pop_int()?;
                m.pop_int()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.active = active;
                    if !active {
                        o.commands.clear();
                        o.current = None;
                    }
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
                // By their groups, as GetGroupHostility.
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                let hostile = match (self.world.get(a), self.world.get(b)) {
                    (Some(a), Some(b)) => self.world.hostile(
                        a.state.get("group").copied().unwrap_or(0),
                        b.state.get("group").copied().unwrap_or(0),
                    ),
                    _ => false,
                };
                m.push(Value::Int(hostile.into()));
            }
            214 => {
                // DestroyObject: now, or after nDelay milliseconds (the world removes it when it
                // takes its next events).
                let o = m.pop_object()?;
                let delay = m.pop_int()?;
                if delay <= 0 {
                    self.world.destroy(o);
                } else {
                    let at = self.world.now + f64::from(delay) / 1000.0;
                    if let Some(o) = self.world.get_mut(o) {
                        o.destroy_at = Some(at);
                    }
                }
            }
            215 => {
                // IsDestroyable: as SetDestroyable set it; else anything but the module, an area,
                // the party and the hero.
                let o = m.pop_object()?;
                let hero = self.world.hero();
                let yes = self.world.get(o).is_some_and(|o| match o.state.get("destroyable") {
                    Some(&v) => v != 0,
                    None => {
                        o.id != hero && !matches!(o.kind, ObjectType::Module | ObjectType::Area | ObjectType::Party)
                    }
                });
                m.push(Value::Int(yes.into()));
            }
            216 => {
                // SetDestroyable: kept for IsDestroyable. DestroyObject does not read it (whether
                // the exe refuses to destroy an object so marked is not read).
                let o = m.pop_object()?;
                let v = m.pop_int()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.state.insert("destroyable", (v != 0).into());
                }
            }
            306 => {
                // CreateObject: the template's contents are not read (the host may fill them in);
                // its tag is taken to be its name, as the toolset's templates mostly have it.
                let kind = m.pop_int()?;
                let template = m.pop_string()?;
                let l = self.pop_location(m)?;
                let script = m.pop_string()?;
                let active = m.pop_int()? != 0;
                m.pop_int()?; // bNoPermDeath: pools are not kept
                let name = template.strip_suffix(".utc").or_else(|| template.strip_suffix(".utp"));
                let name = name.unwrap_or(&template).to_string();
                let made = match kind_of(kind) {
                    Some(k) if self.world.get(l.area).is_some() => {
                        let id = self.world.add(k, &name, &name, l.area, l.position);
                        let o = self.world.get_mut(id).expect("just added");
                        o.facing = l.facing;
                        o.active = active;
                        o.script = script.to_string();
                        id
                    }
                    _ => OBJECT_INVALID,
                };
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
                let o = m.pop_object()?;
                let tag = m.pop_string()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.tag = tag.to_string();
                }
            }
            235 => {
                // Deprecated_GetMaxHealth: the health the host or scripts gave it; -1 for no
                // object.
                let o = m.pop_object()?;
                let v = self.world.get(o).map_or(-1, |o| {
                    o.state
                        .get("max_health")
                        .or(o.state.get("health"))
                        .copied()
                        .unwrap_or(0)
                });
                m.push(Value::Int(v));
            }
            // Place and facing.
            22 => {
                // There is no walkmesh to find a safe position on: the position as given, which
                // script.ldf says of objects other than creatures too.
                let o = m.pop_object()?;
                let p = m.pop_vector()?;
                m.pop_int()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.position = p;
                }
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
            }
            464 => {
                let l = self.pop_location(m)?;
                let [x, y] = direction(l.facing);
                m.push_vector([x, y, 0.0]);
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
            }
            460 => {
                let mut l = self.pop_location(m)?;
                l.position = m.pop_vector()?;
                let v = self.keep_location(l);
                m.push(v);
            }
            658 => {
                let mut l = self.pop_location(m)?;
                l.facing = m.pop_float()?;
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
                // The facing along the orientation on the ground; a vertical or empty one leaves
                // the facing as it was.
                let mut l = self.pop_location(m)?;
                let [x, y, _] = m.pop_vector()?;
                if x != 0.0 || y != 0.0 {
                    l.facing = facing_along(x, y);
                }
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
                            && !o.dead
                            && o.area == l.area
                            && (o.position[0] - l.position[0]).hypot(o.position[1] - l.position[1]) < PERSONAL_SPACE
                    });
                m.push(Value::Int(safe.into()));
            }
            659 => {
                // No walkmesh to search: the location is taken as safe.
                let l = self.pop_location(m)?;
                let v = self.keep_location(l);
                m.push(v);
            }
            606 => {
                // GetMeleeRingPosition: the rings round a creature are not kept; its own position.
                let o = m.pop_object()?;
                m.pop_int()?;
                m.push_vector(self.world.get(o).map_or([0.0; 3], |o| o.position));
            }
            186 => {
                // GetVisualEffectLocation: where the object the effect is applied to is. Effects
                // applied at a location are not kept: an invalid location for those.
                let id = match m.pop()? {
                    Value::Engine(Engine { kind: EFFECT, id }) => match self.world.engine(id) {
                        Some(EngineData::Effect(e)) => e.id,
                        _ => 0,
                    },
                    v => return Err(format!("an effect wanted, {v:?} found")),
                };
                let on = self
                    .world
                    .ids()
                    .into_iter()
                    .filter_map(|o| self.world.get(o))
                    .find(|o| id != 0 && o.effects.iter().any(|e| e.id == id));
                let l = on.map_or(
                    Location {
                        area: OBJECT_INVALID,
                        ..Location::default()
                    },
                    |o| Location {
                        area: o.area,
                        position: o.position,
                        facing: o.facing,
                    },
                );
                let v = self.keep_location(l);
                m.push(v);
            }
            445 => {
                // GetClusterCenter: clusters are not sought (an ability's area is not read): an
                // invalid location, which ai_conditions_h takes as none found.
                for _ in 0..5 {
                    m.pop()?;
                }
                let v = self.keep_location(Location {
                    area: OBJECT_INVALID,
                    ..Location::default()
                });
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
                // CheckLineOfSightObject: nothing blocks sight (no walls are read): seen within an
                // area.
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                let seen = matches!((self.world.get(a), self.world.get(b)), (Some(a), Some(b)) if a.area == b.area);
                m.push(Value::Int(seen.into()));
            }
            47 => {
                // CheckLineOfSightVector: nothing blocks sight (no walls are read).
                m.pop_vector()?;
                m.pop_vector()?;
                m.push(Value::Int(1));
            }
            39 => {
                // IsInTrigger: triggers' shapes are not read; in none.
                m.pop_object()?;
                m.pop_object()?;
                m.push(Value::Int(0));
            }
            337 => {
                // Areas of effect are not objects of the world yet: none holds a creature.
                m.pop_object()?;
                m.push(Value::Array(OBJECTS, Vec::new()));
            }
            336 => {
                m.pop_object()?;
                m.pop_object()?;
                m.push(Value::Int(0));
            }
            745 => {
                // DoAreaTransition: kept for the host, which loads the area and places the party.
                let area = m.pop_string()?;
                let waypoint = m.pop_string()?;
                let ok = !area.is_empty();
                if ok {
                    self.world.area_transition = Some((area.to_string(), waypoint.to_string()));
                }
                m.push(Value::Int(ok.into()));
            }
            // Placeables.
            151 => {
                // The placeable's state machine (its placeables.gda state controller) is not read:
                // the action and its result are kept for the host.
                let o = m.pop_object()?;
                let action = m.pop_int()?;
                let success = m.pop_int()?;
                let variation = m.pop_int()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.state.insert("action_result_action", action);
                    o.state.insert("action_result_success", success);
                    o.state.insert("action_result_variation", variation);
                }
            }
            153 => {
                // Its base type: its appearance's row, which the host gives it.
                let o = m.pop_object()?;
                let v = self.state_of(o, "base_type", self.world.get(o).map_or(0, |o| o.appearance));
                m.push(Value::Int(v));
            }
            // The plot actions control.
            796 => {
                let id = m.pop_int()?;
                let state = m.pop_int()?;
                self.world.plot_actions.states.insert(id, state);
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
            810 => self.world.plot_actions.set = m.pop_int()?,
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
            438 => m.push(Value::Object(OBJECT_INVALID)),
            440 => {
                // BeginConversation(oInitiator, oTarget, rDialogFile): asked of the host, which
                // plays the target's conversation (or the one named) and says so (dialogue.rs).
                let initiator = m.pop_object()?;
                let target = m.pop_object()?;
                let file = m.pop_string()?.to_string();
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

    fn area_with(world: &mut World) -> u32 {
        world.add(ObjectType::Area, "area", "area", world.module(), [0.0; 3])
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
        world.get_mut(near).unwrap().active = false;
        assert_eq!(run(&mut world, me, ops(0)), [Value::Object(far)]);
    }

    #[test]
    fn facing_orientation_and_angles() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let a = world.add(ObjectType::Creature, "a", "a", area, [0.0; 3]);
        let b = world.add(ObjectType::Creature, "b", "b", area, [0.0, 5.0, 0.0]);
        // SetFacingObject(a, b): b is north, 180.
        run(
            &mut world,
            a,
            vec![int(1), object(b), object(a), Op::Action { command: 24, args: 3 }],
        );
        assert!((world.get(a).unwrap().facing.abs() - 180.0).abs() < 1e-3);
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
        // SetOrientation to the south: facing 0.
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
        assert!(world.get(a).unwrap().facing.abs() < 1e-3);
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
        world.get_mut(north).unwrap().dead = true;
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

    #[test]
    fn destroy_now_and_later() {
        let mut world = World::default();
        let area = area_with(&mut world);
        let a = world.add(ObjectType::Placeable, "a", "a", area, [0.0; 3]);
        let b = world.add(ObjectType::Placeable, "b", "b", area, [0.0; 3]);
        run(
            &mut world,
            a,
            vec![int(0), object(a), Op::Action { command: 214, args: 2 }],
        );
        run(
            &mut world,
            b,
            vec![int(1500), object(b), Op::Action { command: 214, args: 2 }],
        );
        assert!(world.get(a).is_none());
        assert_eq!(world.destroyed, [a]);
        world.now = 1.0;
        world.next_due();
        assert!(world.get(b).is_some());
        world.now = 2.0;
        world.next_due();
        assert!(world.get(b).is_none());
        assert_eq!(world.destroyed, [a, b]);
        // SetDestroyable overrides IsDestroyable's default either way.
        use crate::combat::tests::call;
        let c = world.add(ObjectType::Placeable, "c", "c", area, [0.0; 3]);
        let hero = world.hero();
        assert_eq!(call(&mut world, c, 215, &[Value::Object(c)]), [Value::Int(1)]);
        call(&mut world, c, 216, &[Value::Object(c), Value::Int(0)]);
        assert_eq!(call(&mut world, c, 215, &[Value::Object(c)]), [Value::Int(0)]);
        call(&mut world, c, 216, &[Value::Object(hero), Value::Int(1)]);
        assert_eq!(call(&mut world, c, 215, &[Value::Object(hero)]), [Value::Int(1)]);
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
        world.get_mut(c).unwrap().dead = true;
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
}
