//! The position and orientation script commands' handlers (SetPosition, GetOrientation, SetFacingObject,
//! GetAngleBetweenObjects), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::ai::pathfinding::placement::SafeLocationAsk;
use crate::animation::sync_align;
use crate::game::combat::melee_ring;
use crate::game::commands::Location;
use crate::game::commands::script_commands;
use crate::game::effects::EFFECT;
use crate::game::effects::sync_pair;
use crate::game::party::follow;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::objects::script_commands::SAFE_POSITION_REACH;
use crate::world::objects::shapes::apply_facing;
use crate::world::placement;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    // Place and facing.
    // SetPosition (0x006554B0; DAOLib dev/PATHFINDING.md, "A. SetPosition"). Anything not a creature is put where it
    // is asked, its z as given. A creature asked for a safe position takes GetSafeLocation's
    // within 5 m (reachable, on the ground), and stays where it is if there is none. Any other
    // move of a creature ends with its body on the ground (the snap 0x006B1790: z =
    // GroundHeight, and at the nearest safe place where its capsule overlaps a shape or a creature
    // there: placement.rs), but in game mode 9 (loading) or for a move of 0.05 m or less. A party member
    // asked for a safe position onto the controlled creature's own spot takes its formation spot first
    // (0x006555F9, `place_in_party_formation`, 0x006AA440).
    pub(crate) fn set_position_command(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let mut p = m.pop_vector()?;
        let safe = m.pop_int()? != 0;
        // An area, the module or the party is found by `GetGameObjectById` (0x0065551F) but its slot 0x18 (AsCCObject,
        // 0x00655535) answers null (0x00655539): nothing, as for no object (`World::object`).
        let Some(kind) = self.game.world.object(o).map(|x| x.kind) else {
            return Ok(());
        };
        if kind == ObjectType::Creature && safe {
            // The safe form of a creature in no area does nothing (`CCObject::Area` null, 0x0065558E).
            let Some(area) = self.game.world.area(o) else {
                return Ok(());
            };
            p = follow::place_near_controlled_in_formation(&mut self.game, o, p); // 0x006555F9
            // GetSafeLocation within 5 m, reachable 1, snap 1, creatureCheck 1, from radius 0; only its answer 1 places
            // the creature, before RemoveSyncEffects (0x00655643). Without a walk grid (`None`), `GetSafeLocation`
            // answers 0 and leaves the creature unmoved.
            let grid = self.game.world.area_grids().get(area);
            let ask = SafeLocationAsk {
                min_radius: 0.0,
                max_radius: SAFE_POSITION_REACH,
                reachable: true,
                snap: true,
            };
            let probe = placement::safe_probe(self.game.world, self.game.tables, o, true);
            let Some(placement::SafeSearch::Found(spot)) =
                self.game
                    .tables
                    .get_safe_location(self.game.world, grid, p, ask, &probe)
            else {
                return Ok(());
            };
            p = spot;
            // RemoveSyncEffects (0x00655643, 0x007A0DC0) first.
            sync_pair::remove_sync_effects(&mut self.game, o);
            // Then the creature lets go of its pair: `SyncAlign::SetRate(0)` at 0x00655656 and
            // `StopPartnerRate` at 0x0065565D, before `RootMotion::Reset`.
            sync_align::set_rate(self.game.world, o, 0.0); // CALL 0x007C1690 at 0x00655656
            sync_align::stop_partner_rate(self.game.world, o); // CALL 0x007C1EA0 at 0x0065565D
            // The safe branch resets the root motion (0x00655671): a clip held is let go; the unsafe branch and
            // every other SetPosition do not.
            if let Some(c) = self.game.world.creature_mut(o) {
                c.root_motion.reset();
            }
        }
        // Both SetPosition calls pass force 0 (PUSH 0x0 at 0x00655676 and 0x0065568F; CALL 0x0065567F and
        // 0x00655698): nothing for the place it holds; else for a creature the snap (0x006B1790, placement.rs)
        // by OnPositionChanged's gate, the ground's z and the nearest safe place where the capsule would
        // overlap a shape or a creature's controller there, but in the loading mode (0x006B5F76).
        placement::set_position(self.game.world, self.game.tables, o, p, false);
        Ok(())
    }

    // GetOrientation 0x00655290: handler (DAOLib dev/script_commands)
    pub(crate) fn get_orientation(&self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        // Its +0x130 as it is (not normalized, z kept, 0x00655307); (0, 0, 0) for no object, and for an area, the
        // module or the party, which `GetGameObjectById` (0x005D5840) finds but whose slot 0x18 (AsCCObject, called at
        // 0x006552E5) answers null (0x006552E9): `World::object`.
        let v = self.placed_object(o).map_or(Vec3::ZERO, |o| o.orientation);
        m.push_vector(v);
        Ok(())
    }

    pub(crate) fn set_orientation(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        // SetOrientation 0x00655340 stores normalize(v) (0x00451A30) through `CCObject::SetOrientation` (0x006553EC),
        // for any object, active or not, at once: a vector of squared length 1e-6 or less is (1, 0, 0), east; a z is
        // kept, so a tilted or vertical one stays so.
        let v = (m.pop_vector()?).normalized();
        // An id that is no object does nothing (0x006553A0), nor does an area, the module or the party, whose slot 0x18
        // (AsCCObject, called at 0x006553A9) answers null (0x006553AD): `World::object_mut`.
        if self.game.world.object(o).is_some()
            && let Some(x) = self.game.world.place_mut(o)
        {
            x.orientation = v;
            self.game.world.after_set_location(o);
        }
        Ok(())
    }

    pub(crate) fn get_angle_between_objects(&self, m: &mut Machine) -> Result<(), String> {
        // GetAngleBetweenObjects 0x00655910: b = normalize(A - B) in 3D (0x00451A30), s = SignedAngleBetween(A's
        // orientation, b) (0x004D4D10: acos of the clamped dot, negated when the xy cross is negative), the answer
        // s + 180: the angle from A's facing to B, counterclockwise, 0 ahead (360 exactly ahead), 90 left, 180
        // behind, 270 right; either object missing is 0.0. Both are found by `GetObjectById` (0x00655959,
        // 0x0065596B), whose slot 0x18 answers null for an area, the module or the party: 0.0 for them too
        // (the `JZ`s at 0x00655978 and 0x00655980), `World::object`.
        let a = m.pop_object()?;
        let b = m.pop_object()?;
        let angle = match (self.placed_object(a), self.placed_object(b)) {
            (Some(a), Some(b)) => {
                let d = (a.position - b.position).normalized();
                // SignedAngleBetween 0x004D4D10 (core's `angle`, 0x004D4CC0 and AngleBetweenUnit 0x004D4B80), A's
                // +0x130 as it is: a tilted or short vector, or (0, 0, 0), gives another angle than its yaw. Then +
                // 180.0, the double at 0x00AF7ED8 (0x00655910).
                a.orientation.signed_angle_between(d) + 180.0
            }
            _ => 0.0,
        };
        m.push(Value::Float(angle));
        Ok(())
    }

    pub(crate) fn set_facing_position(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let p = m.pop_vector()?;
        // SetFacingPosition 0x006556B0: the 3D direction normalized (0x00451A30), so a point within 1e-3 m of the
        // object is east; then the facing apply. An area, the module or the party is found by `GetGameObjectById`
        // (0x00655713) but its slot 0x18 (AsCCObject, 0x00655725) answers null (0x00655729): nothing, as for no object
        // (`World::object`).
        if let Some(at) = self.placed_object(o).map(|o| o.position) {
            let d = (p - at).normalized();
            // SETFACINGPOSITION's call, 0x00655778.
            if apply_facing(self.game.world, self.game.tables, o, d) {
                self.game.world.after_set_location(o);
            }
        }
        Ok(())
    }

    pub(crate) fn set_facing_object(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // bInvert TRUE (the default) faces the target; FALSE turns the other way, as the
        // ballista's script (cli220ip_ballista_top) uses it for a model built backwards.
        let o = m.pop_object()?;
        let target = m.pop_object()?;
        // SETFACINGOBJECT 0x00655790 (command 24): bInvert is popped for more than 2 arguments alone (`006557de CMP
        // argc,2 / JLE`), else it stays 1, toward the target (set at 0x006557E2).
        let toward = crate::scripting::commands::machine::helpers::opt_bool(m, args, 3, true)?;
        // SetFacingObject 0x00655790, as SetFacingPosition; the same spot is east, or west when facing away (the
        // normalized 3D direction negated, 0x006558C9). Both ids must be objects: an area, the module or the party is
        // found by `GetGameObjectById` (0x0065580B, 0x0065581D) but its slot 0x18 (AsCCObject, 0x00655833 and
        // 0x0065584C) answers null, and nothing is done (`World::object`), the facer's place not reported either.
        if let (Some(at), Some(from)) = (
            self.placed_object(target).map(|t| t.position),
            self.placed_object(o).map(|o| o.position),
        ) {
            let mut d = (at - from).normalized();
            if !toward {
                d = -d;
            }
            // SETFACINGOBJECT's call, 0x006558F7.
            if apply_facing(self.game.world, self.game.tables, o, d) {
                self.game.world.after_set_location(o);
            }
        }
        Ok(())
    }

    pub(crate) fn get_melee_ring_position(&self, m: &mut Machine) -> Result<(), String> {
        // GetMeleeRingPosition (0x0066CAC0, objects.md): the centre of the creature's ring
        // nRingIndex, (0, 0, 0) for anything not a creature or an index not below its
        // ring count (compared unsigned, so a negative one too). The rings are melee_ring.rs's:
        // ring 0 the creature's own, rings 1 to 9 where its appearance has meleering1 to 9 rows. The centre is
        // the ring's stored one (its +0..+8, read at 0x0066CB54..0x0066CB61), as `UpdateMeleeRingCentre`
        // (0x006A3060) last made it ([`crate::game::combat::melee_ring::ring_centre`]).
        // Left too: the return code (0x0066CB82) is the VM's plumbing; a failed pop is the `Err` of
        // `pop_object`/`pop_int`, and `push_vector` cannot fail.
        let o = m.pop_object()?;
        let ring = m.pop_int()?;
        let v = melee_ring::ring_centre(self.game.world, o, ring).unwrap_or(Vec3::ZERO);
        m.push_vector(v);
        Ok(())
    }

    pub(crate) fn get_visual_effect_location(&self, m: &mut Machine) -> Result<(), String> {
        // GetVisualEffectLocation (0x006646B0, DAOLib dev/script_commands/
        // effect_access.md): for a visual effect (type 4) alone, by its object 0, which its
        // start makes its holder: an area gives the effect's vectors 0 and 1 as position and
        // orientation (applied at a location, 0x00664768 to 0x00664786), any other object its
        // +0x120 and +0x130 as they are and its area id +0x254 (0x006647AD to 0x006647BB), the -1 of
        // one in no area included: only an area id of 0 is refused (`TEST ESI, ESI` at 0x006647C1).
        // Anything else, an effect never applied, a holder gone, or the module or the party (slot 0x18,
        // AsCCObject, null at 0x006647AB: `World::object`): the default location (`CScriptLocation`
        // 0x007ABD00: area none, both vectors zero).
        let e = match m.pop()? {
            Value::Engine(Engine { kind: EFFECT, data: id }) => match id.as_deref() {
                Some(EngineData::Effect(e)) => e.clone(),
                _ => crate::game::effects::EffectData::default(),
            },
            v => return Err(format!("an effect wanted, {v:?} found")),
        };
        let none = Location::empty();
        let holder = e.script.objects().first().copied().unwrap_or(OBJECT_INVALID);
        let l = match self.game.world.get(holder) {
            _ if e.kind != crate::game::effects::TYPE_VISUAL_EFFECT => none, // CMP [ECX + 0x24], 4 at 0x00664745
            Some(a) if a.kind == ObjectType::Area => Location {
                area: holder,
                position: e.script.vectors().first().copied().unwrap_or_default(),
                ..Location::default()
            }
            .with_vector(e.script.vectors().get(1).copied().unwrap_or_default()),
            _ => match self.game.world.object(holder).and(self.game.world.place(holder)) {
                Some(o) if o.area != 0 => Location::of(o), // TEST ESI, ESI at 0x006647C1
                _ => none,
            },
        };
        let v = script_commands::location_value(l);
        m.push(v);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::SET_POSITION;
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
    use crate::test_support::{call_counted, world};
    use crate::world::state::object::ObjectType;

    /// `SetPosition` (0x006554B0) with `bSafePosition = TRUE` leaves the creature unmoved (and preserves root motion
    /// and sync rates) when `Data::get_safe_location` returns `None` (missing walk grid), rather than falling through
    /// to unsafe placement.
    #[test]
    fn safe_set_position_does_not_move_when_get_safe_location_returns_none() {
        let (mut w, area) = world();
        let start = Vec3::new(2.0, 2.0, 0.0);
        let target = Vec3::new(9.0, 9.0, 1.0);
        let c = w.add(ObjectType::Creature, "c", "c", area, start);
        let partner = w.add(ObjectType::Creature, "p", "p", area, Vec3::new(3.0, 2.0, 0.0));
        w.creature_mut(c).unwrap().root_motion = crate::ai::movement::root_motion::holding_a_clip();
        for (owner, other) in [(c, partner), (partner, c)] {
            let record = w.sync_align_mut(owner).unwrap().record_mut();
            record.creature = Some(other);
            record.rate = 1.0;
        }
        w.sync_align_mut(c).unwrap().partner = Some(partner);

        let safe_cells = [O(c), F(target.z), F(target.y), F(target.x), I(1)];
        call_counted(&mut w, c, SET_POSITION, &safe_cells, 3);
        assert_eq!(w.place(c).unwrap().position, start);
        assert!(w.creature(c).unwrap().root_motion.is_root_motion_clip_held());
        assert!(w.sync_rate_runs(c));
        assert!(w.sync_rate_runs(partner));

        let plain_cells = [O(c), F(target.z), F(target.y), F(target.x), I(0)];
        call_counted(&mut w, c, SET_POSITION, &plain_cells, 3);
        assert_eq!(w.place(c).unwrap().position, target);
    }
}
