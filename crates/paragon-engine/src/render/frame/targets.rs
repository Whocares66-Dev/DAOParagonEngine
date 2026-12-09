//! Persistent named render targets and resize handling.

use super::{FrameTarget, FrameTargets};
use bevy::render::render_resource::{
    Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureViewDescriptor,
};
use bevy::render::renderer::RenderDevice;
use bevy::render::view::ViewTarget;
use paragon_core::rendering::frame_effects::effect_file::{TargetSize, parse_size};

/// INFERRED (#169): size follows the current window; dimensions never become zero.
fn target_size(target: &TargetSize, main: Extent3d) -> (u32, u32) {
    (
        parse_size(&target.width, main.width, main.height).max(1),
        parse_size(&target.height, main.width, main.height).max(1),
    )
}

impl FrameTargets {
    pub(super) fn prepare(&mut self, wanted_targets: &[TargetSize], view: &ViewTarget, device: &RenderDevice) {
        let main = view.main_texture().size();
        let format = view.main_texture_format();
        // An unshared target lives as long as its instance (FBRenderTargetResource::Create 0x00461C00), which the plan
        // names while it does; a shared one stays registered (RegisterSharedTarget 0x00458E50).
        if self.0.values().any(|target| !target.shared) {
            self.0
                .retain(|name, target| target.shared || wanted_targets.iter().any(|t| t.name == *name));
        }
        if wanted_targets.is_empty() {
            if !self.1.is_empty() {
                self.1.clear();
            }
            return;
        }
        let steady = self.1.len() <= wanted_targets.len()
            && wanted_targets.iter().all(|wanted| {
                let size = target_size(wanted, main);
                self.1.get(&wanted.name) == Some(&size)
                    && self
                        .0
                        .get(&wanted.name)
                        .is_some_and(|t| t.size == size && t.format == format)
            })
            && self
                .1
                .keys()
                .all(|name| wanted_targets.iter().any(|wanted| wanted.name == *name));
        if steady {
            return;
        }
        self.1.clear();
        for wanted in wanted_targets {
            let size = target_size(wanted, main);
            if !self.1.contains_key(&wanted.name) {
                self.1.insert(wanted.name.clone(), size);
            }
            if self
                .0
                .get(&wanted.name)
                .is_some_and(|t| t.size == size && t.format == format)
            {
                continue;
            }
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
            self.0.insert(
                wanted.name.clone(),
                FrameTarget {
                    shared: wanted.shared,
                    size,
                    format,
                    texture,
                    view: target_view,
                },
            );
        }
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
}
