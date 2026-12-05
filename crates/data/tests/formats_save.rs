//! The oracle for paragon-formats' saved-game reader: the saves the existing save tests find read both ways, by DAOLib
//! (daolib-sys's `save::Save`, over core's `savegame::Read`) and by `paragon_formats::save`, and every value compared;
//! each `.das.met` beside a save likewise. The saves are the one PARAGON_TEST_SAVE names (`<character>/<slot>` in the
//! profile) and every `.das` under the folder PARAGON_TEST_SAVES names (a scratch copy); skipped where neither is set.
//!
//! A field of paragon-formats' that is none is compared with the value daolib-sys gives for an absent one (its view's
//! default). Where the exe's loader differs from DAOLib by design, the comparison states the exe's rule:
//! - a field whose loader asks `IsFieldUnset` is none for a slot of 0xFF bytes, where DAOLib reads the raw value
//!   (-1, 255, NaN, true, an empty string): such a none matches DAOLib's default or that raw value;
//! - the item's stack is the file's, where daolib-sys raises it to 1;
//! - the map's legend is read only with its zoom (`CCPlayer::LoadFromSavegame` 0x0069DBB0);
//! - an area of effect's absent flags are its ability's, as daolib-sys's view gives them too.

use std::fmt::Debug;
use std::path::{Path, PathBuf};

use daolib_sys::save as theirs;
use paragon_formats::save as mine;

/// The saves the existing save tests read.
fn saves() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::env::var("PARAGON_TEST_SAVE")
        .ok()
        .and_then(|n| theirs::find_save(&n))
        .into_iter()
        .collect();
    if let Some(root) = std::env::var_os("PARAGON_TEST_SAVES") {
        let mut found = Vec::new();
        walk(Path::new(&root), &mut found);
        found.sort();
        out.extend(found);
    }
    out
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out);
        } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("das")) {
            out.push(path);
        }
    }
}

/// The differences found, each the file, the field's path and both values.
struct Cmp {
    file: String,
    found: Vec<String>,
}

impl Cmp {
    /// Equal, or both print alike (a NaN on both sides).
    fn eq<T: PartialEq + Debug>(&mut self, at: &str, ours: T, dao: T) {
        if ours != dao && format!("{ours:?}") != format!("{dao:?}") {
            self.found
                .push(format!("{}: {at}: paragon-formats {ours:?}, DAOLib {dao:?}", self.file));
        }
    }

    /// A field whose loader asks IsFieldUnset: some equals DAOLib's value; none matches DAOLib's default for an absent
    /// field or the raw value it reads from an unset slot.
    fn unset<T: PartialEq + Debug>(
        &mut self,
        at: &str,
        ours: Option<T>,
        dao: T,
        default: T,
        raw_unset: impl Fn(&T) -> bool,
    ) {
        match ours {
            Some(v) => self.eq(at, v, dao),
            None if dao == default || raw_unset(&dao) => {}
            None => self
                .found
                .push(format!("{}: {at}: paragon-formats none, DAOLib {dao:?}", self.file)),
        }
    }

    fn len<A, B>(&mut self, at: &str, ours: &[A], dao: &[B]) -> bool {
        self.eq(&format!("{at}.len"), ours.len(), dao.len());
        ours.len() == dao.len()
    }
}

const NO: u32 = u32::MAX;

fn data(c: &mut Cmp, at: &str, o: &mine::effect::DataArrays, d: &theirs::DataArrays) {
    c.eq(&format!("{at}.ints"), &o.ints, &d.ints);
    c.eq(&format!("{at}.floats"), &o.floats, &d.floats);
    c.eq(&format!("{at}.bools"), &o.bools, &d.bools);
    c.eq(&format!("{at}.objects"), &o.objects, &d.objects);
    c.eq(&format!("{at}.strings"), &o.strings, &d.strings);
    c.eq(&format!("{at}.vectors"), &o.vectors, &d.vectors);
    c.eq(&format!("{at}.quaternions"), &o.quaternions, &d.quaternions);
}

fn vars(c: &mut Cmp, at: &str, o: &[mine::variables::Var], d: &[theirs::Var]) {
    use mine::variables::VarValue as M;
    use theirs::VarValue as T;
    if !c.len(at, o, d) {
        return;
    }
    for (i, (o, d)) in o.iter().zip(d).enumerate() {
        let at = format!("{at}[{i}]");
        c.eq(&format!("{at}.name"), &o.name, &d.name);
        let value = match &o.value {
            M::Int(v) => T::Int(*v),
            M::Float(v) => T::Float(*v),
            M::Text(v) => T::Text(v.clone()),
            M::Object(v) => T::Object(*v),
            M::Resource(v) => T::Resource(v.clone()),
        };
        c.eq(&format!("{at}.value"), &value, &d.value);
    }
}

fn effects(c: &mut Cmp, at: &str, o: &[mine::effect::SavedEffect], d: &[theirs::SavedEffect]) {
    if !c.len(at, o, d) {
        return;
    }
    for (i, (o, d)) in o.iter().zip(d).enumerate() {
        let at = format!("{at}[{i}]");
        c.eq(
            &format!("{at}.head"),
            (o.id, o.kind, o.duration_type, o.duration_ms, o.elapsed_ms, o.animation),
            (d.id, d.kind, d.duration_type, d.duration_ms, d.elapsed_ms, d.animation),
        );
        c.eq(&format!("{at}.priority"), o.priority(), d.priority);
        c.eq(
            &format!("{at}.creator,ability"),
            (o.creator, o.ability),
            (d.creator, d.ability),
        );
        c.unset(&format!("{at}.flags"), o.flags, d.flags, 0, |v| *v == -1);
        data(c, &format!("{at}.engine"), &o.engine, &d.engine);
        data(c, &format!("{at}.data"), &o.data, &d.data);
    }
}

