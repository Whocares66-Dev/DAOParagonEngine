import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import paragon_engine::render::shaders::dao_gtao::{
    u, linear_depth_tex, scene_tex, prefiltered_view_point_px, surface_along,
    GTAO_FAR, GTAO_SKY_DEPTH, GTAO_LEAST, CONTACT_VIS_FLOOR, CONTACT_FADE_START, CONTACT_FADE_END,
    BOUNCE_FADE_START, BOUNCE_FADE_END
};

enable wgpu_ray_query;

enable wgpu_ray_query_vertex_return;

@if(RAY_FETCH)
@group(0) @binding(6) var world: acceleration_structure<vertex_return>;
@else
@group(0) @binding(6) var world: acceleration_structure;

// Same 32-byte stride as the dynamic BLAS. Only non-opaque triangles
// generate candidates. Alpha test the interpolated UV before accepting one.
struct RayVertex { position: vec3<f32>, uv: u32, mask: u32, }
@group(0) @binding(7) var<storage,read> moving: array<RayVertex>;
@group(0) @binding(8) var atlas1: texture_2d<f32>;
@group(0) @binding(9) var atlas2: texture_2d<f32>;
@group(0) @binding(10) var atlas3: texture_2d<f32>;
@group(0) @binding(11) var atlas4: texture_2d<f32>;
struct LightNode { sphere: vec4<f32>, color: vec4<f32>, }
@group(0) @binding(12) var<storage,read> lamps: array<LightNode>;

@group(0) @binding(15) var water_surface: texture_2d<f32>;

fn coverage(tex: texture_2d<f32>, uv: vec2<f32>) -> f32 {
    // Bilinear, repeat addressing. A nearest texel flips the entire shadow
    // ray as a wind-deformed blade crosses the texel boundary.
    let dims = vec2<i32>(textureDimensions(tex));
    let p = fract(uv)*vec2<f32>(dims)-0.5;
    let a = (vec2<i32>(floor(p))+dims)%dims;
    let b = (a+vec2<i32>(1))%dims;
    let f = fract(p);
    return mix(mix(textureLoad(tex,a,0).a,textureLoad(tex,vec2<i32>(b.x,a.y),0).a,f.x),
               mix(textureLoad(tex,vec2<i32>(a.x,b.y),0).a,textureLoad(tex,b,0).a,f.x),f.y);
}
fn covered(hit: RayIntersection) -> bool {
    let i = hit.primitive_index * 3u;
    let mask = moving[i].mask;
    let atlas = mask >> 16u;
    if atlas == 0u { return true; }
    let b = hit.barycentrics;
    let uv = unpack2x16float(moving[i].uv) * (1.0-b.x-b.y)
        + unpack2x16float(moving[i+1u].uv) * b.x + unpack2x16float(moving[i+2u].uv) * b.y;
    let threshold = f32(mask & 65535u) / 65535.0;
    switch atlas {
        case 1u: { return coverage(atlas1, uv) > threshold; }
        case 2u: { return coverage(atlas2, uv) > threshold; }
        case 3u: { return coverage(atlas3, uv) > threshold; }
        default: { return coverage(atlas4, uv) > threshold; }
    }
}

fn to_world(d: vec3<f32>) -> vec3<f32> {
    return (u.world_from_gtao * vec4<f32>(d,0.)).xyz;
}
fn trace_distance(origin: vec3<f32>, dir: vec3<f32>, limit: f32, flags: u32) -> f32 {
    @if(RAY_FETCH)
    var query: ray_query<vertex_return>;
    @else
    var query: ray_query;
    rayQueryInitialize(&query, world, RayDesc(flags, 0xffu, 0.001, limit, origin, normalize(to_world(dir))));
    while rayQueryProceed(&query) {
        if covered(rayQueryGetCandidateIntersection(&query)) { rayQueryConfirmIntersection(&query); }
    }
    let hit = rayQueryGetCommittedIntersection(&query);
    if hit.kind == 0u { return limit; }
    return hit.t;
}

