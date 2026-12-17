//! Every script function's argument count checked against its declaration in the install's
//! script.ldf (core's ldf::LdfOf through the shim): a count written by hand that differs from
//! the file's fails here, not in a script's run. Skipped where there is no install
//! (PARAGON_GAME names another).

use paragon_assets::{Index, ldf_functions};
use paragon_core::scripting::commands::is_here;
use paragon_core::scripting::commands::names::{
    ADD_ITEM_SUB_ITEM, ADD_TO_PARTY, GET_ABILITY_LIST, GET_CONVERSATION_ENTRY_PARAMETER, GET_PARTY_SIZE,
    GET_PLAYER_MAP_PATCH, GET_PLAYER_MAP_PIN, IS_PACKAGE_LOADED, REMOVE_FROM_PARTY, REMOVE_ITEM_SUB_ITEM,
    REQUEST_TARGET, SET_PLOT_ACTION_COOLDOWN,
};
use std::collections::HashMap;
use std::path::PathBuf;

fn game() -> Option<PathBuf> {
    let path = paragon_assets::game_install();
    path.join("bin_ship").exists().then_some(path)
}

/// Registered by the exe, not declared in script.ldf (AddToParty and RemoveFromParty are there
/// commented out): RemoveFromParty, AddToParty, GetAbilityList, IsPackageLoaded, and
/// GetConversationEntryParameter (443, 0x0065DBD0; DAOLib dev/PLOTS.md), SetPlotActionCooldown (861, 0x00665B20),
/// GETPARTYSIZE (398, 0x0065E610), ADDITEMSUBITEM (822, 0x00654E40), REMOVEITEMSUBITEM (823, 0x00654F30) and
/// REQUESTTARGET (860, 0x00664840).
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
    REQUEST_TARGET,
];

/// Registered by the exe as `IgnoreCommand` (0x00A21F90) and not declared in script.ldf: IsItemIdentified (226)
/// through IsCreatureSkillSuccessful (232), `InitializeCommands` (0x00675210).
const IGNORED: std::ops::RangeInclusive<u16> = 226..=232;

/// Declared in script.ldf, with no handler in the exe: GetPlayerMapPatch (651) and GetPlayerMapPin (654),
/// whose numbers `CVirtualMachineCommands::InitializeCommands` (0x00675210) never registers, so `ExecuteCommand`
/// (0x0064DD60) ends a script calling either with -642.
const DECLARED_WITHOUT_HANDLER: &[u16] = &[GET_PLAYER_MAP_PATCH, GET_PLAYER_MAP_PIN];

#[test]
fn every_function_here_is_declared_and_every_declared_one_is_here() {
    let Some(game) = game() else { return };
    let cache = std::env::temp_dir().join("paragon-index");
    let index = Index::build(&game, None, Some(&cache)).expect("index");
    let functions = ldf_functions(&index.read("script.ldf").expect("script.ldf")).expect("parse script.ldf");
    assert!(functions.len() > 600, "{} functions", functions.len());
    let declared: HashMap<i32, &paragon_assets::LdfFunction> = functions.iter().map(|f| (f.number, f)).collect();
    let mut wrong = Vec::new();
    let mut here = 0;
    for command in 0..=u16::MAX {
        if !is_here(command) {
            continue;
        }
        here += 1;
        if !UNDECLARED.contains(&command) && !IGNORED.contains(&command) && !declared.contains_key(&i32::from(command))
        {
            wrong.push(format!("{command}: not in script.ldf"));
        }
    }
    println!("{here} functions here of {} declared", functions.len());
    // The declared ones not here yet, for the next to do (`-- --nocapture`).
    let mut missing: Vec<&&paragon_assets::LdfFunction> = declared
        .values()
        .filter(|f| u16::try_from(f.number).map_or(true, |n| !is_here(n) && !DECLARED_WITHOUT_HANDLER.contains(&n)))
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
    assert!(missing.is_empty(), "{} declared functions not answered", missing.len());
    assert!(
        wrong.is_empty(),
        "here and not script.ldf's:
{}",
        wrong.join(
            "
"
        )
    );
}

/// The shipped calls whose count lies outside script.ldf's declaration (the parameters without a default to all of
/// them): scripts compiled against an older declaration. The exe checks no count (`ExecuteCommand` 0x0064DD60), so each
/// runs its handler, which pops what its own code pops: SetFacingPosition (0x006556B0) and IsInTrigger (0x0066DA90) take
/// their cells whatever the count, SetFacingObject (0x00655790) and CommandFly (0x0066F5C0) test it.
const OUTSIDE_THE_DECLARATION: [(i32, u8); 4] = [(23, 1), (24, 1), (39, 0), (811, 2)];

/// Every call in the shipped scripts passes a count its function's declaration allows, but for the four pinned above:
/// the compiler writes a declared default at the call, so a handler meets a short count from those scripts alone.
#[test]
fn every_shipped_calls_count_is_within_its_declaration_but_four() {
    use paragon_assets::Ncs;
    use paragon_core::scripting::decode::{Fields, op_of};
    use paragon_core::scripting::machine::Op;
    use std::collections::BTreeSet;
    let Some(game) = game() else { return };
    let cache = std::env::temp_dir().join("paragon-index");
    let index = Index::build(&game, None, Some(&cache)).expect("index");
    let functions = ldf_functions(&index.read("script.ldf").expect("script.ldf")).expect("parse script.ldf");
    let range: HashMap<i32, (usize, usize)> = functions
        .iter()
        .map(|f| {
            let least = f.parameters.iter().filter(|p| !p.contains('=')).count();
            (f.number, (least, f.parameters.len()))
        })
        .collect();
    let mut outside = BTreeSet::new();
    for name in index.names().filter(|n| n.ends_with(".ncs")) {
        let Ok(script) = index.read(&name).and_then(|b| Ncs::parse(&b)) else {
            continue;
        };
        for i in &script.code {
            let fields = Fields {
                opcode: i.opcode,
                kind: i.kind,
                value: i.value,
                second: i.second,
                third: i.third,
                real: i.real,
                text: &i.text,
            };
            if let Ok(Op::Action { command, args }) = op_of(&fields)
                && let Some(&(least, most)) = range.get(&i32::from(command))
                && !(least..=most).contains(&usize::from(args))
            {
                outside.insert((i32::from(command), args));
            }
        }
    }
    assert_eq!(outside.into_iter().collect::<Vec<_>>(), OUTSIDE_THE_DECLARATION);
}
