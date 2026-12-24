//! Inlines `ImportAssets` / `ImportAssets2` symbols from referenced Dragon Age `.swf`/`.gfx` libraries directly into
//! a mod SWF before Ruffle loads it.
//!
//! Scaleform GFx resolves `ImportAssets2` synchronously before Frame 1 scripts execute and automatically makes
//! imported symbols available to `attachMovie(name)`. Ruffle loads `ImportAssets2` asynchronously after Frame 1 and
//! only registers `ExportAssets` names for `attachMovie`. Inlining the transitive character definitions and emitting
//! matching `ExportAssets` entries gives mod SWFs 100% synchronous Frame 1 parity with Scaleform GFx.

use std::collections::{HashMap, HashSet};

use ruffle_core::swf::{self, CharacterId, ExportedAsset, FillStyle, PlaceObjectAction, ShapeRecord, ShapeStyles, Tag};

/// Resolves all `ImportAssets` / `ImportAssets2` tags in `swf_bytes` by loading each referenced library via `load`,
/// copying the exported characters and their transitive dependencies into the movie with conflict-free character IDs,
/// and emitting matching `ExportAssets` tags so `attachMovie` works synchronously on Frame 1.
pub fn inline_imported_assets(swf_bytes: &[u8], load: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Vec<u8> {
    inline_depth(swf_bytes, load, 0)
}

fn inline_depth(swf_bytes: &[u8], load: &mut dyn FnMut(&str) -> Option<Vec<u8>>, depth: u8) -> Vec<u8> {
    if depth > 2 {
        return swf_bytes.to_vec();
    }
    let Ok(swf_buf) = swf::decompress_swf(swf_bytes) else {
        return swf_bytes.to_vec();
    };
    let Ok(parsed) = swf::parse_swf(&swf_buf) else {
        return swf_bytes.to_vec();
    };
    let has_imports = parsed
        .tags
        .iter()
        .any(|t| matches!(t, Tag::ImportAssets { .. } | Tag::ImportAssets2 { .. }));
    if !has_imports {
        return swf_bytes.to_vec();
    }

    // Load & recursively inline every unique library URL referenced by ImportAssets / ImportAssets2 tags.
    let mut lib_buffers: HashMap<String, swf::SwfBuf> = HashMap::new();
    for tag in &parsed.tags {
        if let Tag::ImportAssets { url, .. } | Tag::ImportAssets2 { url, .. } = tag {
            let url_str = url.to_str_lossy(swf::UTF_8).into_owned();
            if !lib_buffers.contains_key(&url_str)
                && let Some(raw) = load(&url_str)
            {
                let resolved = inline_depth(&raw, load, depth + 1);
                if let Ok(buf) = swf::decompress_swf(resolved.as_slice()) {
                    lib_buffers.insert(url_str, buf);
                }
            }
        }
    }
    if lib_buffers.is_empty() {
        return swf_bytes.to_vec();
    }

    // Parse all loaded libraries (their tags borrow from `lib_buffers`, which lives across `write_swf`).
    let mut libs: HashMap<String, Library<'_>> = HashMap::new();
    for (url, buf) in &lib_buffers {
        if let Ok(swf_lib) = swf::parse_swf(buf) {
            libs.insert(url.clone(), Library::from_tags(swf_lib.tags));
        }
    }

    // Find highest character ID already used in destination SWF so remapped dependencies never collide.
    let mut next_id: CharacterId = max_character_id(&parsed.tags).saturating_add(1).max(1);
    let mut existing_exports: HashMap<String, CharacterId> = HashMap::new();
    for tag in &parsed.tags {
        if let Tag::ExportAssets(assets) = tag {
            for asset in assets {
                existing_exports.insert(asset.name.to_str_lossy(swf::UTF_8).to_ascii_lowercase(), asset.id);
            }
        }
    }

    let mut defined_so_far: HashSet<CharacterId> = HashSet::new();
    let mut new_tags: Vec<Tag<'_>> = Vec::with_capacity(parsed.tags.len() + 64);
    let mut any_inlined = false;

    for tag in parsed.tags {
        let (is_v2, url, imports) = match tag {
            Tag::ImportAssets { url, imports } => (false, url, imports),
            Tag::ImportAssets2 { url, imports } => (true, url, imports),
            other => {
                if let Some(id) = defined_character_id(&other) {
                    defined_so_far.insert(id);
                }
                new_tags.push(other);
                continue;
            }
        };
        {
            let url_str = url.to_str_lossy(swf::UTF_8).into_owned();
            let Some(lib) = libs.get_mut(&url_str) else {
                new_tags.push(if is_v2 {
                    Tag::ImportAssets2 { url, imports }
                } else {
                    Tag::ImportAssets { url, imports }
                });
                continue;
            };

            let mut remaining_imports = Vec::new();
            let mut exports_to_add = Vec::new();

            // Verify every transitive dependency exists in `lib.emitted` or `lib.defs` before mutating `lib.id_map`
            // or removing the import; unsupported character tags (e.g. `DefineSound`) stay in `remaining_imports`.
            // Transitive dependencies whose export name is already defined in the destination movie (e.g.
            // `BtnXboxAction` / `Xbox_ActionButton` when `gp_abilities.gfx` imports `BM_ButtonSet` from
            // `BattleMenu.swf`) reuse the destination movie's character ID so AVM1 `Object.registerClass`
            // constructors bind properly instead of leaving an unexported duplicate sprite.
            let mut plans = Vec::with_capacity(imports.len());
            for asset in &imports {
                let key = asset.name.to_str_lossy(swf::UTF_8).to_ascii_lowercase();
                let plan = lib.exports.get(&key).copied().and_then(|src_root| {
                    let mut order = Vec::new();
                    let mut visiting = HashSet::new();
                    let mut reused = HashMap::new();
                    lib.collect_postorder(
                        src_root,
                        true,
                        &existing_exports,
                        &defined_so_far,
                        &mut visiting,
                        &mut reused,
                        &mut order,
                    );
                    let complete = order
                        .iter()
                        .all(|id| lib.emitted.contains(id) || lib.defs.contains_key(id));
                    complete.then_some((src_root, order, reused))
                });
                if let Some((src_root, _, reused)) = &plan {
                    lib.id_map.entry(*src_root).or_insert(asset.id);
                    for (&src_dep, &dst_existing) in reused {
                        lib.id_map.entry(src_dep).or_insert(dst_existing);
                    }
                }
                plans.push((key, plan));
            }

            for (asset, (key, plan)) in imports.into_iter().zip(plans) {
                let Some((src_root, order, reused)) = plan else {
                    remaining_imports.push(asset);
                    continue;
                };
                for (src_dep, dst_existing) in reused {
                    lib.id_map.entry(src_dep).or_insert(dst_existing);
                    lib.emitted.insert(src_dep);
                }
                for src_id in order {
                    if !lib.emitted.insert(src_id) {
                        continue;
                    }
                    let dst_id = *lib.id_map.entry(src_id).or_insert_with(|| {
                        let allocated = next_id;
                        next_id = next_id.saturating_add(1);
                        allocated
                    });
                    if let Some(mut owned) = lib.defs.remove(&src_id) {
                        remap_tag(&mut owned, dst_id, &mut lib.id_map, &mut next_id);
                        defined_so_far.insert(dst_id);
                        new_tags.push(owned);
                    }
                    // Also copy any companion tags (font zones/names, 9-slice grids, DoInitAction) for this character.
                    if let Some(extras) = lib.companions.remove(&src_id) {
                        for mut extra in extras {
                            remap_tag(&mut extra, dst_id, &mut lib.id_map, &mut next_id);
                            new_tags.push(extra);
                        }
                    }
                    // Emit `ExportAssets` for newly copied transitive exported dependencies so any inlined
                    // `DoInitAction` (`Object.registerClass`) binds to `dst_id`.
                    if src_id != src_root
                        && let Some(names) = lib.export_names.get(&src_id)
                    {
                        for &name in names {
                            let dep_key = name.to_str_lossy(swf::UTF_8).to_ascii_lowercase();
                            if let std::collections::hash_map::Entry::Vacant(slot) = existing_exports.entry(dep_key) {
                                slot.insert(dst_id);
                                exports_to_add.push(ExportedAsset { id: dst_id, name });
                            }
                        }
                    }
                }
                let mapped_id = lib.id_map.get(&src_root).copied().unwrap_or(asset.id);
                if let std::collections::hash_map::Entry::Vacant(slot) = existing_exports.entry(key) {
                    slot.insert(mapped_id);
                    exports_to_add.push(ExportedAsset {
                        id: mapped_id,
                        name: asset.name,
                    });
                }
                any_inlined = true;
            }

            if !exports_to_add.is_empty() {
                new_tags.push(Tag::ExportAssets(exports_to_add));
            }
            if !remaining_imports.is_empty() {
                new_tags.push(if is_v2 {
                    Tag::ImportAssets2 {
                        url,
                        imports: remaining_imports,
                    }
                } else {
                    Tag::ImportAssets {
                        url,
                        imports: remaining_imports,
                    }
                });
            }
        }
    }

    if !any_inlined {
        return swf_bytes.to_vec();
    }

    let mut header = parsed.header.swf_header().clone();
    header.compression = swf::Compression::None;
    let mut out = Vec::with_capacity(swf_bytes.len() * 2);
    if swf::write_swf(&header, &new_tags, &mut out).is_ok() {
        out
    } else {
        swf_bytes.to_vec()
    }
}

struct Library<'a> {
    defs: HashMap<CharacterId, Tag<'a>>,
    companions: HashMap<CharacterId, Vec<Tag<'a>>>,
    exports: HashMap<String, CharacterId>,
    export_names: HashMap<CharacterId, Vec<&'a swf::SwfStr>>,
    id_map: HashMap<CharacterId, CharacterId>,
    emitted: HashSet<CharacterId>,
}