// Gather scene colour only from neighbours at the actual secondary hit.
// A subpixel camera jitter must not swap the whole path between a bright
// offscreen proxy and a dark visible texel. Alpha is visible coverage.
fn path_colour(hit: vec3<f32>) -> vec4<f32> {
    if hit.z <= 0.0 { return vec4<f32>(0.); }
    let uv = vec2<f32>(0.5) - u.jitter_uv.xy + vec2<f32>(hit.x, -hit.y) / (u.lens_proj.xy * hit.z);
    if any(uv <= vec2<f32>(0.)) || any(uv >= vec2<f32>(1.)) { return vec4<f32>(0.); }
    let size = vec2<i32>(textureDimensions(scene_tex));
    let coord = (u.viewport.xy + uv*u.viewport.zw)*vec2<f32>(size)-0.5;
    let base = vec2<i32>(floor(coord));
    let f = fract(coord);
    let tolerance = 0.025 + hit.z * 0.002;
    var result = vec4<f32>(0.);
    for (var i=0; i<4; i++) {
        let offset = vec2<i32>(i%2,i/2);
        let px = clamp(base+offset,vec2<i32>(0),size-1);
        let w = mix(vec2<f32>(1.)-f,f,vec2<f32>(offset));
        let delta = abs(textureLoad(linear_depth_tex,px,0).r-hit.z);
        let weight = w.x*w.y*(1.-smoothstep(0.5*tolerance,1.5*tolerance,delta));
        result += vec4<f32>(textureLoad(scene_tex,px,0).rgb,1.)*weight;
    }
    let border = min(uv,1.-uv)*vec2<f32>(size);
    return result*smoothstep(0.,3.,min(border.x,border.y));
}

fn hit_radiance(hit: vec3<f32>) -> vec3<f32> {
    return path_colour(hit).rgb;
}

// Project a receiver back along the sunlight direction onto a finite
// aperture. A fixed disk pattern keeps penumbrae stable as the camera moves.
fn window_light(origin:vec3<f32>, n:vec3<f32>, eye:vec3<f32>, profile:u32) -> vec3<f32> {
    let count = i32(u.window_params.y);
    var energy = 0.;
    if count==0 {return vec3<f32>(0.);}
    for(var i=0;i<i32(u.window_params.x);i++) {
        let src = u.windows[2*i];
        let beam = u.windows[2*i+1];
        let delta = src.xyz-origin;
        let travel = -dot(delta,beam.xyz);
        let cosine = -dot(n,beam.xyz);
        if travel<=0.02 || travel>=16.*src.w || cosine<=0. || beam.w<=0. {continue;}
        let radial = delta+travel*beam.xyz;
        let width = src.w*1.35+0.055*travel;
        let weight = (1.-smoothstep(0.45*width,width,length(radial)))*
            (1.-smoothstep(10.*src.w,16.*src.w,travel));
        if weight<=0. {continue;}
        let x = normalize(cross(beam.xyz,vec3<f32>(0.,1.,0.)));
        let y = cross(x,beam.xyz);
        var visible = 0.;
        for(var j=0;j<count;j++) {
            let angle = 2.399963*f32(j);
            let radius = 0.28*src.w*sqrt(f32(j)/f32(count));
            let d = delta+radius*(x*cos(angle)+y*sin(angle));
            let stop = length(d)-0.03;
            if stop<=0.002 {continue;}
            @if(RAY_FETCH)
            var q: ray_query<vertex_return>;
            @else
            var q: ray_query;
            rayQueryInitialize(&q,world,RayDesc(4u,255u,0.002,stop,origin,normalize(d)));
            while rayQueryProceed(&q) {
                if covered(rayQueryGetCandidateIntersection(&q)) {rayQueryConfirmIntersection(&q);}
            }
            if rayQueryGetCommittedIntersection(&q).kind==0u {visible+=1.;}
        }
        var response = cosine;
        if profile<17u {
            response = finish_lobe(n,eye,-beam.xyz,receiver_material(profile));
        }
        energy += beam.w*weight*response*visible/f32(count);
    }
    return vec3<f32>(3.6,3.04,2.23)*energy;
}

