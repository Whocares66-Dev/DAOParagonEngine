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

/// The variables of the add-ins' files `CCModule::PreloadCifResources` (0x00602780) finds for `module`: each enabled
/// add-in of content that extends it ([`paragon_core::app::add_ins::collect_enabled_add_in_names`]), its `<uid>.cif`
/// as the install's resources find it (`Resources::FindNoWait`; a file not found is no entry), in that order; a file
/// that is no campaign's info is skipped, as `ReadScriptVariablesFromCifs` (0x005FF010) skips an image that is not
/// valid. The offer manager's add-ins (`OfferManager::GetAddInUidsForModule`, the function's second loop) are not
/// read: its list comes from BioWare's servers, which Paragon has none of (the content manager's note); of the
/// install's eight offers' files, three hold a table, of names singleplayer.cif declares, which the campaign's own read
/// after them then sets.
pub fn add_in_variables(
    install: &paragon_assets::Index,
    records: &[paragon_core::app::add_ins::AddInRecord],
    module: &str,
) -> Vec<Vec<(String, CampaignVar)>> {
    paragon_core::app::add_ins::collect_enabled_add_in_names(records, module)
        .iter()
        .filter_map(|uid| install.read(&format!("{uid}.cif")).ok())
        .filter_map(|bytes| Campaign::parse(&bytes).ok())
        .map(|campaign| variables(&campaign))
        .collect()
}