impl<'a> Library<'a> {
    fn from_tags(tags: Vec<Tag<'a>>) -> Self {
        let mut defs = HashMap::new();
        let mut companions: HashMap<CharacterId, Vec<Tag<'a>>> = HashMap::new();
        let mut exports = HashMap::new();
        let mut export_names: HashMap<CharacterId, Vec<&'a swf::SwfStr>> = HashMap::new();
        for tag in tags {
            match &tag {
                Tag::ExportAssets(assets) => {
                    for a in assets {
                        exports.insert(a.name.to_str_lossy(swf::UTF_8).to_ascii_lowercase(), a.id);
                        export_names.entry(a.id).or_default().push(a.name);
                    }
                }
                Tag::DefineFontAlignZones { id, .. }
                | Tag::DefineFontName { id, .. }
                | Tag::DefineScalingGrid { id, .. }
                | Tag::DoInitAction { id, .. }
                | Tag::DefineButtonColorTransform(swf::ButtonColorTransform { id, .. }) => {
                    companions.entry(*id).or_default().push(tag);
                }
                Tag::DefineFontInfo(info) => {
                    companions.entry(info.id).or_default().push(tag);
                }
                _ => {
                    if let Some(id) = defined_character_id(&tag) {
                        defs.insert(id, tag);
                    }
                }
            }
        }
        Self {
            defs,
            companions,
            exports,
            export_names,
            id_map: HashMap::new(),
            emitted: HashSet::new(),
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "post-order traversal tracks destination reuse state"
    )]
    fn collect_postorder(
        &self,
        id: CharacterId,
        is_root: bool,
        existing_exports: &HashMap<String, CharacterId>,
        defined_so_far: &HashSet<CharacterId>,
        visited: &mut HashSet<CharacterId>,
        reused: &mut HashMap<CharacterId, CharacterId>,
        order: &mut Vec<CharacterId>,
    ) {
        if !visited.insert(id) {
            return;
        }
        if !is_root
            && let Some(names) = self.export_names.get(&id)
            && let Some(dst_existing) = names.iter().find_map(|name| {
                let key = name.to_str_lossy(swf::UTF_8).to_ascii_lowercase();
                existing_exports
                    .get(&key)
                    .copied()
                    .filter(|dst_id| defined_so_far.contains(dst_id))
            })
        {
            reused.insert(id, dst_existing);
            return;
        }
        if let Some(tag) = self.defs.get(&id) {
            let mut deps = Vec::new();
            collect_tag_deps(tag, &mut deps);
            for dep in deps {
                self.collect_postorder(dep, false, existing_exports, defined_so_far, visited, reused, order);
            }
        }
        order.push(id);
    }
}

