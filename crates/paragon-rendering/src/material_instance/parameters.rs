//! Parameter lookup and precedence for a material instance.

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

/// `Graphics::MaterialObject::HasFloatParameter` (0x004FF3F0): whether a material object's table of one kind of
/// parameter, given as the names in it, holds `name`. The name is made its id (`MaterialParameterNames::GetOrAddId`
/// 0x00506D40, whose `hash_map` find 0x00A28B50 hashes and compares the characters as written, so "mml_fA" and
/// "mml_fa" are two names) and the id is looked up in the object's float table (+0xD0, `MapTryFind` 0x004F2F00), its
/// found byte returned (0x004FF420). Its kin are the same lookup in the other tables: `HasTextureParameter` 0x004FF330
/// (+0x78), `HasVector4ArrayParameter` 0x004FF3B0 (+0x90), `HasVector4Parameter` 0x004FF370 (+0xB0) and
/// `HasMatrixParameter` 0x004FF430 (+0xF8).
///
/// Left: 0x004FF3FB, 0x00506D8C-0x00506DFB: the names' registry (`MaterialParameterNames::Get` 0x00506CD0), which
/// gives an unknown name a new id under its lock; a name is its own id here, so there is none to grow. 0x004F2F2A: the
/// table is a `std::map` by id, here its names. 0x004F2F4F: the found node `MapTryFind` also hands back at +0 and +4
/// of its record, of which 0x004FF420 takes the byte at +8 alone.
pub fn has_float_parameter<'a>(table: impl IntoIterator<Item = &'a str>, name: &str) -> bool {
    table.into_iter().any(|own| own == name)
}

/// The kinds of parameter a morph node's material object can hold, each a map of its own in the object and in an
/// instance (`Morph::NodeInfo::ApplyMaterialParams` 0x005696E0 walks the object's at +0x78, +0x90, +0xB0 and +0xD0 in
/// this order): a name is one parameter per kind, and a value of one kind neither sets nor removes another kind's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ParameterKind {
    Texture,
    Vector4Array,
    Vector4,
    Float,
}

/// Parameters by kind and name: a morph node's material object's, or the ones an instance has of its own (the ones
/// its pass asks before its material object's, [`apply_pass_parameters`]).
pub type Parameters<P> = std::collections::BTreeMap<(ParameterKind, String), P>;

/// Reads a material object's "x y z w" vector parameter.
pub fn vector(value: &str) -> Option<[f32; 4]> {
    let v: Vec<f32> = value.split_whitespace().filter_map(|s| s.parse().ok()).collect();
    (v.len() == 4).then(|| [v[0], v[1], v[2], v[3]])
}

#[cfg(test)]
mod tests;
