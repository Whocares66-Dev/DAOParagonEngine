//! The texture manager's naming of what it loads: `TexManager::TextureManager::Load` (0x00845D80).

/// The texture the manager loads in place of a name it does not find: the global string 0x00C39DA0, which `Load` asks
/// for at 0x008461CA.
pub const MISSING_TEXTURE: &str = "default_missing";

/// The extensions `Load` tries, in order, for a name with none (0x0084611B-0x008461A8): the function's static
/// `s_extensions` (0x00C39E30, four strings 0x1C apart), copied at its first such call from the globals 0x00C39DBC,
/// 0x00C39DD8, 0x00C39DF4 and 0x00C39E10 (0x008460AB-0x00846102).
pub const IMAGE_EXTENSIONS: [&str; 4] = [".dds", ".tga", ".png", ".jpg"];

/// The extension mark: the name is cut at the first (`find(0x2E, 0)` at 0x00845E26 and 0x0084608D).
const EXTENSION_DOT: char = '.';

/// The name `Load` keeps a texture under (`FindCachedTexture` 0x00845600 at 0x00845E90, `AddNamedTexture` 0x00845D00
/// at 0x00846246): the asked-for name lowered (`String::ToLowerAscii`, 0x00845E0E) and cut before its first '.'
/// (0x00845E2E-0x00845E65), so "Foo.dds" and "foo.tga" are one texture, whichever was loaded first.
pub fn texture_cache_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    match lower.find(EXTENSION_DOT) {
        Some(at) => lower[..at].to_owned(),
        None => lower,
    }
}

/// What `Load` gives for a name it has not cached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextureLoad {
    /// An empty name: a texture of no resource (`new Texture(1)`, 0x00845F3B-0x00846052).
    Blank,
    /// The resource found for the name, loaded (at once, or queued by `PendingLoads::QueueLoad` 0x0084ACC0 where the
    /// caller allows it and the graphics thread asks: the same texture either way).
    File(String),
    /// No resource of the name: `Load` loads [`MISSING_TEXTURE`] (0x008461D4) and keeps that under the name.
    Missing,
    /// No resource of the name, and the name is [`MISSING_TEXTURE`]'s own (0x008461B7): no texture, and none kept.
    None,
}

/// `TexManager::TextureManager::Load` (0x00845D80) for a name not in its cache ([`texture_cache_name`]): the resource
/// it takes, where `has` answers whether the resources have a file of that name (resources are found in any case, so
/// the file is named lower case). A name with an extension is that file (0x00846316); one with none is the first of
/// it with each of [`IMAGE_EXTENSIONS`] that there is (0x00846122-0x008461A8).
pub fn texture_manager_load(name: &str, has: impl Fn(&str) -> bool) -> TextureLoad {
    if name.is_empty() {
        return TextureLoad::Blank;
    }
    let lower = name.to_ascii_lowercase();
    let found = if lower.contains(EXTENSION_DOT) {
        has(&lower).then_some(lower)
    } else {
        IMAGE_EXTENSIONS
            .iter()
            .map(|extension| format!("{lower}{extension}"))
            .find(|file| has(file))
    };
    match found {
        Some(file) => TextureLoad::File(file),
        None if texture_cache_name(name) != MISSING_TEXTURE => TextureLoad::Missing,
        None => TextureLoad::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x0084608D finds a '.' and 0x00846316 looks for the whole name: that file only, in any case.
    #[test]
    fn a_name_with_an_extension_is_that_file_in_any_case() {
        let has = |f: &str| f == "rock.tga" || f == "rock.dds";
        assert_eq!(
            texture_manager_load("Rock.TGA", has),
            TextureLoad::File("rock.tga".into())
        );
        let only_dds = |f: &str| f == "rock.dds";
        assert_eq!(texture_manager_load("rock.tga", only_dds), TextureLoad::Missing);
    }

    /// 0x0084611B-0x008461A8: with no extension, .dds, .tga, .png, .jpg are tried in that order.
    #[test]
    fn a_name_without_an_extension_takes_the_first_extension_there_is() {
        let all = |f: &str| f.starts_with("wall.");
        assert_eq!(
            texture_manager_load("wall", all),
            TextureLoad::File(format!("wall{}", IMAGE_EXTENSIONS[0]))
        );
        let no_dds = |f: &str| f == "wall.png" || f == "wall.tga" || f == "wall.jpg";
        assert_eq!(
            texture_manager_load("wall", no_dds),
            TextureLoad::File("wall.tga".into())
        );
        let jpg = |f: &str| f == "wall.jpg";
        assert_eq!(texture_manager_load("Wall", jpg), TextureLoad::File("wall.jpg".into()));
        assert_eq!(IMAGE_EXTENSIONS, [".dds", ".tga", ".png", ".jpg"]);
    }

    /// 0x008461AE-0x008461E1: a name with no resource is answered with MISSING_TEXTURE loaded in its place, which is
    /// itself found as any name is.
    #[test]
    fn a_name_with_no_resource_takes_the_missing_texture() {
        let has = |f: &str| f == format!("{MISSING_TEXTURE}.dds");
        assert_eq!(texture_manager_load("nothing", has), TextureLoad::Missing);
        assert_eq!(texture_manager_load("nothing.dds", has), TextureLoad::Missing);
        assert_eq!(
            texture_manager_load(MISSING_TEXTURE, has),
            TextureLoad::File(format!("{MISSING_TEXTURE}.dds"))
        );
    }

    /// 0x008461B7: the missing texture's own name with no resource is no texture, not another retry; the compare is on
    /// the lowered, cut name, so any case or extension of it stops too.
    #[test]
    fn the_missing_texture_without_a_resource_is_no_texture() {
        let none = |_: &str| false;
        assert_eq!(texture_manager_load(MISSING_TEXTURE, none), TextureLoad::None);
        assert_eq!(texture_manager_load("Default_Missing.tga", none), TextureLoad::None);
    }

    /// 0x00845F29: an empty name is a blank texture of no resource, whatever the resources hold.
    #[test]
    fn an_empty_name_is_a_blank_texture() {
        assert_eq!(texture_manager_load("", |_| true), TextureLoad::Blank);
        assert_eq!(texture_manager_load("", |_| false), TextureLoad::Blank);
    }

    /// 0x00845E0E, 0x00845E3F: the cache's name is the name lowered and cut before its first '.'.
    #[test]
    fn the_cache_name_is_lowered_and_cut_at_the_first_dot() {
        assert_eq!(texture_cache_name("Rock.DDS"), "rock");
        assert_eq!(texture_cache_name("rock.tga"), "rock");
        assert_eq!(texture_cache_name("a.b.dds"), "a");
        assert_eq!(texture_cache_name("Wall"), "wall");
        assert_eq!(texture_cache_name(""), "");
    }
}
