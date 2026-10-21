//! A saved game of the original, summarised: `cargo run --example save -- Hero/Slot_1`.

use daolib_sys::save::{Save, find_save};

fn main() {
    let name = std::env::args().nth(1).expect("a save: <character>/<slot>");
    let path = find_save(&name).expect("no such save in the profile");
    let started = std::time::Instant::now();
    let save = Save::open(&path).expect("save");
    println!(
        "read in {:?}, build {}, {} s played",
        started.elapsed(),
        save.build,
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
        c.groups.len(),
        c.journal_active.len(),
        c.journal_completed.len()
    );
    let h = &save.hero;
    println!(
        "hero {} id {} at {:?}: {} talents, {} skills, {} spells, {} stats, equipment {:?}, morph {} bytes",
        h.template,
        h.id,
        h.position,
        h.talents.len(),
        h.skills.len(),
        h.spells.len(),
        h.stats.len(),
        h.equipment.iter().map(|i| i.template.as_str()).collect::<Vec<_>>(),
        h.morph.len()
    );
    let p = &save.party;
    println!(
        "party {} pool {:?}, backpack {} items, money {}, leader {}, selected {}, {} plots",
        p.id,
        p.pool
            .iter()
            .map(|m| (m.template.as_str(), m.id, m.active, m.follower_state))
            .collect::<Vec<_>>(),
        p.backpack.len(),
        p.money,
        p.leader,
        p.selected,
        p.plots.len()
    );
    println!(
        "hero stats {:?}
hero heroic {:?}",
        &h.stats[..h.stats.len().min(8)],
        h.heroic_stats
    );
    println!("{} areas kept", save.area_tags.len());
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
            a.aoes,
            a.stores,
            a.sounds,
            a.vars.len(),
            started.elapsed()
        );
    }
    // The commands and tactics the save keeps: the party's, then every creature of every area.
    let mut every: Vec<(String, &daolib_sys::save::SavedCreature)> = vec![("hero".into(), &save.hero)];
    every.extend(save.party.pool.iter().map(|m| ("pool".to_owned(), m)));
    for (who, m) in &every {
        if m.tactics.is_some() || !m.commands.is_empty() || m.current_command.is_some() {
            println!(
                "{who} {} commands {:?} current {:?}",
                m.template, m.commands, m.current_command
            );
            if let Some(t) = &m.tactics {
                println!("  tactics {}", t.entries.len());
                println!("  {t:?}");
            }
        }
    }
    let (mut with_commands, mut total, mut tactics) = (0, 0, 0);
    for tag in &save.area_tags {
        let Some(area) = save.area(tag) else { continue };
        for c in &area.creatures {
            tactics += usize::from(c.tactics.is_some());
            if !c.commands.is_empty() || c.current_command.is_some() {
                with_commands += 1;
                total += c.commands.len() + usize::from(c.current_command.is_some());
                if with_commands <= 6 {
                    println!(
                        "{tag} {} {}: current {:?}, queued {:?}",
                        c.template, c.id, c.current_command, c.commands
                    );
                }
            }
        }
        for p in &area.placeables {
            if !p.commands.is_empty() || p.current_command.is_some() {
                println!(
                    "{tag} placeable {}: current {:?}, queued {:?}",
                    p.template, p.current_command, p.commands
                );
            }
        }
    }
    println!("{with_commands} area creatures with commands ({total} commands), {tactics} with tactics");
}
