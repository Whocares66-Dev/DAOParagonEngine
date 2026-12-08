//! Script command IDs from the game's `script.ldf` function table and the executable's extra registrations.
//!
//! The generator converts names to SCREAMING_SNAKE and appends the ID when names collide. Use these constants
//! wherever code refers to a command by ID.
//!
//! To refresh the range modules from the repository root, pass a temporary output path to the generator.
//!
//! ```sh
//! generated=$(mktemp)
//! cargo run -p paragon-data --example command_names -- "$generated" &&
//!     awk -v dir=crates/core/src/scripting/commands/names '
//!         /^\/\/\/ Script command / {
//!             first = int($4 / 200) * 200
//!             last = first + 199
//!             file = sprintf("%s/ids_%03d_%03d.rs", dir, first, last)
//!             if (!seen[file]++) printf "//! Script commands %d–%d.\n\n", first, last > file
//!             print > file
//!             getline
//!             print > file
//!         }
//!     ' "$generated" && rm "$generated"
//! ```
//!
//! Add a module declaration and re-export here if the generated IDs extend into a new range.

mod ids_000_199;
mod ids_200_399;
mod ids_400_599;
mod ids_600_799;
mod ids_800_999;

pub use ids_000_199::*;
pub use ids_200_399::*;
pub use ids_400_599::*;
pub use ids_600_799::*;
pub use ids_800_999::*;
