//! A saved game of the original, summarised: `cargo run --example save -- Hero/Slot_1` (`-- Hero/Slot_1 effects`:
//! the party's stats, effects and queued events whole).

use paragon_assets::save::find_save;

fn main() {
    let name = std::env::args().nth(1).expect("a save: <character>/<slot>");
    let path = find_save(&name).expect("no such save in the profile");
    let started = std::time::Instant::now();
    let save = paragon_data::savegame::open(&path).expect("save");
    println!(
        "read in {:?}, build {}, {} s played",
        started.elapsed(),
        save.version.build,
        save.seconds_played
    );
    println!(
        "world timer {:?}, {} events queued",
        save.world_timer,
        save.events.len()
    );
    for e in save.events.iter().take(12) {
        println!("  {e:?}");
    }
    let c = &save.campaign;
    println!(
        "campaign {}: area {} at {:?}, {} module variables, {} groups, {} quests, {} completed",
        c.resource,
        c.entry_area,
        c.entry_position,
        c.vars.len(),
        c.groups.as_ref().map_or(0, Vec::len),
        c.journal_active.len(),
        c.journal_completed.len()
    );
    let h = save.hero.as_ref().expect("hero");
    println!(
        "hero {} id {:?} at {:?}: {} talents, {} skills, {} spells, {} stats, equipment {:?}, morph {} bytes",
        h.template.as_deref().unwrap_or(""),
        h.id,
        h.position,
        h.talents.len(),
        h.skills.len(),
        h.spells.len(),
        h.stats.len(),
        h.equipment
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|i| i.template.as_deref().unwrap_or(""))
            .collect::<Vec<_>>(),
        h.morph.len()
    );
    let p = save.party.as_ref().expect("party");
    println!(
        "party {} pool {:?}, backpack {} items, money {:?}, leader {:?}, selected {}, {} plots",
        p.id,
        p.pool
            .iter()
            .map(|m| (m.template.as_deref().unwrap_or(""), m.id, m.active, m.follower_state))
            .collect::<Vec<_>>(),
        p.backpack.as_deref().unwrap_or_default().len(),
        p.money,
        p.leader,
        p.selected,
        p.plots.len()
    );
    println!(
        "approval (id, level) {:?}, descriptions {:?}",
        p.approval, p.approval_desc
    );
    println!(
        "hero stats {:?}
hero heroic {:?}",
        &h.stats[..h.stats.len().min(8)],
        h.heroic_stats
    );
    println!("{} areas kept", save.areas.len());
    let started = std::time::Instant::now();
    if let Some(a) = save.area(&c.entry_area) {
        println!(
            "area {} id {}: {} placeables, {} creatures, {} triggers, {} waypoints, {} aoes, {} stores, {} sounds, {} vars ({:?})",
            a.tag,
            a.id,
            a.placeables.len(),
            a.creatures.len(),
            a.triggers.len(),
            a.waypoints.len(),
            a.aoe_objects.len(),
            a.stores.len(),
            a.sound_objects.len(),
            a.vars.len(),
            started.elapsed()
        );
    }
    // The stores of every kept area: their money, marks and stock.
    for a in &save.areas {
        for s in &a.stores {
            println!(
                "store {} {} ({}): gold {:?}, up {:?}, down {:?}, max buy {:?}, {} items",
                a.tag,
                s.tag.as_deref().unwrap_or(""),
                s.template.as_deref().unwrap_or(""),
                s.gold,
                s.markup,
                s.markdown,
                s.max_buy_price,
                s.items.len()
            );
        }
    }
    // The same for the creatures of the area the party is in.
    if let Some(a) = save.area(&c.entry_area) {
        for m in &a.creatures {
            let worn = m.effects.iter().filter(|e| e.duration_type == 4).count();
            if worn > 0 {
                println!(
                    "area {} {:?}: {} effects, {worn} worn-item",
                    m.template.as_deref().unwrap_or(""),
                    m.id,
                    m.effects.len()
                );
            }
        }
    }
    // The commands and tactics the save keeps: the party's, then every creature of every area.
    let mut every: Vec<(String, &paragon_formats::save::SavedCreature)> = vec![("hero".into(), h)];
    every.extend(p.pool.iter().map(|m| ("pool".to_owned(), m)));
    // The effects each party creature holds, and the duration-4 ones an item put on its wearer (creator, type).
    for (who, m) in &every {
        let worn: Vec<_> = m.effects.iter().filter(|e| e.duration_type == 4).collect();
        println!(
            "{who} {} {:?}: {} effects, worn-item {:?}, equipment {:?}",
            m.template.as_deref().unwrap_or(""),
            m.id,
            m.effects.len(),
            worn.iter().map(|e| (e.creator, e.kind)).collect::<Vec<_>>(),
            m.equipment
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|i| (i.id, i.template.as_deref().unwrap_or("")))
                .collect::<Vec<_>>()
        );
    }
    // `-- <save> effects`: the creatures of the party's area by their distance from the hero (group, active, dead),
    // then every stat, effect and queued event of the party's creatures whole.
    if std::env::args().nth(2).as_deref() == Some("effects")
        && let Some(a) = save.area(&c.entry_area)
    {
        let at = h.position.unwrap_or([0.0; 3]);
        let mut near: Vec<_> = a
            .creatures
            .iter()
            .map(|m| {
                let pos = m.position.unwrap_or([0.0; 3]);
                (((pos[0] - at[0]).powi(2) + (pos[1] - at[1]).powi(2)).sqrt(), m)
            })
            .collect();
        near.sort_by(|x, y| x.0.total_cmp(&y.0));
        for (d, m) in near {
            let dead = m.effects.iter().any(|e| e.duration_type == 6);
            let active = m.active.unwrap_or(false);
            println!(
                "near {d:6.1} {} {:?} group {:?} team {:?} active {active} dead {dead} stealth {:?} at {:?}",
                m.tag.as_deref().unwrap_or(""),
                m.id,
                m.group,
                m.team,
                m.stealth,
                m.position
            );
            if active && (m.current_command.is_some() || !m.commands.is_empty()) {
                println!("    current {:?}, queued {:?}", m.current_command, m.commands);
            }
            // The effects that would hold an ExecuteEffect (32): a priority or an animation.
            for e in m
                .effects
                .iter()
                .filter(|e| active && (e.priority() != 0 || e.animation != 0))
            {
                println!("    effect {e:?}");
            }
        }
        // The pool's members: where each is, active or not, its follower state.
        for m in &p.pool {
            println!(
                "pool {} {:?} at {:?} active {:?} follower {:?} group {:?}",
                m.tag.as_deref().unwrap_or(""),
                m.id,
                m.position,
                m.active,
                m.follower_state,
                m.group
            );
        }
    }
    // `-- <save> effects`: every effect of the party's creatures whole.
    if std::env::args().nth(2).as_deref() == Some("effects") {
        for (who, m) in &every {
            let tmpl = m.template.as_deref().unwrap_or("");
            println!("{who} {tmpl} stats {:?}", m.stats);
            for e in &m.effects {
                println!("{who} {tmpl} effect {e:?}");
            }
            let mid = m.id.unwrap_or(u32::MAX);
            for e in save.events.iter().filter(|e| e.caller == mid || e.target == mid) {
                println!("{who} {tmpl} event {e:?}");
            }
        }
    }
    for (who, m) in &every {
        if m.tactics.is_some() || !m.commands.is_empty() || m.current_command.is_some() {
            println!(
                "{who} {} commands {:?} current {:?}",
                m.template.as_deref().unwrap_or(""),
                m.commands,
                m.current_command
            );
            if let Some(t) = &m.tactics {
                println!("  tactics {}", t.entries.len());
                println!("  {t:?}");
            }
        }
    }
    let (mut with_commands, mut total, mut tactics) = (0, 0, 0);
    for area in &save.areas {
        let tag = &area.tag;
        for c in &area.creatures {
            tactics += usize::from(c.tactics.is_some());
            if !c.commands.is_empty() || c.current_command.is_some() {
                with_commands += 1;
                total += c.commands.len() + usize::from(c.current_command.is_some());
                if with_commands <= 6 {
                    println!(
                        "{tag} {} {:?}: current {:?}, queued {:?}",
                        c.template.as_deref().unwrap_or(""),
                        c.id,
                        c.current_command,
                        c.commands
                    );
                }
            }
        }
        for p in &area.placeables {
            if !p.commands.is_empty() || p.current_command.is_some() {
                println!(
                    "{tag} placeable {}: current {:?}, queued {:?}",
                    p.template.as_deref().unwrap_or(""),
                    p.current_command,
                    p.commands
                );
            }
        }
    }
    println!("{with_commands} area creatures with commands ({total} commands), {tactics} with tactics");
}
