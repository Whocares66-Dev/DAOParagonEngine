//! The console's inventory, `gp_inventory.gfx`: the list opens on the tab the screen does.

use crate::as2::{self, call, if_then_else, member, path, run, set_member, this};
use crate::patch;

/// The tabs are on the movie's 2nd frame, where the one the screen opens on pushes itself, and the list is on its 11th:
/// `ItemCategoryButton.OnButtonAction` finds no list then and does nothing, so the header named one tab and the list had
/// the items of all. A push that finds no list is made again as the list has loaded, by the movie's own hook
/// (`GUI.Element.CallPostLoadFunctions`).
///
/// Returns `None` where it is not that movie.
pub fn open_list_on_its_tab(movie: &[u8]) -> Option<Vec<u8>> {
    if !as2::holds_name(movie, "ItemCategoryButton") {
        return None;
    }
    let button = || path("ItemCategoryButton", &["prototype"]);
    let push_again = call(
        path("FuncUtils", &[]),
        "Bind",
        vec![this(), member(this(), "OnButtonAction")],
    );
    let action = patch::function(&if_then_else(
        path("_root", &["InventoryContents_mc", "Scrollable_mc"]),
        run(this(), "_paragonAction", vec![]),
        set_member(
            path("GUI", &["Element", "cm_aPostLoadFunctions"]),
            "Scrollable_mc",
            as2::array(vec![push_again]),
        ),
    ));
    patch::append_do_action(
        movie,
        &patch::join(&[
            set_member(button(), "_paragonAction", member(button(), "OnButtonAction")),
            set_member(button(), "OnButtonAction", action),
        ]),
    )
}
