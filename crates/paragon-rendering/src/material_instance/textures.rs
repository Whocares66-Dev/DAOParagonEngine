//! Texture declarations and variant bindings.

/// The resource whose texture request is given a substitute, compared with the resource lowercased (A to Z only,
/// `String::ToLowerAscii` 0x004C3970): the wide string at 0x00AF41B0.
const LIGHTMAP_RESOURCE: &str = "lm.dds";

/// The substitute of an `lm.dds` request where the game does not render: the wide string at 0x00AF4194.
pub const DEFAULT_BLACK: &str = "Default_Black";

/// The character a request's resource is cut at: the 0x2E pushed at 0x00500EFB.
const EXTENSION_DOT: char = '.';

/// One of a material object's texture declarations (`Graphics::MaterialTextureDeclaration`, 0x40 bytes, the vector
/// at the object's +0x10C that `GetDeclaredTextures` 0x004FE910 gives): a RequiresID texture, which
/// `ApplyDeclaredTextures` (0x004F6310) binds as `base` + a variant + `extension`, or as `substitute` where there is
/// no variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureRequest {
    /// The parameter the texture is for (+0x00, the name's id in `MaterialParameterNames`, 0x00506D40: a name has
    /// one id, so the name is the id here).
    pub name: String,
    /// The resource up to its first '.', as written (+0x04): the whole resource when it has none.
    pub base: String,
    /// The resource from its first '.' on, the dot with it (+0x20): empty when it has none.
    pub extension: String,
    /// The texture bound where there is no variant (+0x3C, a name's id). `None` is the value the record's
    /// constructor (0x004F26B0) leaves, which `AddTextureRequest` writes only for `lm.dds`.
    pub substitute: Option<String>,
}

/// `Graphics::MaterialObject::AddTextureRequest` (0x00500DF0): a RequiresID texture of a material object (the
/// builder's call at 0x005078AD, made in place of `SetTextureParameterByName`) is appended to the object's
/// `requests` (0x00500F8A) as its parameter `name` and its `resource` cut at the first '.' (0x00500EFF: "LM.dds" is
/// "LM" and ".dds"; with no '.' the whole is the base, 0x00500F0B).
///
/// A resource that is "lm.dds" once lowercased (0x00500E62, 0x00500E76), and no other, is given a substitute:
/// `missing_texture`, the texture manager's name for a texture it does not find (the global string 0x00C39DA0, which
/// `TextureManager::Load` 0x00845D80 loads in its place at 0x008461CA), when `rendering` (the graphics object
/// 0x00C31650 is there and its slot 0xF8 answers true, 0x00500E98 and 0x00500EA8: `TreeLodFactor::rendering_enabled`),
/// else [`DEFAULT_BLACK`] (0x00500EC1).
pub fn add_texture_request(
    requests: &mut Vec<TextureRequest>,
    name: &str,
    resource: &str,
    rendering: bool,
    missing_texture: &str,
) {
    let substitute = (resource.to_ascii_lowercase() == LIGHTMAP_RESOURCE)
        .then(|| if rendering { missing_texture } else { DEFAULT_BLACK }.to_owned());
    let (base, extension) = resource.split_at(resource.find(EXTENSION_DOT).unwrap_or(resource.len()));
    requests.push(TextureRequest {
        name: name.to_owned(),
        base: base.to_owned(),
        extension: extension.to_owned(),
        substitute,
    });
}

/// The declared parameter name `ApplyDeclaredTextures` binds under [`LIGHTMAP_PARAMETER`] instead: the wide string
/// "lightmap" at 0x00AF282C, compared with case (`std::operator==` 0x004C0E10 at 0x004F6431).
const LIGHTMAP_DECLARATION: &str = "lightmap";

/// The parameter a lightmap is bound to: the wide string "mml_tLightmap" at 0x00AF2810 (0x004F643A).
pub const LIGHTMAP_PARAMETER: &str = "mml_tLightmap";

