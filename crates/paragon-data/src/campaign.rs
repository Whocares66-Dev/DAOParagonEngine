//! A campaign's info files (`.cif`) read for the module's load: the campaign's own and the enabled add-ins' that extend
//! it, their script variables as core's [`CampaignVar`]s, which core's `world::campaign` declares on the module.

use paragon_core::world::campaign::CampaignVar;
use paragon_formats::campaign::{Campaign, Variable};

/// A campaign file's script variables (paragon-formats' reading of `ReadFromListField17000` 0x00704F60) as core takes
/// them, in the file's order.
pub fn variables(campaign: &Campaign) -> Vec<(String, CampaignVar)> {
    campaign
        .variables
        .iter()
        .map(|(name, value)| {
            let value = match value {
                Variable::Int(v) => CampaignVar::Int(*v),
                Variable::Float(v) => CampaignVar::Float(*v),
                Variable::String(v) => CampaignVar::String(v.clone()),
                Variable::Object(v) => CampaignVar::Object(*v),
                Variable::Player(v) => CampaignVar::Player(*v),
                Variable::Resource(v) => CampaignVar::Resource(v.clone()),
            };
            (name.clone(), value)
        })
        .collect()
}

/// The variables of the add-in and offer files `CCModule::PreloadCifResources` (0x00602780) finds for `module`: each
/// enabled content add-in followed by each content offer extending `module`
/// ([`paragon_assets::Index::module_cif_names`]), its `<uid>.cif` as the install's resources find it
/// (`Resources::FindNoWait`; a file not found is no entry), in that order; a file that is no campaign's info is
/// skipped, as `ReadScriptVariablesFromCifs` (0x005FF010) skips an image that is not valid.
pub fn add_in_variables(
    install: &paragon_assets::Index,
    records: &[paragon_formats::addins::AddInRecord],
    module: &str,
) -> Vec<Vec<(String, CampaignVar)>> {
    install
        .module_cif_names(records, module)
        .iter()
        .filter_map(|uid| install.read(&format!("{uid}.cif")).ok())
        .filter_map(|bytes| Campaign::parse(&bytes).ok())
        .map(|campaign| variables(&campaign))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cif_with_int_var(name: &str, value: i32) -> Vec<u8> {
        use paragon_formats::gff4::{LIST, Type};
        use paragon_formats::gff4_writer::{FieldSpec as F, Writer};

        let mut w = Writer::new("CIF ", "V0.1");
        let var_t = w.add_template(
            "VARS",
            &[
                F::scalar(17001, Type::String),
                F::scalar(17002, Type::U8),
                F::scalar(17003, Type::S32),
            ],
        );
        let root = w.root("CMPN", &[F::of_struct(17000, var_t, LIST)]);
        let vars = w.structs(root, 17000, 1);
        w.string(vars[0], 17001, name);
        w.u8(vars[0], 17002, 1);
        w.i32(vars[0], 17003, value);
        w.save()
    }

    /// `CCModule::PreloadCifResources` (0x00602780) + `OfferManager::GetAddInUidsForModule` (0x0049F830):
    /// `add_in_variables` reads enabled add-in `.cif`s first and appends extending offer `.cif`s in ascending priority
    /// order.
    #[test]
    fn add_in_variables_includes_offer_cifs_after_enabled_add_ins_in_priority_order() {
        let root = std::env::temp_dir().join(format!("paragon-campaign-offer-vars-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        let profile = root.join("profile");
        let settings = profile.join("Settings");
        std::fs::create_dir_all(&settings).unwrap();
        std::fs::write(
            settings.join("AddIns.xml"),
            "<AddInsList>\n\
             \x20 <AddInItem UID=\"dao_prc_cp_1\" ExtendedModuleUID=\"Single Player\" Priority=\"100\" Enabled=\"1\" Format=\"1\"><Type>1</Type><GameVersion>1.0</GameVersion></AddInItem>\n\
             </AddInsList>\n",
        )
        .unwrap();
        std::fs::write(
            settings.join("offers.xml"),
            "<OfferList>\n\
             \x20 <OfferItem UID=\"DAO_PRC_OCP_2\" ExtendedModuleUID=\"Single Player\" Priority=\"200\" Presentation=\"1\"><Price>0</Price><Type>1</Type><GameVersion>1.0</GameVersion></OfferItem>\n\
             \x20 <OfferItem UID=\"DAO_PRC_OCP_1\" ExtendedModuleUID=\"Single Player\" Priority=\"100\" Presentation=\"1\"><Price>0</Price><Type>1</Type><GameVersion>1.0</GameVersion></OfferItem>\n\
             </OfferList>\n",
        )
        .unwrap();

        for (rel, var_name, val) in [
            ("Addins/dao_prc_cp_1/module/dao_prc_cp_1.cif", "ADDIN_VAR", 1),
            ("Offers/dao_prc_ocp_1/module/dao_prc_ocp_1.cif", "OFFER_FIRST", 2),
            ("Offers/dao_prc_ocp_2/module/dao_prc_ocp_2.cif", "OFFER_SHL", 3),
        ] {
            let path = game.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, cif_with_int_var(var_name, val)).unwrap();
        }

        let install = paragon_assets::Index::build(&game, Some(&profile), None).unwrap();
        let records = crate::add_ins::records_with_profile(Some(&profile), &install, &game, |_| None).unwrap();
        let vars = add_in_variables(&install, &records, "single player");
        assert_eq!(
            vars,
            vec![
                vec![("ADDIN_VAR".into(), CampaignVar::Int(1))],
                vec![("OFFER_FIRST".into(), CampaignVar::Int(2))],
                vec![("OFFER_SHL".into(), CampaignVar::Int(3))],
            ]
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
