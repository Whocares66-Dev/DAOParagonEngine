//! A death effect's unfinished death, and what the world keeps of the deaths: the dying and the corpses' decay
//! ([`Deaths`]). To go to `game/effects/`.

use crate::world::World;

/// A creature a death effect took, whose death is not finished yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dying {
    pub creature: u32,
    /// The death effect's creator, the killer EVENT_TYPE_DEATH carries.
    pub killer: u32,
    /// When the death is finished (the world's time): the end of its ExecuteEffect's step (sub-action 51, 0x007AAC10,
    /// whose first tick sets the timer and whose later ticks raise DEATH once it is out). None while that command is
    /// gone, ended before DEATH by a clear of static commands (`ClearCurrentCommand` 0x0073C730) or a deactivation: no
    /// DEATH comes until the creature's update queues the command again (0x006BE6FF) and its first tick starts the step
    /// afresh.
    pub due: Option<f64>,
}

/// What the world keeps of the deaths: the creatures a death effect took whose death is not finished, and the corpses'
/// decay. One resource of the Bevy world under [`World`], the deaths' concern of what `WorldState` held (#532, the
/// objects' plan, section 3). The rules reach it through [`World::deaths`] and [`World::deaths_mut`], a host through
/// `Res<Deaths>`; a new world has the default ([`World::install`]), a world moved in or a module unloaded brings its
/// own.
#[derive(Clone, Debug, Default, bevy_ecs::resource::Resource)]
pub struct Deaths {
    /// Creatures a death effect took, for the host to play their death (effects.rs). `expire_effects` finishes each
    /// `effects::death::DEATH_DELAY` after it was taken; a host playing the death animation moves the time with
    /// `play_death`.
    pub dying: Vec<Dying>,
    /// The corpses' decay globals and the corpses waiting to fade (decay.rs).
    pub decay: crate::game::combat::decay::Decays,
}

impl World {
    /// What the world keeps of the deaths ([`Deaths`]).
    pub fn deaths(&self) -> &Deaths {
        self.ecs().resource::<Deaths>()
    }

    /// [`World::deaths`], to change it.
    pub fn deaths_mut(&mut self) -> &mut Deaths {
        self.ecs_mut().resource_mut::<Deaths>().into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: the creature dying in each world.
    const MADE: u32 = 101;
    const NEXT: u32 = 202;

    /// A death begun for `creature`, its killer none and its step not yet started.
    fn dying(creature: u32) -> Dying {
        Dying {
            creature,
            killer: crate::scripting::value::OBJECT_INVALID,
            due: None,
        }
    }

    /// When a world made beside is moved into a Bevy world (a host's start, a test's), the deaths it kept shall be the
    /// rules' world's; when a module is unloaded for the next, the next module's shall stand in their place.
    #[test]
    fn the_deaths_come_with_the_world_moved_in_and_the_next_module() {
        let mut made = World::default();
        made.deaths_mut().dying.push(dying(MADE));
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(world.deaths().dying, [dying(MADE)]);
        let mut next = World::default();
        next.deaths_mut().dying.push(dying(NEXT));
        world.unload_module(next);
        assert_eq!(world.deaths().dying, [dying(NEXT)]);
    }
}
