//! Build an area’s creatures from templates, instances, and saved state.

use super::drawing::{AreaDrawn, Finish};
use super::objects::{ContentsEnv, MadeObjects, add_placed_waiting};
use crate::save::savegame::{SavedObject, saved_objects};
use crate::scripting::install_data::InstallData;
use crate::scripting::with_world_functions;
use crate::vector::ToCore;
use crate::world::area::{Area, Placed};
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::world::state::object::ObjectType;

/// Each creature's looks, a save's where a save keeps it (`character::saved_look`).
pub(super) fn creature_looks_of(install: &Index, area: &Area) -> Vec<Option<paragon_assets::Look>> {
    area.creatures
        .iter()
        .map(|placed| match &placed.saved {
            Some(SavedObject::Creature(saved)) => {
                crate::creature::character::saved_look(install, &placed.template, saved)
            } // CALL 0x006C1D1D
            _ => None,
        })
        .collect()
}

/// A creature's appearance where it is not drawn: its looks', else its template's (what the drawing's parts answer).
fn creature_appearance(install: &Index, template: &str, look: Option<&paragon_assets::Look>) -> Option<i32> {
    look.map(|l| l.appearance).or_else(|| {
        install
            .read(&paragon_core::world::area::creature_file(template))
            .and_then(|b| paragon_assets::Resolved::resolve(install, &b))
            .ok()
            .map(|r| r.appearance)
    })
}

