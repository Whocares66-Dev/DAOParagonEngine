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
            .read(&format!("{template}.utc"))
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
        // Its script and its template's variables, the instance's ints over them; then the
        // engine's EVENT_TYPE_SPAWN (3), which the creature's script (creature_core) handles.
        let utc = format!("{}.utc", placed.template);
        let mut template = {
            let _phase = paragon_assets::profile::phase("template_script utc");
            paragon_data::templates::template_script(install, &utc)
        };
        // The template load's sound set (0x006C06F0): its default and its set, a save's laid over them below.
        if let Some(t) = &template {
            paragon_core::world::creature::set_sound_set::load_sound_set(world, object, &t.sound_set);
        }
        if let Some(s) = world.script_state_mut(object) {
            if let Some(t) = template.as_mut() {
                s.script = std::mem::take(&mut t.script);
                s.locals = std::mem::take(&mut t.locals);
            }
            placed.set_vars(&mut s.locals);
        }
        if let Some(m) = world.model_state_mut(object) {
            m.appearance = appearance.unwrap_or(0);
        }
        let mut template_abilities = Vec::new();
        let mut template_state = Vec::new();
        let mut instance_state = Vec::new();
        let mut start_row = None;
        // What its figure was drawn in: what its template's read equips it with, or what a save restores it in.
        let worn;
        if let Some(kind) = world.get(object).map(|o| o.kind) {
            // The template's head-morph name (`CAppearance::ReadFromGff3` 0x00748AE0, `SetMorphName` at 0x00748CB9),
            // perception range (`CCCreatureStats::LoadFromTemplate` 0x0071F520), Importance (+0xCF8), and
            // WeaponsDrawn (combat data +0xA, kept for the idle re-check `scripting::idle_twitch`).
            if let Some(c) = world.creature_mut(object) {
                if let Some(t) = &template {
                    c.morph_name = paragon_core::animation::character::set_morph_name(&t.head_morph).to_owned();
                    if let Some(range) = t.perception_range {
                        c.perception.set_range(range);
                    }
                }
                if let Some(importance) = placed.importance {
                    c.profile.importance = importance;
                }
                if placed.weapons_drawn {
                    c.combat.set_keeps_weapons_drawn(true);
                }
            }
            if let Some(t) = template {
                // sf-creatures (#18): kept with the object, as CreateObject keeps a made one's, so that it is drawn
                // with it in another area (draw_made): the camp's recruits in the Wilds, where
                // pre200pt_dying_soldier's UT_Talk(oJory, oPC) found none. With HasConversation's answer, as a
                // placeable's, and in lower case (0x006C0B87).
                if let Some(o) = world.get_mut(object) {
                    paragon_core::world::area::load_template_dialog(o, &t.dialog);
                }
                template_state = t.state;
                template_abilities = t.abilities;
            }
            // Its own TeamId, Rank, TreasureCategory and IsSelectable over its template's, as CCCreature::ReadFields
            // 0x006C06F0 reads the .are instance (area.rs's instance_state; #275): stored with the template's below.
            instance_state = placed.instance_state(kind);
        }
        // CCObject's part of the template's read (`CCObject::ReadFields` 0x0069AAD0, the first call of
        // `CCCreature::ReadFields` 0x006C06F0 at 0x006C0745): GroupId, TeamId into both teams, Plot, Immortal,
        // IsDestroyable, the name (LocName) and InteractRadius, before the instance's.
        paragon_data::fields::with_template_fields(install, &utc, &mut |s| {
            paragon_core::world::state::object::saved::read_fields(world, object, s);
        });
        // The template's state, then the instance's over it, each by its record's path (its standing's or its own):
        // neither names the dialog, the perception range, the importance or the drawn weapons set above.
        for (key, v) in template_state.into_iter().chain(instance_state) {
            world.set_object_field(object, key, paragon_core::world::state::record::Value::Int(v));
        }
        // Its appearance sized with the template's gender (`CAppearance::ReadFromGff3` 0x00748AE0: `SetGender`, then
        // `SizeFromAprBase` 0x00748A40); a save's read below sizes it again for the saved type.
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
        // The template's lists (`LoadTemplateAbilityLists` 0x0071F1F0, from `LoadFromTemplate`), before its items: each
        // ability given with its passive, or, for a creature a save restores, quietly (`CCCreature::Load` 0x006ABDC0
        // holds the loading word across the template's lists and the save's).
        let how = if placed.saved.is_some() {
            paragon_core::game::abilities::giving::Acquisition::FromSave
        } else {
            paragon_core::game::abilities::giving::Acquisition::Live
        };
        with_world_functions(world, install, script_cache, None, |f| {
            paragon_core::game::abilities::lists::give_template_abilities(
                &mut f.game,
                object,
                &template_abilities,
                how,
            );
        });
        // The rest of CCObject's part of the reader (0x0069AAD0, called by the creature's ReadFields at 0x006C0745)
        // over the template's values just set: EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the
        // listeners, the reaction block, GroupId, AILevel and Conversation, each only where the instance has it.
        world.read_instance_reactions(object, &placed.instance_reactions()); // call 0x006C0745
        // Its GroupId, read by `CCCreature::ReadFields` (0x006C0833) through `SetGroupId`: its IsHostile is cached
        // then.
        paragon_core::game::combat::perception::cache_hostility(world, object);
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
                    paragon_core::world::creature::restore_state::restore_state(f.game.world, object);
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
            // Template figures carry DrawnIn until their first live outfit comparison.
            // A saved figure already has its live equipment, so snapshot it before area scripts run.
            let equipped = if worn.is_none() {
                world
                    .holdings(object)
                    .map(|items| crate::world::level::redraw::DrawnEquipped::capture(items, |id| world.item(id)))
            } else {
                None
            };
            finish.push(Finish::Creature {
                index,
                object,
                equipped,
                row: start_row,
                worn,
            });
        }
    }
}
