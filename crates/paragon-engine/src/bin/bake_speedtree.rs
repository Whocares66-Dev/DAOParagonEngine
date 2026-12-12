//! Pre-bakes all SpeedTree `.spt` meshes and `.wnd` wind tables from a Dragon Age: Origins install
//! into `<game>/paragon/speedtree` using `tools/spt_bake` (natively on Windows, or via Wine on macOS/Linux).

use paragon_engine::render::trees::{bake_all, baker, cache_dir};
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let arg_game = std::env::args_os().nth(1).filter(|s| !s.is_empty()).map(PathBuf::from);
    let env_game = std::env::var_os("PARAGON_GAME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let env_options = std::env::var_os("PARAGON_OPTIONS")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let game =
        arg_game.unwrap_or_else(|| paragon_engine::resolve_game_dir(env_game.as_deref(), env_options.as_deref()));

    let Some(baker_path) = baker() else {
        eprintln!(
            "error: no 32-bit SpeedTree baker was built.\n\
             - Windows: install Visual Studio C++ x86 build tools and rebuild.\n\
             - macOS / Linux: install mingw-w64 (i686-w64-mingw32-g++) and Wine, then rebuild\n\
               (or set PARAGON_SPT_BAKE=/path/to/spt_bake.exe)."
        );
        return ExitCode::FAILURE;
    };

    println!("Game install : {}", game.display());
    println!("Tree baker   : {}", baker_path.display());
    println!("Output cache : {}", cache_dir(&game).display());

    match bake_all(&game, Some(&baker_path)) {
        Ok(summary) => {
            println!(
                "SpeedTree bake complete in {}: {}/{} trees ({} failed), {}/{} wind tables ({} failed).",
                summary.out_dir.display(),
                summary.trees_ok,
                summary.trees_total,
                summary.trees_failed,
                summary.winds_ok,
                summary.winds_total,
                summary.winds_failed,
            );
            if summary.trees_ok == 0 && summary.trees_total > 0 {
                eprintln!(
                    "error: 0 of {} trees baked. On macOS/Linux verify `wine` is installed and works (or set PARAGON_WINE).",
                    summary.trees_total
                );
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
