//! How a visual effect ends from outside: the objects it is held against, and the requests of a frame that end effects
//! (`VfxManager::RemoveEffectsOfObject` 0x0079EC20, `Remove` 0x0079EAE0 into `StopEffect` 0x0079E3E0, `DestroyEffect`
//! 0x0079DF10).
//!
//! An effect is held against its owner (+0x450) and, for a crust row, the object whose model it is made over (+0x454).
//! What ends it, in the order the host asks:
//! 1. An object's end ends every effect it owns or is the crust target of: gracefully (a stop, the cessation played)
//!    from `CCObject::~CCObject` 0x0069A140, at once from a creature's destructor 0x006BAFE0, an area's 0x0068A7E0, a
//!    projectile's release 0x007E7680 and `CCObject::RemoveVisualEffects` 0x006978C0. Asked both ways, it ends at once.
//! 2. An object made inactive (`CCObject::SetActive` 0x00698CD0 calls `RemoveVisualEffects`): its effects go at once.
//! 3. The area left: the effects it holds at locations go with it (its contents destroyed, 0x00684760).
//! 4. The effect's own stop by its holder (`EffectsManager::RemoveVisualEffect` 0x007A0150 to the holder's slot 17,
//!    `CCObject::RemoveVfx` 0x00695360): at once where the holder asks it immediate, else a stop.
//!
//! Paragon departs in one point of shape: the exe's callers end an effect inside their own call; here core gathers a
//! frame's requests ([`Endings`]) and the host asks each effect's ending at its turn in the frame.

/// The objects a visual effect is held against: its owner (+0x450) and its crust target (+0x454). None for an effect
/// no game object placed (a room's model, a projectile's model).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EffectObjects {
    /// The owner, +0x450: an object or an area.
    pub owner: Option<u32>,
    /// The crust target, +0x454: the object whose model a crust row is made over.
    pub crust_target: Option<u32>,
}

impl EffectObjects {
    /// `VfxManager::CreateEffect` (0x0079E8A0) given no crust target, as every caller of `Place` (0x0079EDC0) but the
    /// paper doll's copy (`DuplicateAttachedEffects` 0x0079EF50) gives it: the owner is the descriptor's object (+4,
    /// stored at 0x0079E97D); a crust row (the row's `CrustEffect`, tested at 0x0079E94A) on an owner the client finds
    /// has as its crust target the id its owner's model answers (the model's slot 0x3C, CALL at 0x0079E98E, stored at
    /// 0x0079E990).
    ///
    /// `model` is that answer, none where the owner gives no model (an area, which `GetObjectById` does not find; an
    /// item with no wearer, 0x00753E82). An object's own model answers the object's id (`CollectEffectsOfObject`
    /// 0x0079E4C0 matches models' answers against owners, which are object ids). An item worn answers its wearer's id:
    /// its model is the wearer's weapon model or the wearer's own (`CCItem::GetModelObject` 0x00753E70,
    /// `crate::game::items::model_object`), and the weapon model is made with the wearer's id (`EquipWeaponModel`
    /// 0x006A6940 is handed the creature's id and passes it through `LoadWeaponAndApplyTint` 0x006A1240 and
    /// `AnimBaseWield::LoadWeapon` 0x00A672F0 to `AnimModelLods::LoadModel` 0x00A68B30), as a placeable's model is made
    /// with its own id (`CCPlaceable::LoadModel` 0x00752600). That the weapon model's slot 0x3C answers that id is
    /// inferred (dev/inferences.csv).
    pub fn create(owner: u32, crust_row: bool, model: Option<u32>) -> Self {
        Self {
            owner: Some(owner),
            crust_target: model.filter(|_| crust_row),
        }
    }

    /// `RemoveEffectsOfObject`'s test: the effect is the object's where its owner (the compare at 0x0079EC64) or its
    /// crust target (0x0079EC6C) is the object.
    pub fn is_of(&self, object: u32) -> bool {
        self.owner == Some(object) || self.crust_target == Some(object)
    }

    /// How the effect ends by the objects' ends asked, each an object and whether gracefully: where any is its object
    /// ([`Self::is_of`]), else none.
    pub fn ending_by(&self, object_ends: &[(u32, bool)]) -> Option<Ending> {
        if object_ends.is_empty() || (self.owner.is_none() && self.crust_target.is_none()) {
            return None;
        }
        let mut strongest = None;
        for &(object, gracefully) in object_ends {
            if !self.is_of(object) {
                continue;
            }
            if !gracefully {
                return Some(Ending::Destroy);
            }
            strongest = Some(Ending::Stop);
        }
        strongest
    }
}

