//! Round & initiative order management with mid-combat joins, fallen party retention, and Delay.

use crate::core::rules::{SplitMix64, effective_tactics_rank, roll_initiative};
use crate::core::types::{CreatureSnapshot, Fighter, OrderSlot};

/// Ordered list of active combatants for the current encounter.
#[derive(Clone, Debug)]
pub struct TurnOrder {
    pub round: u32,
    fighters: Vec<Fighter>,
    active_index: usize,
    rng: SplitMix64,
}

impl Default for TurnOrder {
    fn default() -> Self {
        Self::new(0xDA07_0B5D_1234_5678)
    }
}

impl TurnOrder {
    pub const fn new(seed: u64) -> Self {
        Self {
            round: 1,
            fighters: Vec::new(),
            active_index: 0,
            rng: SplitMix64::new(seed),
        }
    }

    pub fn clear(&mut self) {
        self.round = 1;
        self.fighters.clear();
        self.active_index = 0;
    }

    pub fn is_empty(&self) -> bool {
        self.fighters.is_empty()
    }

    pub fn len(&self) -> usize {
        self.fighters.len()
    }

    pub fn fighters(&self) -> &[Fighter] {
        &self.fighters
    }

    pub fn fighter(&self, id: u32) -> Option<&Fighter> {
        self.fighters.iter().find(|f| f.id == id)
    }

    pub fn fighter_mut(&mut self, id: u32) -> Option<&mut Fighter> {
        self.fighters.iter_mut().find(|f| f.id == id)
    }

    pub fn contains(&self, id: u32) -> bool {
        self.fighters.iter().any(|f| f.id == id)
    }

    pub fn active(&self) -> Option<&Fighter> {
        self.fighters.get(self.active_index)
    }

    pub fn active_mut(&mut self) -> Option<&mut Fighter> {
        self.fighters.get_mut(self.active_index)
    }

    pub fn active_id(&self) -> Option<u32> {
        self.active().map(|f| f.id)
    }

    pub fn any_standing_party(&self) -> bool {
        self.fighters.iter().any(|f| f.is_party && !f.down)
    }

    pub fn any_standing_hostile(&self) -> bool {
        self.fighters.iter().any(|f| !f.is_party && !f.down)
    }

    /// Initializes a brand-new encounter from `snapshots`, rolling initiative and sorting
    /// descending (party members win ties, then deterministic object ID).
    pub fn start_fight(&mut self, snapshots: Vec<CreatureSnapshot>) {
        self.round = 1;
        self.active_index = 0;
        self.fighters = snapshots
            .into_iter()
            .map(|snap| {
                let init = roll_initiative(&mut self.rng, snap.dexterity, snap.survival_rank);
                let tactics = effective_tactics_rank(snap.in_party, snap.tactics_rank, snap.rank);
                Fighter::from_snapshot(snap, init, tactics)
            })
            .collect();
        self.sort_by_initiative();
    }

    /// Adds a newcomer joining an in-progress combat at the end of the current round (rolling
    /// their initiative for subsequent rounds).
    pub fn join_mid_fight(&mut self, snap: CreatureSnapshot) {
        if self.contains(snap.id) {
            return;
        }
        let init = roll_initiative(&mut self.rng, snap.dexterity, snap.survival_rank);
        let tactics = effective_tactics_rank(snap.in_party, snap.tactics_rank, snap.rank);
        self.fighters.push(Fighter::from_snapshot(snap, init, tactics));
    }

    /// Updates cached snapshots for all fighters already in the order, including `down` state
    /// (fallen party members stay in the order and automatically stand back up when revived).
    /// Any fighter missing from `snapshots` is marked non-existent so it is pruned cleanly instead
    /// of keeping a stale pre-death/pre-deactivation snapshot.
    pub fn refresh_snapshots(&mut self, snapshots: &[CreatureSnapshot]) {
        for f in &mut self.fighters {
            if let Some(snap) = snapshots.iter().find(|s| s.id == f.id) {
                f.name.clone_from(&snap.name);
                f.tactics_rank = effective_tactics_rank(snap.in_party, snap.tactics_rank, snap.rank);
                f.down = snap.dead;
                f.last_snapshot = snap.clone();
            } else {
                f.last_snapshot.exists = false;
                f.last_snapshot.active = false;
                f.down = true;
            }
        }
    }

