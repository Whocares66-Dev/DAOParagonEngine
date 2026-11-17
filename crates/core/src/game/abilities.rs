//! What a creature holds of its abilities between uses.
//!
//! A creature has abilities (talents, spells, skills and the abilities its items give), and of them it keeps four things:
//! which it holds, in the order each type was given; what their passives add to its properties, for the weapons it
//! wields; how long until each may be used again; and which sustained modes it has on. From that it answers the one
//! question the rest of the game asks, "may this ability be used now".
//!
//! The area decides very little. The engine never sets a cooldown, never takes a cost and never switches a mode on:
//! the scripts do all three through the commands here, and the area keeps what they said. The use itself (its command,
//! its conjure, its cast) is the commands' and combat's; a use asks the gate and nothing else of this area.
//!
//! The mechanisms, each a file:
//! - [`held`]: the four lists of abilities held, and with them the stats' other per-ability state (the cooldowns, the
//!   weapon style the passives stand for, the animation trees asked for);
//! - [`giving`]: an ability given and an ability taken, each one flow in the exe's order (`AddAbility` 0x0071EAC0,
//!   `RemoveAbility` 0x0071EF00);
//! - [`passives`]: what an ability's passive adds to the properties, put on at the giving, taken off at the taking, moved
//!   when the weapons change, and swapped out around a save's write;
//! - [`cooldowns`]: the timers, set by the scripts and run down by the creature's own update;
//! - [`lists`]: the lists a template and a save give, and the lists a save writes;
//! - [`gate`]: whether an ability may be used now (`CanUseAbility` 0x0071CE90) and its use conditions.
//!
//! The sustained modes switched on are the creature's modal list ([`crate::game::combat::modal`]: the list's one writer,
//! and the engine's requests to switch a mode off).

pub mod cooldowns;
pub mod gate;
pub mod giving;
pub mod held;
pub mod lists;
pub mod passives;

#[cfg(test)]
mod contract_tests;
