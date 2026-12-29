// AMD FidelityFX FSR 3.1.4 Upscaler (Vulkan backend) C ABI wrapper for Paragon.
//
// When PARAGON_HAS_FSR3 == 1 (Windows/Linux with Vulkan headers), statically wraps
// FidelityFX-SDK v1.1.4's ffx_fsr3upscaler + ffx_backend_vk.
// When PARAGON_HAS_FSR3 == 0 (macOS or builds without Vulkan headers/glslangValidator),
// provides clean no-op stubs with dl_fsr3_is_compiled() == 0.

#include "paragon_native.h"

#include <cmath>
#include <cstdint>
#include <cstring>
#include <memory>
#include <string>
#include <vector>

namespace
{
thread_local std::string g_fsr3_error;

void set_fsr3_error(std::string message)
{
    g_fsr3_error = std::move(message);
}

float quality_ratio_fallback(uint32_t quality_mode)
{
    switch (quality_mode)
    {
    case DL_FSR3_QUALITY_NATIVE_AA:
        return 1.0F;
    case DL_FSR3_QUALITY_QUALITY:
        return 1.5F;
    case DL_FSR3_QUALITY_BALANCED:
        return 1.7F;
    case DL_FSR3_QUALITY_PERFORMANCE:
        return 2.0F;
    case DL_FSR3_QUALITY_ULTRA_PERFORMANCE:
        return 3.0F;
    default:
        return 1.0F;
    }
}
} // namespace

#if defined(PARAGON_HAS_FSR3) && PARAGON_HAS_FSR3

#include <vulkan/vulkan.h>

#include <FidelityFX/host/backends/vk/ffx_vk.h>
#include <FidelityFX/host/ffx_fsr3upscaler.h>

