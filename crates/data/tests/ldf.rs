//! Every script function's argument count checked against its declaration in the install's
//! script.ldf (core's ldf::LdfOf through the shim): a count written by hand that differs from
//! the file's fails here, not in a script's run. Skipped where there is no install
//! (PARAGON_GAME names another).

use daolib_sys::{Index, ldf_functions};
use paragon_core::scripting::commands::arity_of;
use paragon_core::scripting::commands::names::{
    ADD_ITEM_SUB_ITEM, ADD_TO_PARTY, GET_ABILITY_LIST, GET_CONVERSATION_ENTRY_PARAMETER, GET_PARTY_SIZE,
    IS_PACKAGE_LOADED, REMOVE_FROM_PARTY, REMOVE_ITEM_SUB_ITEM, SET_PLOT_ACTION_COOLDOWN,
};
use std::collections::HashMap;
use std::path::PathBuf;

fn game() -> Option<PathBuf> {
    let path = std::env::var("PARAGON_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
    path.join("bin_ship").exists().then_some(path)
}

/// Registered by the exe, not declared in script.ldf (AddToParty and RemoveFromParty are there
/// commented out): RemoveFromParty, AddToParty, GetAbilityList, IsPackageLoaded, and
/// GetConversationEntryParameter (443, 0x0065DBD0; DAOLib dev/PLOTS.md), SetPlotActionCooldown (861, 0x00665B20),
/// GETPARTYSIZE (398, 0x0065E610), ADDITEMSUBITEM (822, 0x00654E40) and REMOVEITEMSUBITEM (823, 0x00654F30).
const UNDECLARED: &[u16] = &[
    ADD_TO_PARTY,
    REMOVE_FROM_PARTY,
    GET_PARTY_SIZE,
    GET_CONVERSATION_ENTRY_PARAMETER,
    ADD_ITEM_SUB_ITEM,
    REMOVE_ITEM_SUB_ITEM,
    GET_ABILITY_LIST,
    SET_PLOT_ACTION_COOLDOWN,
    IS_PACKAGE_LOADED,
];

#[test]
fn every_arity_is_script_ldfs() {
    let Some(game) = game() else { return };
    let cache = std::env::temp_dir().join("paragon-index");
    let index = Index::build(&game, None, Some(&cache)).expect("index");
    let functions = ldf_functions(&index.read("script.ldf").expect("script.ldf")).expect("parse script.ldf");
    assert!(functions.len() > 600, "{} functions", functions.len());
    let declared: HashMap<i32, &daolib_sys::LdfFunction> = functions.iter().map(|f| (f.number, f)).collect();
    let mut wrong = Vec::new();
    let mut here = 0;
    for command in 0..=u16::MAX {
        let Some(args) = arity_of(command) else { continue };
        here += 1;
        if UNDECLARED.contains(&command) {
            continue;
        }
        match declared.get(&i32::from(command)) {
            None => wrong.push(format!("{command}: not in script.ldf")),
            Some(f) if f.parameters.len() != usize::from(args) => wrong.push(format!(
                "{command} {}: {args} here, {} declared ({})",
                f.name,
                f.parameters.len(),
                f.parameters.join(", ")
            )),
            Some(_) => {}
        }
    }
    println!("{here} of {} declared functions here", declared.len());
    // The declared ones not here yet, for the next to do (`-- --nocapture`).
    let mut missing: Vec<&&daolib_sys::LdfFunction> = declared
        .values()
        .filter(|f| u16::try_from(f.number).map_or(true, |n| arity_of(n).is_none()))
        .collect();
    missing.sort_by_key(|f| f.number);
    for f in &missing {
        println!(
            "not here: {}	{} {}({})",
            f.number,
            f.returns,
            f.name,
            f.parameters.join(", ")
        );
    }
    // The call routes by arity, so a handler with none is never reached.
    assert!(missing.is_empty(), "{} declared functions not answered", missing.len());
    assert!(
        wrong.is_empty(),
        "arities that are not script.ldf's:\n{}",
        wrong.join("\n")
    );
}
