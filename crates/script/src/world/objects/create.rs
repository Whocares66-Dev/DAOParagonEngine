//! An object made from its template (`CreateObject`, and the remote's spawn).

use super::shapes::kind_of;
use crate::commands::Location;
use crate::interface::GameMode;
use crate::vm::functions::Functions;
use crate::vm::value::OBJECT_INVALID;
use crate::world::ObjectType;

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
                    crate::world::creature::load_sound_set(self.world, id, &t.sound_set);
                }
                let o = self.world.get_mut(id).expect("just added");
                o.facing = l.facing;
                o.set_loaded_active(active);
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
                // AddToArea (SetLocation 0x006B6BC0) makes the physics controller (CreatePhysicsController 0x006B1ED0),
                // which outside the loading mode calls SnapToGround(1) (0x006B1790): the overlap test skipped, the
                // nearest safe place (GetSafeLocation within 10 m) always asked for, so a spot that is not safe (in
                // the void, beyond a wall) moves the creature to one that is. Read 2026-11-04; Eluvian's spawns agree.
                if k == ObjectType::Creature && self.world.interface.game_mode != GameMode::Loading {
                    let landed = self.snap_placement_forced(id, position);
                    if let Some(o) = self.world.get_mut(id) {
                        o.position = landed;
                    }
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
