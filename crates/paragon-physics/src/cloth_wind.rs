//! A cloth's wind and its run gate (issue #363; DAOLib dev/SCENE.md section 8, the exe read as `ObjectNodeCloth`
//! 0x00563950 and `ClothWind` 0x00586850): what the game decides for a banner, a flag or a tent's cloth before PhysX
//! steps it.
//!
//! - **The wind** is the level's: each cloth takes the `.wnd`'s cloth block once, at its first update (the sample
//!   interval is 10000 s, 0x00AFB900), and runs [`GustTrain`] (`ClothWind::Update`) from then on, handing the cloth
//!   `direction * strength` as its wind acceleration (0x005865B0, 0x00563CA3).
//! - **The run gate** (0x00563A3A-0x00563B93): the cloth steps only while its centre is within 100 m of the camera
//!   (`d^2 <= 10000.0`, 0x00BF87B0) and its object is shown; otherwise it is made static and keeps its last pose, and
//!   steps again when the test passes.
//!
//! The level's wind a cloth samples (settled, #169): `ClothWind::SampleWorldWind` asks the scene's `SpeedTreeWorld` for
//! a wind proxy (`CreateWindProxy` 0x00536570: `WindProxy` 0x0052E630 draws `rand() / 32767` once, and
//! `GetWindByFraction` 0x0052D060 takes `wind[trunc(5 * (fraction - 1e-5))]` of the five
//! `CSpeedTreeWind::WindInstance`s, re-picked by `UpdateWindProxies` 0x005324E0 when `SetWind` 0x005329C0 gives the
//! world a new wind), and reads that instance's strength (the smoother's +0x48) and direction (+0x54, +0x64, +0x74).
//! `LoadWnd` 0x00A57680 gives all five the file's `WndStrength` and `WndDirection` (`SetStrengthAndDirection`
//! 0x00A56450, `all` true, which fills both the target and the current of each smoother), and nothing advances them
//! afterwards: `SpeedTreeWorld::Update` 0x0052E5A0 calls `Advance` only when `g_debugSpeedTreeWorldTime` (0x00C31668)
//! has grown by 0.001, and nothing in the exe writes it. So every instance answers the file's strength and direction
//! for ever, the pick changes nothing seen, and [`GustTrain::sample_world_wind`] taking them from the block is the
//! exe's. The proxy's `rand()` is the only trace of the pick, one draw of the C runtime's stream a cloth, which no game
//! rule observes.
//!
//! Inferred (#169): the generator's seed.

mod gust;
mod run_gate;

pub use gust::{ClothRandom, ClothWindBlock, GustTrain};
pub use run_gate::{RUN_DISTANCE_SQUARED, bounding_sphere_centre, bounding_sphere_radius, cloth_runs, is_near};

/// The area's world wind (`EC::ChunkManager::LoadWind` 0x005C8830): `load` run on the area's wind name
/// (`EnvAreaGlobalwindResRef`, `ReadGlobalWindName` 0x005CFD60). An empty name gives none and loads nothing
/// (0x005C8833: the `SpeedTreeWorld` is switched off, 0x005C88CE); a load that fails gives none too (0x005C88B5). The
/// answer replaces the area's earlier wind (0x005C8869, 0x005C887B). What `load` stands for is the exe's making of the
/// wind and its instances (`CSpeedTreeWind::Create` 0x00A57610, `WindInstance` 0x00A572E0) and the file's load into
/// them (`LoadWnd` 0x00A57680). `load` is generic so the host takes from the file what the cloth samples
/// ([`GustTrain::sample_world_wind`]). The exe's `CSpeedTreeWind` simulation behind it is not ported: nothing advances
/// it (the module's head), and the trees' own wind is the SpeedTree DLL's.
pub fn world_wind<T>(name: &str, load: impl FnOnce(&str) -> Option<T>) -> Option<T> {
    if name.is_empty() {
        return None;
    }
    load(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x005C8833 to 0x005C883D, 0x005C88CE: an empty wind name gives no world wind, and nothing is loaded.
    #[test]
    fn an_area_without_a_wind_name_has_no_world_wind_and_loads_nothing() {
        let wind: Option<()> = world_wind("", |_| panic!("load"));
        assert!(wind.is_none());
    }
}
