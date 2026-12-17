//! The PRC script commands over an install's add-in and offer lists.

use paragon_core::scripting::commands::names::{GET_PRC_ENABLED, IS_PRC_AVAILABLE};
use paragon_core::scripting::delivery::functions;
use paragon_core::scripting::machine::{Machine, Op, Script};
use paragon_core::scripting::value::Value;
use paragon_core::world::World;
use paragon_data::install_data::InstallData;
use std::sync::Arc;

/// GetPRCEnabled (0x0066D6D0) compares the UID exactly and needs both mounts.
/// IsPRCAvailable (0x0066D930) also counts the offer manager's list.
#[test]
fn prc_exact_uid_and_offers_only() {
    use Value::Int;
    let game = std::env::temp_dir().join(format!("paragon-prc-{}", std::process::id()));
    let settings = game.join("__support/userdocs");
    let module = game.join("Addins/DAO_TEST/module/data");
    std::fs::create_dir_all(&module).unwrap();
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(module.join("test.gda"), b"gda").unwrap();
    let xml = settings.join("AddIns.xml");
    std::fs::write(&xml, r#"<AddInsList><AddInItem UID="DAO_TEST" ExtendedModuleUID="Single Player" Priority="1" Enabled="1" Format="1"><Type>1</Type></AddInItem></AddInsList>"#).unwrap();
    let query = |campaign: &str| {
        let index = paragon_assets::Index::build_for_campaign(&game, None, None, campaign).unwrap();
        let tables = InstallData::new(&index, None);
        let mut world = World::default();
        let mut host = functions(&mut world);
        host.game.tables = &tables;
        let mut vm = Machine::default();
        let enabled = Op::Action {
            command: GET_PRC_ENABLED,
            args: 1,
        };
        let script = Script::assemble(
            "prc",
            vec![
                Op::Const(Value::String("dao_test".into())),
                enabled.clone(),
                Op::Const(Value::String("DAO_TEST".into())),
                enabled,
                Op::Action {
                    command: IS_PRC_AVAILABLE,
                    args: 0,
                },
                Op::Retn,
            ],
        );
        vm.run(&Arc::new(script), &mut host).unwrap();
        vm.stack().to_vec()
    };
    let installed = query("single player");
    let other = query("another campaign");
    std::fs::write(xml, "<AddInsList/>").unwrap();
    std::fs::write(settings.join("offers.xml"), r#"<OfferList><OfferItem UID="offer" Priority="1" Presentation="4"><Type>1</Type><Price>0</Price></OfferItem></OfferList>"#).unwrap();
    let offers = query("single player");
    std::fs::remove_dir_all(game).unwrap();
    assert_eq!(
        [installed, other, offers],
        [
            [Int(0), Int(1), Int(1)],
            [Int(0), Int(0), Int(1)],
            [Int(0), Int(0), Int(1)]
        ]
    );
}