// RGB is unblocked local irradiance. Alpha is the fraction blocked,
// weighted by incident power so an occluded candle cannot shadow a brighter lamp.
fn local_lighting(origin: vec3<f32>, n: vec3<f32>) -> vec4<f32> {
    var rgb = vec3<f32>(0.);
    var total = 0.;
    var blocked = 0.;
    var i = 0u;
    while i < u32(u.gi.y) {
        let node = lamps[i];
        let reach = node.sphere.w;
        if reach < 0. {
            let outside = any(origin < node.sphere.xyz) || any(origin > node.color.xyz);
            i += select(1u, u32(-reach), outside);
            continue;
        }
        i += 1u;
        let delta = node.sphere.xyz - origin;
        let d2 = dot(delta,delta);
        if d2>=reach*reach || d2<0.0016 {continue;}
        let dist = sqrt(d2);
        let l = delta/dist;
        let cosine = dot(n,l);
        if cosine<=0. {continue;}
        let contribution = node.color.xyz * (cosine*(1.-smoothstep(0.,reach,dist)));
        let power = dot(contribution,vec3<f32>(0.2126,0.7152,0.0722));
        total += power;
        // Sample the luminous volume around a flame. A single ray to
        // its centre projects the end of the holder across the entire floor.
        // A fixed emissive patch is already one sample of a larger mesh.
        // Its signed radius still provides the near edge for the ray.
        let radius = abs(node.color.w);
        let count = select(1,4,node.color.w>0.035);
        var visible = 0.;
        for (var j=0; j<count; j++) {
            var target_delta = delta;
            if count>1 {
                let a = f32(j)*1.5707963+0.39;
                target_delta += radius*vec3<f32>(cos(a),0.3+0.45*f32(j%2),sin(a));
            }
            let distance_to_sample = length(target_delta);
            let stop = distance_to_sample-min(max(0.02,radius),0.5*distance_to_sample);
            if stop<=0.002 {visible+=1.;continue;}
            @if(RAY_FETCH)
            var q: ray_query<vertex_return>;
            @else
            var q: ray_query;
            rayQueryInitialize(&q,world,RayDesc(4u,255u,0.002,stop,origin,target_delta/distance_to_sample));
            while rayQueryProceed(&q) {
                if covered(rayQueryGetCandidateIntersection(&q)) {rayQueryConfirmIntersection(&q);}
            }
            if rayQueryGetCommittedIntersection(&q).kind==0u { visible+=1.; }
        }
        visible /= f32(count);
        rgb += visible*contribution;
        blocked += (1.-visible)*power;
    }
    return vec4<f32>(rgb+window_light(origin,n,vec3<f32>(0.),17u),blocked/(0.18+total));
}

fn light_visibility(origin: vec3<f32>, p: vec3<f32>, n: vec3<f32>, blocked: f32) -> f32 {
    let fade = 1.0 - smoothstep(CONTACT_FADE_START, CONTACT_FADE_END, p.z);
    var shadow = blocked;
    if u.sun_view_dir.w>0. {
        let dir = u.sun_view_dir.xyz;
        let reach = 8.0 * u.lighting.y;
        let weight = smoothstep(0.0,0.35,dot(n,dir));
        shadow *= 0.45;
        if weight>0. && trace_distance(origin,dir,reach,4u)<reach { shadow = max(shadow,weight); }
    }
    return 1.0 - shadow * fade * u.lighting.x;
}

