//! Pure deterministic turn-based combat core (zero Bevy/engine runtime coupling).

pub mod machine;
pub mod party_tactics;
pub mod rules;
pub mod turn_order;
pub mod types;

#[cfg(test)]
mod tests;
