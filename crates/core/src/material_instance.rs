//! A material object instance's rules (`Graphics::MaterialObjectInstance`): the material object an instance takes
//! (`SetMaterialObject` 0x004F49B0) and the values its pass is given (`ApplyPassParameters` 0x004F3340).

/// The material object an invalid one is replaced by: `MaterialObjectManager::GetDefaultMaterialName` (0x004F6F30), the
/// string `FUN_00ACF000` makes at start-up.
pub const DEFAULT_MATERIAL_OBJECT: &str = "Default_Miss01.mao";

/// `SetMaterialObject` (0x004F49B0): the name of the material object an instance takes. The one given when
/// `MaterialObject::IsValid` (0x004FE920, the flag `ApplyMaterialDefaults` 0x00502BB0 leaves) says so (0x004F49EC), else
/// the default material object (`MaterialObjectManager::GetObject` of the default name). The flag is clear when the
/// object's material is not valid (`Material::Validate` 0x00503240: it has a valid semantic, any of them, not the
/// object's own). `ApplyParamDefaults` 0x005028C0 can clear it too, but only for a Vector4f array parameter with no
/// "has a value" byte, which `MaterialArtVector4f::SetDefault` 0x0050F540 sets for every parameter a .mat makes
/// (0x0050F540's first statement, called by `CreateArt` with the empty text where there is no Default): never.
pub fn set_material_object(name: &str, material_valid: bool) -> &str {
    if material_valid { name } else { DEFAULT_MATERIAL_OBJECT }
}

/// Whether an instance that kept its material object draws anything: not when its own semantic (the object's
/// `DefaultSemantic`, else the material's default) has no technique, valid being the other semantics' business only
/// for the material (`MaterialObjectInstance::Render` 0x004F5840 draws what the semantic's technique gives, 0x004F58FD).
pub fn instance_draws(own_semantic_valid: bool) -> bool {
    own_semantic_valid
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

/// `MaterialObjectManager::Load` (0x004F72D0): the resource a material object is read from, `exists` saying whether the
/// install has a resource of that name. The name is made a ".mao" one when it is shorter than 4 characters or does not end
/// in ".mao" (0x004F735C, 0x004F738F, case-insensitive); "X.mao.xml" is looked up first, and "X.mao" only when it is
/// not found (0x004F7485). `None` when neither is (0x004F74FF: nothing is parsed, the object stays null and
/// `GetObject` 0x004F78E0 takes the default material object).
pub fn material_object_resource(name: &str, exists: impl Fn(&str) -> bool) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    let mao = if lower.ends_with(".mao") {
        name.to_owned()
    } else {
        format!("{name}.mao")
    };
    let xml = format!("{mao}.xml");
    if exists(&xml) {
        Some(xml)
    } else if exists(&mao) {
        Some(mao)
    } else {
        None
    }
}