/// How an effect ends. Ordered so the stronger wins: an effect asked both ways ends at once, as the exe's calls do in
/// either order (destroyed first, the graceful call finds it gone; stopped first, the destroy still takes it at once).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ending {
    /// A stop not immediate (`Remove(handle, 0)` 0x0079EAE0 into `StopEffect` 0x0079E3E0): its cessation plays, as
    /// [`super::phases::EffectLife::stop`] says.
    Stop,
    /// `DestroyEffect` (0x0079DF10): gone at once, no cessation.
    Destroy,
}

impl Ending {
    /// The ending of an effect matched by object ends of these `stopGracefully`s (the `TEST BL,BL` at 0x0079EC74): a
    /// destroy wins over a stop; none, no ending.
    pub fn strongest(stop_gracefully: impl IntoIterator<Item = bool>) -> Option<Self> {
        let mut strongest = None;
        for gracefully in stop_gracefully {
            if !gracefully {
                return Some(Self::Destroy);
            }
            strongest = Some(Self::Stop);
        }
        strongest
    }
}

/// An effect's key with its holder: the holder's id and the game effect's id on it, as the effects area names the
/// visuals it asks for (`crate::game::effects::visuals::Order`). The exe's handle is the effect's object id, which
/// the holder's game effect keeps (+0x74).
pub type EffectKey = (u32, i32);

/// The requests of a frame that end effects, gathered from the world's lists, each effect then asked its ending.
#[derive(Clone, Debug, Default)]
pub struct Endings {
    /// Objects ended, each with `stopGracefully`.
    object_ends: Vec<(u32, bool)>,
    /// Sorted unique object ids made inactive.
    deactivated: Vec<u32>,
    /// Sorted unique holders' own stops, by effect: `Some(immediate)` while unclaimed, `None` once claimed.
    stops: Vec<(EffectKey, Option<bool>)>,
    /// Number of unclaimed entries remaining in `stops`.
    remaining_stops: usize,
    /// The area left, whose located effects go.
    left_area: Option<u32>,
}

impl Endings {
    /// A frame's requests: the objects ended (with `stopGracefully`), the objects whose activity changed (made active
    /// or not), the holders' stops (holder, id, immediate) and the area left, if any.
    pub fn new(
        object_ends: Vec<(u32, bool)>,
        activity: &[(u32, bool)],
        stops: impl IntoIterator<Item = (EffectKey, bool)>,
        left_area: Option<u32>,
    ) -> Self {
        let mut deactivated: Vec<u32> = activity.iter().filter(|a| !a.1).map(|a| a.0).collect();
        if deactivated.len() > 1 {
            deactivated.sort_unstable();
            deactivated.dedup();
        }
        let mut stops: Vec<(EffectKey, Option<bool>)> = stops.into_iter().map(|(k, v)| (k, Some(v))).collect();
        if stops.len() > 1 {
            stops.sort_by_key(|&(k, _)| k);
            // Keep the last entry for each duplicate key, matching BTreeMap::from_iter.
            let mut write = 0;
            for read in 0..stops.len() {
                if read + 1 < stops.len() && stops[read].0 == stops[read + 1].0 {
                    continue;
                }
                stops[write] = stops[read];
                write += 1;
            }
            stops.truncate(write);
        }
        let remaining_stops = stops.len();
        Self {
            object_ends,
            deactivated,
            stops,
            remaining_stops,
            left_area,
        }
    }

    /// Whether nothing is asked.
    pub fn is_empty(&self) -> bool {
        self.object_ends.is_empty()
            && self.deactivated.is_empty()
            && self.remaining_stops == 0
            && self.left_area.is_none()
    }

    /// The objects ended, each with `stopGracefully`.
    pub fn object_ends(&self) -> &[(u32, bool)] {
        &self.object_ends
    }

    fn is_deactivated(&self, objects: EffectObjects) -> bool {
        if self.deactivated.is_empty() {
            return false;
        }
        objects
            .owner
            .is_some_and(|id| self.deactivated.binary_search(&id).is_ok())
            || objects
                .crust_target
                .is_some_and(|id| self.deactivated.binary_search(&id).is_ok())
    }

