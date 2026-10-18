//! A creature's properties as the engine keeps them (DAOLib dev/PROPERTIES.md, read in the exe
//! by lib-agent-2): one per row of properties.gda (table 98), an ATTRIBUTE, a DEPLETABLE or a
//! SIMPLE one, each with a base and a modifier and, a depletable, a current. Its total is
//! worked out on every read: the base, the modifier (not a simple one's) and the engine's own
//! share by the row's EngineLink (attack, defense, spellpower, health's and mana's maximum and
//! the resistances follow the attributes), clamped to the row's Min and Max. Nothing derived is
//! stored. A property never set holds its default, max(Min, 0) within Max, as the template load
//! resets every one; the scripts' spawn (sys_autoscale_h) sets the rest. Health and mana or
//! stamina regenerate natively, each 3 s out of combat and 2 s in it.

use std::collections::HashMap;
use std::sync::Arc;

use crate::functions::Functions;
use crate::world::{Object, ObjectType, World};

/// script.ldf's `PROPERTY_VALUE_*`.
pub(crate) const TOTAL: i32 = 1;
pub(crate) const BASE: i32 = 2;
pub(crate) const CURRENT: i32 = 3;
pub(crate) const MODIFIER: i32 = 4;

/// properties.gda's number among the m2da tables.
const TABLE: i32 = 98;

/// The milliseconds between two regeneration steps, out of combat and in it (`UpdateRegeneration`,
/// 0x0071B0E0).
const REGENERATE_EVERY: f32 = 3000.0;
const REGENERATE_EVERY_IN_COMBAT: f32 = 2000.0;

/// A property's kind, properties.gda's Type (the exe's four classes; no row is DERIVED).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Attribute,
    Depletable,
    Simple,
}

/// A row of properties.gda.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Row {
    pub kind: Kind,
    pub min: f32,
    pub max: f32,
    /// Which of the engine's formulas adds to its total (0 none).
    pub link: i32,
    /// A depletable's regeneration properties, out of combat and in it (0 none).
    pub regen: i32,
    pub regen_combat: i32,
}

/// properties.gda's rows by property id.
pub(crate) type Rows = HashMap<i32, Row>;

/// A property's row; where the table is not at hand (tests, a host with no data), health and
/// mana/stamina as depletables from 1 and 0, the rest attributes with no limits and no formula.
pub(crate) fn row(rows: &Rows, property: i32) -> Row {
    rows.get(&property).copied().unwrap_or(Row {
        kind: if matches!(property, 7 | 8) {
            Kind::Depletable
        } else {
            Kind::Attribute
        },
        min: if property == 7 { 1.0 } else { f32::MIN },
        max: f32::MAX,
        link: 0,
        regen: 0,
        regen_combat: 0,
    })
}

/// What a property holds before anything sets it: max(Min, 0) within Max (0x00795C10).
fn default(r: &Row) -> f32 {
    r.min.max(0.0).min(r.max)
}

/// An attribute's total less 10, not below 0 (the engine's formulas' "max0").
fn above_ten(rows: &Rows, o: &Object, attribute: i32) -> f32 {
    (get(rows, o, attribute, TOTAL) - 10.0).max(0.0)
}

/// The engine's share of a total by EngineLink (the table at 0x00C0F604): from the attributes'
/// totals, 1 STR, 2 DEX, 3 WIL, 4 MAG, 5 CUN, 6 CON.
fn engine_share(rows: &Rows, o: &Object, link: i32) -> f32 {
    let a = |id| above_ten(rows, o, id);
    let less_ten = |id| get(rows, o, id, TOTAL) - 10.0;
    match link {
        1 => a(1) * 0.5 + a(2) * 0.5, // attack
        2 => a(2),                    // defense
        4 => a(5) / 7.0,              // armour penetration
        5 => a(4),                    // spellpower
        6 => a(6) * 5.0,              // health
        7 => a(3) * 5.0,              // mana or stamina
        // The resistances: three attributes each less 10, summed and halved, not floored (the
        // signs not checked in the exe).
        8 => (less_ten(4) + less_ten(3) + less_ten(5)) * 0.5,
        9 => (less_ten(1) + less_ten(6) + less_ten(2)) * 0.5,
        _ => 0.0,
    }
}