namespace
{
PFN_vkGetDeviceProcAddr g_real_vk_get_device_proc_addr = nullptr;

// wgpu-hal creates a Vulkan 1.2/1.3 device using core promoted entry points without enabling
// redundant legacy KHR extension strings (e.g. VK_KHR_get_memory_requirements2). FidelityFX
// v1.1.4's ffx_vk.cpp queries "vkGetBufferMemoryRequirements2KHR" and calls it unchecked, so
// fall back to the promoted core symbol whenever a *KHR lookup returns null.
PFN_vkVoidFunction VKAPI_PTR paragon_vk_get_device_proc_addr(VkDevice device, const char *name)
{
    PFN_vkGetDeviceProcAddr real_fn = g_real_vk_get_device_proc_addr ? g_real_vk_get_device_proc_addr : vkGetDeviceProcAddr;
    PFN_vkVoidFunction fn = real_fn(device, name);
    if (!fn && name)
    {
        const size_t len = std::strlen(name);
        if (len > 3 && std::strcmp(name + len - 3, "KHR") == 0)
        {
            std::string core_name(name, len - 3);
            fn = real_fn(device, core_name.c_str());
        }
    }
    return fn;
}

FfxFsr3UpscalerQualityMode to_ffx_quality(uint32_t quality_mode)
{
    switch (quality_mode)
    {
    case DL_FSR3_QUALITY_NATIVE_AA:
        return FFX_FSR3UPSCALER_QUALITY_MODE_NATIVEAA;
    case DL_FSR3_QUALITY_QUALITY:
        return FFX_FSR3UPSCALER_QUALITY_MODE_QUALITY;
    case DL_FSR3_QUALITY_BALANCED:
        return FFX_FSR3UPSCALER_QUALITY_MODE_BALANCED;
    case DL_FSR3_QUALITY_PERFORMANCE:
        return FFX_FSR3UPSCALER_QUALITY_MODE_PERFORMANCE;
    case DL_FSR3_QUALITY_ULTRA_PERFORMANCE:
        return FFX_FSR3UPSCALER_QUALITY_MODE_ULTRA_PERFORMANCE;
    default:
        return FFX_FSR3UPSCALER_QUALITY_MODE_NATIVEAA;
    }
}

FfxResource wrap_image(const dl_fsr3_image_desc &img, const wchar_t *name)
{
    FfxResourceDescription desc{};
    desc.type = FFX_RESOURCE_TYPE_TEXTURE2D;
    desc.format = ffxGetSurfaceFormatVK(static_cast<VkFormat>(img.vk_format));
    desc.width = img.width;
    desc.height = img.height;
    desc.depth = 1;
    desc.mipCount = img.mip_levels > 0 ? img.mip_levels : 1;
    desc.flags = FFX_RESOURCE_FLAGS_NONE;
    if (img.is_depth)
    {
        desc.usage = FFX_RESOURCE_USAGE_DEPTHTARGET;
    }
    else if (img.is_uav)
    {
        desc.usage = FFX_RESOURCE_USAGE_UAV;
    }
    else
    {
        desc.usage = FFX_RESOURCE_USAGE_READ_ONLY;
    }
    const FfxResourceStates state =
        img.is_uav ? FFX_RESOURCE_STATE_UNORDERED_ACCESS : FFX_RESOURCE_STATE_COMPUTE_READ;
    return ffxGetResourceVK(reinterpret_cast<void *>(static_cast<uintptr_t>(img.vk_image)), desc, name, state);
}

void transition_depth_layout(PFN_vkCmdPipelineBarrier cmd_pipeline_barrier, VkCommandBuffer cmd, VkImage depth_image,
                             VkImageLayout old_layout, VkImageLayout new_layout)
{
    if (!cmd_pipeline_barrier || depth_image == VK_NULL_HANDLE || old_layout == new_layout)
    {
        return;
    }
    VkImageMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    barrier.srcAccessMask = VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT;
    barrier.dstAccessMask = VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT;
    barrier.oldLayout = old_layout;
    barrier.newLayout = new_layout;
    barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.image = depth_image;
    barrier.subresourceRange.aspectMask = VK_IMAGE_ASPECT_DEPTH_BIT;
    barrier.subresourceRange.baseMipLevel = 0;
    barrier.subresourceRange.levelCount = 1;
    barrier.subresourceRange.baseArrayLayer = 0;
    barrier.subresourceRange.layerCount = 1;

    cmd_pipeline_barrier(cmd,
                         VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT | VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT |
                             VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                         VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT | VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT |
                             VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                         0, 0, nullptr, 0, nullptr, 1, &barrier);
}
} // namespace

struct dl_fsr3
{
    VkDevice vk_device = VK_NULL_HANDLE;
    PFN_vkDeviceWaitIdle vk_device_wait_idle = nullptr;
    PFN_vkCmdPipelineBarrier vk_cmd_pipeline_barrier = nullptr;
    VkDeviceContext vk_device_context{};
    std::vector<uint8_t> scratch;
    FfxInterface backend_interface{};
    FfxFsr3UpscalerContext ffx_context{};
    FfxUInt32 shared_effect_id = 0;
    FfxResourceInternal dilated_depth{};
    FfxResourceInternal dilated_motion_vectors{};
    FfxResourceInternal reconstructed_prev_nearest_depth{};
    bool has_shared_resources = false;
    bool initialized = false;
};