fn command(c: &mut Cmp, at: &str, o: &mine::effect::SavedCommand, d: &theirs::SavedCommand) {
    c.eq(
        &format!("{at}.head"),
        (o.kind, o.is_static, o.player_issued),
        (d.kind, d.is_static, d.player_issued),
    );
    data(c, &format!("{at}.data"), &o.data, &d.data);
}

/// An object's queued commands, the command under way and its sub-actions.
type OurQueue<'a> = (
    &'a [mine::effect::SavedCommand],
    &'a Option<mine::effect::SavedCommand>,
    &'a Option<Vec<mine::effect::SavedSubaction>>,
);
type DaoQueue<'a> = (
    &'a [theirs::SavedCommand],
    &'a Option<theirs::SavedCommand>,
    &'a Option<Vec<theirs::SavedSubaction>>,
);

/// An object's queue and action queue.
fn queue(c: &mut Cmp, at: &str, o: OurQueue<'_>, d: DaoQueue<'_>) {
    if c.len(&format!("{at}.commands"), o.0, d.0) {
        for (i, (oc, dc)) in o.0.iter().zip(d.0).enumerate() {
            command(c, &format!("{at}.commands[{i}]"), oc, dc);
        }
    }
    match (o.1, d.1) {
        (Some(oc), Some(dc)) => command(c, &format!("{at}.current_command"), oc, dc),
        (oc, dc) => c.eq(&format!("{at}.current_command"), oc.is_some(), dc.is_some()),
    }
    match (o.2, d.2) {
        (Some(os), Some(ds)) => {
            if c.len(&format!("{at}.subactions"), os, ds) {
                for (i, (os, ds)) in os.iter().zip(ds).enumerate() {
                    let at = format!("{at}.subactions[{i}]");
                    c.eq(
                        &at,
                        (
                            os.kind,
                            os.flag,
                            os.interruptable,
                            os.elapsed_ms,
                            os.last_ms,
                            os.length_ms,
                            os.delay_ms,
                        ),
                        (
                            ds.kind,
                            ds.flag,
                            ds.interruptable,
                            ds.elapsed_ms,
                            ds.last_ms,
                            ds.length_ms,
                            ds.delay_ms,
                        ),
                    );
                    data(c, &format!("{at}.data"), &os.data, &ds.data);
                }
            }
        }
        (os, ds) => c.eq(&format!("{at}.subactions"), os.is_some(), ds.is_some()),
    }
}

fn items(c: &mut Cmp, at: &str, o: &[mine::item::SavedItem], d: &[theirs::SavedItem]) {
    if !c.len(at, o, d) {
        return;
    }
    for (i, (o, d)) in o.iter().zip(d).enumerate() {
        let at = format!("{at}[{i}]");
        let flag = |v: Option<bool>| v.unwrap_or(false);
        c.eq(&format!("{at}.id"), o.id.unwrap_or(0), d.id);
        c.eq(
            &format!("{at}.template"),
            o.template.clone().unwrap_or_default(),
            d.template.clone(),
        );
        c.eq(&format!("{at}.tag"), o.tag.clone().unwrap_or_default(), d.tag.clone());
        c.eq(&format!("{at}.position"), o.position.unwrap_or_default(), d.position);
        c.eq(
            &format!("{at}.costs"),
            (
                o.cost.unwrap_or(0),
                o.base_cost.unwrap_or(0),
                o.crafting_recipe.unwrap_or(0),
            ),
            (d.cost, d.base_cost, d.crafting_recipe),
        );
        // daolib-sys raises a stack under 1 to 1; the exe sets the file's (0x00758340).
        c.eq(&format!("{at}.stack"), o.stack.unwrap_or(0).max(1), d.stack);
        c.eq(&format!("{at}.ability"), o.ability.unwrap_or(0), d.ability);
        c.eq(
            &format!("{at}.properties"),
            (&o.properties, &o.powers, &o.property_effects, &o.property_vfx),
            (&d.properties, &d.powers, &d.property_effects, &d.property_vfx),
        );
        c.eq(&format!("{at}.subitems"), &o.subitems, &d.subitems);
        c.eq(
            &format!("{at}.flags"),
            (
                flag(o.droppable),
                flag(o.damaged),
                flag(o.irremovable),
                flag(o.indestructible),
                flag(o.stealable),
                flag(o.plot),
            ),
            (
                d.droppable,
                d.damaged,
                d.irremovable,
                d.indestructible,
                d.stealable,
                d.plot,
            ),
        );
        c.unset(&format!("{at}.infinite"), o.infinite, d.infinite, false, |v| *v);
        c.eq(&format!("{at}.material"), o.material.unwrap_or(0), d.material);
        vars(c, &format!("{at}.vars"), &o.vars, &d.vars);
        effects(c, &format!("{at}.effects"), &o.effects, &d.effects);
        c.unset(
            &format!("{at}.current_vfx"),
            o.current_vfx.map(Some),
            d.current_vfx,
            None,
            |v| *v == Some(-1),
        );
        c.unset(
            &format!("{at}.current_vfx_power"),
            o.current_vfx_power.map(Some),
            d.current_vfx_power,
            None,
            |v| *v == Some(-1),
        );
        c.unset(&format!("{at}.heraldry"), o.heraldry.map(Some), d.heraldry, None, |v| {
            *v == Some(255)
        });
    }
}

fn opt_items(c: &mut Cmp, at: &str, o: &Option<Vec<mine::item::SavedItem>>, d: &[theirs::SavedItem]) {
    items(c, at, o.as_deref().unwrap_or_default(), d);
}

fn stats(c: &mut Cmp, at: &str, o: &[mine::creature::Stat], d: &[theirs::Stat]) {
    if !c.len(at, o, d) {
        return;
    }
    for (i, (o, d)) in o.iter().zip(d).enumerate() {
        c.eq(
            &format!("{at}[{i}]"),
            (
                o.property,
                o.base.unwrap_or(0.0),
                o.modifier.unwrap_or(0.0),
                o.current,
                o.regen,
                o.combat_regen,
            ),
            (d.property, d.base, d.modifier, d.current, d.regen, d.combat_regen),
        );
    }
}

