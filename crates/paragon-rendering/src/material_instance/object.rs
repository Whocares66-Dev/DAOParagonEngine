//! Material object lookup, fallback and draw eligibility.

/// The material object an invalid one is replaced by: `MaterialObjectManager::GetDefaultMaterialName` (0x004F6F30), the
/// string `FUN_00ACF000` makes at start-up.
pub const DEFAULT_MATERIAL_OBJECT: &str = "Default_Miss01.mao";

/// `SetMaterialObject` (0x004F49B0): the name of the material object an instance takes. The one given when
/// `MaterialObject::IsValid` (0x004FE920, the flag `ApplyMaterialDefaults` 0x00502BB0 leaves) says so (0x004F49EC),
/// else the default material object (`MaterialObjectManager::GetObject` of the default name). The flag is clear when
/// the object's material is not valid (`Material::Validate` 0x00503240: it has a valid semantic, any of them, not the
/// object's own). `ApplyParamDefaults` 0x005028C0 can clear it too, but only for a Vector4f array parameter with no
/// "has a value" byte, which `MaterialArtVector4f::SetDefault` 0x0050F540 sets for every parameter a .mat makes
/// (0x0050F540's first statement, called by `CreateArt` with the empty text where there is no Default): never.
pub fn set_material_object(name: &str, material_valid: bool) -> &str {
    if material_valid { name } else { DEFAULT_MATERIAL_OBJECT }
}

/// Whether an instance that kept its material object draws anything: not when its own semantic (the object's
/// `DefaultSemantic`, else the material's default) has no technique, valid being the other semantics' business only for
/// the material (`MaterialObjectInstance::Render` 0x004F5840 draws what the semantic's technique gives, 0x004F58FD).
pub fn instance_draws(own_semantic_valid: bool) -> bool {
    own_semantic_valid
}

/// The opacity at which `MaterialObjectInstance::Render` draws none of a faded instance's passes: the FLDZ at
/// 0x004F58DD, compared for equality with the override's mml_fOpacityMultiplier (0x004F58DF to 0x004F58E6).
const SKIPPED_OPACITY: f32 = 0.0;

/// `MaterialObjectInstance::Render` (0x004F5840): whether an instance with a semantic draws its technique's passes, the
/// fade considered. `override_applied` is whether its `MaterialStateOverride` put its states on the passes this frame
/// (+0xD1, the override's +0x1D, which `MaterialStateOverride::Apply` 0x004F5720 sets while the fade is on, +0xD0).
/// `opacity` is the override's mml_fOpacityMultiplier (+0xDC, the parameter `SetOpacity` 0x004F43C0 writes the fade's
/// opacity to), `None` before any opacity was set. A faded instance at an opacity of exactly 0 draws nothing
/// (0x004F58E8: Render returns at once). An opacity of -0 counts as 0, and a NaN is drawn: the FCOMP is unordered, and
/// the JP at 0x004F58E6 takes the draw. Any other opacity draws its passes under the override's states (0x004F58EF, the
/// flag the passes are given). An instance with no fade on draws them too. Whether it has a semantic at all is
/// [`instance_draws`].
pub fn render(override_applied: bool, opacity: Option<f32>) -> bool {
    !(override_applied && opacity == Some(SKIPPED_OPACITY))
}

/// `MaterialObjectManager::Load` (0x004F72D0): the resource a material object is read from, `exists` saying whether the
/// install has a resource of that name. The name is made a ".mao" one when it is shorter than 4 characters or does not
/// end in ".mao" (0x004F735C, 0x004F738F, case-insensitive); "X.mao.xml" is looked up first, and "X.mao" only when it
/// is not found (0x004F7485). `None` when neither is (0x004F74FF: nothing is parsed, the object stays null and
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

/// The material objects a `MaterialObjectManager` holds, by name, and the way it reads one it does not.
pub trait MaterialObjectManager {
    /// A held material object (the exe's reference-counted handle).
    type Object: Clone;
    /// `Find` 0x004F7230: the object held under `name`, if any.
    fn find(&self, name: &str) -> Option<Self::Object>;
    /// `Load` 0x004F72D0: the object read from `name`'s resource ([`material_object_resource`]); `None` when there is
    /// no resource or it does not parse.
    fn load(&mut self, name: &str) -> Option<Self::Object>;
    /// `Register` 0x004F7830: holds a loaded object under `name`.
    fn register(&mut self, name: &str, object: Self::Object);
}

/// `MaterialObjectManager::GetObject` (0x004F78E0): the material object of `name`. The one held under it (0x004F7930);
/// else the one loaded from its resource, which is registered (0x004F7967); else, when that gives no object, the
/// default material object ([`DEFAULT_MATERIAL_OBJECT`], 0x004F6F30), asked for the same way (0x004F7991). The name
/// that gave no object being the default's, compared case-insensitively (0x004F797C), it is not asked again and there
/// is none.
pub fn get_object<M: MaterialObjectManager + ?Sized>(manager: &mut M, name: &str) -> Option<M::Object> {
    if let Some(held) = manager.find(name) {
        return Some(held);
    }
    if let Some(loaded) = manager.load(name) {
        manager.register(name, loaded.clone());
        return Some(loaded);
    }
    if name.eq_ignore_ascii_case(DEFAULT_MATERIAL_OBJECT) {
        None
    } else {
        get_object(manager, DEFAULT_MATERIAL_OBJECT)
    }
}

#[cfg(test)]
mod tests;
