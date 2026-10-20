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
            .map(|m| (m.template.as_str(), m.id, m.active, m.party_member))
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
}
