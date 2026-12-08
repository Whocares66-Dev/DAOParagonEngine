//! The oracle for paragon-formats' wind reader: every `.wnd` of the install read both ways, by DAOLib (through
//! paragon-assets) and by `paragon_formats::wind`, and every value paragon-assets gives compared by its bits. Skipped where there
//! is no install (PARAGON_GAME names another).
//!
//! paragon-assets gives two views of a wind: what `SpeedTreeLibrary::LoadWinds` (0x005369C0) hands a tree's CSpeedWind
//! (`wind_read`: the gusts' frequency a second, the file's over 60) and the cloth's block with the wind's strength and
//! direction (`wind_cloth_read`). Each is compared in its shape.

use std::collections::BTreeSet;
use std::path::PathBuf;

use paragon_assets::Index;
use paragon_formats::wind::{self, Wind};

fn install() -> Option<Index> {
    let game = std::env::var("PARAGON_GAME").map_or_else(
        |_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
        PathBuf::from,
    );
    if !game.join("bin_ship").exists() {
        return None;
    }
    let cache = std::env::temp_dir().join("paragon-index");
    Some(Index::build(&game, None, Some(&cache)).expect("index"))
}

fn names(index: &Index, extension: &str) -> BTreeSet<String> {
    index
        .names()
        .filter(|n| {
            n.rsplit_once('.')
                .is_some_and(|(_, e)| e.eq_ignore_ascii_case(extension))
        })
        .collect()
}

fn bits(floats: &[f32]) -> Vec<u32> {
    floats.iter().map(|f| f.to_bits()).collect()
}

/// The seconds in a minute: the file's gust frequency is a minute's, a CSpeedWind's a second's.
const SECONDS_A_MINUTE: f32 = 60.0;
/// The wind files: 115 with the add-ins' (DAOLib #196), 92 of them in the core's levels.
const WINDS_AT_LEAST: usize = 80;

/// What `wind_read` gives: strength, direction, the gusts' strengths, frequency a second and durations.
fn speed_wind(w: &Wind) -> [f32; 9] {
    [
        w.strength,
        w.direction[0],
        w.direction[1],
        w.direction[2],
        w.gust_min_strength,
        w.gust_max_strength,
        w.gust_frequency / SECONDS_A_MINUTE,
        w.gust_min_duration,
        w.gust_max_duration,
    ]
}

/// What `wind_cloth_read` gives, in its order.
fn cloth(w: &Wind) -> Vec<f32> {
    let c = &w.cloth;
    let mut out = vec![
        c.response,
        c.response_limit,
        c.strength,
        c.gust_strength_min,
        c.gust_strength_max,
        c.gust_duration_min,
        c.gust_duration_max,
        c.gust_interval_min,
        c.gust_interval_max,
        c.gust_direction_change,
    ];
    out.extend(c.gust_axis_ratio);
    out.push(w.strength);
    out.extend(w.direction);
    out
}

fn their_cloth(c: &paragon_assets::ClothWindBlock) -> Vec<f32> {
    let mut out = vec![
        c.response,
        c.response_limit,
        c.strength,
        c.gust_strength[0],
        c.gust_strength[1],
        c.gust_duration[0],
        c.gust_duration[1],
        c.gust_interval[0],
        c.gust_interval[1],
        c.gust_direction_change,
    ];
    out.extend(c.gust_axis_ratio);
    out.push(c.world_strength);
    out.extend(c.world_direction);
    out
}

/// Every wind file of the install shall read through paragon-formats as through DAOLib: the same files refused, and in
/// each what the trees and the cloth take the same.
#[test]
fn the_installs_winds_read_as_daolib_reads_them() {
    let Some(index) = install() else { return };
    let mut read = 0usize;
    let mut wrong = Vec::new();
    for name in names(&index, "wnd") {
        let Ok(bytes) = index.read(&name) else { continue };
        let theirs = paragon_assets::wind_read(&bytes).zip(paragon_assets::wind_cloth_read(&bytes));
        let result = match (theirs, wind::read(&bytes)) {
            (Some((trees, block)), Ok(ours)) => {
                read += 1;
                if bits(&trees) != bits(&speed_wind(&ours)) {
                    Err("the trees' wind differs".to_owned())
                } else if bits(&their_cloth(&block)) != bits(&cloth(&ours)) {
                    Err("the cloth's wind differs".to_owned())
                } else {
                    Ok(())
                }
            }
            (None, Err(_)) => Ok(()),
            (Some(_), Err(e)) => Err(format!("DAOLib reads it, paragon-formats refuses it: {e}")),
            (None, Ok(_)) => Err("paragon-formats reads it, DAOLib refuses it".to_owned()),
        };
        if let Err(what) = result {
            wrong.push(format!("{name}: {what}"));
        }
    }
    println!("{read} wind files compared");
    assert!(
        wrong.is_empty(),
        "{} files differ, the first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
    assert!(read >= WINDS_AT_LEAST, "only {read} wind files read");
}
