//! The exe's own wind: `GraphicsStructures::CSpeedTreeWind` (a `WindInstance` each); the area's load of it is kept here.
//!
//! What was read (GOG exe, 2026-11-05, #382). `ChunkManager::LoadWind` 0x005C8830 (its wind load from 0x005C8880) builds one (`Create` 0x00A57610), loads
//! the area's .wnd into it (`LoadWnd` 0x00A57680) and installs it as the world's wind (`SpeedTreeWorld::SetWind`
//! 0x005329C0): the wind proxies hand it to what samples the world's wind (`ClothWind::SampleWorldWind` 0x005865F0).
//! Its `Advance` steps each instance; that simulation is not ported (dev/ledger_notes.csv): nothing in Paragon samples it.
//!
//! It is not the trees' wind. The trees' shaders take their matrices and leaf angles from five `CSpeedWind`s of
//! speedtreert.dll (`SpeedTree::UpdateWinds` 0x0052ED90, `GetInstanceWindMatrices` 0x00534E80), loaded from the text
//! `SpeedTreeLibrary::LoadWinds` 0x005369C0 builds. The two share a shape (the same text keys, smoothers and
//! oscillations) but are not the same numbers. So the trees keep the DLL's winds, baked by tools/spt_bake, and this
//! is the world's wind for the cloth and what else samples it.

/// One wind (`CSpeedTreeWind::WindInstance`, constructed at 0x00A572E0).
#[derive(Clone, Debug)]
pub struct Wind {}

impl Wind {
    /// `EC::ChunkManager::LoadWind` 0x005C8830: the area's world wind, `load` run on the area's wind name (the wstring
    /// at +0x2C, `EnvAreaGlobalwindResRef` read by `ReadGlobalWindName` 0x005CFD60). An empty name (its length, +0x40,
    /// 0 at 0x005C8833) gives none: the `SpeedTreeWorld` is switched off (`EnableSpeedTreeWorld` 0x00537C80 with false,
    /// 0x005C88CE) and nothing is loaded. Otherwise the wind is made, two instances of it (`Create` 0x00A57610,
    /// 0x005C8880), and the named .wnd loaded into it (`LoadWnd` 0x00A57680, 0x005C8890): what `load` answers. A load
    /// that fails (false at 0x005C8897) gives none too, the world switched off again (0x005C88B5); one that succeeds
    /// is the world's wind (+0x53C, `SetWind` 0x005329C0 at 0x005C88A7). The answer replaces the area's earlier wind
    /// whatever it is (the old one is taken off the world and released first, 0x005C8869 and 0x005C887B), so the
    /// caller keeps only it. `load` is generic so the app can take, from the same file, what the world's wind gives
    /// the cloth (`ClothWind::SampleWorldWind` 0x005865F0 finds no wind with no world, 0x0058661E).
    ///
    /// Left: the `SpeedTreeWorld` object itself (made at 0x005C8846, the exe's scene plumbing: here the world is
    /// whoever holds the answer), and the exe's ownership of the wind (the handle at +0x53C stored at 0x005C8899 for
    /// the next call's release, the releases at 0x005C887B and 0x005C88C6, the re-test of the handle at 0x005C8871
    /// that cannot fail after 0x005C884B): the answer is owned, and replacing it drops the earlier one.
    pub fn load_wind<T>(name: &str, load: impl FnOnce(&str) -> Option<T>) -> Option<T> {
        if name.is_empty() {
            return None;
        }
        load(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x005C8833 to 0x005C883D, 0x005C88CE: an empty wind name gives no world wind, and nothing is loaded.
    #[test]
    fn load_wind_without_a_name_gives_no_wind_and_loads_nothing() {
        let wind: Option<Vec<Wind>> = Wind::load_wind("", |_| panic!("load"));
        assert!(wind.is_none());
    }
}
