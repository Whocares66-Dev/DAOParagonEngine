//! A saved game's load, in the exe's order of steps (`GameModeLoading::UpdateGameLoad` 0x006C76F0, kind 2, one step a
//! call on `GameModeLoadingState`+0x64). The host reads the save's file and builds what each holder holds; this file
//! owns the order those parts reach the world in, where the order shows to a script or a player.
//!
//! The steps, and who carries each out here:
//! - Steps 1 to 4, the game paused, the old game unloaded, the world database reset: the host's start-over, which makes
//!   the world again with the controller and the loading mode kept ([`World::unload_module`]).
//! - Steps 5 to 0x10, the file parsed, the id pools, world timer and effect counter read, the module, its campaign
//!   state, the party object, the hero and the party read: the host's reading of the save into the new world. What the
//!   later steps apply is held back here ([`World::hold_for_game_load`]): the saved events, which step 0x12 appends
//!   behind what steps 8 and 0xB queued, and the saved selection, which step 0x15 applies after the placement.
//! - Steps 8 and 0xB, the module's MODULE_LOAD queued and its GETCHARSTAGE run, then the hero's ENTER queued to the
//!   module: the host's area build ([`crate::world::area::send_module_events`],
//!   [`crate::game::party::player::load_from_savegame`]), in the loading mode that took the load
//!   ([`World::ask_game_load`], the routine [`crate::game_modes::game_mode_loading::LoadRoutine::GameLoad`]).
//! - Step 0x11, the areas and their objects, each area built from a struct of the tree marked so
//!   ([`crate::save::marks::SaveMarks::area_built_from_tree`]): the host's.
//! - Steps 0x12, 0x15 and 0x16, the saved events appended to the queue; the party placed, each creature at its own
//!   saved place, the area's ENTER from the controlled creature, the creatures listed in the regions they stand in with
//!   no ENTER; the saved selection applied; every area's built-from-the-tree word cleared:
//!   [`World::place_party_after_load`].
//! - Step 0x17, the area steps asked for (kind 6) and the game unpaused: [`World::begin_area_load_steps`].
//!
//! A list swap (the areas area's) builds the areas it comes back to from the same tree, but clears their words before
//! its party is placed (0x006C8DFC): the area's own creatures are listed in silence and the party's arrival raises
//! ENTER. [`World::place_party_after_load`] holds both orders, so the placement's caller is the same.

use crate::world::World;
use crate::world::state::ai_master::ReadEvent;

/// What a saved game's load holds from the reading of the save until the step that applies it.
#[derive(Clone, Debug)]
pub struct GameLoad {
    /// The save's queued events (`AIMaster::Load` 0x0064AAD0, step 0x12).
    events: Vec<ReadEvent>,
    /// The creature the save had selected (`CCParty`'s `controlledIdAcrossLoad`, +0x208), none for -1: applied by
    /// `CCParty::RestoreSelection` (0x00638560) after the placement, step 0x15.
    selected: Option<u32>,
}

impl World {
    /// The host has read a save into this world (steps 5 to 0x10): what the later steps apply is held until them.
    /// `selected` is the save's selected creature, `OBJECT_INVALID` where it had none.
    pub fn hold_for_game_load(&mut self, events: Vec<ReadEvent>, selected: u32) {
        let selected = (selected != crate::scripting::value::OBJECT_INVALID).then_some(selected);
        self.pending_game_load_mut().0 = Some(GameLoad { events, selected });
    }

    /// Whether a saved game's load is held, read and waiting for its area to be built.
    pub fn game_load_held(&self) -> bool {
        self.pending_game_load().0.is_some()
    }

    /// Finish a list swap's silent region scan before the first party member is placed
    /// (0x006C8DFC). A full save load keeps the silence through selection restoration.
    pub(crate) fn prepare_party_arrival(&mut self, area: u32) {
        if !self.save_marks().any_built_from_tree() || self.game_load_held() {
            return;
        }
        let party = crate::game::party::membership::travelling(self);
        let own: Vec<u32> = self
            .ids()
            .into_iter()
            .filter(|&id| {
                self.get(id).zip(self.place(id)).is_some_and(|(o, place)| {
                    place.area == area
                        && o.kind == crate::world::state::object::ObjectType::Creature
                        && !party.contains(&id)
                })
            })
            .collect();
        crate::game::combat::aoe::regions_found_again(self, own);
        self.save_marks_mut().areas_built();
    }

    /// The party placed in `area` (`GameModeLoading::PlaceParty` 0x006C73C0), with what a save's load or a list swap
    /// does round it. `arrive` places the party, which raises the area's ENTER from the controlled creature
    /// (`CCArea::AddObject` 0x0068BF90).
    ///
    /// A saved game's load (steps 0x12 to 0x16): its saved events appended to the queue, in file order, behind the
    /// module's events and the hero's ENTER (step 0x12); the party placed; every creature listed in the regions it
    /// stands in while the areas' built-from-the-tree words still hold their ENTER back (the placement's and the areas
    /// of effect's scans); the saved selection applied (`RestoreSelection` 0x00638560); then every area's word cleared
    /// (step 0x16, 0x006C82BC). Anything else that built an area from the tree, a list swap: its words cleared before
    /// the party is placed (0x006C8DFC), once the area's own creatures are listed in silence, so the party's arrival is
    /// heard. Answers how many saved events the queue took back.
    pub fn place_party_after_load(&mut self, area: u32, arrive: impl FnOnce(&mut Self)) -> usize {
        let Some(load) = self.pending_game_load_mut().0.take() else {
            self.prepare_party_arrival(area);
            arrive(self);
            return 0;
        };
        // The hero and earlier area creatures can attack objects created later in step 0x11.
        // Resolve those references before restoring events, without replaying command startup.
        for id in self.ids() {
            self.bind_restored_attack(id);
        }
        let restored = self.load(load.events); // step 0x12, CALL 0x0064AAD0
        arrive(self); // step 0x15, CALL 0x006C73C0
        let everyone: Vec<u32> = self
            .ids()
            .into_iter()
            .filter(|&id| {
                self.get(id)
                    .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
            })
            .collect();
        crate::game::combat::aoe::regions_found_again(self, everyone);
        if let Some(selected) = load.selected {
            crate::game::party::selection::set_selection(self, selected, false); // CALL 0x00638560
        }
        self.save_marks_mut().areas_built(); // step 0x16, 0x006C82BC
        restored
    }
}