    /// How an effect held against `objects` and keyed `key` ends this frame, in the order of the module's head;
    /// `drawn_on` is the ending asked of the entity it is drawn on, for an effect no game object placed. The holder's
    /// stop of the effect is taken: a stop asked for an effect no longer seen is left for [`Self::unclaimed_stops`].
    pub fn ending(
        &mut self,
        objects: EffectObjects,
        key: Option<EffectKey>,
        drawn_on: Option<Ending>,
    ) -> Option<Ending> {
        if drawn_on == Some(Ending::Destroy) {
            return Some(Ending::Destroy);
        }
        let by_object = objects.ending_by(&self.object_ends).max(drawn_on);
        if by_object == Some(Ending::Destroy) || self.is_deactivated(objects) {
            return Some(Ending::Destroy);
        }
        if by_object.is_some() {
            return by_object;
        }
        let key = key?;
        if self.left_area == Some(key.0) {
            return Some(Ending::Destroy);
        }
        if self.remaining_stops == 0 {
            return None;
        }
        let idx = self.stops.binary_search_by_key(&key, |&(k, _)| k).ok()?;
        let immediate = self.stops[idx].1.take()?;
        self.remaining_stops -= 1;
        Some(if immediate { Ending::Destroy } else { Ending::Stop })
    }

