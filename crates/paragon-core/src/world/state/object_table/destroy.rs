//! Object destruction and area unloading (`~CCObject`, `~CCCreature`, `~CCItem`, `~CCPlaceable`).

use crate::game::effects::visuals::VisualOrder;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::effect_pictures::VfxRemoval;
use crate::world::state::object::{Object, ObjectType};

impl World {
    /// An area's objects let go (the party left it; the host wrote them to the save tree first): destroyed with what
    /// they hold. The queue is left alone, as the engine's is (lib-agent-2): AIMaster's one global queue (app+0x1AC) is
    /// neither purged nor saved by an area swap (0x00683C80 writes no events); an event is delivered by target id, and
    /// ProcessEvent (0x0064A8C0) frees it silently when no object answers (0x0064A9B5, `dispatch`). So one not yet due
    /// reaches the object rebuilt under the same id, and one that falls due while the object is absent is dropped. A
    /// creator is never resolved, only passed through. The perception lists keep the dead ids until the perceiver's
    /// next update drops them by lookup (perception.rs). What the host keeps by object id (path blockers, the walkers'
    /// motion) is dropped here; what the rules told the host for an object's body (its additive animations, its
    /// release's play) finds no drawing of the object once its entity is gone. And the melee rings: released as the
    /// attacker's command ends (0x006A3610, 0x007CC060). A destroyed creature's command ends before it goes:
    /// `CCCreature::~CCCreature` (0x006BAFE0) and event 0xB's handler (`CCObject::EventHandler` 0x00698A50, slot 0xFC)
    /// both run `CCCreature::RemoveFromArea` (0x006B6E60), which calls `ClearAllCommands(1, 0)` (0x0073C930), whose
    /// `ClearCurrentCommand` (0x0073C730) ends the current command through `Commands::End`: `EndShared` (0x00746900, at
    /// 0x00746A65) releases the claim on the target's rings. So the claims go with the attacker, here at once (a claim
    /// by a missing id would otherwise mark a place taken, `MeleeRing::MarkPerceivedBody` 0x007CC870).
    pub fn unload(&mut self, ids: &[u32]) {
        if ids.is_empty() {
            return;
        }
        let gone: std::collections::HashSet<u32> = ids.iter().copied().collect();
        for &id in ids {
            self.destroy(id);
        }
        self.forget_path_blockers(&gone);
        self.party_state_mut().membership.forget_unloaded(&gone);
    }

