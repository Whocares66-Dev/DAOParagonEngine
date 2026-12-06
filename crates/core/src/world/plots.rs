//! Plots: the game's story state. A plot is a record of a `.plo` file (plot.rs); the party's plot manager (manager.rs) holds
//! every plot and the party's stored flags of it; a flag is read and set through one door (flags.rs), and a flag set TRUE
//! tells the journal, the codex, the tutorials and the map what changed (told.rs); the journal (journal.rs) keeps what the
//! player has been told; a new game, a load and a save go through saves.rs.
//!
//! What happens, in order: the host gives the plot files once, when the world is made, and every plot is entered with its
//! file's flags; while the game runs, the scripts, the conversations and the job board read and set flags, a set possibly
//! filing, updating or completing a quest, unlocking a codex article or queuing a tutorial page; a save writes every plot's
//! flags and the journal, and a load puts them back and replays the journal through its own rules.
//!
//! What a script, a player or a save can observe of all this is asked by contract_tests.rs.

pub mod flags;
pub mod journal;
pub mod manager;
pub mod plot;
pub mod saves;
pub mod told;

#[cfg(test)]
mod contract_tests;

use crate::world::World;
use crate::world::objects::plot_actions::PlotActions;
use crate::world::plots::journal::Journal;
use crate::world::plots::manager::PlotManager;

/// The story's plots as the world keeps them: one resource of the Bevy world under [`World`], the plots' concern of
/// what `WorldState` held (#532, the objects' plan, section 3: the world's fields that are no object's become
/// resources, one per concern). The rules reach it through [`World::plots`] and [`World::plots_mut`], a host through
/// `Res<Plots>`; a new world has the default ([`World::install`]), a world moved in or a module unloaded brings its
/// own.
#[derive(Clone, Debug, Default, bevy_ecs::resource::Resource)]
pub struct Plots {
    /// The party's plot manager: every plot of the install's files and the party's stored flags of it (manager.rs).
    pub manager: PlotManager,
    /// The plot actions control (world/objects/plot_actions.rs).
    pub actions: PlotActions,
    /// The journal: what the player has been told of the story, which a flag set TRUE tells (journal.rs, told.rs) and a
    /// save keeps.
    pub journal: Journal,
}

impl World {
    /// The story's plots: the plot manager, the plot actions control and the journal ([`Plots`]).
    pub fn plots(&self) -> &Plots {
        self.ecs().resource::<Plots>()
    }

    /// [`World::plots`], to change them.
    pub fn plots_mut(&mut self) -> &mut Plots {
        self.ecs_mut().resource_mut::<Plots>().into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: the active quest each world keeps.
    const MADE: &str = "made_quest";
    const NEXT: &str = "next_quest";

    /// When a world made beside is moved into a Bevy world (a host's start, a test's), the plots it kept shall be the
    /// rules' world's; when a module is unloaded for the next, the next module's plots shall stand in their place.
    #[test]
    fn the_plots_come_with_the_world_moved_in_and_the_next_module() {
        let mut made = World::default();
        made.plots_mut().journal.active_quest = MADE.to_owned();
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(world.plots().journal.active_quest, MADE);
        let mut next = World::default();
        next.plots_mut().journal.active_quest = NEXT.to_owned();
        world.unload_module(next);
        assert_eq!(world.plots().journal.active_quest, NEXT);
    }
}
