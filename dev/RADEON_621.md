# Radeon device loss at Medium detail

[Issue #621](https://github.com/Whocares66-Dev/DAOParagonEngine/issues/621) reports Windows 11, RX 6750 XT, AMD Vulkan driver 26.12.1. [The log](https://github.com/user-attachments/files/36646937/log.txt) records a device loss 729 ms after the Castle Cousland load screen closes. The swapchain semaphore panic comes during shutdown. The log has no faulting draw.

The [patched wgpu run](https://github.com/Whocares66-Dev/DAOParagonEngine/issues/621#issuecomment-7928001250) still lost the device when turning right. With the same test executable and [individual bindings](https://github.com/Whocares66-Dev/DAOParagonEngine/issues/621#issuecomment-7928388533), the reporter [completed the origin without a crash](https://github.com/Whocares66-Dev/DAOParagonEngine/issues/621#issuecomment-7930332001). This comparison changes batching, buffer access and texture access together. The faulting draw remains unknown.

[Bindless Rendering](BUILD.md#bindless-rendering) defaults to Auto. The renderer checks the vendor of the active Vulkan adapter. The fallback covers AMD across models as a precaution. Only the RX 6750 XT has been verified by the reporter. Enabled preserves Bevy's normal feature checks. Disabled also allows testing individual bindings on other hardware.

## What the Vulkan driver receives

The Windows build at `31fd3c25d` uses wgpu 30.0.2, wgpu-hal 30.0.1 and Naga 30.0.2. At Medium in `hrt201d`, 128 materials use `static1_fast.psh` in place of Low's `sm2_static3.psh`. In [dao_static.wesl](../crates/paragon-engine/src/render/shaders/dao_static.wesl), the instance selects a material slot and the slot selects texture and sampler indices. These can differ across instances.

On an RTX 3090, the Vulkan SDK API dump layer with `lunarg_api_dump.show_shader = true` captured the SPIR-V passed to `vkCreateShaderModule`. In a static fragment shader with the 20-field material index table, the texture and sampler loads had `NonUniform` decorations. The combined sampled image passed to the sample instruction lacked one. For example, the disassembly included these instructions.

```text
OpCapability ShaderNonUniform
OpDecorate %270 NonUniform
OpDecorate %273 NonUniform
%270 = OpLoad %38 %269
%273 = OpLoad %40 %272
%275 = OpSampledImage %274 %270 %273
%276 = OpImageSampleImplicitLod %v4float %275 %252 Bias %264
```

The module also lacks `SampledImageArrayNonUniformIndexing` and `StorageBufferArrayNonUniformIndexing`. Vulkan [10135 and 10136](https://docs.vulkan.org/spec/latest/appendices/spirvenv.html#VUID-RuntimeSpirv-SampledImageArrayNonUniformIndexing-10135) require uniform access at the specified scope without those capabilities. For divergent access, check the [resource operand rule](https://docs.vulkan.org/spec/latest/appendices/spirvenv.html#VUID-RuntimeSpirv-subgroupSize-10149) and the [Khronos sampled image example](https://docs.vulkan.org/samples/latest/samples/extensions/descriptor_indexing/README.html). A shader dump alone cannot show whether a subgroup actually used different indices.

## Minimal compiler reproduction

This example needs no game files or AMD card. With `naga = { version = "=30.0.2", features = ["wgsl-in", "spv-out"] }`, run this Rust program and inspect `spirv-dis probe.spv`.

```rust
use naga::{back::spv, front::wgsl, valid::*};

fn main() {
    let module = wgsl::parse_str(r#"
        enable wgpu_binding_array;
        @group(0) @binding(0) var textures: binding_array<texture_2d<f32>, 8>;
        @group(0) @binding(1) var samplers: binding_array<sampler, 8>;
        @fragment fn fs(@location(0) @interpolate(flat) slot: u32, @location(1) uv: vec2<f32>) -> @location(0) vec4<f32> {
            let i = slot & 7u;
            return textureSampleBias(textures[i], samplers[i], uv, 0.0);
        }
    "#).unwrap();
    let info = Validator::new(ValidationFlags::all(), Capabilities::all()).validate(&module).unwrap();
    let words = spv::write_vec(&module, &info, &spv::Options::default(), None).unwrap();
    std::fs::write("probe.spv", words.into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>()).unwrap();
}
```

The probe passes `spirv-val --target-env vulkan1.3` and reproduces the missing sampled image capability and decoration. Check Naga's SPIR-V writer and wgpu-hal's Vulkan capability list when testing an upstream fix. The separate explicit layout warning [wgpu #7696](https://github.com/gfx-rs/wgpu/issues/7696) occurs at both Low and Medium in Paragon. [wgpu #9910](https://github.com/gfx-rs/wgpu/issues/9910) reports a similar failure with binding arrays on a different Radeon.