fn tactic_entries(c: &mut Cmp, at: &str, o: &[mine::creature::SavedTacticEntry], d: &[theirs::SavedTacticEntry]) {
    if !c.len(at, o, d) {
        return;
    }
    for (i, (o, d)) in o.iter().zip(d).enumerate() {
        c.eq(
            &format!("{at}[{i}]"),
            (
                o.target_object,
                o.condition_object,
                o.enabled,
                o.target,
                o.condition,
                o.command,
                o.command_param,
                &o.item_tag,
                &o.item_resref,
            ),
            (
                d.target_object,
                d.condition_object,
                d.enabled,
                d.target,
                d.condition,
                d.command,
                d.command_param,
                &d.item_tag,
                &d.item_resref,
            ),
        );
    }
}

/// A raw float an unset slot gives: every bit set, a NaN.
fn nan(v: &f32) -> bool {
    v.is_nan()
}

fn creature(c: &mut Cmp, at: &str, o: &mine::creature::SavedCreature, d: &theirs::SavedCreature) {
    let flag = |v: Option<bool>| v.unwrap_or(false);
    let text = |v: &Option<String>| v.clone().unwrap_or_default();
    c.eq(&format!("{at}.id"), o.id.unwrap_or(0), d.id);
    c.eq(
        &format!("{at}.template,tag"),
        (text(&o.template), text(&o.tag)),
        (d.template.clone(), d.tag.clone()),
    );
    c.eq(
        &format!("{at}.placement"),
        (
            o.position.unwrap_or_default(),
            o.orientation.unwrap_or([0.0, 0.0, 0.0, 1.0]),
        ),
        (d.position, d.orientation),
    );
    // daolib-sys widens the follower state's signed byte as unsigned.
    c.eq(
        &format!("{at}.follower_state"),
        i32::from(o.follower_state.unwrap_or(0) as i8 as u8),
        d.follower_state,
    );
    c.eq(
        &format!("{at}.event_script"),
        text(&o.event_script),
        d.event_script.clone(),
    );
    c.eq(
        &format!("{at}.name_strref"),
        o.name_strref.filter(|s| *s != NO),
        d.name_strref,
    );
    c.eq(&format!("{at}.name"), &o.name, &d.name);
    c.eq(
        &format!("{at}.flags"),
        (
            flag(o.plot_giver),
            flag(o.active),
            flag(o.immortal),
            flag(o.plot),
            flag(o.items_scaled),
            flag(o.controllable),
            flag(o.interactive),
            flag(o.trackable),
            flag(o.non_party),
            flag(o.follower_locked),
            flag(o.follower_follow),
        ),
        (
            d.plot_giver,
            d.active,
            d.immortal,
            d.plot,
            d.items_scaled,
            d.controllable,
            d.interactive,
            d.trackable,
            d.non_party,
            d.follower_locked,
            d.follower_follow,
        ),
    );
    c.eq(
        &format!("{at}.numbers"),
        (
            o.group.unwrap_or(0),
            o.team.unwrap_or(-1),
            o.race.unwrap_or(0),
            o.rank.unwrap_or(0),
            o.stealth.unwrap_or(0),
            o.can_level_up.unwrap_or(0),
            o.follower_substate.unwrap_or(0),
        ),
        (
            d.group,
            d.team,
            d.race,
            d.rank,
            d.stealth,
            d.can_level_up,
            d.follower_substate,
        ),
    );
    c.unset(&format!("{at}.importance"), o.importance, d.importance, 0, |v| *v == -1);
    match o.no_perm_death {
        Some(v) => c.eq(
            &format!("{at}.no_perm_death"),
            (v, false),
            (d.no_perm_death, d.no_perm_death_absent),
        ),
        None => c.eq(
            &format!("{at}.no_perm_death"),
            true,
            d.no_perm_death_absent || d.no_perm_death,
        ),
    }
    match o.time_since_death {
        Some(v) => c.eq(
            &format!("{at}.time_since_death"),
            (v, false),
            (d.time_since_death, d.time_since_death_absent),
        ),
        None => c.eq(
            &format!("{at}.time_since_death"),
            true,
            d.time_since_death_absent || d.time_since_death == -1,
        ),
    }
    c.eq(
        &format!("{at}.body_bag_id"),
        o.body_bag_id.filter(|v| *v != NO),
        d.body_bag_id,
    );
    c.unset(&format!("{at}.roam_radius"), o.roam_radius, d.roam_radius, 0.0, nan);
    c.unset(
        &format!("{at}.roam_center"),
        o.roam_center,
        d.roam_center,
        [0.0; 3],
        |v| v.iter().all(|x| x.is_nan()),
    );
    c.unset(
        &format!("{at}.pool_name"),
        o.pool_name.clone(),
        d.pool_name.clone(),
        String::new(),
        |_| false,
    );
    c.eq(&format!("{at}.pool_available"), o.pool_available, d.pool_available);
    c.eq(&format!("{at}.has_stats"), o.has_stats, d.has_stats);
    c.eq(
        &format!("{at}.abilities"),
        (&o.spells, &o.talents, &o.skills, &o.modal_abilities),
        (&d.spells, &d.talents, &d.skills, &d.modal_abilities),
    );
    stats(c, &format!("{at}.stats"), &o.stats, &d.stats);
    stats(c, &format!("{at}.heroic_stats"), &o.heroic_stats, &d.heroic_stats);
    stats(
        c,
        &format!("{at}.heroic_party_stats"),
        &o.heroic_party_stats,
        &d.heroic_party_stats,
    );
    if c.len(&format!("{at}.quickslots"), &o.quickslots, &d.quickslots) {
        for (i, (oq, dq)) in o.quickslots.iter().zip(&d.quickslots).enumerate() {
            c.eq(
                &format!("{at}.quickslots[{i}]"),
                (oq.ability, &oq.item_tag, &oq.template, oq.number, oq.bar),
                (dq.ability, &dq.item_tag, &dq.template, dq.number, dq.bar),
            );
        }
    }
    c.eq(
        &format!("{at}.quickbar"),
        (
            o.has_quickbar,
            o.current_quickbar.unwrap_or(0),
            flag(o.quickbar_locked),
            o.auto_level_up.unwrap_or(0),
            text(&o.module_names),
            text(&o.module_overrides),
        ),
        (
            d.has_quickbar,
            d.current_quickbar,
            d.quickbar_locked,
            d.auto_level_up,
            d.module_names.clone(),
            d.module_overrides.clone(),
        ),
    );
    let (oa, da) = (&o.appearance, &d.appearance);
    c.eq(
        &format!("{at}.appearance"),
        (
            oa.kind,
            oa.gender,
            oa.original,
            oa.gore.unwrap_or(0.0),
            flag(oa.decapitated),
            oa.heraldry.clone().unwrap_or_default(),
            text(&oa.morph_name),
        ),
        (
            da.kind,
            da.gender,
            da.original,
            da.gore,
            da.decapitated,
            da.heraldry.clone(),
            da.morph_name.clone(),
        ),
    );
    c.eq(
        &format!("{at}.equipment_set"),
        o.equipment_set.unwrap_or(0),
        d.equipment_set,
    );
    opt_items(c, &format!("{at}.equipment"), &o.equipment, &d.equipment);
    opt_items(c, &format!("{at}.backpack"), &o.backpack, &d.backpack);
    opt_items(c, &format!("{at}.plot_items"), &o.plot_items, &d.plot_items);
    c.eq(&format!("{at}.money"), o.money.unwrap_or(0), d.money);
    effects(c, &format!("{at}.effects"), &o.effects, &d.effects);
    vars(c, &format!("{at}.vars"), &o.vars, &d.vars);
    c.eq(&format!("{at}.morph"), &o.morph, &d.morph);
    c.eq(&format!("{at}.sound_set"), text(&o.sound_set), d.sound_set.clone());
    c.eq(
        &format!("{at}.class_ranks"),
        o.class_ranks.clone().unwrap_or_default(),
        d.class_ranks.clone(),
    );
    queue(
        c,
        at,
        (&o.commands, &o.current_command, &o.current_subactions),
        (&d.commands, &d.current_command, &d.current_subactions),
    );
    match (&o.tactics, &d.tactics) {
        (Some(ot), Some(dt)) => {
            c.eq(
                &format!("{at}.tactics"),
                (ot.enabled, ot.dirty, ot.preset_type, ot.preset_index, &ot.preset_list),
                (dt.enabled, dt.dirty, dt.preset_type, dt.preset_index, &dt.preset_list),
            );
            tactic_entries(c, &format!("{at}.tactics.entries"), &ot.entries, &dt.entries);
            if c.len(&format!("{at}.tactics.custom"), &ot.custom, &dt.custom) {
                for (i, (oc, dc)) in ot.custom.iter().zip(&dt.custom).enumerate() {
                    tactic_entries(c, &format!("{at}.tactics.custom[{i}]"), oc, dc);
                }
            }
        }
        (ot, dt) => c.eq(&format!("{at}.tactics"), ot.is_some(), dt.is_some()),
    }
    // daolib-sys has a portrait only where DAOLib's pitch and distance are both there, each other field 0 where absent.
    if let Some(dp) = &d.portrait {
        let op = o.portrait.unwrap_or_default();
        let pairs = [
            ("pitch", op.pitch, dp.pitch),
            ("yaw", op.yaw, dp.yaw),
            ("tint", op.tint, dp.tint),
            ("expression", op.expression, dp.expression),
            ("distance", op.distance, dp.distance),
            ("position_h", op.position_h, dp.position_h),
            ("position_v", op.position_v, dp.position_v),
        ];
        for (name, ours, dao) in pairs {
            c.unset(&format!("{at}.portrait.{name}"), ours, dao, 0.0, nan);
        }
    }
}

