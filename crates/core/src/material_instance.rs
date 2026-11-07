//! A material object instance's rules (`Graphics::MaterialObjectInstance`): the material object an instance takes
//! (`SetMaterialObject` 0x004F49B0) and the values its pass is given (`ApplyPassParameters` 0x004F3340).

/// The material object an invalid one is replaced by: `MaterialObjectManager::GetDefaultMaterialName` (0x004F6F30), the
/// string `FUN_00ACF000` makes at start-up.
pub const DEFAULT_MATERIAL_OBJECT: &str = "Default_Miss01.mao";

/// `SetMaterialObject` (0x004F49B0): the name of the material object an instance takes. The one given when
/// `MaterialObject::IsValid` (0x004FE920, the flag `ApplyMaterialDefaults` 0x00502BB0 leaves: the material has a valid
/// semantic and every pass's parameters have their defaults) says so (0x004F49EC), else the default material object
/// (`MaterialObjectManager::GetObject` of the default name).
pub fn set_material_object(name: &str, valid: bool) -> &str {
    if valid { name } else { DEFAULT_MATERIAL_OBJECT }
}

/// `ApplyPassParameters` (0x004F3340): the value each of a pass's `requests` is given, in the pass's order. Nothing
/// is applied to an instance whose material object is not enabled (`enabled`, 0x004F3347). Each request asks the
/// instance's own value first (`ProvideParameter` 0x004F3050: its texture, float, vector, vector array and matrix
/// providers, a request taken by its kind and name) and the material object's default only where the instance
/// gave none (0x004F33A1, `MaterialObject::ProvideParameter` 0x004FF7A0); a request neither has a value for is left
/// out. The pass's parameter block chosen by index (0x004F334F, 0x004F335F) is not a thing here: values are
/// returned, not written into a block.
pub fn apply_pass_parameters<R, V>(
    enabled: bool,
    requests: &[R],
    instance: impl Fn(&R) -> Option<V>,
    object: impl Fn(&R) -> Option<V>,
) -> Vec<(&R, V)> {
    if !enabled {
        return Vec::new();
    }
    requests
        .iter()
        .filter_map(|request| {
            instance(request)
                .or_else(|| object(request))
                .map(|value| (request, value))
        })
        .collect()
}