    /// Removes an object: its entity is despawned, which is how the host learns of it (the despawn of its
    /// [`super::ObjectId`]). An item leaves whoever holds it (items.rs); the items an object holds go with it.
    pub fn destroy(&mut self, id: u32) -> Option<Object> {
        let initial_kind = self.get(id)?.kind;
        // A creature destroyed in an area is taken out of it first (`~CCCreature` 0x006BAFE0 calls `RemoveFromArea`
        // 0x006B6E60 where `CCObject::GetArea` 0x00695CD0 finds one): its regions left with EXIT to each (0x006AE100
        // with an empty set, aoe.rs), its areas of effect removed from the area, its commands cleared.
        if initial_kind == ObjectType::Creature {
            // Before that it leaves the party (`CCParty::Remove` and `RemoveFromPartyPool` forced, 0x006BB120 and
            // 0x006BB131).
            crate::game::party::membership::remove_destroyed(self, id);
            let in_area = self
                .place(id)
                .is_some_and(|o| self.get(o.area).is_some_and(|a| a.kind == ObjectType::Area));
            if in_area {
                self.with_installed_tables(|f| {
                    crate::game::commands::script_commands::remove_from_area(f, id);
                }); // CALL 0x006BB143
            }
            // Off the corpses waiting to decay (`VectorRemoveValue` on 0x00C3552C, 0x006BB15D), the list's only remover
            // besides the decay's own end.
            self.deaths_mut().decay.forget(id);
            // Off its AI level's list (`AIMaster::ClearAILevel` 0x0064B240, CALL 0x006BB20F, with the AI master
            // app+0x1AC).
            crate::ai::ai_level::clear_ai_level(self, id);
            // SyncAlign::~SyncAlign (0x007C1EE0), even when the creature has already left its area.
            crate::animation::sync_align::stop_partner_rate(self, id);
        } else if matches!(
            initial_kind,
            ObjectType::Item | ObjectType::Placeable | ObjectType::Trigger | ObjectType::AreaOfEffect
        ) {
            // `~CCAreaOfEffectObject` (0x007E5770) calls `RemoveFromArea` (0x007E5670) before `ClearAILevel`. One no
            // longer in an area (its destroy event, `area_of_effect_destroy_event`, took it out) raises nothing more
            // (the `JZ` at 0x007E567E); one still in an area leaves it by the one port of that function, as its
            // destroy event would have it leave.
            if initial_kind == ObjectType::AreaOfEffect && self.area(id).is_some() {
                self.remove_destroyed_area_of_effect(id);
            }
            // An item's destructor (`CCItem::~CCItem` 0x00755F60) clears its AI level too (`AIMaster::ClearAILevel`
            // 0x0064B240, CALL 0x0075607A): an item holds none (-1) unless a script gave it one (`ForScript_SetAILevel`
            // 0x0064B480), and then it leaves that level's list as it is destroyed. Its other steps leave nothing here:
            // the tag index entry it drops (0x00600270) is `tagged`'s filter over the objects there are, its
            // `RemoveFromArea` (0x00697060, where its possessor has an area, `CCItem::GetArea` 0x00753030) takes it off
            // lists the object's removal below ends, and its animation's release (0x00752B80) is the host's. So do a
            // placeable's, a trigger's and an area of effect's (`AIMaster::ClearAILevel` called by `CCPlaceable`'s
            // 0x00751160, `CCTrigger`'s 0x0079ADD0 and `CCAreaOfEffectObject`'s 0x007E5770): off list 0, or the list a
            // script moved it to.
            crate::ai::ai_level::clear_ai_level(self, id);
            // `~CCPlaceable` (0x00751160): if this placeable is the currently open container
            // (`GetTokenObject(L"Container") == this`), send `HideFullScreenGUIMessage` (0x0060B2E0:
            // `FinishFullScreenGUIForMode` + `PopAllFullScreens`) and `ClearTokenObject(L"Container")`.
            if initial_kind == ObjectType::Placeable && self.interface().open_container == Some(id) {
                crate::gui::full_screen::finish_full_screen_gui_for_mode(self, true);
                self.tell(crate::gui::PopAllFullScreens);
                let ui = self.interface_mut();
                ui.open_container = None;
                ui.open_container_can_add = false;
                ui.open_container_sound = None;
                ui.full_screen_panel = false;
            }
        }
        // Any pending death timer for this object dies with it.
        self.remove_part::<super::super::death_effect::PendingDeath>(id);
        // An object's destructor ends all its effects with the script events off (the effects holder's 0x007A16F0,
        // called from the object destructors at 0x0069A297 and 0x0068AADF: each valid effect through EndEffect
        // 0x007A0A90): no REMOVE_EFFECT is raised, but a native type's remove handler runs. The area of effect an
        // EFFECT_TYPE_AOE effect made (0x007A0520) is asked to be destroyed. The other native handlers (visuals,
        // movement rate, alpha) leave nothing in this world once their holder is gone.
        let areas: Vec<u32> = self.effects(id).map_or_else(Vec::new, |o| {
            o.valid()
                .filter(|e| e.kind == crate::game::effects::TYPE_AOE)
                .filter_map(|e| e.aoe_object_id)
                .collect()
        });
        for aoe in areas {
            crate::game::combat::aoe::area_of_effect_effect_ended(self, aoe);
        }
        // A placeable's destructor takes it out of its area first (`~CCPlaceable` 0x00751160 ->
        // `CCPlaceable::RemoveFromArea` 0x00750A60): its patch lifted from the grid.
        if initial_kind == ObjectType::Placeable {
            self.apply_current_walk_patch(id, crate::world::objects::walk_patch::PatchWrite::Lift);
        }
        if initial_kind == ObjectType::Area {
            self.creature_pools_mut().pools.retain(|p| p.area != id);
        }
        // What it holds, taken before its entity goes, for its items to go with it below, and the parts of its kind the
        // steps below read: an item's values, a creature's own fields.
        let holdings = self.holdings_mut(id).map_or_default(std::mem::take);
        let item = self.remove_part::<crate::game::items::ItemData>(id);
        let mut creature = self.remove_part::<crate::game::combat::CreatureData>(id);
        // `despawn_object` removes the object from the tag index, area lists, and `visible_objects`.
        let o = self.despawn_object(id)?;
        // ~CCObject (0x0069A140) ends every bark the object owns or takes part in, its voice's fade cut (`Clear(id, 0,
        // 1)`).
        let clear = crate::conversation::ambient::BarkClear::of(id, true);
        if !self.bark_clears().0.contains(&clear) {
            self.bark_clears_mut().0.push(clear);
        }
        // Its floaties go with it (`RemoveFloatiesOfOwner` 0x0063DD70, the floaty layer's `markers` for an object
        // gone), and its visual effects are stopped gracefully (`RemoveEffectsOfObject(id, true)` 0x0079EC20,
        // ~CCObject's at 0x0069A440). A creature's are destroyed at once before that (`~CCCreature` passes false, `PUSH
        // EBX` at 0x006BB373, CALL 0x006BB37C).
        self.tell(VisualOrder::Removal(VfxRemoval {
            object: id,
            gracefully: o.kind != ObjectType::Creature,
        }));
        // A creature that has a sound set (+0x980, its name's length, tested at 0x006BB3CD) lets its project go
        // (`SoundManager::UnloadProject` 0x005B8630, CALL 0x006BB3E4).
        if let Some(c) = &mut creature
            && !c.voice.sound_set.is_empty()
        {
            let set = std::mem::take(&mut c.voice.sound_set);
            self.tell(crate::gui::sound::SoundRequest::Project(
                crate::audio::sound_set::ProjectStep::Unload(set),
            ));
        }
        // ~CCObject (0x0069A140): each object attached to it (the +0x108 list, an area of effect an effect of another
        // made) has its link to its owner (+0x118) set to -1; it is taken off its own owner's list, which is derived
        // from the links here (`carry_attached`) and so needs no step. Each object is changed alone, so the pass takes
        // the entities in any order; one is marked changed only where it is.
        if self
            .0
            .components()
            .component_id::<crate::game::combat::aoe::AoeData>()
            .is_some()
        {
            let mut attached = self.0.query::<&mut crate::game::combat::aoe::AoeData>();
            for mut a in attached.iter_mut(&mut self.0) {
                if a.owner == id {
                    a.owner = OBJECT_INVALID;
                }
            }
        }
        // An area of effect gone leaves no creature listed in it (the engine's creature drops the id at its next
        // crossing, GetObjectById answering none).
        if o.kind == ObjectType::AreaOfEffect
            && self
                .0
                .components()
                .component_id::<crate::game::combat::CreatureData>()
                .is_some()
        {
            let mut creatures = self.0.query::<&mut crate::game::combat::CreatureData>();
            for mut c in creatures.iter_mut(&mut self.0) {
                if c.regions.contains(&id) {
                    c.regions.retain(|&a| a != id);
                }
            }
        }
        if let Some(item) = &item {
            crate::game::items::release(self, id, &o.tag, item);
        }
        // Destroy held items and runes directly from owned collections without collecting into a temporary Vec.
        for held in holdings.equipped.into_values() {
            self.destroy(held);
        }
        for held in holdings.weapon_sets.into_values() {
            self.destroy(held);
        }
        for held in holdings.inventory {
            self.destroy(held);
        }
        // An item's destructor (CCItem 0x00755F60) deletes each rune in its slots (+0x4BC) with it.
        if let Some(item) = item {
            for rune in item.runes {
                if rune != OBJECT_INVALID {
                    self.destroy(rune);
                }
            }
        }
        // A creature's destructor (0x006BAFE0) destroys its body bag (+0x790) with it only while the bag is still a
        // body bag (+0x600 != 0, 0x006BB17F; JZ 0x006BB185 skips it): the decay's `InitBodyBagFromCreature`
        // (0x007526F0) clears that flag, so a decayed corpse's bag stays, its link (+0x664) left as it was.
        let bag = creature
            .as_ref()
            .map_or(OBJECT_INVALID, crate::game::combat::body_bag::recorded_body_bag);
        if o.kind == ObjectType::Creature
            && self.get(bag).is_some_and(|b| b.kind == ObjectType::Placeable)
            && self.placeable(bag).is_some_and(|h| h.container.is_body_bag != 0)
        {
            self.destroy(bag);
        }
        Some(o)
    }
}
