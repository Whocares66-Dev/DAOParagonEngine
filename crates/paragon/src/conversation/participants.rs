//! A conversation's participants: the creatures its line cuts have bound (`Conversation` +0x70, 0x14-byte records, DAOLib
//! dev/CUTSCENES.md and dev/PLOTS.md; the layout of `Conversation::Participant` is LY06's).
//!
//! The engine keeps one list, and the cut and the dialogue mode only ask it:
//!
//! - `AddParticipant` (0x007F19E0) clears the mark of a record that exists, else appends one (unbound, unmarked).
//! - `BindParticipant` (0x007F1E90), from `CutscenePlayer::BindObject` (0x007CF390) when the player has a conversation:
//!   adds, and on the first bind only (the record not bound) does the binding (`BindLookAt` 0x007F2460: the module told
//!   event 86, the creature stopped, its commands cleared); the record is then bound and unmarked. A creature already bound
//!   is not bound again: consecutive line cuts with the same actor do not stop it twice.
//! - `MarkParticipantForRemoval` (0x007F0770), from `CutscenePlayer::UnbindObject` (0x007CF3D0), as a line cut is torn down:
//!   the mark only, the creature stays bound.
//! - `ReleaseParticipant` (0x007F0790) acts only on a bound record (`ReleaseLookAt` 0x007F2800), and leaves it unbound AND
//!   marked. `ReleaseAllParticipants(onlyMarked)` (0x007F0870) releases each record, or each marked one. `RemoveMarked`
//!   (0x007F12E0) releases the marked, then erases them; `RemoveParticipant` (0x007F1370) releases one, then erases it.
//! - The callers: a line without a cut (`ShowLine` 0x0068E250) removes the marked and releases all; a line's cut with
//!   StageAtCurrentLocation (`MakeLineCutscene` 0x007F0960) releases every one but the line's speaker and the conversation's
//!   player (+0x30); the conversation's end and its ambient switch release all. A line's cut that follows another releases
//!   nothing.
//!
//! This file is the list and its rules, with no world in it: each call answers the creatures whose binding or release is
//! due, for the caller to do (`bind_effects`, `release_effects`).

use crate::scripting::ScriptWorld;

#[derive(Clone, Debug, PartialEq)]
struct Participant {
    id: u32,
    bound: bool,
    marked: bool,
    /// The bind froze the creature (it was not already held), so its release gives its update back.
    froze: bool,
}

#[derive(Default, Debug)]
pub struct Participants(Vec<Participant>);

impl Participants {
    fn find(&mut self, id: u32) -> Option<&mut Participant> {
        self.0.iter_mut().find(|p| p.id == id)
    }

    /// `AddParticipant` (0x007F19E0).
    pub fn add(&mut self, id: u32) {
        match self.find(id) {
            Some(p) => p.marked = false,
            None => self.0.push(Participant {
                id,
                bound: false,
                marked: false,
                froze: false,
            }),
        }
    }

    /// `BindParticipant` (0x007F1E90): whether the creature is to be bound now, which is on its first bind only.
    pub fn bind(&mut self, id: u32) -> bool {
        self.add(id);
        let Some(p) = self.find(id) else { return false };
        p.marked = false;
        !std::mem::replace(&mut p.bound, true)
    }

    /// That a bind found the creature not yet held, and froze it.
    pub fn froze(&mut self, id: u32) {
        if let Some(p) = self.find(id) {
            p.froze = true;
        }
    }

    /// `MarkParticipantForRemoval` (0x007F0770).
    pub fn mark(&mut self, id: u32) {
        if let Some(p) = self.find(id) {
            p.marked = true;
        }
    }

    /// The creatures bound now, in list order.
    pub fn bound_ids(&self) -> Vec<u32> {
        self.0.iter().filter(|p| p.bound).map(|p| p.id).collect()
    }

    #[cfg(test)]
    pub fn is_bound(&self, id: u32) -> bool {
        self.0.iter().any(|p| p.id == id && p.bound)
    }

    /// `ReleaseParticipant` (0x007F0790): the creature to release, if it was bound. It stays in the list, unbound and marked.
    pub fn release(&mut self, id: u32) -> Option<Released> {
        let p = self.find(id).filter(|p| p.bound)?;
        p.bound = false;
        p.marked = true;
        Some(Released {
            id,
            froze: std::mem::take(&mut p.froze),
        })
    }

    /// `ReleaseAllParticipants` (0x007F0870), in list order.
    pub fn release_all(&mut self, only_marked: bool) -> Vec<Released> {
        let ids: Vec<u32> = self
            .0
            .iter()
            .filter(|p| !only_marked || p.marked)
            .map(|p| p.id)
            .collect();
        ids.into_iter().filter_map(|id| self.release(id)).collect()
    }

    /// `RemoveMarkedParticipants` (0x007F12E0): the marked released, then erased.
    pub fn remove_marked(&mut self) -> Vec<Released> {
        let released = self.release_all(true);
        self.0.retain(|p| !p.marked);
        released
    }

    /// `RemoveParticipant` (0x007F1370): one released, then erased.
    #[cfg(test)]
    pub fn remove(&mut self, id: u32) -> Option<Released> {
        let released = self.release(id);
        self.0.retain(|p| p.id != id);
        released
    }