    /// The holders' stops no effect has taken: those of effects not yet drawn, which the host keeps for the next frame.
    pub fn unclaimed_stops(self) -> impl Iterator<Item = (EffectKey, bool)> {
        self.stops
            .into_iter()
            .filter_map(|(key, immediate)| immediate.map(|immediate| (key, immediate)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a creature's object id.
    const WEARER: u32 = 0x10;
    /// Fixture: the id of an item it wields.
    const ITEM: u32 = 0x20;
    /// Fixture: another object.
    const OTHER: u32 = 0x30;
    /// Fixture: an area's object id.
    const AREA: u32 = 0x40;

    /// `CreateEffect` (0x0079E8A0), case by case: the owner and crust target an effect is held against, from the
    /// descriptor's object, whether the row is a crust, and the id its owner's model answers.
    #[test]
    fn an_effect_is_held_against_its_owner_and_crust_target() {
        let cases: &[(&str, u32, bool, Option<u32>, Option<u32>)] = &[
            // 0x0079E94A: a row that is no crust never asks the model.
            ("no crust on a wielded item", ITEM, false, Some(WEARER), None),
            ("no crust on an object found", WEARER, false, Some(WEARER), None),
            // 0x0079E95F and 0x0069A100.
            (
                "a crust on an object is over the object itself",
                WEARER,
                true,
                Some(WEARER),
                Some(WEARER),
            ),
            // 0x00753E70 and 0x0079EC6C (issue #478).
            (
                "a crust on a wielded item is over its wearer",
                ITEM,
                true,
                Some(WEARER),
                Some(WEARER),
            ),
            // 0x00753E79-0x00753E82, 0x0079E946.
            ("a crust on an item with no wearer has none", ITEM, true, None, None),
            // 0x0067C070: the area writes its own id (0x0067C09E); no model answers for it.
            ("a crust the area holds has none", AREA, true, None, None),
            ("another row the area holds has none", AREA, false, None, None),
            // 0x0079E990: the model's answer, not the owner.
            (
                "the crust target is the model's answer",
                ITEM,
                true,
                Some(OTHER),
                Some(OTHER),
            ),
        ];
        for &(case, owner, crust, model, target) in cases {
            let e = EffectObjects::create(owner, crust, model);
            assert_eq!((e.owner, e.crust_target), (Some(owner), target), "{case}");
            assert!(e.is_of(owner), "{case}");
        }
        assert!(!EffectObjects::default().is_of(WEARER), "an effect no object placed");
    }

    /// `RemoveEffectsOfObject` (0x0079EC20), case by case: how an effect held against an owner and crust target ends by
    /// the objects' ends asked. Its owner (0x0079EC64) or crust target (0x0079EC6C) matches; graceful is a stop
    /// (0x0079EC85), not graceful a destroy (0x0079EC8F); a destroy wins over a stop in either order.
    #[test]
    fn an_objects_end_ends_the_effects_held_against_it() {
        let wielded_crust = EffectObjects::create(ITEM, true, Some(WEARER));
        let own = EffectObjects::create(WEARER, false, None);
        let cases: &[(&str, EffectObjects, &[(u32, bool)], Option<Ending>)] = &[
            ("the owner's, gracefully", own, &[(WEARER, true)], Some(Ending::Stop)),
            ("the owner's, at once", own, &[(WEARER, false)], Some(Ending::Destroy)),
            (
                "the crust target's, gracefully",
                wielded_crust,
                &[(WEARER, true)],
                Some(Ending::Stop),
            ),
            (
                "the crust target's, at once",
                wielded_crust,
                &[(WEARER, false)],
                Some(Ending::Destroy),
            ),
            (
                "another object's",
                EffectObjects::create(ITEM, true, Some(OTHER)),
                &[(WEARER, true), (WEARER, false)],
                None,
            ),
            ("no object's", EffectObjects::default(), &[(WEARER, false)], None),
            ("nothing asked", own, &[], None),
            (
                "a destroy after a stop",
                wielded_crust,
                &[(WEARER, true), (ITEM, false)],
                Some(Ending::Destroy),
            ),
            (
                "a destroy before a stop",
                wielded_crust,
                &[(ITEM, false), (WEARER, true)],
                Some(Ending::Destroy),
            ),
            (
                "another's destroy beside a stop",
                wielded_crust,
                &[(OTHER, false), (WEARER, true)],
                Some(Ending::Stop),
            ),
        ];
        for &(case, objects, ends, ending) in cases {
            assert_eq!(objects.ending_by(ends), ending, "{case}");
        }
    }

    /// 0x0079EC40-0x0079EC96: the walk takes every effect of the object, not the first alone.
    #[test]
    fn an_objects_end_takes_every_effect_of_it() {
        let effects = [
            EffectObjects::create(WEARER, false, None),
            EffectObjects::create(ITEM, true, Some(WEARER)),
            EffectObjects::create(OTHER, false, None),
        ];
        let ended: Vec<_> = effects.iter().map(|e| e.ending_by(&[(WEARER, true)])).collect();
        assert_eq!(ended, [Some(Ending::Stop), Some(Ending::Stop), None]);
    }

    /// The order of the module's head: a deactivation, a destroy by an object, the area left and an immediate stop end
    /// at once; a graceful object end and a holder's stop not immediate stop; a stop asked for an effect not seen is
    /// left over for the next frame.
    #[test]
    fn a_frames_requests_end_each_effect_once_and_the_strongest_way() {
        let key = (WEARER, 7);
        let own = EffectObjects::create(WEARER, false, None);
        let mut endings = Endings::new(vec![], &[], [(key, false), ((WEARER, 8), true)], None);
        assert_eq!(
            endings.ending(own, Some(key), None),
            Some(Ending::Stop),
            "the holder's stop"
        );
        assert_eq!(endings.ending(own, Some(key), None), None, "taken once");
        assert_eq!(endings.unclaimed_stops().collect::<Vec<_>>(), [((WEARER, 8), true)]);

        let mut endings = Endings::new(vec![(WEARER, true)], &[(WEARER, false)], [], None);
        assert_eq!(
            endings.ending(own, Some(key), None),
            Some(Ending::Destroy),
            "made inactive wins"
        );
        let mut endings = Endings::new(vec![], &[(WEARER, true)], [(key, true)], None);
        assert_eq!(
            endings.ending(own, Some(key), None),
            Some(Ending::Destroy),
            "an immediate stop"
        );
        let mut endings = Endings::new(vec![], &[], [], Some(AREA));
        let located = EffectObjects::create(AREA, false, None);
        assert_eq!(
            endings.ending(located, Some((AREA, -1)), None),
            Some(Ending::Destroy),
            "the area left"
        );
        assert_eq!(
            endings.ending(own, None, Some(Ending::Stop)),
            Some(Ending::Stop),
            "its entity's end"
        );
        assert!(Endings::default().is_empty());
    }

    #[test]
    fn duplicate_stops_keep_last_and_sorted_deactivations_match_crust_targets() {
        let key_a = (WEARER, 2);
        let key_b = (ITEM, 1);
        let mut endings = Endings::new(
            vec![],
            &[(OTHER, false), (WEARER, false), (OTHER, false), (ITEM, true)],
            [(key_a, false), (key_b, false), (key_a, true)],
            None,
        );
        let crust = EffectObjects::create(ITEM, true, Some(WEARER));
        assert_eq!(endings.ending(crust, None, None), Some(Ending::Destroy));
        let other = EffectObjects::create(AREA, false, None);
        assert_eq!(endings.ending(other, Some(key_a), None), Some(Ending::Destroy));
        assert_eq!(endings.ending(other, Some(key_a), None), None);
        assert_eq!(endings.unclaimed_stops().collect::<Vec<_>>(), [(key_b, false)]);
    }
}