fn placeable(c: &mut Cmp, at: &str, o: &mine::placeable::SavedPlaceable, d: &theirs::SavedPlaceable) {
    let flag = |v: Option<bool>| v.unwrap_or(false);
    let text = |v: &Option<String>| v.clone().unwrap_or_default();
    c.eq(&format!("{at}.id"), o.id.unwrap_or(0), d.id);
    c.eq(
        &format!("{at}.strings"),
        (text(&o.template), text(&o.tag), text(&o.event_script)),
        (d.template.clone(), d.tag.clone(), d.event_script.clone()),
    );
    c.eq(
        &format!("{at}.placement"),
        (
            o.position.unwrap_or_default(),
            o.orientation.unwrap_or([0.0, 0.0, 0.0, 1.0]),
        ),
        (d.position, d.orientation),
    );
    c.eq(
        &format!("{at}.flags"),
        (
            flag(o.plot_giver),
            flag(o.useable),
            flag(o.active),
            flag(o.immortal),
            flag(o.plot),
            flag(o.trap_detected),
            flag(o.body_bag),
        ),
        (
            d.plot_giver,
            d.useable,
            d.active,
            d.immortal,
            d.plot,
            d.trap_detected,
            d.body_bag,
        ),
    );
    c.eq(
        &format!("{at}.numbers"),
        (
            o.state.unwrap_or(0),
            o.health.unwrap_or(0) as f32,
            o.max_health.unwrap_or(0) as f32,
            o.treasure_group.unwrap_or(0),
            o.rank.unwrap_or(0),
            o.team.unwrap_or(-1),
            o.pick_lock.unwrap_or(0),
        ),
        (
            d.state,
            d.health,
            d.max_health,
            d.treasure_group,
            d.rank,
            d.team,
            d.pick_lock,
        ),
    );
    c.eq(
        &format!("{at}.options"),
        (o.max_items, o.detect_check, o.disarm_check, o.interaction_radius),
        (d.max_items, d.detect_check, d.disarm_check, d.interaction_radius),
    );
    c.eq(
        &format!("{at}.name_strref"),
        o.name_strref.filter(|s| *s != NO),
        d.name_strref,
    );
    c.eq(
        &format!("{at}.lootable"),
        (o.lootable_object.filter(|v| *v != NO), o.lootable_appearance),
        (d.lootable_object, d.lootable_appearance),
    );
    items(c, &format!("{at}.items"), &o.items, &d.items);
    effects(c, &format!("{at}.effects"), &o.effects, &d.effects);
    vars(c, &format!("{at}.vars"), &o.vars, &d.vars);
    queue(
        c,
        at,
        (&o.commands, &o.current_command, &o.current_subactions),
        (&d.commands, &d.current_command, &d.current_subactions),
    );
}