    /// `MakeLineCutscene`'s release for a StageAtCurrentLocation line (0x007F0960): every participant but the line's speaker
    /// and the conversation's player, each as `ReleaseParticipant`.
    pub fn release_others(&mut self, speaker: u32, player: u32) -> Vec<Released> {
        let ids: Vec<u32> = self
            .0
            .iter()
            .map(|p| p.id)
            .filter(|&id| id != speaker && id != player)
            .collect();
        ids.into_iter().filter_map(|id| self.release(id)).collect()
    }
}

/// A creature let go: whether the bind froze it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Released {
    pub id: u32,
    pub froze: bool,
}

/// What binding a creature does to the world (`BindLookAt` 0x007F2460, as far as the world holds it): the module told
/// EVENT_TYPE_CREATURE_ENTERS_DIALOGUE (86), its commands cleared, and held from its own update. Whether it was frozen by
/// this, for the release.
pub fn bind_effects(world: &mut ScriptWorld, object: u32) -> bool {
    enters_dialogue(world, object);
    world.0.clear_all_commands(object);
    world.0.frozen.insert(object)
}

/// EVENT_TYPE_CREATURE_ENTERS_DIALOGUE (86) for a creature, told to the module from the creature, delivered now: at a cut's
/// bind of it (`BindLookAt` 0x007F2460), and once for a line with no cut whose speaker is a creature (`ShowLine` 0x0068E250,
/// `AIMaster::DeliverNow(speaker, module, 10, event)`; `paragon_core::staging::sends_enters_dialogue`).
pub fn enters_dialogue(world: &mut ScriptWorld, object: u32) {
    let module = world.0.module();
    let mut e = paragon_core::EventData::new(paragon_core::staging::EVENT_CREATURE_ENTERS_DIALOGUE);
    e.target = module;
    e.creator = object;
    e.objects = vec![object];
    let now = world.0.now;
    world.0.queue(paragon_core::Queued {
        at: now,
        event: e,
        script: None,
    });
}

/// What releasing a creature does (`ReleaseLookAt` 0x007F2800, as far as the world holds it): its own update back where the
/// bind took it, its CREATURE_SPAWN_DEAD read again (0x007F2B12), and its looks built again from what it has equipped
/// (RebuildAppearanceFromEquipment, at 0x007F2881: the cut's worn-set dropped).
pub fn release_effects(world: &mut ScriptWorld, released: &[Released]) {
    for r in released {
        if r.froze {
            world.0.frozen.remove(&r.id);
        }
        world.0.spawn_dead_pending.push(r.id);
        if let Some(o) = world.0.get_mut(r.id) {
            o.state.remove(crate::creature::character::CUT_WORN);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(released: &[Released]) -> Vec<u32> {
        released.iter().map(|r| r.id).collect()
    }

    /// 0x007F1E90: the binding is done on the first bind only; a creature a cut marked and the next cut binds again keeps its
    /// binding (the mark gone).
    #[test]
    fn a_creature_is_bound_once_through_consecutive_cuts() {
        let mut list = Participants::default();
        assert!(list.bind(7));
        assert!(!list.bind(7));
        list.mark(7);
        assert!(!list.bind(7), "bound again by the next cut: no second binding");
        assert!(list.is_bound(7));
        // Its mark was cleared: nothing is removed.
        assert!(list.remove_marked().is_empty());
        assert!(list.is_bound(7));
    }

    /// 0x007F0790: only a bound record is released; it stays, unbound and marked, and is erased by RemoveMarked.
    #[test]
    fn a_release_acts_on_a_bound_record_only_and_leaves_it_marked() {
        let mut list = Participants::default();
        list.add(1);
        assert!(list.release(1).is_none(), "added, never bound");
        assert!(list.bind(2));
        list.froze(2);
        let released = list.release(2).expect("bound");
        assert_eq!(released, Released { id: 2, froze: true });
        assert!(list.release(2).is_none(), "released once");
        assert!(list.bind(2), "released, it binds afresh");
    }

    /// 0x007F12E0 and 0x007F0870: the marked are released and erased; ReleaseAll(false) releases every bound one.
    #[test]
    fn a_line_without_a_cut_removes_the_marked_and_releases_all() {
        let mut list = Participants::default();
        for id in [1, 2, 3] {
            assert!(list.bind(id));
        }
        // A line's cut was torn down: actors 1 and 3 marked, and 2 bound again by the next cut (mark cleared).
        list.mark(1);
        list.mark(2);
        list.mark(3);
        list.add(2);
        assert_eq!(ids(&list.remove_marked()), [1, 3]);
        assert!(!list.is_bound(1) && list.is_bound(2));
        assert_eq!(ids(&list.release_all(false)), [2]);
        assert!(list.release_all(false).is_empty());
        // A creature released and erased binds afresh.
        assert!(list.bind(1));
    }

    /// 0x007F0960: a StageAtCurrentLocation cut lets go of every participant but the speaker and the player.
    #[test]
    fn a_stage_at_current_location_cut_keeps_the_speaker_and_the_player() {
        let mut list = Participants::default();
        for id in [10, 11, 12, 13] {
            list.bind(id);
        }
        assert_eq!(ids(&list.release_others(11, 13)), [10, 12]);
        assert!(list.is_bound(11) && list.is_bound(13));
        assert_eq!(ids(&list.remove(11).into_iter().collect::<Vec<_>>()), [11]);
    }
}