/// The area's creatures, skipping saved party members the world already holds.
pub(super) fn make_creatures(
    world: &mut paragon_core::world::World,
    env: &ContentsEnv<'_>,
    creatures: &[Placed],
    creature_looks: &[Option<paragon_assets::Look>],
    drawn: Option<&AreaDrawn>,
    made: &mut MadeObjects,
    finish: &mut Vec<Finish>,
) {
    let (install, script_cache, area_object) = (env.install, env.script_cache, env.area_object);
    for (index, (placed, look)) in creatures.iter().zip(creature_looks).enumerate() {
        // A saved creature whose id the world already holds (a party member) is not made again (core's
        // `saved_creature_is_made`, `CCArea::ReadCreatureList` 0x00683820): the area shown's were found before its
        // drawing ([`creatures_made_already`]), which drew none of them.
        let drawn_as = drawn.map(|d| d.creatures[index].as_ref());
        match drawn_as {
            Some(None) => continue,
            None => {
                if let Some(SavedObject::Creature(c)) = &placed.saved
                    && !paragon_core::world::area_index::saved_creature_is_made(world, c.id.unwrap_or(0))
                {
                    continue;
                }
            }
            Some(Some(_)) => {}
        }
        let drawn_as = drawn_as.flatten();
        debug!("creature {} at {:?}", placed.template, placed.at);
        // Its appearance as drawn, else as its looks or its template give it.
        let appearance = match drawn_as {
            Some((_, built)) => built.appearance,
            None => creature_appearance(install, &placed.template, look.as_ref()),
        };
        made.creatures += 1;
        // Every creature is an object of the script world, drawn or not, active or not (a script
        // wakes the inactive with SetObjectActive: the Fade's demons, Mouse's other shapes).
        let object = add_placed_waiting(world, area_object, ObjectType::Creature, placed);
        // Its template's read (core's one port of `CCCreature::LoadTemplate` 0x006A27B0, with its `ReadFields`
        // 0x006C06F0), its lists given quietly for a creature a save restores (`CCCreature::Load` 0x006ABDC0 holds the
        // loading word across the template's lists and the save's); then the .are instance's struct by the same reader
        // (#275): its TeamId, Rank, TreasureCategory and IsSelectable, its InteractRadius, and the rest of CCObject's
        // part (EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the listeners, the reaction block, GroupId,
        // AILevel and Conversation, each only where the instance has it); its GroupId's `SetGroupId` (0x006C0833)
        // caches its IsHostile.
        let utc = paragon_core::world::area::creature_file(&placed.template);
        let template = {
            let _phase = paragon_assets::profile::phase("template_script utc");
            paragon_core::world::game::Data::object_template(&InstallData::new(install, None), &utc)
        };
        let how = if placed.saved.is_some() {
            paragon_core::game::abilities::giving::Acquisition::FromSave
        } else {
            paragon_core::game::abilities::giving::Acquisition::Live
        };
        if let Some(t) = template {
            with_world_functions(world, install, script_cache, None, |f| {
                paragon_core::world::objects::create::load_creature_template(&mut f.game, object, &utc, t, how);
            });
        }
        // Its appearance as drawn (its looks, or what the template gives), sized with its gender; Importance (+0xCF8)
        // and WeaponsDrawn (combat data +0xA, kept for the idle re-check `scripting::idle_twitch`).
        if let Some(m) = world.model_state_mut(object) {
            m.appearance = appearance.unwrap_or(0);
        }
        if let Some(c) = world.creature_mut(object) {
            if let Some(importance) = placed.importance {
                c.profile.importance = importance;
            }
            if placed.weapons_drawn {
                c.combat.set_keeps_weapons_drawn(true);
            }
        }
        for (key, v) in placed.instance_state(ObjectType::Creature) {
            world.set_object_field(object, key, paragon_core::world::state::record::Value::Int(v));
        }
        // A save's read below sizes it again for the saved type.
        paragon_core::world::creature::appearance::size_from_apr_base(world, &InstallData::new(install, None), object);
        // The area's rotation supplies the orientation used by StartConversation to find the
        // approach point. This is needed even for creatures made before their area is drawn.
        // A saved creature gets its original quaternion from apply_saved below.
        if let Some(o) = world.place_mut(object) {
            if placed.saved.is_none() {
                o.load_rotation(placed.turn.core());
            }
            if let Some(r) = placed.fields.interact_radius {
                o.interaction_radius = r;
            }
        }
        world.read_instance_reactions(object, &placed.instance_reactions()); // call 0x006C0745
        paragon_core::game::combat::perception::cache_hostility(world, object);
        let mut start_row = None;
        // What its figure was drawn in: what its template's read equips it with, or what a save restores it in.
        let worn;
        if let Some(saved) = &placed.saved {
            // Restored from a save: its values as saved over its template's, and no SPAWN, no template items
            // (its equipment and backpack are the save's) and no CREATURE_SPAWN_DEAD.
            world.mark_spawned(object);
            // With the scripts: the restore of its equipment delivers EQUIP at once to its script, as the exe's
            // Equipment loader does (0x00797D10 -> 0x006C16E0), and player_core's handler puts a worn item set's bonus
            // on it (#422).
            with_world_functions(world, install, script_cache, None, |f| {
                saved_objects::apply_saved(f, object, saved, None);
            });
            // Its figure is drawn as saved (`creature_looks_of`), and an area's load event can equip it otherwise
            // before that figure's first frame, as one of a template can: den510ar_arl_estate's, entered again from
            // the dungeon once Howe is dead, puts Anora in Howe's guard disguise (EquipItem at 0x0649, 0x0670, 0x0697
            // and 0x06be of the script), where the exe's equip tells her appearance (`OnItemEquipped` 0x006C16E0).
            worn = Some(crate::creature::character::worn_items(world, object));
            // The row it was saved looping (`CCObject::LoadFromStruct` 0x00698ED0, 0x00698F90 to 0x00699045), where the
            // save has one, played again in place of the pause its drawing stood it in: a creature saved sitting sits
            // (#566). The exe asks for an animation base, which every creature has (made with its template's read,
            // 0x006C06F0); here the row is kept until the creature is drawn, now for the area shown, when it is entered
            // for another of the list (`give_kept_rows`, #571).
            if let SavedObject::Creature(c) = saved
                && let Some(row) = c.looping_animation
            {
                made.looping.push((object, row as i32));
            }
        } else {
            // Its first entry (add-to-area 0x006B6BC0: +0xC54 still 0, as an area's placed creatures keep it) queues
            // its SPAWN to itself, the event naming no creator, when the area's waiting list is entered (DAOLib
            // dev/LOAD_EVENTS.md "SPAWN at the first entry"; `World::enter_waiting_objects`).
            {
                let _phase = paragon_assets::profile::phase("give_template_items");
                // With the scripts: an equipped item's property effects (a weapon's -1 Dexterity, its armour
                // penetration) are scripted effects, whose APPLY_EFFECT runs rules_core's handler (the modifier
                // is that script's ApplyEffectModifyProperty), as on any equip. The area load's equip is any equip:
                // the creature's read of its template (`CCCreature::ReadFields` 0x006C06F0, which ends in
                // `LoadEquipItemList` 0x006BCC30 with bReplaceInventory) makes each `Equip_ItemList` item and calls
                // `CCCreature::Equip` (0x006BC7F0), whose add to the equipment runs the on-equip
                // (`CCCreature::OnItemEquipped` 0x006C16E0) for the active set: the item's stats (0x0071B3C0) and its
                // properties' effects (`CCItem::ApplyProperties` 0x00759A40) while the creature's +0xC58 is 0 (it is 1
                // only inside a saved game's `CCCreature::Load` 0x006ABE40, so that a restored creature's stats are
                // not doubled), then EQUIP, delivered at once to the creature's script. Without a script
                // runner the effect was listed and its modifier never made; the later material scaling
                // (`scale_equipped_items`: stats off, stats on) then took off what was never put on, and the native
                // came out at the template's base. Vanilla's native alpha: Dexterity 18 on base 19, armour
                // penetration 0.5 (DAOParagonEngine #22).
                with_world_functions(world, install, script_cache, None, |f| {
                    paragon_core::game::items::inventory::load_items_from_template(
                        &mut f.game,
                        object,
                        &placed.template,
                        true,
                    );
                    // CREATURE_SPAWN_DEAD read inside the instance's read, after its equipment and before its ambient
                    // idle (`CCCreature::ReadFields` 0x006C06F0 with flags 2: `ApplySpawnDead` 0x006BF710 called after
                    // `LoadEquipItemList`), so before `RestoreState` and before its SPAWN is queued.
                    paragon_core::game::effects::death::spawn_dead(&mut f.game, object);
                    // `CCArea::CreateObjectFromTemplate` (0x0068631A) ends in `RestoreState` (0x006A8AC0).
                    paragon_core::world::creature::restore_state::restore_state(f.game.world, f.game.tables, object);
                });
                worn = Some(crate::creature::character::worn_items(world, object));
            }
            // Its ambient idle (`ChooseAmbientIdle` 0x006A26D0, at the end of the template's read, 0x006C0BB1): the
            // first pose of its AMBIENT_ANIM_PATTERN as its next animation, where its ambient state has ENABLED and
            // SPAWNSTART. It asks `CCObject::IsAnimationLooping` (0x00695390) whether a pose loops, of a base made by
            // the same read (`CreateAnimBase` 0x00694DB0) whose model is not yet built: `AnimBase::IsAnimationLooping`
            // (0x00A5E940) answers by the table's Type bit alone (0x00A5E947).
            let data = InstallData::new(install, None);
            start_row = paragon_core::game::creature_update::ambient_idle_row(
                world,
                &data,
                object,
                &|r| paragon_core::animation::is_animation_looping(&data, r, None),
                &|r| paragon_core::game::performing::row_transition(&data, r),
            );
        }
        // Creatures spawned playing dead (`CREATURE_SPAWN_DEAD = 2` -> `EFFECT_TYPE_SIMULATE_DEATH` with
        // `SPAWNED_DEAD_MARK = 1`, including inactive decorative corpses) start lying in `DEAD` (3) on frame 0
        // rather than standing upright until an active `ExecuteEffect` ticks.
        if start_row.is_none() && paragon_core::game::effects::death::is_spawned_dead(world, object) {
            start_row = Some(paragon_core::game::performing::DEAD);
        }
        // The load's last step (`CCCreature::OnCreated` 0x006C2010), after the equipment, whose equip events sheathe
        // (`refresh_wielded_weapons`): the PHYSICS_DISABLED local's controller count, its model loaded (`OnModelLoaded`
        // 0x006C04C0 in its first mode: a template with WeaponsDrawn raises the draws of both hands at once, with no
        // clip, and the statue byte is given again to SetIsStatue) and a restored body's interactive effect.
        with_world_functions(world, install, script_cache, None, |f| {
            paragon_core::world::creature::model_loaded::on_created(&mut f.game, object);
        });
        if drawn_as.is_some() {
            finish.push(Finish::Creature {
                index,
                object,
                row: start_row,
                worn,
            });
        }
    }
}