fn sounds(c: &mut Cmp, at: &str, o: &[mine::area::SavedSound], d: &[theirs::SavedSound]) {
    if !c.len(at, o, d) {
        return;
    }
    for (i, (o, d)) in o.iter().zip(d).enumerate() {
        c.eq(
            &format!("{at}[{i}]"),
            (
                o.id,
                &o.tag,
                &o.event,
                o.position,
                o.orientation,
                o.active,
                o.volume,
                o.pitch,
                o.fade_in_ms,
                o.fade_out_ms,
                o.max_distance_mult,
                (o.cone_inside, o.cone_outside, o.cone_volume, o.priority, o.occludable),
            ),
            (
                d.id,
                &d.tag,
                &d.event,
                d.position,
                d.orientation,
                d.active,
                d.volume,
                d.pitch,
                d.fade_in_ms,
                d.fade_out_ms,
                d.max_distance_mult,
                (d.cone_inside, d.cone_outside, d.cone_volume, d.priority, d.occludable),
            ),
        );
    }
}

/// The class `CCTrigger::Create` (0x0067A690) makes for a type: 0 to 5 as they are, any other (and an absent one,
/// 0x00687B9D) a plain trigger.
fn trigger_class(t: Option<i32>) -> i32 {
    t.filter(|t| (0..=5).contains(t)).unwrap_or(0)
}

fn area(c: &mut Cmp, at: &str, o: &mine::area::SavedArea, d: &theirs::SavedArea) {
    c.eq(&format!("{at}.id"), o.id, d.id);
    if c.len(&format!("{at}.placeables"), &o.placeables, &d.placeables) {
        for (i, (op, dp)) in o.placeables.iter().zip(&d.placeables).enumerate() {
            placeable(c, &format!("{at}.placeables[{i}]"), op, dp);
        }
    }
    if c.len(&format!("{at}.creatures"), &o.creatures, &d.creatures) {
        for (i, (oc, dc)) in o.creatures.iter().zip(&d.creatures).enumerate() {
            creature(c, &format!("{at}.creatures[{i}]"), oc, dc);
        }
    }
    if c.len(&format!("{at}.triggers"), &o.triggers, &d.triggers) {
        for (i, (ot, dt)) in o.triggers.iter().zip(&d.triggers).enumerate() {
            let at = format!("{at}.triggers[{i}]");
            let text = |v: &Option<String>| v.clone().unwrap_or_default();
            c.eq(
                &format!("{at}.head"),
                (
                    ot.id.unwrap_or(0),
                    &ot.kind,
                    text(&ot.template),
                    text(&ot.tag),
                    ot.active.unwrap_or(false),
                    text(&ot.event_script),
                ),
                (
                    dt.id,
                    &dt.kind,
                    dt.template.clone(),
                    dt.tag.clone(),
                    dt.active,
                    dt.event_script.clone(),
                ),
            );
            c.eq(
                &format!("{at}.placement"),
                (
                    ot.position.unwrap_or_default(),
                    ot.orientation.unwrap_or([0.0, 0.0, 0.0, 1.0]),
                ),
                (dt.position, dt.orientation),
            );
            c.eq(&format!("{at}.geometry"), &ot.geometry, &dt.geometry);
            vars(c, &format!("{at}.vars"), &ot.vars, &dt.vars);
            queue(
                c,
                &at,
                (&ot.commands, &ot.current_command, &ot.current_subactions),
                (&dt.commands, &dt.current_command, &dt.current_subactions),
            );
            c.eq(&format!("{at}.reverb"), &ot.reverb, &dt.reverb);
            sounds(c, &format!("{at}.sounds"), &ot.sounds, &dt.sounds);
            let music = ot.music.map(|m| {
                (
                    m.enter_state.unwrap_or(0),
                    m.exit_state.unwrap_or(0),
                    m.enter_delay_s.unwrap_or(0.0),
                    m.exit_delay_s.unwrap_or(0.0),
                )
            });
            c.eq(
                &format!("{at}.music"),
                music,
                dt.music
                    .map(|m| (m.enter_state, m.exit_state, m.enter_delay_s, m.exit_delay_s)),
            );
            c.eq(
                &format!("{at}.trigger_type"),
                trigger_class(ot.trigger_type),
                dt.trigger_type.unwrap_or(0),
            );
        }
    }
    if c.len(&format!("{at}.waypoints"), &o.waypoints, &d.waypoints) {
        for (i, (ow, dw)) in o.waypoints.iter().zip(&d.waypoints).enumerate() {
            let at = format!("{at}.waypoints[{i}]");
            c.eq(
                &format!("{at}.head"),
                (
                    ow.id.unwrap_or(0),
                    ow.tag.clone().unwrap_or_default(),
                    ow.position.unwrap_or_default(),
                    ow.orientation.unwrap_or([0.0, 0.0, 0.0, 1.0]),
                    ow.active.unwrap_or(false),
                ),
                (dw.id, dw.tag.clone(), dw.position, dw.orientation, dw.active),
            );
            c.eq(
                &format!("{at}.map_note"),
                ow.map_note
                    .as_ref()
                    .map(|m| (m.enabled, m.kind as i32, m.text.unwrap_or(NO))),
                dw.map_note.as_ref().map(|m| (m.enabled, m.kind, m.text)),
            );
        }
    }
    c.eq(&format!("{at}.rooms_viewed"), &o.rooms_viewed, &d.rooms_viewed);
    effects(c, &format!("{at}.effects"), &o.effects, &d.effects);
    vars(c, &format!("{at}.vars"), &o.vars, &d.vars);
    if c.len(&format!("{at}.aoes"), &o.aoe_objects, &d.aoe_objects) {
        for (i, (oe, de)) in o.aoe_objects.iter().zip(&d.aoe_objects).enumerate() {
            let text = |v: &Option<String>| v.clone().unwrap_or_default();
            c.eq(
                &format!("{at}.aoes[{i}]"),
                (
                    oe.id.unwrap_or(NO),
                    oe.position.unwrap_or_default(),
                    oe.orientation.unwrap_or([0.0, 0.0, 0.0, 1.0]),
                    text(&oe.event_script),
                    text(&oe.tag),
                    oe.row.unwrap_or(0),
                    oe.shape.unwrap_or(0),
                    (
                        oe.radius.unwrap_or(0.0),
                        oe.width.unwrap_or(0.0),
                        oe.length.unwrap_or(0.0),
                    ),
                    oe.creator.unwrap_or(NO),
                    (
                        oe.duration_ms.unwrap_or(0),
                        oe.duration_type.unwrap_or(0),
                        oe.linked.unwrap_or(false),
                    ),
                    (
                        oe.ability.unwrap_or(0),
                        oe.flags_loaded().unwrap_or(0),
                        oe.stationary.unwrap_or(false),
                    ),
                ),
                (
                    de.id,
                    de.position,
                    de.orientation,
                    de.event_script.clone(),
                    de.tag.clone(),
                    de.row,
                    de.shape,
                    (de.radius, de.width, de.length),
                    de.creator,
                    (de.duration_ms, de.duration_type, de.linked),
                    (de.ability, de.flags, de.stationary),
                ),
            );
        }
    }
    sounds(c, &format!("{at}.sounds"), &o.sound_objects, &d.sound_objects);
    if c.len(&format!("{at}.stores"), &o.stores, &d.stores) {
        for (i, (os, ds)) in o.stores.iter().zip(&d.stores).enumerate() {
            let at = format!("{at}.stores[{i}]");
            let text = |v: &Option<String>| v.clone().unwrap_or_default();
            c.eq(
                &format!("{at}.head"),
                (
                    os.id.unwrap_or(0),
                    text(&os.template),
                    text(&os.tag),
                    os.position.unwrap_or_default(),
                    text(&os.event_script),
                ),
                (
                    ds.id,
                    ds.template.clone(),
                    ds.tag.clone(),
                    ds.position,
                    ds.event_script.clone(),
                ),
            );
            c.eq(
                &format!("{at}.terms"),
                (os.markup, os.markdown, os.gold, os.max_buy_price, os.max_items),
                (ds.markup, ds.markdown, ds.gold, ds.max_buy_price, ds.max_items),
            );
            c.eq(
                &format!("{at}.buys"),
                (&os.will_not_buy, &os.will_only_buy),
                (&ds.will_not_buy, &ds.will_only_buy),
            );
            items(c, &format!("{at}.items"), &os.items, &ds.items);
        }
    }
    c.eq(&format!("{at}.explored"), &o.explored, &d.explored);
    c.unset(
        &format!("{at}.min_creature_importance"),
        o.min_creature_importance.map(Some),
        d.min_creature_importance,
        Some(0),
        |v| *v == Some(-1),
    );
}

