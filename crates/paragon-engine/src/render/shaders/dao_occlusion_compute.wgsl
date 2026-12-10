// Game-camera Hi-Z occlusion evaluation for creature update throttling (#441).
//
// Evaluates candidate creature figure meshes and selection ring meshes against the active
// PathCamera's 5-plane frustum and post-frame hierarchical Z-buffer (`ViewDepthPyramid`),
// matching Bevy's two-phase occlusion test (`mesh_preprocess.wesl` + `occlusion_culling.wesl`)
// in reverse-Z NDC space (near = 1.0, far = 0.0). Surviving items set their creature slot's
// model bit (1u) or selection-ring bit (2u) atomically for non-stalling asynchronous readback.

struct OcclusionView {
    clip_from_world: mat4x4<f32>,
    view_from_world: mat4x4<f32>,
    clip_from_view: mat4x4<f32>,
    frustum: array<vec4<f32>, 6>,
    // x: item_count, y: creature_count, z: mip_count, w: reserved.
    counts: vec4<u32>,
};

struct OcclusionItem {
    world_from_local: mat4x4<f32>,
    aabb_center: vec4<f32>,
    aabb_half_extents: vec4<f32>,
    // x: creature_slot, y: bit_mask (1 = model, 2 = ring), z: flags (1 = skip_frustum_cull), w: reserved.
    slot_and_flags: vec4<u32>,
};

const FLAG_NO_FRUSTUM_CULLING: u32 = 1u;

@group(0) @binding(0) var<uniform> view: OcclusionView;
@group(0) @binding(1) var<storage, read> items: array<OcclusionItem>;
@group(0) @binding(2) var<storage, read_write> results: array<atomic<u32>>;
@group(0) @binding(3) var depth_pyramid: texture_2d<f32>;

fn view_frustum_intersects_obb(
    world_from_local: mat4x4<f32>,
    world_center: vec4<f32>,
    half_extents: vec3<f32>,
) -> bool {
    for (var i = 0; i < 5; i = i + 1) {
        let plane = view.frustum[i];
        let relative_radius = dot(
            abs(vec3<f32>(
                dot(plane.xyz, world_from_local[0].xyz),
                dot(plane.xyz, world_from_local[1].xyz),
                dot(plane.xyz, world_from_local[2].xyz),
            )),
            half_extents,
        );
        if (dot(plane.xyz, plane.xyz) > 0.0 && dot(plane, world_center) + relative_radius <= 0.0) {
            return false;
        }
    }
    return true;
}

fn occluder_depth_at(aabb: vec4<f32>) -> f32 {
    let mip0_size = vec2<f32>(textureDimensions(depth_pyramid, 0));
    let pixel_size = vec2<f32>(
        max((aabb.z - aabb.x) * mip0_size.x, 0.0),
        max((aabb.w - aabb.y) * mip0_size.y, 0.0),
    );
    let max_span = max(max(pixel_size.x, pixel_size.y), 1.0);
    let available_mips = min(view.counts.z, textureNumLevels(depth_pyramid));
    let max_level = max(i32(available_mips) - 1, 0);
    let depth_level = clamp(i32(ceil(log2(max_span))), 0, max_level);

    let mip_dims = max(textureDimensions(depth_pyramid, depth_level), vec2<u32>(1u));
    let max_coord = mip_dims - vec2<u32>(1u);
    let top_left = min(vec2<u32>(aabb.xy * vec2<f32>(mip_dims)), max_coord);
    let right_bottom = min(top_left + vec2<u32>(1u, 1u), max_coord);

    let d00 = textureLoad(depth_pyramid, top_left, depth_level).x;
    let d10 = textureLoad(depth_pyramid, vec2<u32>(right_bottom.x, top_left.y), depth_level).x;
    let d01 = textureLoad(depth_pyramid, vec2<u32>(top_left.x, right_bottom.y), depth_level).x;
    let d11 = textureLoad(depth_pyramid, right_bottom, depth_level).x;
    return min(min(d00, d10), min(d01, d11));
}

@compute
@workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) global_id: vec3<u32>) {
    let idx = global_id.x;
    if (idx >= view.counts.x) {
        return;
    }
    let item = items[idx];
    let slot = item.slot_and_flags.x;
    if (slot >= view.counts.y) {
        return;
    }

    let center = item.aabb_center.xyz;
    let half_extents = item.aabb_half_extents.xyz;
    if ((item.slot_and_flags.z & FLAG_NO_FRUSTUM_CULLING) == 0u) {
        let world_center = item.world_from_local * vec4<f32>(center, 1.0);
        if (!view_frustum_intersects_obb(item.world_from_local, world_center, half_extents)) {
            return;
        }
    }

    var aabb = vec4<f32>(1.0e30, 1.0e30, -1.0e30, -1.0e30);
    var max_depth_view = -1.0e30;
    var crosses_near = false;
    let is_ortho = view.clip_from_view[3][3] == 1.0;
    let near = view.clip_from_view[3][2];

    for (var corner = 0u; corner < 8u; corner = corner + 1u) {
        let signs = vec3<f32>(
            select(-1.0, 1.0, (corner & 1u) != 0u),
            select(-1.0, 1.0, (corner & 2u) != 0u),
            select(-1.0, 1.0, (corner & 4u) != 0u),
        );
        let local_pos = center + signs * half_extents;
        let world_pos = (item.world_from_local * vec4<f32>(local_pos, 1.0)).xyz;
        let view_pos = (view.view_from_world * vec4<f32>(world_pos, 1.0)).xyz;
        max_depth_view = max(max_depth_view, view_pos.z);
        if (!is_ortho && view_pos.z >= -near) {
            crosses_near = true;
        }
        let clip_pos = view.clip_from_world * vec4<f32>(world_pos, 1.0);
        if (clip_pos.w > 0.0) {
            let ndc_xy = clip_pos.xy / clip_pos.w;
            let uv_pos = ndc_xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5);
            aabb = vec4<f32>(min(aabb.xy, uv_pos), max(aabb.zw, uv_pos));
        } else {
            crosses_near = true;
        }
    }

    // Any OBB touching or straddling the near plane reaches NDC depth 1.0 and cannot be occluded.
    if (crosses_near) {
        atomicOr(&results[slot], item.slot_and_flags.y);
        return;
    }

    if (aabb.z <= 0.0 || aabb.x >= 1.0 || aabb.w <= 0.0 || aabb.y >= 1.0) {
        return;
    }
    let clamped_aabb = clamp(aabb, vec4<f32>(0.0), vec4<f32>(1.0));

    if (!is_ortho) {
        max_depth_view = min(-near, max_depth_view);
    }
    let ndc_depth = view.clip_from_view * vec4<f32>(0.0, 0.0, max_depth_view, 1.0);
    let max_depth_ndc = ndc_depth.z / ndc_depth.w;
    let occluder_depth_ndc = occluder_depth_at(clamped_aabb);

    if (max_depth_ndc >= occluder_depth_ndc) {
        atomicOr(&results[slot], item.slot_and_flags.y);
    }
}
