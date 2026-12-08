//! Pure grid and search contracts.
use super::contract_support::*;
/// A door's cell kind (a shut door's patch), which bars a leg and blocks an end.
const DOOR: u8 = 7;
/// A wall's cell kind: no step onto it.
const WALL: u8 = 8;
/// The cell kind off the walkable ground: no step out of it either.
const OUTSIDE: u8 = 9;
/// The kind the walk grid answers for a cell off it (0x00A49070).
const OFF_THE_GRID: u8 = 9;
/// An ordinary creature's stamp kind.
const STANDING: u8 = 6;
/// A ghost's stamp kind.
const GHOST: u8 = 5;
/// The kind a lifted patch leaves.
const OPENED: u8 = 1;

/// The ring counter's lowest bit in a cell's byte (bits 6 and 7).
const RING_ONE: u8 = 0x40;
/// A triangle wound as a melee ring's places are (centre, vertex, next vertex clockwise from +Y) holding cell (0, 0)'s
/// middle (0.25, 0.25) on the test grids.
const CLOCKWISE: [Vec2; 3] = [Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(1.0, 0.0)];

mod abstraction;
mod cells;
mod ends;
mod legs;
mod open_list;
mod planning;
mod request;
mod search;
mod steps;
