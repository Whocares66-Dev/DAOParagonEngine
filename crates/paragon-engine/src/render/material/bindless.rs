//! AMD Vulkan can lose the device with bindless materials (#621).

use crate::{mods::native_options::read_launcher_value, settings::Settings};
use bevy::render::renderer::RenderDevice;
use paragon_assets::BindlessMode;
use std::sync::OnceLock;
use wgpu::Backend;

const AMD_VENDOR_ID: u32 = 0x1002;

// AsBindGroup receives only the device. Keep the startup choice fixed across shader
// specialization, layout creation and material uploads for the life of the process.
static MODE: OnceLock<BindlessMode> = OnceLock::new();

pub(super) fn configure(settings: &Settings) {
    MODE.get_or_init(|| {
        if settings.graphics.no_bindless {
            return BindlessMode::Disabled;
        }
        read_launcher_value(settings.options_file.as_deref(), "Bindless")
            .as_deref()
            .map(BindlessMode::from_ini)
            .unwrap_or_default()
    });
}

fn individual_bindings(mode: BindlessMode, backend: Backend, vendor: u32) -> bool {
    match mode {
        BindlessMode::Auto => backend == Backend::Vulkan && vendor == AMD_VENDOR_ID,
        BindlessMode::Enabled => false,
        BindlessMode::Disabled => true,
    }
}

/// Enabled still leaves Bevy's hardware capability checks in place.
pub(super) fn force_individual(device: &RenderDevice) -> bool {
    let info = device.wgpu_device().adapter_info();
    individual_bindings(MODE.get().copied().unwrap_or_default(), info.backend, info.vendor)
}

pub(super) fn log_policy(device: &RenderDevice) {
    if MODE.get() == Some(&BindlessMode::Auto) && force_individual(device) {
        bevy::log::info!(
            "Using individual bindings on AMD Vulkan (#621). Set Bindless Rendering to Enabled in the launcher to opt in."
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_uses_individual_bindings_on_amd_vulkan_only() {
        use BindlessMode::{Auto, Disabled, Enabled};
        const NVIDIA_VENDOR_ID: u32 = 0x10de;
        assert!(individual_bindings(Auto, Backend::Vulkan, AMD_VENDOR_ID));
        assert!(!individual_bindings(Auto, Backend::Vulkan, NVIDIA_VENDOR_ID));
        assert!(!individual_bindings(Auto, Backend::Metal, AMD_VENDOR_ID));
        for vendor in [AMD_VENDOR_ID, NVIDIA_VENDOR_ID] {
            assert!(!individual_bindings(Enabled, Backend::Vulkan, vendor));
            assert!(individual_bindings(Disabled, Backend::Vulkan, vendor));
        }
    }

    #[test]
    fn shader_and_bind_group_layout_agree_for_both_materials() {
        use super::super::{DaoCharacter, DaoStatic};
        use bevy::render::material_bind_groups::material_uses_bindless_resources;
        use bevy::render::render_resource::AsBindGroup;

        fn check<M: AsBindGroup>(device: &RenderDevice) {
            let bindless = material_uses_bindless_resources::<M>(device);
            let entries = M::bind_group_layout_entries(device, false);
            assert_eq!(entries.iter().any(|entry| entry.count.is_some()), bindless);
            if force_individual(device) {
                assert!(!bindless);
            }
            assert!(
                M::bind_group_layout_entries(device, true)
                    .iter()
                    .all(|entry| entry.count.is_none())
            );
        }

        let Some(gpu) = crate::render::test_gpu::resources() else {
            return;
        };
        check::<DaoStatic>(&gpu.0);
        check::<DaoCharacter>(&gpu.0);
    }
}