// Cosine-weighted diffuse transport after the rasterized primary hit.
// Fetch actual triangle vertices for geometric normals, including off-screen
// hits. Use the visible frame as a color proxy and neutral diffuse elsewhere.
@if(RAY_FETCH)
fn path_light(start: vec3<f32>, first_dir: vec3<f32>, seed: vec2<f32>) -> vec4<f32> {
    var first_distance = 24.;
    var p = start;
    var dir = first_dir;
    var throughput = vec3<f32>(1.0);
    var radiance = vec3<f32>(0.0);
    let basis = mat3x3<f32>(u.world_from_gtao[0].xyz,u.world_from_gtao[1].xyz,u.world_from_gtao[2].xyz);
    let intensity = clamp(u.path.yzw, vec3<f32>(0.), vec3<f32>(4.));
    // Baked surfaces already carry indirect irradiance. Keep the second
    // bounce for full relighting, including off-screen hits there.
    let limit = select(1,i32(u.path.x),u.gi.w>0.5);
    for (var bounce=0; bounce<limit; bounce++) {
        let origin = (u.world_from_gtao * vec4<f32>(p,1.)).xyz;
        var q: ray_query<vertex_return>;
        rayQueryInitialize(&q, world, RayDesc(0u,255u,0.002,24.,origin,to_world(dir)));
        while rayQueryProceed(&q) {
            if covered(rayQueryGetCandidateIntersection(&q)) { rayQueryConfirmIntersection(&q); }
        }
        let hit = rayQueryGetCommittedIntersection(&q);
        if hit.kind==0u {
            if u.sun_view_dir.w>0.0 {
                let elevation = max(to_world(dir).y,0.);
                // An unobstructed horizon contributes skylight too. Only the
                // replacement pass lacks the game's baked sky irradiance.
                let sky = select(0.06*elevation, 0.018+0.082*elevation, u.gi.w>0.5);
                radiance += throughput * intensity * sky;
            }
            break;
        }
        if bounce==0 {first_distance=hit.t;}
        let v = getCommittedHitVertexPositions(&q);
        let e1 = hit.object_to_world * vec4<f32>(v[1]-v[0],0.);
        let e2 = hit.object_to_world * vec4<f32>(v[2]-v[0],0.);
        let normal = transpose(basis)*normalize(cross(e1,e2));
        let n = select(normal,-normal,dot(normal,dir)>0.);
        p += dir*hit.t;
        let surface_colour = path_colour(p);
        let rgb = surface_colour.rgb / max(surface_colour.a,0.0001);
        // Incoming scene radiance already includes reflectance at the hit.
        // Carry only the preceding surfaces' throughput for this component.
        // Keep the estimate bounded where an emissive surface dominates.
        // In replacement mode the frame holds reflectance, not emitted light.
        if u.gi.w<0.5 { radiance += throughput * min(rgb,vec3<f32>(1.5)) * (0.35*surface_colour.a); }
        let diffuse = select(sqrt(rgb/(rgb+vec3<f32>(0.12))),rgb,u.gi.w>0.5);
        let albedo = mix(vec3<f32>(0.42),clamp(diffuse,vec3<f32>(0.12),vec3<f32>(0.85)),surface_colour.a);
        throughput *= albedo;
        p += n * 0.008;
        let shadow_origin = (u.world_from_gtao * vec4<f32>(p,1.)).xyz;
        // Direct irradiance at the secondary surface. Do not add a light
        // through walls, even when the surface is outside the camera view.
        let sun_cos = max(dot(n,u.sun_view_dir.xyz),0.);
        if u.sun_view_dir.w>0. && sun_cos>0. && trace_distance(shadow_origin,u.sun_view_dir.xyz,80.,4u)>=80. {
            // Use the same diffuse units as the primary sun and the lamps.
            // Cosine sampling already accounts for the Lambertian factor.
            // Retain the smaller supplement when lightmaps supply indirect sun.
            let sun_gain = select(0.31831, 1.0, u.gi.w>0.5);
            radiance += throughput * intensity * (sun_cos*sun_gain);
        }
        let local = local_lighting(shadow_origin,to_world(n));
        // Cosine-weighted sampling cancels the Lambertian 1/pi. Local
        // lights already use the same diffuse units as the primary surface.
        radiance += throughput * local.rgb;
        if bounce+1 >= limit { break; }
        let axis = select(vec3<f32>(0.,0.,1.),vec3<f32>(1.,0.,0.),abs(n.z)>0.95);
        let t = normalize(cross(axis,n));
        let angle = 6.28318531*seed.x;
        dir = sqrt(seed.y)*(cos(angle)*t+sin(angle)*cross(n,t))+sqrt(1.-seed.y)*n;
    }
    return vec4<f32>(radiance,first_distance);
}

fn ray_point(px: vec2<i32>, size: vec2<i32>) -> vec3<f32> {
    let v = prefiltered_view_point_px(px,size);
    let offset = u.jitter_uv.xy * vec2<f32>(u.lens_proj.x,-u.lens_proj.y);
    return vec3<f32>(v.xy + offset*v.z,v.z);
}

// On a plane, reciprocal depth varies linearly across pixels. Use both
// neighbours there so tiny depth changes cannot flip the chosen side.
// Keep the one-sided estimate at silhouettes and across sharp creases.
fn ray_tangent(p: vec3<f32>, a: vec3<f32>, b: vec3<f32>) -> vec3<f32> {
    let single = surface_along(p,a,b);
    if u.path.x<1.5 || min(a.z,b.z)<=0. { return single; }
    let error = abs(p.z/a.z + p.z/b.z - 2.);
    let planar = 1.-smoothstep(0.00001,0.00015,error);
    return mix(single,(b-a)*0.5,planar);
}