fn quests(c: &mut Cmp, at: &str, o: &[mine::journal::SavedQuest], d: &[theirs::SavedQuest]) {
    if !c.len(at, o, d) {
        return;
    }
    for (i, (o, d)) in o.iter().zip(d).enumerate() {
        c.eq(
            &format!("{at}[{i}]"),
            (
                &o.resref,
                &o.parent,
                &o.group,
                o.completed,
                o.title.filter(|s| *s != NO),
                o.text.filter(|s| *s != NO),
                Some(o.updated),
                &o.area,
                &o.offer_id,
            ),
            (
                &d.resref,
                &d.parent,
                &d.group,
                d.completed,
                d.title,
                d.text,
                d.updated,
                &d.area,
                &d.offer_id,
            ),
        );
    }
}

fn campaign(c: &mut Cmp, o: &mine::campaign::SavedCampaign, d: &theirs::SavedCampaign) {
    let at = "campaign";
    c.eq(&format!("{at}.id,resource"), (o.id, &o.resource), (d.id, &d.resource));
    c.unset(
        &format!("{at}.creature_time_before_decay"),
        o.creature_time_before_decay.map(Some),
        d.creature_time_before_decay,
        Some(60000),
        |v| *v == Some(-1),
    );
    vars(c, &format!("{at}.vars"), &o.vars, &d.vars);
    c.eq(
        &format!("{at}.entry"),
        (&o.entry_area, &o.entry_area_list, o.entry_position, o.entry_orientation),
        (&d.entry_area, &d.entry_area_list, d.entry_position, d.entry_orientation),
    );
    c.eq(&format!("{at}.groups"), &o.groups, &d.groups);
    quests(c, &format!("{at}.journal_active"), &o.journal_active, &d.journal_active);
    quests(
        c,
        &format!("{at}.journal_completed"),
        &o.journal_completed,
        &d.journal_completed,
    );
    quests(c, &format!("{at}.journal_bare"), &o.journal_bare, &d.journal_bare);
    c.eq(
        &format!("{at}.plot_actions"),
        (&o.plot_actions, o.plot_actions_enabled, Some(o.plot_actions_set)),
        (&d.plot_actions, d.plot_actions_enabled, d.plot_actions_set),
    );
    c.eq(
        &format!("{at}.world_map"),
        (
            &o.world_map,
            &o.world_map_secondary,
            o.world_map_gui,
            o.world_map_last_pin,
        ),
        (
            &d.world_map,
            &d.world_map_secondary,
            d.world_map_gui,
            d.world_map_last_pin,
        ),
    );
    c.eq(&format!("{at}.world_map_pins"), &o.world_map_pins, &d.world_map_pins);
    c.eq(
        &format!("{at}.world_map_activated"),
        Some(&o.world_map_activated),
        d.world_map_activated.as_ref(),
    );
    c.eq(
        &format!("{at}.world_map_flashing"),
        &o.world_map_flashing,
        &d.world_map_flashing,
    );
    c.eq(
        &format!("{at}.world_map_pin_names"),
        o.world_map_pin_names
            .iter()
            .filter(|p| p.2 != NO)
            .cloned()
            .collect::<Vec<_>>(),
        d.world_map_pin_names.clone(),
    );
    c.eq(
        &format!("{at}.world_map_pin_last_states"),
        &o.world_map_pin_last_states,
        &d.world_map_pin_last_states,
    );
    if c.len(&format!("{at}.world_map_maps"), &o.world_map_maps, &d.world_map_maps) {
        for (i, (om, dm)) in o.world_map_maps.iter().zip(&d.world_map_maps).enumerate() {
            c.eq(
                &format!("{at}.world_map_maps[{i}]"),
                (&om.tag, &om.player, &om.before, &om.after),
                (&dm.tag, &dm.player, &dm.before, &dm.after),
            );
        }
    }
    c.eq(
        &format!("{at}.plot_destinations"),
        &o.plot_destinations,
        &d.plot_destinations,
    );
    if c.len(&format!("{at}.journal_groups"), &o.journal_groups, &d.journal_groups) {
        for (i, (og, dg)) in o.journal_groups.iter().zip(&d.journal_groups).enumerate() {
            c.eq(
                &format!("{at}.journal_groups[{i}]"),
                (&og.resref, og.priority, og.open_in_current, og.open_in_completed),
                (&dg.resref, dg.priority, dg.open_in_current, dg.open_in_completed),
            );
        }
    }
    c.eq(
        &format!("{at}.journal_conversations"),
        &o.journal_conversations,
        &d.journal_conversations,
    );
    c.eq(&format!("{at}.journal_marked"), &o.journal_marked, &d.journal_marked);
    c.eq(
        &format!("{at}.journal_story_text"),
        o.journal_story_text.filter(|s| *s != NO),
        d.journal_story_text,
    );
    let barks: Vec<_> = o
        .ambient_dialogs
        .iter()
        .map(|b| (b.owner, b.speaker, &b.conversation, b.line))
        .collect();
    let dao_barks: Vec<_> = d
        .ambient_dialogs
        .iter()
        .map(|b| (b.owner, b.speaker, &b.conversation, b.line))
        .collect();
    c.eq(&format!("{at}.ambient_dialogs"), barks, dao_barks);
}