/// `Graphics::MaterialObjectInstance::ApplyDeclaredTextures` (0x004F6310): the textures an instance binds for its
/// material object's declared textures (`requests`, `GetDeclaredTextures` 0x004FE910) given a texture variant `infix`,
/// as (parameter, texture) pairs in the declarations' order. With an infix, each is its `base` + the infix + its
/// `extension` (0x004F63CE to 0x004F63F1). With none, each is its `substitute` (0x004F63F8, the name of its +0x3C). A
/// declaration whose texture is empty, a substitute it has none of, binds nothing (0x004F6417). A declaration named
/// "lightmap" is bound to [`LIGHTMAP_PARAMETER`] (0x004F6438), any other to its own name (0x004F646C). Callers: a mesh
/// node's instantiation with the empty infix (`ObjectNodeMeshBlueprint::Instantiate` 0x0057D23E), and
/// `ObjectNodeMesh::ApplyTextureVariant` (0x0055AB10) with the object's variant + the node's name, or the empty one for
/// an object with no variant.
///
/// Left: the graphics object's byte +0xC6 (0x004F637A), which when clear binds the substitute under any infix
/// (0x004F63C7): its constructor sets it (0x0052ADCC) and its one setter, `IGraphicsInternal::SetFlag_0xC6` 0x00527770,
/// has no direct caller. Left to the vector's accessor: its out-of-range default (0x004F63B8), which a loop up to the
/// vector's own size (0x004F636C) never takes. The binding itself (`SetTextureParameter` 0x004F5CE0, which loads the
/// texture into the instance's map) is the caller's: a later binding of a parameter replaces an earlier one.
pub fn apply_declared_textures<'a>(requests: &'a [TextureRequest], infix: &str) -> Vec<(&'a str, String)> {
    requests
        .iter()
        .filter_map(|request| {
            let texture = if infix.is_empty() {
                request.substitute.clone()?
            } else {
                format!("{}{infix}{}", request.base, request.extension)
            };
            if texture.is_empty() {
                return None;
            }
            let parameter = if request.name == LIGHTMAP_DECLARATION {
                LIGHTMAP_PARAMETER
            } else {
                request.name.as_str()
            };
            Some((parameter, texture))
        })
        .collect()
}

/// The name a material's PBR files start with: its diffuse texture's, less the extension. An equipment material's lower
/// models (`_l2`, `_l3`) have smaller copies of the texture (`_0dl2`, `_0dl3`) on the same UVs, and take the files of
/// the full one. `key` and `diffuse` are in lower case.
pub fn pbr_stem<'a>(key: &str, diffuse: &'a str) -> &'a str {
    let key = key.strip_suffix(".mao").unwrap_or(key);
    let stem = diffuse.strip_suffix(".dds").unwrap_or(diffuse);
    [("_l2", "l2"), ("_l3", "l3")]
        .into_iter()
        .find_map(|(model, copy)| key.ends_with(model).then(|| stem.strip_suffix(copy))?)
        .unwrap_or(stem)
}

/// The selected diffuse and ORM resources of a PBR material.
#[derive(Debug, PartialEq, Eq)]
pub struct PbrTexturePair {
    pub base: String,
    pub orm: String,
    pub uses_native_diffuse: bool,
}

/// A static material can opt into its original diffuse and mip chain with a `_pbr_native_orm.dds` file.
/// A complete conventional override takes precedence.
pub fn pbr_texture_pair(stem: &str, native_diffuse: Option<&str>, exists: impl Fn(&str) -> bool) -> PbrTexturePair {
    let base = format!("{stem}_pbr_base.dds");
    let orm = format!("{stem}_pbr_orm.dds");
    if let Some(diffuse) = native_diffuse
        && !(exists(&orm) && exists(&base))
    {
        let native_orm = format!("{stem}_pbr_native_orm.dds");
        if exists(&native_orm) {
            let diffuse = if diffuse.ends_with(".dds") {
                diffuse.to_owned()
            } else {
                format!("{diffuse}.dds")
            };
            return PbrTexturePair {
                base: diffuse,
                orm: native_orm,
                uses_native_diffuse: true,
            };
        }
    }
    PbrTexturePair {
        base,
        orm,
        uses_native_diffuse: false,
    }
}

/// The height map of a surface with parallax: linear, in red, mid grey on the model's surface.
pub fn pbr_height(stem: &str) -> String {
    format!("{stem}_pbr_height.dds")
}

/// How a PBR normal map stores its tangent-space X and Y.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NormalLayout {
    /// The game's own: X in alpha, Y in green, green down.
    Dao = 0,
    /// X in red, Y in green, green up.
    OpenGl = 1,
    /// X in red, Y in green, green down.
    DirectX = 2,
}

impl NormalLayout {
    const ALL: [Self; 3] = [Self::Dao, Self::OpenGl, Self::DirectX];

    fn kind(self) -> &'static str {
        match self {
            Self::Dao => "normal",
            Self::OpenGl => "normalgl",
            Self::DirectX => "normaldx",
        }
    }
}

/// The names a PBR normal map may have, a group for each choice, the first choice first: one made for the stock normal
/// where several share the diffuse, then the diffuse's own. A group's names differ only in layout.
pub fn pbr_normals(stem: &str, stock_normal: Option<&str>) -> Vec<[(String, NormalLayout); 3]> {
    let stock = stock_normal.map(str::to_ascii_lowercase);
    let stock = stock
        .as_deref()
        .map(|name| name.strip_suffix(".dds").unwrap_or(name))
        .filter(|name| {
            !name.is_empty()
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        })
        .map(|name| format!("_{name}"));
    stock
        .into_iter()
        .chain([String::new()])
        .map(|variant| NormalLayout::ALL.map(|layout| (format!("{stem}_pbr_{}{variant}.dds", layout.kind()), layout)))
        .collect()
}

#[cfg(test)]
mod tests;