// Keep the original combined output for the engine filter and NRD fallback.
struct RayLightingOutput {
    @location(0) combined: vec4<f32>,
    @location(1) direct: vec4<f32>,
}
@fragment
fn ray_lighting(in: FullscreenVertexOutput) -> RayLightingOutput {
    let size = vec2<i32>(textureDimensions(linear_depth_tex));
    let px = vec2<i32>(in.position.xy);
    let here = ray_point(px, size);
    let neutral = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    let relight = u.gi.w>0.5;
    var first_distance = 24.;
    // Trace the bed through the shoreline. Unit irradiance here would
    // bleed through the spatial and temporal filters onto the bank.
    if here.z >= select(GTAO_FAR,GTAO_SKY_DEPTH,relight) || here.z <= 0.0 { return RayLightingOutput(neutral,vec4<f32>(0.,0.,0.,2047.)); }
    let x = vec2<i32>(1, 0);
    let y = vec2<i32>(0, 1);
    let left = ray_point(px-x, size);
    let right = ray_point(px+x, size);
    let above = ray_point(px-y, size);
    let below = ray_point(px+y, size);
    let dx = ray_tangent(here, left, right);
    let dy = ray_tangent(here, above, below);
    // On a one-pixel blade both neighbours may belong to the background.
    // Never derive a surface normal from that depth jump or return unlit albedo.
    let footprint = u.lens_proj.xy * here.z / (u.viewport.zw*vec2<f32>(size));
    // On a continuous plane reciprocal depth varies linearly, even at
    // grazing angles. Reject only isolated foreground samples with both
    // neighbours farther away. A slope cutoff creates a camera-locked band.
    let gap_x = min(left.z,right.z) - here.z;
    let gap_y = min(above.z,below.z) - here.z;
    let sx = select(dx,vec3<f32>(footprint.x,0.,0.),gap_x>6.*footprint.x);
    let sy = select(dy,vec3<f32>(0.,-footprint.y,0.),gap_y>6.*footprint.y);
    let raw = cross(sx, sy);
    var n = normalize(-here);
    if length(raw) >= 1e-10 { n = normalize(select(raw,-raw,dot(raw,here)>0.)); }
    let axis = select(vec3<f32>(0., 0., 1.), vec3<f32>(1., 0., 0.), abs(n.z) > 0.95);
    let tangent = normalize(cross(axis, n));
    let bitangent = cross(n, tangent);
    let biased = here + n * 0.008;
    var ray_start = biased;
    if u.path.x>1.5 {
        // Anchor both direct and indirect rays to the same tangent
        // plane. Keep the origin close to the receiver at silhouettes.
        let centre = here - vec3<f32>(u.jitter_uv.xy*u.lens_proj.xy*vec2<f32>(1.,-1.)*here.z,0.);
        let denom = dot(n,centre);
        if abs(denom)>0.04*here.z {
            let shift = centre*(dot(n,here)/denom)-here;
            if length(shift)<6.*max(footprint.x,footprint.y) { ray_start+=shift; }
        }
    }
    let origin = (u.world_from_gtao * vec4<f32>(ray_start, 1.0)).xyz;
    let radius = u.params.y;
    // Replacement paths already sample hemisphere visibility. Only the
    // lightmapped mode needs a separate short-range occlusion estimate.
    let samples = select(i32(u.lighting.w), 0, relight);
    let spin = fract(52.9829189 * fract(dot(in.position.xy, vec2<f32>(0.06711056, 0.00583715))));
    var occlusion = 0.0;
    var bounce = vec3<f32>(0.0);
    // Rotated cosine-weighted hemisphere with stratified elevation.
    for (var i = 0; i < samples; i++) {
        let r2 = (f32(i) + 0.5) / f32(samples);
        let phi = 6.28318531 * (spin + 0.61803399 * f32(i));
        let dir = sqrt(r2) * (cos(phi)*tangent + sin(phi)*bitangent) + sqrt(1.0-r2)*n;
        let d = trace_distance(origin, dir, radius, 0u);
        if d < radius {
            let weight = 1.0 - smoothstep(0.0, radius, d);
            occlusion += weight;
            if here.z < BOUNCE_FADE_END {
                bounce += weight * hit_radiance(biased + dir*d);
            }
        }
    }
    @if(RAY_FETCH) {
        let count = i32(u.gi.x);
        if count>0 && (relight || here.z<BOUNCE_FADE_END) {
            // Stratify the cosine-weighted hemisphere independently of AO.
            // Keep the rotation fixed between frames to avoid temporal sparkle.
            var indirect = vec4<f32>(0.);
            let jitter = fract(52.9829189*fract(dot(in.position.yx,vec2<f32>(0.06711056,0.00583715))));
            for (var j=0; j<count; j++) {
                let r2 = (f32(j)+jitter)/f32(count);
                let phi = 6.28318531*(spin+0.61803399*f32(j));
                let dir = sqrt(r2)*(cos(phi)*tangent+sin(phi)*bitangent)+sqrt(1.-r2)*n;
                let seed = fract(vec2<f32>(spin*17.77,jitter*43.91)+f32(j)*vec2<f32>(0.75487767,0.56984029));
                indirect += path_light(ray_start,dir,seed);
            }
            // Cancel the shared AO composite gain for this independent estimator.
            if relight {
                bounce = indirect.rgb / f32(count);
                first_distance = indirect.w/f32(count);
            } else {
                bounce += indirect.rgb * (0.72*f32(samples)/(u.lighting.z*f32(count)));
            }
        }
    }
    var local = vec4<f32>(0.);
    if relight || here.z < BOUNCE_FADE_END { local = local_lighting(origin,to_world(n)); }
    if relight {
        // Return irradiance for multiplication with the unlit material in the
        // bilateral composite. No lightmap, probe, or camera-colour bounce.
        var direct_light = local.rgb;
        let sun_cos = max(dot(n,u.sun_view_dir.xyz),0.);
        if u.sun_view_dir.w>0. && sun_cos>0. && trace_distance(origin,u.sun_view_dir.xyz,160.,4u)>=160. {
            direct_light += u.path.yzw * sun_cos;
        }
        // Each path already tests visibility to the sky and light sources.
        // Multiplying by AO again loses the colour carried into deep shade.
        return RayLightingOutput(vec4<f32>(direct_light + bounce, select(0.,-first_distance,u.jitter_uv.w>0.)),
                                 vec4<f32>(direct_light,2047.));
    }
    let open = max(0.001, 1.0 - occlusion / f32(samples));
    let ao = mix(max(GTAO_LEAST, pow(open, u.params.x)), 1.0, saturate(here.z / GTAO_FAR));
    // Contact and hemisphere rays often see the same blocker. Apply the
    // stronger occlusion once to the already shaded lightmapped surface.
    let contact = light_visibility(origin, biased, n, local.a);
    let vis = max(CONTACT_VIS_FLOOR, min(ao, contact));
    let fade = 1.0 - smoothstep(BOUNCE_FADE_START, BOUNCE_FADE_END, here.z);
    // Retain the baked base and supplement it with a small visible direct
    // component, strongest near the emitting surface.
    // Unsaturated highlights should remain confined to the source's pool.
    let direct = local.rgb / (vec3<f32>(1.)+local.rgb) * (0.78/u.lighting.z);
    // FP16 stores integers through 2048 exactly. Separate AO (6 bits)
    // from contact visibility (5 bits) without adding a third target.
    let packed_vis = round(saturate(ao)*63.) + 64.*round(saturate(max(CONTACT_VIS_FLOOR,contact))*31.);
    return RayLightingOutput(vec4<f32>((bounce / f32(samples) + direct) * fade, vis),
                             vec4<f32>(direct*fade,packed_vis));
}