fn party(c: &mut Cmp, o: &mine::party::SavedParty, d: &theirs::SavedParty) {
    let at = "party";
    c.eq(&format!("{at}.id"), o.id, d.id);
    if c.len(&format!("{at}.pool"), &o.pool, &d.pool) {
        for (i, (oc, dc)) in o.pool.iter().zip(&d.pool).enumerate() {
            creature(c, &format!("{at}.pool[{i}]"), oc, dc);
        }
    }
    opt_items(c, &format!("{at}.backpack"), &o.backpack, &d.backpack);
    opt_items(c, &format!("{at}.plot_items"), &o.plot_items, &d.plot_items);
    c.eq(
        &format!("{at}.purse"),
        (o.money.unwrap_or(0), o.max_items, o.recipes.clone().unwrap_or_default()),
        (d.money, d.max_items, d.recipes.clone()),
    );
    c.eq(
        &format!("{at}.selected,leader"),
        (if o.selected == NO { 0 } else { o.selected }, o.leader.unwrap_or(0)),
        (d.selected, d.leader),
    );
    c.eq(&format!("{at}.approval"), &o.approval, &d.approval);
    c.eq(
        &format!("{at}.approval_desc"),
        o.approval_desc
            .iter()
            .filter(|a| a.1 != NO)
            .copied()
            .collect::<Vec<_>>(),
        d.approval_desc.clone(),
    );
    c.eq(
        &format!("{at}.picker_gui_status"),
        o.picker_gui_status,
        d.picker_gui_status,
    );
    c.eq(
        &format!("{at}.flags"),
        (o.hold_positions, o.quickbar_locked, o.auto_level_default),
        (d.hold_positions, d.quickbar_locked, d.auto_level_default),
    );
    // An unset run flag's raw byte is 0xFF, not 1: DAOLib's view gives false for it.
    c.unset(
        &format!("{at}.run_in_drive_mode"),
        o.run_in_drive_mode.map(Some),
        d.run_in_drive_mode,
        None,
        |v| *v == Some(false),
    );
    c.unset(
        &format!("{at}.backpack_sort"),
        o.backpack_sort,
        d.backpack_sort,
        0,
        |v| *v == 255,
    );
    c.unset(
        &format!("{at}.quickbar_expand"),
        o.quickbar_expand,
        d.quickbar_expand,
        0.0,
        nan,
    );
    let stored: Vec<_> = o
        .stored_items
        .iter()
        .map(|s| (s.item, s.owner, s.slot, s.weapon_set))
        .collect();
    let dao_stored: Vec<_> = d
        .stored_items
        .iter()
        .map(|s| (s.item, s.owner, s.slot, s.weapon_set))
        .collect();
    c.eq(&format!("{at}.stored_items"), stored, dao_stored);
    c.eq(&format!("{at}.new_items"), &o.new_items, &d.new_items);
    let plots: Vec<_> = o.plots.iter().map(|p| (&p.guid, p.words)).collect();
    let dao_plots: Vec<_> = d.plots.iter().map(|p| (&p.guid, p.words)).collect();
    c.eq(&format!("{at}.plots"), plots, dao_plots);
    c.eq(&format!("{at}.seen_lines"), &o.seen_lines, &d.seen_lines);
    c.eq(&format!("{at}.unread_codex"), &o.unread_codex, &d.unread_codex);
}

