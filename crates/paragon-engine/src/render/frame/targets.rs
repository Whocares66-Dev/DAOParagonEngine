//! Persistent named render targets and resize handling.

use super::{FrameTarget, FrameTargets};
use bevy::render::render_resource::{
    Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureViewDescriptor,
};
use bevy::render::renderer::RenderDevice;
use bevy::render::view::ViewTarget;
use paragon_core::rendering::frame_effects::effect_file::{TargetSize, parse_size};
use std::collections::HashMap;
use std::sync::Arc;

/// INFERRED (#169): size follows the current window; dimensions never become zero.
fn target_size(target: &TargetSize, main: Extent3d) -> (u32, u32) {
    (
        parse_size(&target.width, main.width, main.height).max(1),
        parse_size(&target.height, main.width, main.height).max(1),
    )
}

fn prepare_target_map<T>(
    entries: &mut HashMap<Arc<str>, T>,
    planned_sizes: &mut HashMap<Arc<str>, (u32, u32)>,
    wanted_targets: &[TargetSize],
    main: Extent3d,
    format: TextureFormat,
    matches: impl Fn(&T, (u32, u32), TextureFormat) -> bool,
    mut create: impl FnMut((u32, u32), TextureFormat) -> T,
) {
    // Release any previously allocated target that is no longer part of the active frame plan
    // (for example, vanilla bloom targets after switching to replacement bloom or ended DoF).
    entries.retain(|name, _| wanted_targets.iter().any(|t| t.name == *name));
    if wanted_targets.is_empty() {
        planned_sizes.clear();
        return;
    }
    let steady = planned_sizes.len() <= wanted_targets.len()
        && wanted_targets.iter().all(|wanted| {
            let size = target_size(wanted, main);
            planned_sizes.get(&wanted.name) == Some(&size)
                && entries.get(&wanted.name).is_some_and(|t| matches(t, size, format))
        })
        && planned_sizes
            .keys()
            .all(|name| wanted_targets.iter().any(|wanted| wanted.name == *name));
    if steady {
        return;
    }
    planned_sizes.clear();
    for wanted in wanted_targets {
        let size = target_size(wanted, main);
        planned_sizes.entry(wanted.name.clone()).or_insert(size);
        if entries.get(&wanted.name).is_some_and(|t| matches(t, size, format)) {
            continue;
        }
        entries.insert(wanted.name.clone(), create(size, format));
    }
}

impl FrameTargets {
    pub(super) fn prepare(&mut self, wanted_targets: &[TargetSize], view: &ViewTarget, device: &RenderDevice) {
        let main = view.main_texture().size();
        let format = view.main_texture_format();
        prepare_target_map(
            &mut self.0,
            &mut self.1,
            wanted_targets,
            main,
            format,
            |target, size, format| target.size == size && target.format == format,
            |size, format| {
                let texture = device.create_texture(&TextureDescriptor {
                    label: Some("dao_frame_target"),
                    size: Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format,
                    usage: target_usage(format),
                    view_formats: &[],
                });
                let target_view = texture.create_view(&TextureViewDescriptor::default());
                FrameTarget {
                    size,
                    format,
                    texture,
                    view: target_view,
                }
            },
        );
    }
}

fn target_usage(format: TextureFormat) -> TextureUsages {
    let mut usage = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    if matches!(format, TextureFormat::Rgba8Unorm | TextureFormat::Rgba16Float) {
        usage |= TextureUsages::STORAGE_BINDING;
    }
    usage
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target_def(name: &str, width: &str, height: &str) -> TargetSize {
        TargetSize {
            name: name.into(),
            shared: true,
            own_texture: true,
            width: width.to_owned(),
            height: height.to_owned(),
        }
    }

    #[test]
    fn hdr_and_vanilla_frame_targets_support_storage_writes() {
        for format in [TextureFormat::Rgba16Float, TextureFormat::Rgba8Unorm] {
            assert!(target_usage(format).contains(
                TextureUsages::STORAGE_BINDING
                    | TextureUsages::RENDER_ATTACHMENT
                    | TextureUsages::TEXTURE_BINDING
                    | TextureUsages::COPY_DST
            ));
        }
        assert!(!target_usage(TextureFormat::Rgba8UnormSrgb).contains(TextureUsages::STORAGE_BINDING));
    }

    #[test]
    fn prepare_releases_pruned_shared_targets_and_reuses_remaining_ones() {
        let uhd = Extent3d {
            width: 3840,
            height: 2160,
            depth_or_array_layers: 1,
        };
        let format = TextureFormat::Rgba16Float;
        let back_copy = target_def("BackBufferCopy", "BACKBUFFER_WIDTH", "BACKBUFFER_HEIGHT");
        let light_mask = target_def("LightMask", "BACKBUFFER_WIDTH/2", "BACKBUFFER_HEIGHT/2");
        let downsampled = target_def("Downsampled16", "BACKBUFFER_WIDTH/2", "BACKBUFFER_HEIGHT/2");

        let mut entries: HashMap<Arc<str>, ((u32, u32), TextureFormat)> = HashMap::new();
        let mut sizes: HashMap<Arc<str>, (u32, u32)> = HashMap::new();
        let mut allocations = 0usize;
        let sync = |entries: &mut HashMap<Arc<str>, ((u32, u32), TextureFormat)>,
                    sizes: &mut HashMap<Arc<str>, (u32, u32)>,
                    allocations: &mut usize,
                    wanted: &[TargetSize]| {
            prepare_target_map(
                entries,
                sizes,
                wanted,
                uhd,
                format,
                |&(size, fmt), expected_size, expected_fmt| size == expected_size && fmt == expected_fmt,
                |size, fmt| {
                    *allocations += 1;
                    (size, fmt)
                },
            );
        };

        // Vanilla bloom + grade allocates all three targets.
        sync(
            &mut entries,
            &mut sizes,
            &mut allocations,
            &[back_copy.clone(), light_mask, downsampled],
        );
        assert_eq!(allocations, 3);
        assert_eq!(entries.len(), 3);
        assert_eq!(sizes.get("LightMask"), Some(&(1920, 1080)));
        assert_eq!(sizes.get("Downsampled16"), Some(&(1920, 1080)));

        // Switching to replacement bloom leaves only BackBufferCopy; bloom targets are released
        // immediately while BackBufferCopy is reused without reallocating.
        sync(&mut entries, &mut sizes, &mut allocations, &[back_copy]);
        assert_eq!(allocations, 3);
        assert_eq!(entries.len(), 1);
        assert!(entries.contains_key("BackBufferCopy"));
        assert!(!entries.contains_key("LightMask"));
        assert!(!entries.contains_key("Downsampled16"));
        assert_eq!(sizes.len(), 1);

        // No active consumers releases everything.
        sync(&mut entries, &mut sizes, &mut allocations, &[]);
        assert!(entries.is_empty());
        assert!(sizes.is_empty());
    }
}