// Resolve material highlights after diffuse denoising. Moving highlights
// must not enter the temporal diffuse history or inherit a neighbour's gloss.
// Companion to hybrid_profile. Keep the original diffuse result and
// add a bounded, visibility-tested BRDF correction in linear HDR.
struct HybridMaterial {
    roughness: f32,
    f0: f32,
    metallic: f32,
    wrap: f32,
    sheen: f32,
}

fn receiver_material(id: u32) -> HybridMaterial {
    if id==15u { return HybridMaterial(0.91,0.018,0.,0.06,0.15); }
    if id==16u { return HybridMaterial(0.56,0.028,0.,0.23,0.); }
    let roughness = 1.-0.205*f32(id%5u);
    let metal = id>=10u;
    return HybridMaterial(roughness,select(select(0.012,0.04,id>=5u),0.62,metal),select(0.,1.,metal),0.,0.);
}

fn finish_lobe(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, m: HybridMaterial) -> f32 {
    let nl = saturate(dot(n,l));
    let nv = saturate(dot(n,v));
    let h = (v+l)*inverseSqrt(max(1e-6,dot(v+l,v+l)));
    let nh = saturate(dot(n,h));
    let vh = saturate(dot(v,h));
    let a = max(0.075,m.roughness*m.roughness);
    let denom = 1.+(a*a-1.)*nh*nh;
    let distribution = a*a/(3.141593*denom*denom);
    let visibility = 0.5/max(0.001,mix(2.*nl*nv,nl+nv,a));
    let fresnel = m.f0+(1.-m.f0)*pow(1.-vh,5.);
    let spec = distribution*visibility*fresnel;
    let diffuse = (0.082+0.038*m.roughness)*(1.-m.metallic)*(nl+m.wrap)/(1.+m.wrap);
    let rim = m.sheen*pow(1.-nv,3.);
    return diffuse+nl*(rim+spec/(1.+0.4*spec));
}