fn events(c: &mut Cmp, o: &[mine::events::SavedEvent], d: &[theirs::SavedEvent]) {
    if !c.len("events", o, d) {
        return;
    }
    for (i, (o, d)) in o.iter().zip(d).enumerate() {
        let at = format!("events[{i}]");
        c.eq(
            &format!("{at}.head"),
            (&o.kind, o.day, o.time, o.caller, o.target, o.id),
            (&d.kind, d.day, d.time, d.caller, d.target, d.id),
        );
        match (&o.script, &d.script) {
            (Some(os), Some(ds)) => {
                c.eq(
                    &format!("{at}.script"),
                    (os.kind, os.creator, os.target, &os.script),
                    (ds.kind, ds.creator, ds.target, &ds.script),
                );
                data(c, &format!("{at}.script.data"), &os.data, &ds.data);
            }
            (os, ds) => c.eq(&format!("{at}.script"), os.is_some(), ds.is_some()),
        }
    }
}

/// Every save read both ways: the hero, the party, the campaign, the game's state, every area the save keeps and the
/// metadata beside it.
#[test]
fn every_save_reads_the_same_both_ways() {
    let paths = saves();
    if paths.is_empty() {
        eprintln!("no saves: set PARAGON_TEST_SAVE or PARAGON_TEST_SAVES");
        return;
    }
    let mut found = Vec::new();
    let mut areas = 0;
    for path in &paths {
        let mut c = Cmp {
            file: path.display().to_string(),
            found: Vec::new(),
        };
        let bytes = std::fs::read(path).expect("read the save");
        let dao = theirs::Save::parse(&bytes);
        let ours = mine::Save::parse(&bytes);
        let (dao, ours) = match (dao, ours) {
            (Ok(dao), Ok(ours)) => (dao, ours),
            (dao, ours) => {
                // daolib-sys refuses a save with no hero; paragon-formats reads it with none.
                let no_hero = ours.as_ref().is_ok_and(|s| s.hero.is_none());
                if !(dao.is_err() && no_hero) {
                    c.found.push(format!(
                        "{}: opened: DAOLib {:?}, paragon-formats {:?}",
                        c.file,
                        dao.is_ok(),
                        ours.is_ok()
                    ));
                }
                found.extend(c.found);
                continue;
            }
        };
        // An unset time played is 0 to the exe (CCPlayer.cpp:442), its raw -1 to DAOLib.
        if !(ours.seconds_played == 0 && dao.seconds_played == -1) {
            c.eq("seconds_played", ours.seconds_played, dao.seconds_played);
        }
        c.eq(
            "version",
            (ours.version.build, ours.version.save_version, ours.version.cheat_used),
            (dao.build, dao.save_version, dao.cheat_used),
        );
        c.eq("map_zoom", ours.map_zoom.unwrap_or(0.0), dao.map_zoom);
        if ours.map_zoom.is_some() {
            c.eq("map_legend", ours.map_legend.unwrap_or(false), dao.map_legend);
        }
        let add_ins: Vec<_> = ours.add_ins.iter().map(|a| (&a.uid, &a.names)).collect();
        let dao_add_ins: Vec<_> = dao.add_ins.iter().map(|a| (&a.uid, &a.names)).collect();
        c.eq("add_ins", add_ins, dao_add_ins);
        c.eq(
            "area_tags",
            ours.area_tags().collect::<Vec<_>>(),
            dao.area_tags.iter().map(String::as_str).collect(),
        );
        c.eq("world_timer", ours.world_timer, dao.world_timer);
        c.unset("next_effect_id", ours.next_effect_id, dao.next_effect_id, 1, |v| {
            *v == -1
        });
        c.eq(
            "id_pools",
            (&ours.id_pools, ours.last_object_id()),
            (&dao.id_pools, dao.last_object_id),
        );
        events(&mut c, &ours.events, &dao.events);
        campaign(&mut c, &ours.campaign, &dao.campaign);
        if let Some(hero) = &ours.hero {
            creature(&mut c, "hero", hero, &dao.hero);
        }
        c.eq("has_party", ours.party.is_some(), dao.has_party);
        if let Some(p) = &ours.party {
            party(&mut c, p, &dao.party);
        }
        for tag in &dao.area_tags {
            match (ours.area(tag), dao.area(tag)) {
                (Some(o), Some(d)) => {
                    areas += 1;
                    area(&mut c, &format!("area {tag}"), o, &d);
                }
                (o, d) => c.eq(&format!("area {tag} used"), o.is_some(), d.is_some()),
            }
        }
        let met = path.with_extension("das.met");
        if let Ok(meta) = std::fs::read(&met) {
            match (theirs::Meta::parse(&meta), mine::meta::Meta::parse(&meta)) {
                (Ok(d), Ok(o)) => c.eq(
                    "meta",
                    (
                        &o.area,
                        &o.character,
                        &o.name,
                        (o.seconds_played, o.level, o.class, o.gender, o.race, o.background),
                        &o.story,
                        &o.modules,
                        &o.module_overrides,
                    ),
                    (
                        &d.area,
                        &d.character,
                        &d.name,
                        (d.seconds_played, d.level, d.class, d.gender, d.race, d.background),
                        &d.story,
                        &d.modules,
                        &d.module_overrides,
                    ),
                ),
                (d, o) => c.eq("meta opened", o.is_ok(), d.is_ok()),
            }
        }
        found.extend(c.found);
    }
    eprintln!("{} saves, {areas} areas compared", paths.len());
    assert!(
        found.is_empty(),
        "{} differences; the first:\n{}",
        found.len(),
        found.iter().take(40).cloned().collect::<Vec<_>>().join("\n")
    );
}