    /// Removes dead enemies or vanished fighters while keeping `active_index` pointing at the same
    /// active fighter (or the next fighter if the active one was removed). Returns
    /// `(removed_ids, active_removed, wrapped_new_round)`.
    pub fn remove_where(&mut self, mut should_remove: impl FnMut(&Fighter) -> bool) -> (Vec<u32>, bool, bool) {
        let active_id = self.active_id();
        let mut removed = Vec::new();
        let mut active_removed = false;
        let mut idx = 0;
        while idx < self.fighters.len() {
            if should_remove(&self.fighters[idx]) {
                let id = self.fighters[idx].id;
                if Some(id) == active_id {
                    active_removed = true;
                }
                removed.push(id);
                self.fighters.remove(idx);
                if idx < self.active_index {
                    self.active_index -= 1;
                }
            } else {
                idx += 1;
            }
        }
        let mut new_round = false;
        if self.fighters.is_empty() {
            self.active_index = 0;
        } else if self.active_index >= self.fighters.len() {
            self.active_index = 0;
            self.round += 1;
            self.begin_new_round_order();
            new_round = true;
        }
        (removed, active_removed, new_round)
    }

    /// Whether the active fighter can delay its turn (at least one other standing fighter remains
    /// later in the current round and this fighter hasn't already delayed this round).
    pub fn can_delay_active(&self) -> bool {
        let Some(active) = self.active() else {
            return false;
        };
        if active.delayed_this_round || active.down {
            return false;
        }
        self.fighters.iter().skip(self.active_index + 1).any(|f| !f.down)
    }

    /// Moves the active fighter to the end of the current round. Returns `true` if delayed.
    pub fn delay_active(&mut self) -> bool {
        if !self.can_delay_active() {
            return false;
        }
        let mut fighter = self.fighters.remove(self.active_index);
        fighter.delayed_this_round = true;
        self.fighters.push(fighter);
        // `active_index` now automatically points to the next fighter in line!
        true
    }

    /// Advances to the next fighter; wraps to the next round (re-sorting by initiative) when the
    /// current round finishes. Returns `true` if a new round began.
    pub fn advance(&mut self) -> bool {
        if self.fighters.is_empty() {
            return false;
        }
        if self.active_index + 1 < self.fighters.len() {
            self.active_index += 1;
            false
        } else {
            self.round += 1;
            self.active_index = 0;
            self.begin_new_round_order();
            true
        }
    }

    /// Builds the ordered sequence of upcoming cards for the Turn Order Bar, matching
    /// `DAOTurnBased::TurnOrder::Upcoming(order.size())`: each combatant appears at most once.
    pub fn upcoming_slots(&self, max_slots: usize) -> Vec<OrderSlot> {
        if self.fighters.is_empty() || max_slots == 0 {
            return Vec::new();
        }
        let mut slots = Vec::with_capacity(self.fighters.len().min(max_slots) + 1);

        // Rest of current round (from active_index to end of current round)
        for (i, f) in self.fighters.iter().enumerate().skip(self.active_index) {
            if slots.len() >= max_slots {
                return slots;
            }
            slots.push(OrderSlot::Fighter {
                id: f.id,
                is_active: i == self.active_index,
            });
        }

        // Only wrap into next round for fighters who already acted this round.
        if self.active_index > 0 {
            if slots.len() < max_slots {
                slots.push(OrderSlot::RoundDivider { round: self.round + 1 });
            }
            for f in self.fighters.iter().take(self.active_index) {
                if slots.len() >= max_slots {
                    break;
                }
                slots.push(OrderSlot::Fighter {
                    id: f.id,
                    is_active: false,
                });
            }
        }
        slots
    }

    fn begin_new_round_order(&mut self) {
        for f in &mut self.fighters {
            f.delayed_this_round = false;
        }
        self.sort_by_initiative();
    }

    fn sort_by_initiative(&mut self) {
        self.fighters.sort_by(compare_fighters);
    }
}

fn compare_fighters(a: &Fighter, b: &Fighter) -> std::cmp::Ordering {
    b.initiative
        .cmp(&a.initiative)
        .then_with(|| b.is_party.cmp(&a.is_party))
        .then_with(|| a.id.cmp(&b.id))
}