fn material_light(base: vec4<f32>, incident: vec3<f32>, depth: f32, dims: vec2<f32>, work: vec2<f32>) -> vec4<f32> {
    if base.a>=0. || u.gi.w>0.5 || u.path.x<1.5 { return base; }
    let clean = vec4<f32>(base.rgb,1.);
    if depth<=0. || depth>=40. { return clean; }
    let bits = pack2x16float(vec2<f32>(-base.a,0.)) & 65535u;
    if bits<1024u || bits>=15321u { return clean; }
    let code = bits-1024u;
    let xy = vec2<f32>(f32(code%29u),f32((code/29u)%29u))/14.-1.;
    let z = 1.-abs(xy.x)-abs(xy.y);
    let fold = (1.-abs(xy.yx))*select(vec2<f32>(-1.),vec2<f32>(1.),xy>=vec2<f32>(0.));
    let n = normalize(vec3<f32>(select(xy,fold,z<0.),z));
    let mat = receiver_material(code/841u);
    let gloss = 1.-mat.roughness;
    let v = -normalize(incident);
    if dot(n,v)<=0. { return clean; }
    let origin = u.world_from_gtao[3].xyz + incident*depth + n*0.012 + v*0.004;
    let basis = mat3x3<f32>(u.world_from_gtao[0].xyz,u.world_from_gtao[1].xyz,u.world_from_gtao[2].xyz);
    var energy = vec3<f32>(0.);
    var i = 0u;
    while i<u32(u.gi.y) {
        let node = lamps[i];
        let reach = node.sphere.w;
        if reach<0. {
            let outside = any(origin<node.sphere.xyz) || any(origin>node.color.xyz);
            i += select(1u,u32(-reach),outside);
            continue;
        }
        i += 1u;
        let d = node.sphere.xyz-origin;
        let dist = length(d);
        if dist>=reach || dist<0.04 { continue; }
        let l = d/dist;
        let w = finish_lobe(n,v,l,mat)*(1.-smoothstep(0.,reach,dist));
        if w<0.0008 { continue; }
        let stop = dist-min(max(0.02,abs(node.color.w)),0.5*dist);
        if trace_distance(origin,transpose(basis)*l,stop,4u)>=stop { energy+=node.color.rgb*w; }
    }
    if u.sun_view_dir.w>0. {
        let w = finish_lobe(n,v,to_world(u.sun_view_dir.xyz),mat);
        if w>0.001 && trace_distance(origin,u.sun_view_dir.xyz,100.,4u)>=100. {
            energy += u.path.yzw*w*0.45;
        }
    }
    if u.window_params.x>0. {
        energy += window_light(origin,n,v,code/841u);
    }
    // One deterministic mirror query on polished receivers. Blend only
    // depth-matched radiance, retaining native probes on a miss.
    if mat.roughness<0.5 && depth<18. {
        let dir = reflect(-v,n);
        let t = trace_distance(origin,transpose(basis)*dir,24.,0u);
        if t>0.04 && t<24. {
            let hit = transpose(basis)*(origin+dir*t-u.world_from_gtao[3].xyz);
            let uv = 0.5-u.jitter_uv.xy+vec2<f32>(hit.x,-hit.y)/(u.lens_proj.xy*max(hit.z,0.001));
            let coord = u.viewport.xy+uv*u.viewport.zw;
            if hit.z>0. && all(uv>vec2<f32>(0.)) && all(uv<vec2<f32>(1.)) {
                let delta = abs(textureLoad(linear_depth_tex,vec2<i32>(coord*work),0).r-hit.z);
                let border = min(uv,1.-uv);
                let weight = smoothstep(0.,0.06,min(border.x,border.y))*(1.-smoothstep(0.01,0.04+0.008*hit.z,delta));
                let reflected = textureLoad(scene_tex,vec2<i32>(coord*dims),0).rgb;
                energy += max(reflected-base.rgb,vec3<f32>(0.))*weight*smoothstep(0.5,0.85,gloss)*(0.22+0.45*mat.metallic+0.30*pow(1.-saturate(dot(n,v)),5.))*(1.-smoothstep(12.,18.,depth));
            }
        }
    }
    let y = max(0.,dot(base.rgb,vec3<f32>(0.2126,0.7152,0.0722)));
    let tint = clamp(base.rgb/(y+0.003),vec3<f32>(0.),vec3<f32>(1.6));
    let response = mix(tint,vec3<f32>(1.),(0.16+0.68*gloss)*(1.-mat.metallic));
    let limit = 0.010+1.05*y+0.10*gloss*gloss;
    let peak = max(energy.r,max(energy.g,energy.b));
    let fog = max(exp(-dot(incident,incident)*depth*depth*u.fog_colour.w),u.fog_params.x);
    let gain = (1.-smoothstep(22.,40.,depth))*select(1.,saturate(fog),u.fog_params.y>0.);
    return vec4<f32>(base.rgb+energy*response*(gain*limit/((limit+peak)*(1.+3.*y))),1.);
}

