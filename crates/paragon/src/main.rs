//! Thin launcher binary running [`paragon_engine`].

use bevy::prelude::AppExit;

fn main() -> AppExit {
    match paragon_engine::build_app(&[]) {
        Ok(mut app) => app.run(),
        Err(e) => {
            eprintln!("{e}");
            AppExit::error()
        }
    }
}