extern "C"
{
    // Referenced by ffxGetInterfaceVK's function-pointer table in ffx_vk.cpp, but unused by the
    // upscaler (we omit FrameInterpolationSwapchain/*.cpp).
    FfxErrorCode ffxSetFrameGenerationConfigToSwapchainVK(FfxFrameGenerationConfig const *)
    {
        return FFX_ERROR_INVALID_ARGUMENT;
    }

    int dl_fsr3_is_compiled(void)
    {
        return 1;
    }

    const char *dl_fsr3_last_error(void)
    {
        return g_fsr3_error.c_str();
    }

    void dl_fsr3_get_render_resolution(uint32_t display_width, uint32_t display_height, uint32_t quality_mode,
                                       uint32_t *out_render_width, uint32_t *out_render_height)
    {
        uint32_t rw = display_width;
        uint32_t rh = display_height;
        if (display_width > 0 && display_height > 0)
        {
            const FfxErrorCode rc = ffxFsr3UpscalerGetRenderResolutionFromQualityMode(
                &rw, &rh, display_width, display_height, to_ffx_quality(quality_mode));
            if (rc != FFX_OK || rw == 0 || rh == 0)
            {
                const float ratio = quality_ratio_fallback(quality_mode);
                rw = static_cast<uint32_t>(std::lround(static_cast<float>(display_width) / ratio));
                rh = static_cast<uint32_t>(std::lround(static_cast<float>(display_height) / ratio));
            }
        }
        if (out_render_width)
        {
            *out_render_width = rw > 0 ? rw : 1;
        }
        if (out_render_height)
        {
            *out_render_height = rh > 0 ? rh : 1;
        }
    }

    int32_t dl_fsr3_get_jitter_phase_count(int32_t render_width, int32_t display_width)
    {
        if (render_width <= 0 || display_width <= 0)
        {
            return 8;
        }
        const int32_t count = ffxFsr3UpscalerGetJitterPhaseCount(render_width, display_width);
        return count > 0 ? count : 8;
    }

    void dl_fsr3_get_jitter_offset(int32_t index, int32_t phase_count, float *out_x, float *out_y)
    {
        float x = 0.0F;
        float y = 0.0F;
        if (phase_count > 0)
        {
            (void)ffxFsr3UpscalerGetJitterOffset(&x, &y, index, phase_count);
        }
        if (out_x)
        {
            *out_x = x;
        }
        if (out_y)
        {
            *out_y = y;
        }
    }

    dl_fsr3 *dl_fsr3_create(const dl_fsr3_create_desc *desc)
    {
        g_fsr3_error.clear();
        if (!desc || desc->vk_device == 0 || desc->vk_physical_device == 0)
        {
            set_fsr3_error("dl_fsr3_create: null descriptor or Vulkan device handle");
            return nullptr;
        }
        if (desc->max_render_width == 0 || desc->max_render_height == 0 || desc->max_upscale_width == 0 ||
            desc->max_upscale_height == 0)
        {
            set_fsr3_error("dl_fsr3_create: zero render or upscale dimensions");
            return nullptr;
        }

        auto ctx = std::make_unique<dl_fsr3>();
        ctx->vk_device = reinterpret_cast<VkDevice>(static_cast<uintptr_t>(desc->vk_device));
        auto vk_phys = reinterpret_cast<VkPhysicalDevice>(static_cast<uintptr_t>(desc->vk_physical_device));
        auto get_dev_proc = reinterpret_cast<PFN_vkGetDeviceProcAddr>(desc->vk_get_device_proc_addr);
        if (!get_dev_proc)
        {
            get_dev_proc = vkGetDeviceProcAddr;
        }
        g_real_vk_get_device_proc_addr = get_dev_proc;
        ctx->vk_device_wait_idle =
            reinterpret_cast<PFN_vkDeviceWaitIdle>(get_dev_proc(ctx->vk_device, "vkDeviceWaitIdle"));
        ctx->vk_cmd_pipeline_barrier =
            reinterpret_cast<PFN_vkCmdPipelineBarrier>(get_dev_proc(ctx->vk_device, "vkCmdPipelineBarrier"));

        ctx->vk_device_context.vkDevice = ctx->vk_device;
        ctx->vk_device_context.vkPhysicalDevice = vk_phys;
        ctx->vk_device_context.vkDeviceProcAddr = paragon_vk_get_device_proc_addr;

        constexpr size_t kMaxContexts = FFX_FSR3UPSCALER_CONTEXT_COUNT + 1;
        const size_t scratch_size = ffxGetScratchMemorySizeVK(vk_phys, kMaxContexts);
        if (scratch_size == 0)
        {
            set_fsr3_error("ffxGetScratchMemorySizeVK returned 0");
            return nullptr;
        }
        ctx->scratch.resize(scratch_size, 0);

        const FfxDevice ffx_device = ffxGetDeviceVK(&ctx->vk_device_context);
        FfxErrorCode rc = ffxGetInterfaceVK(&ctx->backend_interface, ffx_device, ctx->scratch.data(),
                                            ctx->scratch.size(), kMaxContexts);
        if (rc != FFX_OK)
        {
            set_fsr3_error("ffxGetInterfaceVK failed with code " + std::to_string(rc));
            return nullptr;
        }

        FfxFsr3UpscalerContextDescription ffx_desc{};
        ffx_desc.maxRenderSize = {desc->max_render_width, desc->max_render_height};
        ffx_desc.maxUpscaleSize = {desc->max_upscale_width, desc->max_upscale_height};
        ffx_desc.backendInterface = ctx->backend_interface;
        if (desc->enable_hdr)
        {
            ffx_desc.flags |= FFX_FSR3UPSCALER_ENABLE_HIGH_DYNAMIC_RANGE;
        }
        if (desc->depth_inverted)
        {
            ffx_desc.flags |= FFX_FSR3UPSCALER_ENABLE_DEPTH_INVERTED;
        }
        if (desc->depth_infinite)
        {
            ffx_desc.flags |= FFX_FSR3UPSCALER_ENABLE_DEPTH_INFINITE;
        }
        if (desc->auto_exposure)
        {
            ffx_desc.flags |= FFX_FSR3UPSCALER_ENABLE_AUTO_EXPOSURE;
        }

        rc = ffxFsr3UpscalerContextCreate(&ctx->ffx_context, &ffx_desc);
        if (rc != FFX_OK)
        {
            set_fsr3_error("ffxFsr3UpscalerContextCreate failed with code " + std::to_string(rc));
            return nullptr;
        }
        ctx->initialized = true;

        // FSR 3.1 requires caller-allocated shared resources (dilated depth, dilated motion vectors,
        // reconstructed previous nearest depth) backed by a shared FFX backend context.
        rc = ctx->backend_interface.fpCreateBackendContext(&ctx->backend_interface, FFX_EFFECT_SHAREDAPIBACKEND,
                                                           nullptr, &ctx->shared_effect_id);
        if (rc != FFX_OK)
        {
            dl_fsr3_destroy(ctx.release());
            set_fsr3_error("fpCreateBackendContext(shared) failed with code " + std::to_string(rc));
            return nullptr;
        }
        ctx->has_shared_resources = true;

        FfxFsr3UpscalerSharedResourceDescriptions shared_descs{};
        rc = ffxFsr3UpscalerGetSharedResourceDescriptions(&ctx->ffx_context, &shared_descs);
        if (rc == FFX_OK)
        {
            rc = ctx->backend_interface.fpCreateResource(&ctx->backend_interface, &shared_descs.dilatedDepth,
                                                         ctx->shared_effect_id, &ctx->dilated_depth);
        }
        if (rc == FFX_OK)
        {
            rc = ctx->backend_interface.fpCreateResource(&ctx->backend_interface, &shared_descs.dilatedMotionVectors,
                                                         ctx->shared_effect_id, &ctx->dilated_motion_vectors);
        }
        if (rc == FFX_OK)
        {
            rc = ctx->backend_interface.fpCreateResource(&ctx->backend_interface,
                                                         &shared_descs.reconstructedPrevNearestDepth,
                                                         ctx->shared_effect_id, &ctx->reconstructed_prev_nearest_depth);
        }
        if (rc != FFX_OK)
        {
            dl_fsr3_destroy(ctx.release());
            set_fsr3_error("creating FSR 3.1 shared resources failed with code " + std::to_string(rc));
            return nullptr;
        }

        return ctx.release();
    }

    void dl_fsr3_destroy(dl_fsr3 *ctx)
    {
        if (!ctx)
        {
            return;
        }
        if ((ctx->initialized || ctx->has_shared_resources) && ctx->vk_device_wait_idle &&
            ctx->vk_device != VK_NULL_HANDLE)
        {
            ctx->vk_device_wait_idle(ctx->vk_device);
        }
        if (ctx->has_shared_resources)
        {
            if (ctx->dilated_depth.internalIndex != 0)
            {
                (void)ctx->backend_interface.fpDestroyResource(&ctx->backend_interface, ctx->dilated_depth,
                                                               ctx->shared_effect_id);
            }
            if (ctx->dilated_motion_vectors.internalIndex != 0)
            {
                (void)ctx->backend_interface.fpDestroyResource(&ctx->backend_interface, ctx->dilated_motion_vectors,
                                                               ctx->shared_effect_id);
            }
            if (ctx->reconstructed_prev_nearest_depth.internalIndex != 0)
            {
                (void)ctx->backend_interface.fpDestroyResource(
                    &ctx->backend_interface, ctx->reconstructed_prev_nearest_depth, ctx->shared_effect_id);
            }
            (void)ctx->backend_interface.fpDestroyBackendContext(&ctx->backend_interface, ctx->shared_effect_id);
            ctx->has_shared_resources = false;
        }
        if (ctx->initialized)
        {
            (void)ffxFsr3UpscalerContextDestroy(&ctx->ffx_context);
            ctx->initialized = false;
        }
        delete ctx;
    }

    int dl_fsr3_dispatch(dl_fsr3 *ctx, const dl_fsr3_dispatch_desc *desc)
    {
        g_fsr3_error.clear();
        if (!ctx || !ctx->initialized || !desc || desc->vk_command_buffer == 0)
        {
            set_fsr3_error("dl_fsr3_dispatch: invalid context or command buffer");
            return 0;
        }

        auto cmd = reinterpret_cast<VkCommandBuffer>(static_cast<uintptr_t>(desc->vk_command_buffer));
        auto depth_image = reinterpret_cast<VkImage>(static_cast<uintptr_t>(desc->depth.vk_image));

        // wgpu-hal transitions read-only depth textures to VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL,
        // while ffx_backend_vk expects FFX_RESOURCE_STATE_COMPUTE_READ == VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL.
        if (desc->depth.is_depth)
        {
            transition_depth_layout(ctx->vk_cmd_pipeline_barrier, cmd, depth_image,
                                    VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL,
                                    VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        }

        FfxFsr3UpscalerDispatchDescription ffx_dispatch{};
        ffx_dispatch.commandList = ffxGetCommandListVK(cmd);
        ffx_dispatch.color = wrap_image(desc->color, L"Paragon_FSR3_Color");
        ffx_dispatch.depth = wrap_image(desc->depth, L"Paragon_FSR3_Depth");
        ffx_dispatch.motionVectors = wrap_image(desc->motion_vectors, L"Paragon_FSR3_MotionVectors");
        ffx_dispatch.dilatedDepth =
            ctx->backend_interface.fpGetResource(&ctx->backend_interface, ctx->dilated_depth);
        ffx_dispatch.dilatedMotionVectors =
            ctx->backend_interface.fpGetResource(&ctx->backend_interface, ctx->dilated_motion_vectors);
        ffx_dispatch.reconstructedPrevNearestDepth =
            ctx->backend_interface.fpGetResource(&ctx->backend_interface, ctx->reconstructed_prev_nearest_depth);
        ffx_dispatch.output = wrap_image(desc->output, L"Paragon_FSR3_Output");
        ffx_dispatch.jitterOffset = {desc->jitter_x, desc->jitter_y};
        ffx_dispatch.motionVectorScale = {desc->motion_vector_scale_x, desc->motion_vector_scale_y};
        ffx_dispatch.renderSize = {desc->render_width, desc->render_height};
        ffx_dispatch.upscaleSize = {desc->upscale_width, desc->upscale_height};
        ffx_dispatch.enableSharpening = desc->enable_sharpening != 0;
        ffx_dispatch.sharpness = desc->sharpness;
        ffx_dispatch.frameTimeDelta = desc->frame_time_delta_ms;
        ffx_dispatch.preExposure = desc->pre_exposure > 0.0F ? desc->pre_exposure : 1.0F;
        ffx_dispatch.reset = desc->reset != 0;
        ffx_dispatch.cameraNear = desc->camera_near;
        ffx_dispatch.cameraFar = desc->camera_far;
        ffx_dispatch.cameraFovAngleVertical = desc->camera_fov_y_radians;
        ffx_dispatch.viewSpaceToMetersFactor = 1.0F;
        ffx_dispatch.flags = 0;

        const FfxErrorCode rc = ffxFsr3UpscalerContextDispatch(&ctx->ffx_context, &ffx_dispatch);

        // Restore depth layout so wgpu-hal's tracked layout remains exact.
        if (desc->depth.is_depth)
        {
            transition_depth_layout(ctx->vk_cmd_pipeline_barrier, cmd, depth_image,
                                    VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                                    VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL);
        }

        if (rc != FFX_OK)
        {
            set_fsr3_error("ffxFsr3UpscalerContextDispatch failed with code " + std::to_string(rc));
            return 0;
        }
        return 1;
    }
} // extern "C"

#else

extern "C"
{
    int dl_fsr3_is_compiled(void)
    {
        return 0;
    }

    const char *dl_fsr3_last_error(void)
    {
        return g_fsr3_error.c_str();
    }

    void dl_fsr3_get_render_resolution(uint32_t display_width, uint32_t display_height, uint32_t quality_mode,
                                       uint32_t *out_render_width, uint32_t *out_render_height)
    {
        const float ratio = quality_ratio_fallback(quality_mode);
        const uint32_t rw = display_width > 0 ? static_cast<uint32_t>(std::lround(display_width / ratio)) : 1;
        const uint32_t rh = display_height > 0 ? static_cast<uint32_t>(std::lround(display_height / ratio)) : 1;
        if (out_render_width)
        {
            *out_render_width = rw > 0 ? rw : 1;
        }
        if (out_render_height)
        {
            *out_render_height = rh > 0 ? rh : 1;
        }
    }

    int32_t dl_fsr3_get_jitter_phase_count(int32_t render_width, int32_t display_width)
    {
        if (render_width <= 0 || display_width <= 0)
        {
            return 8;
        }
        const float ratio = static_cast<float>(display_width) / static_cast<float>(render_width);
        const int32_t count = static_cast<int32_t>(std::ceil(8.0F * ratio * ratio));
        return count > 0 ? count : 8;
    }

    void dl_fsr3_get_jitter_offset(int32_t index, int32_t phase_count, float *out_x, float *out_y)
    {
        auto halton = [](int32_t i, int32_t base) -> float {
            float f = 1.0F;
            float r = 0.0F;
            while (i > 0)
            {
                f /= static_cast<float>(base);
                r += f * static_cast<float>(i % base);
                i /= base;
            }
            return r;
        };
        const int32_t p = phase_count > 0 ? phase_count : 8;
        const int32_t sample = ((index % p) + p) % p + 1;
        if (out_x)
        {
            *out_x = halton(sample, 2) - 0.5F;
        }
        if (out_y)
        {
            *out_y = halton(sample, 3) - 0.5F;
        }
    }

    dl_fsr3 *dl_fsr3_create(const dl_fsr3_create_desc *)
    {
        set_fsr3_error("FSR 3.1 native Vulkan backend is not compiled on this target");
        return nullptr;
    }

    void dl_fsr3_destroy(dl_fsr3 *)
    {
    }

    int dl_fsr3_dispatch(dl_fsr3 *, const dl_fsr3_dispatch_desc *)
    {
        set_fsr3_error("FSR 3.1 native Vulkan backend is not compiled on this target");
        return 0;
    }
} // extern "C"

#endif