// One specular ray per covered water pixel. A miss retains the material's
// sky/probe/SSR result. Use resolved HDR for depth-matched visible surfaces.
@fragment
fn water_reflection(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.position.xy);
    let base = textureLoad(scene_tex,px,0);
    var surface = vec4<f32>(0.);
    if u.jitter_uv.z>0.5 { surface = textureLoad(water_surface,px,0); }
    let weight = length(surface.xyz);
    let water = u.jitter_uv.z>0.5 && surface.w>0. && weight>=0.002;
    let dims = vec2<f32>(textureDimensions(scene_tex));
    let uv = (in.position.xy/dims-u.viewport.xy)/u.viewport.zw;
    if any(uv<vec2<f32>(0.)) || any(uv>=vec2<f32>(1.)) {return base;}
    let work = vec2<f32>(textureDimensions(linear_depth_tex));
    let depth = textureLoad(linear_depth_tex,vec2<i32>(in.position.xy*work/dims),0).r;

    let jitter = u.jitter_uv.xy - select(vec2<f32>(0.),vec2<f32>(0.5),dims==2.*work)/(dims*u.viewport.zw);
    let ndc = (uv+jitter-0.5)*vec2<f32>(u.lens_proj.x,-u.lens_proj.y);
    let incident = to_world(vec3<f32>(ndc,1.));
    if !water || surface.w>depth+0.015+0.003*surface.w {
        return material_light(base,incident,depth,dims,work);
    }
    let n = surface.xyz/weight;
    let start = u.world_from_gtao[3].xyz + incident*surface.w + n*0.018;
    let dir = reflect(normalize(incident),n);
    @if(RAY_FETCH)
    var q: ray_query<vertex_return>;
    @else
    var q: ray_query;
    rayQueryInitialize(&q,world,RayDesc(0u,255u,0.025,120.,start,dir));
    while rayQueryProceed(&q) {
        if covered(rayQueryGetCandidateIntersection(&q)) {rayQueryConfirmIntersection(&q);}
    }
    let hit = rayQueryGetCommittedIntersection(&q);
    if hit.kind==0u {return base;}
    let point = start+dir*hit.t;
    let basis = mat3x3<f32>(u.world_from_gtao[0].xyz,u.world_from_gtao[1].xyz,u.world_from_gtao[2].xyz);
    let v = transpose(basis)*(point-u.world_from_gtao[3].xyz);
    let screen = vec2<f32>(0.5)-jitter+vec2<f32>(v.x,-v.y)/(u.lens_proj.xy*max(0.001,v.z));
    let coord = u.viewport.xy+screen*u.viewport.zw;
    var reflected = vec3<f32>(0.);
    var confidence = 1.;
    var visible = false;
    if v.z>0. && all(screen>=vec2<f32>(0.)) && all(screen<vec2<f32>(1.)) {
        let z = textureLoad(linear_depth_tex,vec2<i32>(coord*work),0).r;
        let source_px = vec2<i32>(coord*dims);
        let water_z = textureLoad(water_surface,source_px,0).w;
        // Never borrow the precomposited water itself as the colour of
        // the bank behind it at a shallow shoreline.
        if abs(z-v.z)<0.04+0.012*v.z && (water_z<=0. || water_z>z+0.015+0.003*z) {
            reflected = textureLoad(scene_tex,source_px,0).rgb;
            visible = true;
        }
    }
    if !visible {
        // Off-screen geometry has no G-buffer material. Estimate diffuse
        // radiance with its actual orientation, local lamps and sun visibility.
        var normal = -dir;
        @if(RAY_FETCH) {
            let verts = getCommittedHitVertexPositions(&q);
            let a = hit.object_to_world*vec4<f32>(verts[1]-verts[0],0.);
            let b = hit.object_to_world*vec4<f32>(verts[2]-verts[0],0.);
            let g = cross(a,b);
            if dot(g,g)>1e-16 {normal=normalize(select(g,-g,dot(g,dir)>0.));}
        }
        let origin = point + normal*0.012;
        let lamp = local_lighting(origin,normal).rgb;
        let cosine = max(0.,dot(normal,to_world(u.sun_view_dir.xyz)));
        var sun = 0.;
        if u.sun_view_dir.w>0. && cosine>0. && trace_distance(origin,u.sun_view_dir.xyz,80.,4u)>=80. {
            sun = cosine;
        }
        reflected = vec3<f32>(0.18,0.16,0.14)*(lamp+u.path.yzw*(0.07+sun));
        confidence = 0.72;
    }
    let amount = saturate(weight*confidence)*(1.-smoothstep(75.,120.,hit.t));
    return vec4<f32>(mix(base.rgb,clamp(reflected,vec3<f32>(0.),vec3<f32>(5.)),amount),select(base.a,-hit.t,u.jitter_uv.w>0.));
}
