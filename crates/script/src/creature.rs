//! Script functions of an object's own state (dev/plan.md, workstream 3): its group and team,
//! combat state, rank, plot flag, AI level, weapon set, interactivity, its template's gender,
//! race and packages; distances, group hostility, roaming, `RandomFloat`. Each value is the
//! template's where it has one (the host sets them), else as scripts set it, else its default.

use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::Value;

/// A state's getter and setter by their script.ldf numbers (0 for none), its key in the
/// object's state and its default.
const STATES: &[(u16, u16, &str, i32)] = &[
    (167, 0, "weapon_set", 0),
    (469, 470, "group", 0),
    (807, 806, "team", -1),
    (526, 525, "combat_state", 0),
    (677, 676, "interactive", 1),
    (183, 766, "rank", 0),
    (221, 222, "ai_level", 0),
    (217, 218, "plot", 0),
    (263, 0, "gender", 1),
    (269, 0, "race", 0),
    (317, 0, "package", 0),
    (318, 0, "package_ai", 0),
    (763, 0, "combatant", 1),
    (219, 0, "immortal", 0),
    // A humanoid is built from parts (apr_base's ModelType starting with P): the host says.
    (363, 0, "humanoid", 0),
];

impl Functions<'_> {
    /// An object-state function by its number (one `arity` lists).
    pub(crate) fn creature_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        if let Some(&(_, _, key, default)) = STATES.iter().find(|s| s.0 == command) {
            let o = m.pop_object()?;
            let v = self
                .world
                .get(o)
                .and_then(|o| o.state.get(key))
                .copied()
                .unwrap_or(default);
            m.push(Value::Int(v));
            return Ok(());
        }
        if let Some(&(_, _, key, _)) = STATES.iter().find(|s| s.1 == command) {
            let o = m.pop_object()?;
            let v = m.pop_int()?;
            if let Some(o) = self.world.get_mut(o) {
                o.state.insert(key, v);
            }
            return Ok(());
        }
        match command {
            714 => {
                // The creature the player controls: the hero, until party control is played.
                let o = m.pop_object()?;
                m.push(Value::Int((o == self.world.hero()).into()));
            }
            37 => {
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                let d = match (self.world.get(a), self.world.get(b)) {
                    (Some(a), Some(b)) if a.area == b.area => {
                        let (p, q) = (a.position, b.position);
                        ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
                    }
                    _ => -1.0,
                };
                m.push(Value::Float(d));
            }
            466 => {
                let a = m.pop_int()?;
                let b = m.pop_int()?;
                m.push(Value::Int(self.world.hostile(a, b).into()));
            }
            467 => {
                let a = m.pop_int()?;
                let b = m.pop_int()?;
                let hostile = m.pop_int()? != 0;
                self.world.set_hostile(a, b, hostile);
            }
            252 => {
                // The abilities a creature has as scripts gave them (its template's and its
                // package's are not given it yet).
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let has = self.world.get(o).is_some_and(|o| o.abilities.contains(&ability));
                m.push(Value::Int(has.into()));
            }
            726 => {
                // A modal ability (a sustained one) switched on: none is, abilities not being used yet.
                m.pop_object()?;
                m.pop_int()?;
                m.push(Value::Int(0));
            }
            253 => {
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                m.pop_int()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.abilities.insert(ability);
                }
            }
            254 => {
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.abilities.remove(&ability);
                }
            }
            401 => {
                // Items are not objects of the world yet: no slot holds one.
                m.pop_int()?;
                m.pop_object()?;
                m.pop_int()?;
                m.push(Value::Object(crate::value::OBJECT_INVALID));
            }
            767 => {
                let n = self.random_unit();
                m.push(Value::Float(n));
            }
            825 => {
                let o = m.pop_object()?;
                let r = m.pop_float()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.roam_radius = r;
                }
            }
            824 => {
                let o = m.pop_object()?;
                let l = self.pop_location(m)?;
                if let Some(o) = self.world.get_mut(o) {
                    o.roam = Some(l);
                }
            }
            826 => {
                let o = m.pop_object()?;
                let l = self.world.get(o).and_then(|o| o.roam).unwrap_or_default();
                let v = self.keep_location(l);
                m.push(v);
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

/// The arguments the object-state functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    if STATES.iter().any(|s| s.0 == command) {
        return Some(1);
    }
    if STATES.iter().any(|s| s.1 == command) {
        return Some(2);
    }
    Some(match command {
        714 | 826 => 1, // IsControlled, GetRoamLocation
        37 | 466 => 2,  // GetDistanceBetween, GetGroupHostility
        252 => 2,       // HasAbility
        253 => 3,       // AddAbility
        726 => 2,       // IsModalAbilityActive
        254 => 2,
        825 | 824 => 2, // SetRoamRadius, SetRoamLocation
        467 => 3,       // SetGroupHostility
        401 => 3,       // GetItemInEquipSlot
        767 => 0,       // RandomFloat
        _ => return None,
    })
}