/// A property of a value type, as `GetCreatureProperty` answers it: TOTAL base + modifier (not
/// a simple one's) + the engine's share, within Min and Max; BASE and MODIFIER as kept; CURRENT a
/// depletable's, -1 for any other kind.
pub(crate) fn get(rows: &Rows, o: &Object, property: i32, kind: i32) -> f32 {
    let r = row(rows, property);
    let stored = |k| o.properties.get(&(property, k)).copied();
    let base = stored(BASE).unwrap_or_else(|| default(&r));
    let modifier = if r.kind == Kind::Simple {
        0.0
    } else {
        stored(MODIFIER).unwrap_or(0.0)
    };
    match kind {
        BASE => base,
        MODIFIER => modifier,
        CURRENT if r.kind == Kind::Depletable => {
            let total = get(rows, o, property, TOTAL);
            stored(CURRENT)
                .unwrap_or_else(|| default(&r))
                .clamp(0.0, total.max(0.0))
        }
        CURRENT => -1.0,
        _ => (base + modifier + engine_share(rows, o, r.link)).clamp(r.min, r.max),
    }
}

/// A depletable's current kept within 0 and its total, as each of the exe's setters leaves it.
fn clamp_current(rows: &Rows, o: &mut Object, property: i32) {
    if row(rows, property).kind == Kind::Depletable
        && let Some(&current) = o.properties.get(&(property, CURRENT))
    {
        let total = get(rows, o, property, TOTAL).max(0.0);
        o.properties.insert((property, CURRENT), current.clamp(0.0, total));
    }
}

/// `SetCreatureProperty`: TOTAL and BASE set the base, CURRENT a depletable's current (within 0
/// and its total), MODIFIER the modifier; a depletable's current then within its new total.
pub(crate) fn set(rows: &Rows, o: &mut Object, property: i32, kind: i32, value: f32) {
    match kind {
        TOTAL | BASE => _ = o.properties.insert((property, BASE), value),
        MODIFIER => _ = o.properties.insert((property, MODIFIER), value),
        CURRENT if row(rows, property).kind == Kind::Depletable => {
            o.properties.insert((property, CURRENT), value);
        }
        _ => return,
    }
    clamp_current(rows, o, property);
}

/// `UpdateCreatureProperty`: adds to a current or a modifier; a base or total is not changed.
pub(crate) fn update(rows: &Rows, o: &mut Object, property: i32, kind: i32, delta: f32) {
    if matches!(kind, CURRENT | MODIFIER) {
        let v = get(rows, o, property, kind) + delta;
        set(rows, o, property, kind, v);
    }
}

/// An object's property as `GetCreatureProperty` answers it, for the host (a HUD's bars): over
/// properties.gda's rows as read so far (`World.property_rows`, read on the scripts' first use);
/// 0 for no object.
pub fn property(world: &World, object: u32, property: i32, kind: i32) -> f32 {
    let rows = world.property_rows.clone().unwrap_or_default();
    world.get(object).map_or(0.0, |o| get(&rows, o, property, kind))
}

impl Functions<'_> {
    /// properties.gda's rows, read once from the data tables and kept on the world; none where
    /// there are no tables (then `row`'s stand-ins).
    pub(crate) fn property_rows(&mut self) -> Arc<Rows> {
        if let Some(rows) = &self.world.property_rows {
            return rows.clone();
        }
        let Some(data) = self.data else {
            return Arc::default();
        };
        let mut rows = Rows::new();
        for id in 0..256 {
            let Some(kind) = data.m2da_string(TABLE, "Type", id, "") else {
                continue;
            };
            let kind = match kind.to_ascii_uppercase().as_str() {
                "DEPLETABLE" => Kind::Depletable,
                "SIMPLE" => Kind::Simple,
                _ => Kind::Attribute,
            };
            let float = |c| data.m2da_float(TABLE, c, id, "");
            let int = |c| data.m2da_int(TABLE, c, id, "").unwrap_or(0);
            rows.insert(
                id,
                Row {
                    kind,
                    min: float("Min").unwrap_or(f32::MIN),
                    max: float("Max").unwrap_or(f32::MAX),
                    link: int("EngineLink"),
                    regen: int("NonCombatEffect"),
                    regen_combat: int("CombatEffect"),
                },
            );
        }
        let rows = Arc::new(rows);
        self.world.property_rows = Some(rows.clone());
        rows
    }
}