fn defined_character_id(tag: &Tag<'_>) -> Option<CharacterId> {
    Some(match tag {
        Tag::DefineBits { id, .. }
        | Tag::DefineBitsJpeg2 { id, .. }
        | Tag::DefineBitsJpeg3(swf::DefineBitsJpeg3 { id, .. })
        | Tag::DefineBitsLossless(swf::DefineBitsLossless { id, .. })
        | Tag::DefineFont(swf::Font1 { id, .. })
        | Tag::DefineFont4(swf::Font4 { id, .. })
        | Tag::DefineSprite(swf::Sprite { id, .. }) => *id,
        Tag::DefineShape(s) => s.id,
        Tag::DefineMorphShape(m) => m.id,
        Tag::DefineFont2(f) => f.id,
        Tag::DefineEditText(t) => t.id(),
        Tag::DefineText(t) | Tag::DefineText2(t) => t.id,
        Tag::DefineButton(b) | Tag::DefineButton2(b) => b.id,
        _ => return None,
    })
}

fn max_character_id(tags: &[Tag<'_>]) -> CharacterId {
    let mut max_id = 0u16;
    for tag in tags {
        if let Some(id) = defined_character_id(tag) {
            max_id = max_id.max(id);
        }
        if let Tag::ImportAssets { imports, .. } | Tag::ImportAssets2 { imports, .. } = tag {
            for a in imports {
                max_id = max_id.max(a.id);
            }
        }
        if let Tag::ExportAssets(assets) = tag {
            for a in assets {
                max_id = max_id.max(a.id);
            }
        }
    }
    max_id
}

/// Flash/Scaleform sentinel bitmap ID (`0xFFFF`) used for unbound/placeholder bitmap fills in `DefineShape`.
const BITMAP_SENTINEL_ID: CharacterId = u16::MAX;

fn collect_fill_and_line_deps(fill_styles: &[FillStyle], line_styles: &[swf::LineStyle], out: &mut Vec<CharacterId>) {
    for fill in fill_styles {
        if let FillStyle::Bitmap { id, .. } = fill
            && *id != BITMAP_SENTINEL_ID
        {
            out.push(*id);
        }
    }
    for line in line_styles {
        if let FillStyle::Bitmap { id, .. } = line.fill_style()
            && *id != BITMAP_SENTINEL_ID
        {
            out.push(*id);
        }
    }
}

fn collect_styles_deps(styles: &ShapeStyles, out: &mut Vec<CharacterId>) {
    collect_fill_and_line_deps(&styles.fill_styles, &styles.line_styles, out);
}

fn collect_tag_deps(tag: &Tag<'_>, out: &mut Vec<CharacterId>) {
    match tag {
        Tag::DefineSprite(sprite) => {
            for sub in &sprite.tags {
                if let Tag::PlaceObject(place) = sub {
                    match place.action {
                        PlaceObjectAction::Place(id) | PlaceObjectAction::Replace(id) => out.push(id),
                        PlaceObjectAction::Modify | PlaceObjectAction::None => {}
                    }
                }
            }
        }
        Tag::DefineShape(shape) => {
            collect_styles_deps(&shape.styles, out);
            for rec in &shape.shape {
                if let ShapeRecord::StyleChange(sc) = rec
                    && let Some(new_styles) = &sc.new_styles
                {
                    collect_styles_deps(new_styles, out);
                }
            }
        }
        Tag::DefineMorphShape(morph) => {
            collect_fill_and_line_deps(&morph.start.fill_styles, &morph.start.line_styles, out);
            collect_fill_and_line_deps(&morph.end.fill_styles, &morph.end.line_styles, out);
        }
        Tag::DefineButton(b) | Tag::DefineButton2(b) => {
            for rec in &b.records {
                out.push(rec.id);
            }
        }
        Tag::DefineEditText(t) => {
            if let Some(font_id) = t.font_id() {
                out.push(font_id);
            }
        }
        Tag::DefineText(t) | Tag::DefineText2(t) => {
            for rec in &t.records {
                if let Some(font_id) = rec.font_id {
                    out.push(font_id);
                }
            }
        }
        _ => {}
    }
}

fn lookup_or_alloc(
    src: CharacterId,
    map: &mut HashMap<CharacterId, CharacterId>,
    next_id: &mut CharacterId,
) -> CharacterId {
    *map.entry(src).or_insert_with(|| {
        let allocated = *next_id;
        *next_id = next_id.saturating_add(1);
        allocated
    })
}

fn remap_fill_and_line_styles(
    fill_styles: &mut [FillStyle],
    line_styles: &mut [swf::LineStyle],
    map: &mut HashMap<CharacterId, CharacterId>,
    next_id: &mut CharacterId,
) {
    for fill in fill_styles {
        if let FillStyle::Bitmap { id, .. } = fill
            && *id != BITMAP_SENTINEL_ID
        {
            *id = lookup_or_alloc(*id, map, next_id);
        }
    }
    for line in line_styles {
        if let FillStyle::Bitmap {
            id,
            matrix,
            is_smoothed,
            is_repeating,
        } = line.fill_style()
            && *id != BITMAP_SENTINEL_ID
        {
            let remapped = FillStyle::Bitmap {
                id: lookup_or_alloc(*id, map, next_id),
                matrix: *matrix,
                is_smoothed: *is_smoothed,
                is_repeating: *is_repeating,
            };
            *line = line.clone().with_fill_style(remapped);
        }
    }
}

fn remap_styles(styles: &mut ShapeStyles, map: &mut HashMap<CharacterId, CharacterId>, next_id: &mut CharacterId) {
    remap_fill_and_line_styles(&mut styles.fill_styles, &mut styles.line_styles, map, next_id);
}

fn remap_tag(
    tag: &mut Tag<'_>,
    dst_id: CharacterId,
    map: &mut HashMap<CharacterId, CharacterId>,
    next_id: &mut CharacterId,
) {
    match tag {
        Tag::DefineBits { id, .. }
        | Tag::DefineBitsJpeg2 { id, .. }
        | Tag::DefineBitsJpeg3(swf::DefineBitsJpeg3 { id, .. })
        | Tag::DefineBitsLossless(swf::DefineBitsLossless { id, .. })
        | Tag::DefineFont(swf::Font1 { id, .. })
        | Tag::DefineFont4(swf::Font4 { id, .. })
        | Tag::DefineFontAlignZones { id, .. }
        | Tag::DefineFontName { id, .. }
        | Tag::DefineScalingGrid { id, .. }
        | Tag::DoInitAction { id, .. }
        | Tag::DefineButtonColorTransform(swf::ButtonColorTransform { id, .. }) => {
            *id = dst_id;
        }
        Tag::DefineFont2(f) => f.id = dst_id,
        Tag::DefineFontInfo(info) => info.id = dst_id,
        Tag::DefineShape(shape) => {
            shape.id = dst_id;
            remap_styles(&mut shape.styles, map, next_id);
            for rec in &mut shape.shape {
                if let ShapeRecord::StyleChange(sc) = rec
                    && let Some(new_styles) = &mut sc.new_styles
                {
                    remap_styles(new_styles, map, next_id);
                }
            }
        }
        Tag::DefineMorphShape(morph) => {
            morph.id = dst_id;
            remap_fill_and_line_styles(&mut morph.start.fill_styles, &mut morph.start.line_styles, map, next_id);
            remap_fill_and_line_styles(&mut morph.end.fill_styles, &mut morph.end.line_styles, map, next_id);
        }
        Tag::DefineButton(b) | Tag::DefineButton2(b) => {
            b.id = dst_id;
            for rec in &mut b.records {
                rec.id = lookup_or_alloc(rec.id, map, next_id);
            }
        }
        Tag::DefineEditText(t) => {
            let mut updated = (**t).clone().with_id(dst_id);
            if let (Some(fid), Some(height)) = (t.font_id(), t.height()) {
                let new_fid = lookup_or_alloc(fid, map, next_id);
                updated = updated.with_font_id(new_fid, height);
            }
            **t = updated;
        }
        Tag::DefineText(t) | Tag::DefineText2(t) => {
            t.id = dst_id;
            for rec in &mut t.records {
                if let Some(fid) = &mut rec.font_id {
                    *fid = lookup_or_alloc(*fid, map, next_id);
                }
            }
        }
        Tag::DefineSprite(sprite) => {
            sprite.id = dst_id;
            for sub in &mut sprite.tags {
                if let Tag::PlaceObject(place) = sub {
                    match &mut place.action {
                        PlaceObjectAction::Place(id) | PlaceObjectAction::Replace(id) => {
                            *id = lookup_or_alloc(*id, map, next_id);
                        }
                        PlaceObjectAction::Modify | PlaceObjectAction::None => {}
                    }
                }
            }
        }
        Tag::ExportAssets(assets) => {
            for ExportedAsset { id, .. } in assets {
                *id = lookup_or_alloc(*id, map, next_id);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ruffle_core::swf::{Compression, Fixed8, Header, Rectangle, Sprite, SwfStr, Twips};

    fn minimal_header() -> Header {
        Header {
            compression: Compression::None,
            version: 8,
            stage_size: Rectangle {
                x_min: Twips::ZERO,
                x_max: Twips::from_pixels(100.0),
                y_min: Twips::ZERO,
                y_max: Twips::from_pixels(100.0),
            },
            frame_rate: Fixed8::from_f32(30.0),
            num_frames: 1,
        }
    }

    fn build_swf(tags: &[Tag<'_>]) -> Vec<u8> {
        let mut out = Vec::new();
        swf::write_swf(&minimal_header(), tags, &mut out).expect("write test swf");
        out
    }

    #[test]
    fn inlines_imported_sprite_and_its_child_and_exports_symbol() {
        let lib_tags = vec![
            Tag::DefineSprite(Sprite {
                id: 10,
                num_frames: 1,
                tags: vec![Tag::ShowFrame],
            }),
            Tag::DefineSprite(Sprite {
                id: 20,
                num_frames: 1,
                tags: vec![
                    Tag::PlaceObject(Box::new(swf::PlaceObject {
                        version: 2,
                        action: PlaceObjectAction::Place(10),
                        depth: 1,
                        matrix: None,
                        color_transform: None,
                        ratio: None,
                        name: None,
                        clip_depth: None,
                        class_name: None,
                        filters: None,
                        background_color: None,
                        blend_mode: None,
                        clip_actions: None,
                        has_image: false,
                        is_bitmap_cached: None,
                        is_visible: None,
                        amf_data: None,
                    })),
                    Tag::ShowFrame,
                ],
            }),
            Tag::DoInitAction {
                id: 20,
                action_data: &[0],
            },
            Tag::ExportAssets(vec![ExportedAsset {
                id: 20,
                name: SwfStr::from_utf8_str("checkbox_mc"),
            }]),
            Tag::ShowFrame,
        ];
        let lib_bytes = build_swf(&lib_tags);

        let mod_tags = vec![
            Tag::ImportAssets {
                url: SwfStr::from_utf8_str("optionsmenu.swf"),
                imports: vec![ExportedAsset {
                    id: 3,
                    name: SwfStr::from_utf8_str("checkbox_mc"),
                }],
            },
            Tag::ShowFrame,
        ];
        let mod_bytes = build_swf(&mod_tags);

        let inlined = inline_imported_assets(&mod_bytes, &mut |url| {
            (url == "optionsmenu.swf").then(|| lib_bytes.clone())
        });
        let buf = swf::decompress_swf(inlined.as_slice()).expect("decompress inlined");
        let parsed = swf::parse_swf(&buf).expect("parse inlined");

        // ImportAssets should be fully resolved and replaced by definitions + ExportAssets.
        assert!(
            !parsed.tags.iter().any(|t| matches!(t, Tag::ImportAssets { .. })),
            "expected ImportAssets to be resolved"
        );
        // ExportAssets must export `checkbox_mc` under destination ID 3.
        let exported = parsed.tags.iter().find_map(|t| match t {
            Tag::ExportAssets(assets) => Some(assets),
            _ => None,
        });
        let assets = exported.expect("expected ExportAssets");
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].id, 3);
        assert_eq!(assets[0].name.to_str_lossy(swf::UTF_8), "checkbox_mc");

        // The exported symbol must actually place the imported child after remapping.
        let sprites: Vec<_> = parsed
            .tags
            .iter()
            .filter_map(|t| match t {
                Tag::DefineSprite(sprite) => Some(sprite),
                _ => None,
            })
            .collect();
        assert_eq!(sprites.len(), 2);
        let root = sprites.iter().find(|s| s.id == 3).expect("imported root");
        let child = sprites.iter().find(|s| s.id != 3).expect("imported child");
        assert!(root.tags.iter().any(|tag| matches!(
            tag,
            Tag::PlaceObject(place) if matches!(place.action, PlaceObjectAction::Place(id) if id == child.id)
        )));
        assert!(parsed.tags.iter().any(|t| matches!(t, Tag::DoInitAction { id: 3, .. })));
    }

    #[test]
    fn preserves_import_for_unsupported_exported_define_sound() {
        let lib_tags = vec![
            Tag::DefineSound(swf::Sound {
                id: 10,
                format: swf::SoundFormat {
                    compression: swf::AudioCompression::Uncompressed,
                    sample_rate: 44100,
                    is_16_bit: true,
                    is_stereo: false,
                },
                num_samples: 1,
                data: &[0, 0],
            }),
            Tag::ExportAssets(vec![ExportedAsset {
                id: 10,
                name: SwfStr::from_utf8_str("click_sfx"),
            }]),
            Tag::ShowFrame,
        ];
        let lib_bytes = build_swf(&lib_tags);

        let mod_tags = vec![
            Tag::ImportAssets {
                url: SwfStr::from_utf8_str("sounds.swf"),
                imports: vec![ExportedAsset {
                    id: 5,
                    name: SwfStr::from_utf8_str("click_sfx"),
                }],
            },
            Tag::ShowFrame,
        ];
        let mod_bytes = build_swf(&mod_tags);

        let inlined = inline_imported_assets(&mod_bytes, &mut |url| (url == "sounds.swf").then(|| lib_bytes.clone()));
        let buf = swf::decompress_swf(inlined.as_slice()).expect("decompress");
        let parsed = swf::parse_swf(&buf).expect("parse");

        // The unsupported DefineSound must remain in ImportAssets and not emit an ExportAssets to an undefined ID.
        let remaining = parsed.tags.iter().find_map(|t| match t {
            Tag::ImportAssets { imports, .. } => Some(imports),
            _ => None,
        });
        let remaining = remaining.expect("expected ImportAssets to remain");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, 5);
        assert_eq!(remaining[0].name.to_str_lossy(swf::UTF_8), "click_sfx");
        assert!(
            !parsed.tags.iter().any(|t| matches!(t, Tag::ExportAssets(_))),
            "must not emit ExportAssets for an unemittable character"
        );
    }

    #[test]
    fn inline_imports_collects_and_remaps_bitmap_line_styles() {
        let bitmap_fill = FillStyle::Bitmap {
            id: 7,
            matrix: swf::Matrix::IDENTITY,
            is_smoothed: false,
            is_repeating: false,
        };
        let line = swf::LineStyle::new()
            .with_width(Twips::from_pixels(2.0))
            .with_fill_style(bitmap_fill);
        let lib_tags = vec![
            Tag::DefineBitsLossless(swf::DefineBitsLossless {
                version: 2,
                id: 7,
                format: swf::BitmapFormat::Rgb32,
                width: 1,
                height: 1,
                data: &[0x78, 0x9c, 0x63, 0x60, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01],
            }),
            Tag::DefineShape(Box::new(swf::Shape {
                version: 4,
                id: 10,
                shape_bounds: Rectangle::default(),
                edge_bounds: Rectangle::default(),
                flags: swf::ShapeFlag::empty(),
                styles: ShapeStyles {
                    fill_styles: vec![],
                    line_styles: vec![line],
                },
                shape: vec![],
            })),
            Tag::ExportAssets(vec![ExportedAsset {
                id: 10,
                name: SwfStr::from_utf8_str("stroked_shape"),
            }]),
            Tag::ShowFrame,
        ];
        let lib_bytes = build_swf(&lib_tags);

        let mod_tags = vec![
            Tag::ImportAssets {
                url: SwfStr::from_utf8_str("lib.swf"),
                imports: vec![ExportedAsset {
                    id: 5,
                    name: SwfStr::from_utf8_str("stroked_shape"),
                }],
            },
            Tag::ShowFrame,
        ];
        let mod_bytes = build_swf(&mod_tags);

        let inlined = inline_imported_assets(&mod_bytes, &mut |url| (url == "lib.swf").then(|| lib_bytes.clone()));
        let buf = swf::decompress_swf(inlined.as_slice()).expect("decompress");
        let parsed = swf::parse_swf(&buf).expect("parse");

        let bitmap_id = parsed.tags.iter().find_map(|t| match t {
            Tag::DefineBitsLossless(b) => Some(b.id),
            _ => None,
        });
        let bitmap_id = bitmap_id.expect("bitmap referenced by LineStyle must be inlined");
        assert_ne!(bitmap_id, 7, "dependency bitmap must receive a freshly remapped ID");

        let line_bitmap_id = parsed.tags.iter().find_map(|t| match t {
            Tag::DefineShape(s) if s.id == 5 => match s.styles.line_styles.first()?.fill_style() {
                FillStyle::Bitmap { id, .. } => Some(*id),
                _ => None,
            },
            _ => None,
        });
        assert_eq!(line_bitmap_id, Some(bitmap_id));
    }

    #[test]
    fn inlines_import_assets2_and_preserves_ffff_bitmap_sentinel() {
        let sentinel_fill = FillStyle::Bitmap {
            id: u16::MAX,
            matrix: swf::Matrix::IDENTITY,
            is_smoothed: false,
            is_repeating: false,
        };
        let lib_tags = vec![
            Tag::DefineShape(Box::new(swf::Shape {
                version: 4,
                id: 10,
                shape_bounds: Rectangle::default(),
                edge_bounds: Rectangle::default(),
                flags: swf::ShapeFlag::empty(),
                styles: ShapeStyles {
                    fill_styles: vec![sentinel_fill],
                    line_styles: vec![],
                },
                shape: vec![],
            })),
            Tag::ExportAssets(vec![ExportedAsset {
                id: 10,
                name: SwfStr::from_utf8_str("slider_m"),
            }]),
            Tag::ShowFrame,
        ];
        let lib_bytes = build_swf(&lib_tags);

        let mod_tags = vec![
            Tag::ImportAssets2 {
                url: SwfStr::from_utf8_str("optionsmenu.swf"),
                imports: vec![ExportedAsset {
                    id: 4,
                    name: SwfStr::from_utf8_str("slider_m"),
                }],
            },
            Tag::ShowFrame,
        ];
        let mod_bytes = build_swf(&mod_tags);

        let inlined = inline_imported_assets(&mod_bytes, &mut |url| {
            (url == "optionsmenu.swf").then(|| lib_bytes.clone())
        });
        let buf = swf::decompress_swf(inlined.as_slice()).expect("decompress");
        let parsed = swf::parse_swf(&buf).expect("parse");

        assert!(
            !parsed
                .tags
                .iter()
                .any(|t| matches!(t, Tag::ImportAssets { .. } | Tag::ImportAssets2 { .. })),
            "ImportAssets2 must be fully resolved"
        );
        let fill_id = parsed.tags.iter().find_map(|t| match t {
            Tag::DefineShape(s) if s.id == 4 => match s.styles.fill_styles.first()? {
                FillStyle::Bitmap { id, .. } => Some(*id),
                _ => None,
            },
            _ => None,
        });
        assert_eq!(fill_id, Some(u16::MAX), "0xFFFF bitmap sentinel must be preserved");
    }

    #[test]
    fn reuses_destination_exported_sprites_and_exports_new_transitive_dependencies() {
        // Library exports:
        // - `BtnXboxAction` (id 20): already defined & exported in destination as id 49 -> must be REUSED (not duplicated).
        // - `UniqueBadge` (id 21): NOT in destination -> must be copied AND exported so `DoInitAction` binds its class.
        // - `BM_ButtonSet` (id 22): places both id 20 and id 21 -> imported by destination as id 309.
        let place = |depth, id| {
            Tag::PlaceObject(Box::new(swf::PlaceObject {
                version: 2,
                action: PlaceObjectAction::Place(id),
                depth,
                matrix: None,
                color_transform: None,
                ratio: None,
                name: None,
                clip_depth: None,
                class_name: None,
                filters: None,
                background_color: None,
                blend_mode: None,
                clip_actions: None,
                has_image: false,
                is_bitmap_cached: None,
                is_visible: None,
                amf_data: None,
            }))
        };
        let lib_tags = vec![
            Tag::DefineSprite(swf::Sprite {
                id: 20,
                num_frames: 1,
                tags: vec![Tag::ShowFrame],
            }),
            Tag::ExportAssets(vec![ExportedAsset {
                id: 20,
                name: SwfStr::from_utf8_str("BtnXboxAction"),
            }]),
            Tag::DoInitAction {
                id: 20,
                action_data: &[0],
            },
            Tag::DefineSprite(swf::Sprite {
                id: 21,
                num_frames: 1,
                tags: vec![Tag::ShowFrame],
            }),
            Tag::ExportAssets(vec![ExportedAsset {
                id: 21,
                name: SwfStr::from_utf8_str("UniqueBadge"),
            }]),
            Tag::DoInitAction {
                id: 21,
                action_data: &[0],
            },
            Tag::DefineSprite(swf::Sprite {
                id: 22,
                num_frames: 1,
                tags: vec![place(1, 20), place(2, 21), Tag::ShowFrame],
            }),
            Tag::ExportAssets(vec![ExportedAsset {
                id: 22,
                name: SwfStr::from_utf8_str("BM_ButtonSet"),
            }]),
            Tag::ShowFrame,
        ];
        let lib_bytes = build_swf(&lib_tags);

        // Destination already defines and exports `BtnXboxAction` as id 49 before the ImportAssets2 tag.
        let mod_tags = vec![
            Tag::DefineSprite(swf::Sprite {
                id: 49,
                num_frames: 1,
                tags: vec![Tag::ShowFrame],
            }),
            Tag::ExportAssets(vec![ExportedAsset {
                id: 49,
                name: SwfStr::from_utf8_str("BtnXboxAction"),
            }]),
            Tag::ImportAssets2 {
                url: SwfStr::from_utf8_str("BattleMenu.swf"),
                imports: vec![ExportedAsset {
                    id: 309,
                    name: SwfStr::from_utf8_str("BM_ButtonSet"),
                }],
            },
            Tag::ShowFrame,
        ];
        let mod_bytes = build_swf(&mod_tags);

        let inlined = inline_imported_assets(&mod_bytes, &mut |url| {
            (url == "BattleMenu.swf").then(|| lib_bytes.clone())
        });
        let buf = swf::decompress_swf(inlined.as_slice()).expect("decompress");
        let parsed = swf::parse_swf(&buf).expect("parse");

        let mut exports: HashMap<String, CharacterId> = HashMap::new();
        for tag in &parsed.tags {
            if let Tag::ExportAssets(assets) = tag {
                for a in assets {
                    exports.insert(a.name.to_str_lossy(swf::UTF_8).into_owned(), a.id);
                }
            }
        }
        assert_eq!(exports.get("BtnXboxAction"), Some(&49));
        assert_eq!(exports.get("BM_ButtonSet"), Some(&309));
        let badge_id = *exports
            .get("UniqueBadge")
            .expect("newly copied exported transitive dependency must receive ExportAssets");
        assert_ne!(badge_id, 49);
        assert_ne!(badge_id, 309);

        // `BM_ButtonSet` (309) must place destination's existing `BtnXboxAction` (49) and the exported `UniqueBadge`.
        let placed_ids: Vec<CharacterId> = parsed
            .tags
            .iter()
            .find_map(|t| match t {
                Tag::DefineSprite(s) if s.id == 309 => Some(
                    s.tags
                        .iter()
                        .filter_map(|st| match st {
                            Tag::PlaceObject(po) => match po.action {
                                PlaceObjectAction::Place(id) => Some(id),
                                _ => None,
                            },
                            _ => None,
                        })
                        .collect(),
                ),
                _ => None,
            })
            .expect("BM_ButtonSet sprite present");
        assert_eq!(placed_ids, vec![49, badge_id]);

        // Only one `BtnXboxAction` sprite definition (id 49) should exist—never an unexported duplicate.
        let sprite_ids: Vec<CharacterId> = parsed
            .tags
            .iter()
            .filter_map(|t| match t {
                Tag::DefineSprite(s) => Some(s.id),
                _ => None,
            })
            .collect();
        assert_eq!(sprite_ids, vec![49, badge_id, 309]);
    }
}