/// The engine's regeneration (`CCCreatureStats::UpdateRegeneration`, `RegenerateAll`): each
/// living creature counts the milliseconds and, each 3 s out of combat (2 s in it), adds to each
/// depletable's current the total of its regeneration property (properties.gda's NonCombatEffect
/// or CombatEffect) within its limits. Needs properties.gda's rows (the functions' data tables):
/// with none, nothing regenerates. The host calls it each frame with the frame's seconds; it also
/// holds a frozen object's effects (`World.frozen`) still for those seconds.
pub fn regenerate(f: &mut Functions<'_>, seconds: f32) {
    let rows = f.property_rows();
    if rows.is_empty() {
        return;
    }
    let world = &mut *f.world;
    let depletables: Vec<(i32, Row)> = rows
        .iter()
        .filter(|(_, r)| r.kind == Kind::Depletable)
        .map(|(id, r)| (*id, *r))
        .collect();
    for id in world.ids() {
        let frozen = world.frozen.contains(&id);
        let Some(o) = world.get_mut(id) else { continue };
        // A frozen object (a conversation's participant) neither regenerates nor ages its effects:
        // their end times move on with the clock.
        if frozen {
            for e in &mut o.effects {
                if let Some(ends) = &mut e.ends {
                    *ends += f64::from(seconds);
                }
            }
            continue;
        }
        if o.kind != ObjectType::Creature || o.dead {
            continue;
        }
        let in_combat = o.state.get("combat_state").copied().unwrap_or(0) != 0;
        let every = if in_combat {
            REGENERATE_EVERY_IN_COMBAT
        } else {
            REGENERATE_EVERY
        };
        o.creature.regenerate_ms += seconds * 1000.0;
        while o.creature.regenerate_ms >= every {
            o.creature.regenerate_ms -= every;
            for (p, r) in &depletables {
                let by = if in_combat { r.regen_combat } else { r.regen };
                if by == 0 {
                    continue;
                }
                let step = get(&rows, o, by, TOTAL);
                let now = get(&rows, o, *p, CURRENT);
                set(&rows, o, *p, CURRENT, now + step);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Rows {
        let attribute = |link| Row {
            kind: Kind::Attribute,
            min: 0.0,
            max: 1000.0,
            link,
            regen: 0,
            regen_combat: 0,
        };
        let mut rows: Rows = (1..=6).map(|id| (id, attribute(0))).collect();
        rows.insert(9, attribute(1));
        rows.insert(10, attribute(2));
        rows.insert(
            7,
            Row {
                kind: Kind::Depletable,
                min: 1.0,
                max: 9999.0,
                link: 6,
                regen: 14,
                regen_combat: 28,
            },
        );
        rows.insert(14, attribute(0));
        rows.insert(28, attribute(0));
        rows.insert(
            15,
            Row {
                kind: Kind::Simple,
                min: 0.0,
                max: 99.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        rows
    }

    fn creature(world: &mut World) -> u32 {
        world.add(ObjectType::Creature, "c", "c", world.module(), [0.0; 3])
    }

    #[test]
    fn totals_take_the_engines_share_and_the_limits() {
        let rows = rows();
        let mut w = World::default();
        let c = creature(&mut w);
        let o = w.get_mut(c).unwrap();
        // Defaults: attributes 0, health 1 (its Min).
        assert_eq!(get(&rows, o, 1, TOTAL), 0.0);
        assert_eq!(get(&rows, o, 7, TOTAL), 1.0);
        // STR 16, DEX 14: attack 3 + 2 on its base of 60; defense 4.
        set(&rows, o, 1, BASE, 16.0);
        set(&rows, o, 2, BASE, 14.0);
        set(&rows, o, 9, BASE, 60.0);
        assert_eq!(get(&rows, o, 9, TOTAL), 65.0);
        assert_eq!(get(&rows, o, 10, TOTAL), 4.0);
        // A modifier counts; the limits hold.
        update(&rows, o, 9, MODIFIER, 10.0);
        update(&rows, o, 9, MODIFIER, 5.0);
        assert_eq!(get(&rows, o, 9, MODIFIER), 15.0);
        assert_eq!(get(&rows, o, 9, TOTAL), 80.0);
        set(&rows, o, 9, BASE, 5000.0);
        assert_eq!(get(&rows, o, 9, TOTAL), 1000.0);
        // A simple property takes no modifier and has no current.
        set(&rows, o, 15, BASE, 3.0);
        set(&rows, o, 15, MODIFIER, 7.0);
        assert_eq!(get(&rows, o, 15, TOTAL), 3.0);
        assert_eq!(get(&rows, o, 15, CURRENT), -1.0);
        // TOTAL sets the base; UpdateCreatureProperty leaves a base be.
        set(&rows, o, 1, TOTAL, 12.0);
        update(&rows, o, 1, BASE, 4.0);
        assert_eq!(get(&rows, o, 1, BASE), 12.0);
    }

    #[test]
    fn a_depletables_current_stays_within_its_total() {
        let rows = rows();
        let mut w = World::default();
        let c = creature(&mut w);
        let o = w.get_mut(c).unwrap();
        // CON 14: health's total 40 on a base of 20; filled as the scripts' AS_SetDepletable does.
        set(&rows, o, 6, BASE, 14.0);
        set(&rows, o, 7, BASE, 20.0);
        let total = get(&rows, o, 7, TOTAL);
        assert_eq!(total, 40.0);
        set(&rows, o, 7, CURRENT, total);
        update(&rows, o, 7, CURRENT, -15.0);
        assert_eq!(get(&rows, o, 7, CURRENT), 25.0);
        // Not above the total, not below 0.
        update(&rows, o, 7, CURRENT, 100.0);
        assert_eq!(get(&rows, o, 7, CURRENT), 40.0);
        update(&rows, o, 7, CURRENT, -100.0);
        assert_eq!(get(&rows, o, 7, CURRENT), 0.0);
        // A lowered total pulls the current down; a raised one leaves it.
        set(&rows, o, 7, CURRENT, 40.0);
        set(&rows, o, 6, BASE, 10.0);
        set(&rows, o, 7, BASE, 20.0);
        assert_eq!(get(&rows, o, 7, CURRENT), 20.0);
        set(&rows, o, 7, BASE, 30.0);
        assert_eq!(get(&rows, o, 7, CURRENT), 20.0);
    }

    #[test]
    fn health_regenerates_each_three_seconds_and_two_in_combat() {
        let mut w = World::default();
        w.property_rows = Some(Arc::new(rows()));
        let rows = rows();
        let regenerate = |w: &mut World, seconds| super::regenerate(&mut Functions::new(w), seconds);
        let c = creature(&mut w);
        {
            let o = w.get_mut(c).unwrap();
            set(&rows, o, 7, BASE, 50.0);
            set(&rows, o, 7, CURRENT, 10.0);
            set(&rows, o, 14, BASE, 4.0);
            set(&rows, o, 28, BASE, 1.0);
        }
        regenerate(&mut w, 2.9);
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 10.0);
        regenerate(&mut w, 0.2);
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 14.0);
        // In combat: each 2 s, by the combat rate.
        w.get_mut(c).unwrap().state.insert("combat_state", 1);
        regenerate(&mut w, 4.0);
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 16.0);
        // The dead do not.
        w.get_mut(c).unwrap().dead = true;
        regenerate(&mut w, 10.0);
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 16.0);
    }

    #[test]
    fn a_frozen_creature_neither_regenerates_nor_ages_its_effects() {
        let mut w = World::default();
        w.property_rows = Some(Arc::new(rows()));
        let rows = rows();
        let c = creature(&mut w);
        {
            let o = w.get_mut(c).unwrap();
            set(&rows, o, 7, BASE, 50.0);
            set(&rows, o, 7, CURRENT, 10.0);
            set(&rows, o, 14, BASE, 4.0);
            o.effects.push(crate::effects::EffectData {
                ends: Some(5.0),
                ..Default::default()
            });
        }
        w.frozen.insert(c);
        super::regenerate(&mut Functions::new(&mut w), 6.0);
        let o = w.get(c).unwrap();
        assert_eq!(get(&rows, o, 7, CURRENT), 10.0);
        assert_eq!(o.effects[0].ends, Some(11.0));
        w.frozen.clear();
        super::regenerate(&mut Functions::new(&mut w), 3.0);
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 14.0);
    }
}
