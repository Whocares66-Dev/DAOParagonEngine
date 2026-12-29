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
struct RayVertex { position: vec3<f32>, uv: u32, mask: u32, diffuse: u32, }
@group(0) @binding(7) var<storage,read> moving: array<RayVertex>;
@group(0) @binding(8) var atlas1: texture_2d<f32>;
@group(0) @binding(9) var atlas2: texture_2d<f32>;
@group(0) @binding(10) var atlas3: texture_2d<f32>;
@group(0) @binding(11) var atlas4: texture_2d<f32>;
struct LightNode { sphere: vec4<f32>, color: vec4<f32>, }
@group(0) @binding(12) var<storage,read> lamps: array<LightNode>;

@group(0) @binding(15) var water_surface: texture_2d<f32>;

// Sparse receiver atlas. One cell spans 12.5 cm with a dominant-axis chart.
// RGB sums are HDR fixed point. Three more channels store the signed first
// moment of incoming diffuse flux. Never read an unrelated hash collision.
@group(0) @binding(17) var<storage,read_write> transport_cells: array<atomic<u32>>;
@group(0) @binding(18) var transported: texture_2d<f32>;

fn cell_key(p: vec3<f32>, n: vec3<f32>, probe: bool) -> u32 {
    let a=abs(n);
    let face=select(select(0u,1u,a.y>a.x),2u,a.z>max(a.x,a.y));
    let chart=select(2u*face+select(1u,2u,n[face]>0.),9u,probe);
    let q=vec3<u32>(vec3<i32>(floor(p*select(8.,0.5,probe))));
    var h=(q.x*73856093u) ^ (q.y*19349663u) ^ (q.z*83492791u) ^ (chart*2654435761u);
    h=(h^(h>>16u))*2246822519u;
    return (h^(h>>13u)) | 1u;
}
fn cell_slot(key:u32)->u32 {return ((key>>1u)%1048576u)*8u;}
fn deposit(key:u32, energy:vec3<f32>, moment:vec3<f32>){
    let i=cell_slot(key);
    let old=atomicCompareExchangeWeak(&transport_cells[i],0u,key);
    if !old.exchanged && old.old_value!=key {return;}
    let limit=select(128u,512u,length(energy)>0.3);
    if atomicLoad(&transport_cells[i+1u])>=limit {return;}
    let count=atomicAdd(&transport_cells[i+1u],1u);
    if count>=512u {atomicSub(&transport_cells[i+1u],1u);return;}
    for(var j=0u;j<3u;j++) {
        atomicAdd(&transport_cells[i+2u+j],u32(round(clamp(energy[j],0.,48.)*65536.)));
        atomicAdd(&transport_cells[i+5u+j],bitcast<u32>(i32(round(clamp(moment[j],-48.,48.)*65536.))));
    }
}
fn cached(key:u32,n:vec3<f32>,directional:bool)->vec4<f32>{
    let i=cell_slot(key);
    if atomicLoad(&transport_cells[i])!=key {return vec4<f32>(0.);}
    let count=f32(atomicLoad(&transport_cells[i+1u]));
    if count<2. {return vec4<f32>(0.);}
    var rgb=vec3<f32>(0.);
    var moment=vec3<f32>(0.);
    for(var j=0u;j<3u;j++){
        rgb[j]=f32(atomicLoad(&transport_cells[i+2u+j]));
        moment[j]=f32(bitcast<i32>(atomicLoad(&transport_cells[i+5u+j])));
    }
    let direction=moment/max(1.,length(moment));
    let factor=select(1.,clamp(0.5+0.8*dot(direction,n),0.25,1.3),directional && length(moment)>1.);
    return vec4<f32>(factor*rgb/(count*65536.),count);
}

// A single fragment owns this pixel per pass. Store FP32 running means
// before grade and reset on camera or depth changes.
fn accumulate(px:vec2<i32>, width:u32, z:f32, rgb:vec3<f32>)->vec3<f32>{
    let i=(u32(px.y)*width+u32(px.x))*4u;
    if i+3u>=arrayLength(&transport_cells) {return rgb;}
    let prior=unpack2x16float(atomicLoad(&transport_cells[i+3u]));
    let still=u.history.z>0. && abs(u.previous_view[2].z-1.)<0.000001 &&
        length(u.previous_view[3].xyz)<0.0001 && abs(prior.x-z)<0.004+0.001*z;
    let count=select(1.,min(2048.,prior.y+1.),still);
    var value=rgb;
    for(var j=0u;j<3u;j++){
        let prev=bitcast<f32>(atomicLoad(&transport_cells[i+j]));
        value[j]=prev+(rgb[j]-prev)/count;
        atomicStore(&transport_cells[i+j],bitcast<u32>(value[j]));
    }
    atomicStore(&transport_cells[i+3u],pack2x16float(vec2<f32>(z,count)));
    return value;
}

fn world_basis()->mat3x3<f32>{
    return mat3x3<f32>(u.world_from_gtao[0].xyz,u.world_from_gtao[1].xyz,u.world_from_gtao[2].xyz);
}
fn is_baking()->bool {return u.study.x==10. || u.study.x==11.;}
fn bounce_enabled(index:i32)->bool {
    return u.study.y<15. || u.study.y>17. || index==i32(u.study.y)-15;
}
fn environment(d:vec3<f32>)->vec3<f32>{
    if (u32(u.study.z)&4096u)!=0u {return vec3<f32>(0.);}
    let sky=select(vec3<f32>(0.07,0.085,0.12),u.path.yzw*vec3<f32>(0.24,0.32,0.46),u.sun_view_dir.w>0.);
    return sky*(0.25+0.75*max(0.,d.y));
}



fn lamp_weight(dist:f32,reach:f32)->f32{
    let r=dist/reach;
    let cutoff=max(0.,1.-r*r);
    return cutoff*cutoff*2.1/(1.+14.*r*r);
}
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
        let radial=select(1.-smoothstep(0.,reach,dist),lamp_weight(dist,reach),u.study.x>=8.);
        let contribution = node.color.xyz * (cosine*radial);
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
        if u.study.x>=8. && (u32(u.study.z)&16u)!=0u {visible=1.;}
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

@group(0) @binding(16) var<storage,read> surfaces: array<u32>;
struct HitMaterial {
    albedo: vec3<f32>,
    emission: vec3<f32>,
    valid: bool,
}

fn tile_uv(i:u32)->vec2<f32>{
    return unpack2x16float(surfaces[i]);
}
fn tile_texel(tile:u32, size:u32, p:vec2<i32>, channel:u32)->vec4<f32>{
    let xy = vec2<u32>(p+vec2<i32>(i32(size)))%vec2<u32>(size);
    return unpack4x8unorm(surfaces[tile+2u*(xy.y*size+xy.x)+channel]);
}
fn sample_tile(tile:u32,size:u32,uv:vec2<f32>,channel:u32)->vec4<f32>{
    var at = fract(uv)*f32(size)-0.5;
    if size==64u { at=clamp(uv*f32(size)-0.5,vec2<f32>(0.),vec2<f32>(f32(size)-1.)); }
    let xy=vec2<i32>(floor(at));
    let f=fract(at);
    return mix(mix(tile_texel(tile,size,xy,channel),tile_texel(tile,size,xy+vec2<i32>(1,0),channel),f.x),
        mix(tile_texel(tile,size,xy+vec2<i32>(0,1),channel),tile_texel(tile,size,xy+vec2<i32>(1),channel),f.x),f.y);
}

// Decode the committed primitive even behind the camera. A missing tile
// is distinct from true black. Only missing materials use the fallback.
fn hit_material(hit:RayIntersection)->HitMaterial{
    let key=hit.instance_custom_data;
    let i=3u*hit.primitive_index;
    let b=hit.barycentrics;
    let w=vec3<f32>(1.-b.x-b.y,b);
    var base=vec3<f32>(0.);
    var emission=vec3<f32>(0.);
    var metal=0.;
    var valid=false;
    if key==1u {
        let c=unpack4x8unorm(moving[i].diffuse)*w.x+unpack4x8unorm(moving[i+1u].diffuse)*w.y+unpack4x8unorm(moving[i+2u].diffuse)*w.z;
        base=c.rgb;
        valid=c.a>0.5;
    } else if key>=2u {
        let tile=surfaces[key];
        let size=surfaces[key+1u];
        let first=key+2u+i;
        let uv=tile_uv(first)*w.x+tile_uv(first+1u)*w.y+tile_uv(first+2u)*w.z;
        let sample=sample_tile(tile,size,uv,0u);
        base=sample.rgb;
        metal=sample.a;
        emission=sample_tile(tile,size,uv,1u).rgb;
        valid=true;
    }
    return HitMaterial(pow(base,vec3<f32>(2.2))*(1.-metal),pow(emission,vec3<f32>(2.2)),valid);
}

// Cosine-weighted transport. Explicit lights and hit emission are evaluated
// once per segment. No lit framebuffer colour is fed back as a light source.
@if(RAY_FETCH)
fn path_light(start: vec3<f32>, first_dir: vec3<f32>, seed: vec2<f32>) -> vec4<f32> {
    var first_distance = 24.;
    var p = start;
    var dir = first_dir;
    var throughput = vec3<f32>(1.0);
    var radiance = vec3<f32>(0.0);
    let basis = mat3x3<f32>(u.world_from_gtao[0].xyz,u.world_from_gtao[1].xyz,u.world_from_gtao[2].xyz);
    let intensity = clamp(u.path.yzw, vec3<f32>(0.), vec3<f32>(4.));
    let limit = select(i32(u.path.x),3,u.study.x==5. || u.study.x>=8.);
    for (var bounce=0; bounce<limit; bounce++) {
        let origin = (u.world_from_gtao * vec4<f32>(p,1.)).xyz;
        var q: ray_query<vertex_return>;
        rayQueryInitialize(&q, world, RayDesc(0u,select(255u,1u,is_baking()),0.002,select(24.,100.,u.study.x>=8.),origin,to_world(dir)));
        while rayQueryProceed(&q) {
            if covered(rayQueryGetCandidateIntersection(&q)) { rayQueryConfirmIntersection(&q); }
        }
        let hit = rayQueryGetCommittedIntersection(&q);
        if hit.kind==0u {
            if u.study.x>=8. {
                if bounce_enabled(bounce){radiance+=throughput*environment(to_world(dir));}
                break;
            }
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
        let material=hit_material(hit);
        var reflectance=material.albedo;
        // Thin cutout sheets transmit a small, diffuse tinted fraction into
        // the opposite hemisphere. Never apply this to opaque skinned actors.
        if u.study.x>=8. && hit.instance_custom_data==1u && (moving[3u*hit.primitive_index].mask>>16u)!=0u {
            let back=origin+to_world(dir)*hit.t-to_world(n)*0.014;
            let incoming=local_lighting(back,-to_world(n)).rgb;
            if bounce_enabled(bounce){radiance+=throughput*material.albedo*incoming*0.18;}
            reflectance*=0.82;
        }
        if !material.valid && u.study.x>=8. {
            reflectance=vec3<f32>(0.24);
        } else if !material.valid {
            let visible=path_colour(p);
            let rgb=visible.rgb/max(visible.a,0.0001);
            let approx=select(sqrt(rgb/(rgb+vec3<f32>(0.12))),rgb,u.gi.w>0.5);
            reflectance=mix(vec3<f32>(0.25),clamp(approx,vec3<f32>(0.),vec3<f32>(0.85)),visible.a);
        }
        if (u32(u.study.z)&8u)==0u && bounce_enabled(bounce) {radiance+=throughput*material.emission;}
        throughput*=min(reflectance,vec3<f32>(0.9));
        if max(throughput.x,max(throughput.y,throughput.z))<0.002 {break;}
        p += n * 0.008;
        let shadow_origin = (u.world_from_gtao * vec4<f32>(p,1.)).xyz;
        // Direct irradiance at the secondary surface. Do not add a light
        // through walls, even when the surface is outside the camera view.
        let sun_cos = max(dot(n,u.sun_view_dir.xyz),0.);
        if bounce_enabled(bounce) && u.sun_view_dir.w>0. && sun_cos>0. && trace_distance(shadow_origin,u.sun_view_dir.xyz,80.,4u)>=80. {
            // Use the same diffuse units as the primary sun and the lamps.
            // Cosine sampling already accounts for the Lambertian factor.
            // Retain the smaller supplement when lightmaps supply indirect sun.
            let sun_gain = select(0.31831, 1.0, u.gi.w>0.5 || u.study.x>=8.);
            radiance += throughput * intensity * (sun_cos*sun_gain);
        }
        let local = local_lighting(shadow_origin,to_world(n));
        // Cosine-weighted sampling cancels the Lambertian 1/pi. Local
        // lights already use the same diffuse units as the primary surface.
        if bounce_enabled(bounce){radiance += throughput * local.rgb;}
        if bounce+1 >= limit { break; }
        let axis = select(vec3<f32>(0.,0.,1.),vec3<f32>(1.,0.,0.),abs(n.z)>0.95);
        let t = normalize(cross(axis,n));
        let seq=fract(seed+vec2<f32>(0.75487767,0.56984029)*f32(bounce));
        let angle = 6.28318531*seq.x;
        dir = sqrt(seq.y)*(cos(angle)*t+sin(angle)*cross(n,t))+sqrt(1.-seq.y)*n;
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


// Reflection radiance is independent of NRD's diffuse history. During tracing,
// binding 18 contains the unlit primary material. During resolve it contains
// filtered diffuse. The two draws share only the packed reflection plane.
fn gloss_normal(code:u32)->vec3<f32>{
    let xy=vec2<f32>(f32(code%21u),f32((code/21u)%21u))/10.-1.;
    let z=1.-abs(xy.x)-abs(xy.y);
    let fold=(1.-abs(xy.yx))*select(vec2<f32>(-1.),vec2<f32>(1.),xy>=vec2<f32>(0.));
    return normalize(vec3<f32>(select(xy,fold,z<0.),z));
}
fn gloss_index(px:vec2<i32>,width:i32)->u32 {
    return select(0u,8388608u,is_baking())+2u*u32(px.y*width+px.x);
}
@if(RAY_FETCH)
fn trace_gloss(px:vec2<i32>,size:vec2<i32>,here:vec3<f32>){
    let slot=gloss_index(px,size.x);
    if slot+1u>=arrayLength(&transport_cells){return;}
    atomicStore(&transport_cells[slot+1u],0u);
    if here.z<=0. || here.z>=GTAO_SKY_DEPTH || (u32(u.study.z)&32u)!=0u {return;}
    let dims=vec2<i32>(textureDimensions(transported));
    let at=clamp(vec2<i32>((vec2<f32>(px)+0.5)*vec2<f32>(dims)/vec2<f32>(size)),vec2<i32>(0),dims-1);
    let bits=pack2x16float(vec2<f32>(-textureLoad(transported,at,0).a,0.))&49151u;
    if bits<1024u || bits>=15136u {return;}
    let code=bits-1024u;
    let normal=gloss_normal(code);
    var m=receiver_material((code/441u)%17u);
    if u.study.y==21. {m=receiver_material(14u);}
    if u.study.y==22. {m=receiver_material(0u);}
    if m.roughness>=0.96 {return;}
    let basis=world_basis();
    let eye=normalize(-(basis*here));
    let mirror=reflect(-eye,normal);
    let axis=select(vec3<f32>(1.,0.,0.),vec3<f32>(0.,1.,0.),abs(mirror.y)<0.9);
    let tangent=normalize(cross(axis,mirror));
    let phase=fract(dot(vec2<f32>(px),vec2<f32>(0.75487767,0.56984029)));
    let phi=phase*6.2831853;
    let dir=normalize(mirror+m.roughness*m.roughness*(cos(phi)*tangent+sin(phi)*cross(mirror,tangent)));
    var rgb=vec3<f32>(0.);
    if dot(normal,dir)>0. {
        let start=here+transpose(basis)*(0.008*eye+0.009*normal);
        rgb=path_light(start,transpose(basis)*dir,vec2<f32>(phase,fract(phase*31.))).rgb;
    }
    rgb=clamp(rgb,vec3<f32>(0.),vec3<f32>(64000.));
    atomicStore(&transport_cells[slot],pack2x16float(rgb.xy));
    atomicStore(&transport_cells[slot+1u],(bits<<16u)|(pack2x16float(vec2<f32>(rgb.z,0.))&65535u));
}

// Weight neighbouring *incoming light* before applying the centre Fresnel.
// Same-frame only. A normal/material gate and tangent plane test prevent
// borrowing light across silhouettes, carved edges and cloth boundaries.
fn resolve_gloss(px:vec2<i32>,size:vec2<i32>,id:u32,n:vec3<f32>,rough:f32)->vec3<f32>{
    let p=ray_point(px,size);
    let local_n=transpose(world_basis())*n;
    let r=select(select(2,4,rough>0.3),5,rough>0.55);
    let broad=smoothstep(0.2,0.64,rough);
    var support=0.;
    let threshold=max(0.004,1.6*length(u.lens_proj.xy/vec2<f32>(size))*p.z);
    var sum=vec3<f32>(0.);
    var weight=0.;
    for(var y=-r;y<=r;y+=1){
        for(var x=-r;x<=r;x+=1){
            let q=px+vec2<i32>(x,y);
            let rr=f32(x*x+y*y)/f32(r*r);
            if rr>1. || any(q<vec2<i32>(0)) || any(q>=size){continue;}
            let k=gloss_index(q,size.x);
            let b=atomicLoad(&transport_cells[k+1u]);
            if b==0u {continue;}
            let c=(b>>16u)-1024u;
            // Roughness is quantised per texel. Permit neighbouring bins
            // of the same finish to share incident radiance, never Fresnel.
            let other=(c/441u)%17u;
            if other/5u!=id/5u || (id>=15u && other!=id){continue;}
            let gap=abs(f32(other)-f32(id));
            if gap>1. {continue;}
            let cosine=dot(n,gloss_normal(c));
            let alignment=smoothstep(0.975-0.49*rough*rough,1.,cosine)*(1.-gap*(1.-0.65*broad));
            if alignment<=0. {continue;}
            let delta=ray_point(q,size)-p;
            let plane=abs(dot(delta,local_n));
            let valid=1.-smoothstep(threshold,threshold*2.5+rough*length(delta)*0.3,plane);
            let rgb=vec3<f32>(unpack2x16float(atomicLoad(&transport_cells[k])),unpack2x16float(b).x);
            let peak=max(rgb.r,max(rgb.g,rgb.b));
            let spatial=alignment*valid*exp(-1.3*rr);
            support+=spatial;
            // Suppress a lone high-energy path before the room gain can
            // amplify it. A broad reflected source retains its colour.
            let w=spatial/(1.+broad*peak*10.);
            sum+=rgb*w;
            weight+=w;
        }
    }
    // With only one compatible sample, normalising by the sum of
    // weights would undo all outlier rejection. Limit sparse estimates.
    let confidence=mix(1.,smoothstep(0.,7.,support),broad);
    return confidence*sum/max(weight,0.00001);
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
    @if(RAY_FETCH) {
        if u.study.x>=9. && u.figure_fill.w<0.5 {trace_gloss(px,size,here);}
    }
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
    @if(RAY_FETCH) {
        if u.study.x>=8. {
            let count=max(1,i32(u.gi.x));
            let random=fract(52.9829189*fract(dot(in.position.yx,vec2<f32>(0.06711056,0.00583715))));
            let frame=select(0.,u.transport.w,u.study.x==8. || is_baking());
            var flux=vec3<f32>(0.);
            var moment=vec3<f32>(0.);
            for(var j=0;j<count;j++){
                let seq=fract(vec2<f32>(random,random*17.17)+frame*vec2<f32>(0.75487767,0.56984029));
                let r2=(f32(j)+seq.x)/f32(count);
                let angle=6.28318531*(seq.y+0.61803399*f32(j));
                let dir=sqrt(r2)*(cos(angle)*tangent+sin(angle)*bitangent)+sqrt(1.-r2)*n;
                let path=path_light(ray_start,dir,fract(seq+vec2<f32>(0.37,0.73)*f32(j)));
                flux+=path.rgb;
                moment+=to_world(dir)*dot(path.rgb,vec3<f32>(0.2126,0.7152,0.0722));
            }
            flux/=f32(count);
            if is_baking() && u.transport.w>3. {
                let point=(u.world_from_gtao*vec4<f32>(here,1.)).xyz;
                let normal=to_world(n);
                var q:ray_query<vertex_return>;
                rayQueryInitialize(&q,world,RayDesc(0u,1u,0.001,0.075,point+normal*0.04,-normal));
                while rayQueryProceed(&q){rayQueryConfirmIntersection(&q);}
                if rayQueryGetCommittedIntersection(&q).kind!=0u {
                    deposit(cell_key(point,normal,false),flux,moment/f32(count));
                    if u.study.x==11. {deposit(cell_key(point,normal,true),flux,moment/f32(count));}
                }
            }
            return RayLightingOutput(vec4<f32>(flux,1.),vec4<f32>(0.,0.,0.,2047.));
        }
    }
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
            if u.path.x<1.5 && here.z < BOUNCE_FADE_END {
                bounce += weight * hit_radiance(biased + dir*d);
            }
        }
    }
    @if(RAY_FETCH) {
        let count = i32(u.gi.x);
        if count>0 && (u.study.x!=2. || u.study.y==2.) && (relight || here.z<BOUNCE_FADE_END) {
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
                bounce += indirect.rgb * (select(0.72,1.10,u.path.x>1.5)*f32(samples)/(u.lighting.z*f32(count)));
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
    // The full-resolution material resolve owns direct illumination on
    // hybrid receivers. Keep a smaller local fill for untagged geometry.
    var direct = local.rgb / (vec3<f32>(1.)+local.rgb) * (0.78/u.lighting.z);
    @if(RAY_FETCH) {
        if u.path.x>1.5 { direct = window_light(origin,to_world(n),vec3<f32>(0.),17u)*(0.18/u.lighting.z); }
    }
    if u.study.x>=2. { direct=vec3<f32>(0.); }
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

// Integrate single scattering along the visible camera segment. Traverse
// the lamp BVH once. The quadratic radial kernel has a closed-form integral
// over the clipped chord, so small flames cannot slip between march steps.
fn air_light(ray:vec3<f32>, depth:f32)->vec3<f32> {
    if u.path.x<1.5 || u.gi.w>0.5 || depth<=0. {return vec3<f32>(0.);}
    let eye = u.world_from_gtao[3].xyz;
    let dir = normalize(ray);
    let far = min(32.,depth*length(ray));
    let inv = select(vec3<f32>(-1.),vec3<f32>(1.),dir>=vec3<f32>(0.))/max(abs(dir),vec3<f32>(1e-6));
    let basis = mat3x3<f32>(u.world_from_gtao[0].xyz,u.world_from_gtao[1].xyz,u.world_from_gtao[2].xyz);
    var sum = vec3<f32>(0.);
    var i=0u;
    while i<u32(u.gi.y) {
        let node=lamps[i];
        let reach=node.sphere.w;
        if reach<0. {
            let a=(node.sphere.xyz-eye)*inv;
            let b=(node.color.xyz-eye)*inv;
            let lo=min(a,b);
            let hi=max(a,b);
            let miss=max(max(lo.x,lo.y),max(lo.z,0.))>min(min(hi.x,hi.y),min(hi.z,far));
            i+=select(1u,u32(-reach),miss);
            continue;
        }
        i+=1u;
        // Exclude large ambient proxies and keep authored pin lights faint.
        if reach>16. || reach<0.25 {continue;}
        let radius=min(3.2,reach*0.40);
        let offset=node.sphere.xyz-eye;
        let centre=dot(offset,dir);
        let lateral=offset-centre*dir;
        let h2=radius*radius-dot(lateral,lateral);
        if h2<=0. {continue;}
        let h=sqrt(h2);
        let a=max(-h,-centre);
        let b=min(h,far-centre);
        if b<=a {continue;}
        let integral=(b-a)*(h2-(a*a+a*b+b*b)/3.)/(radius*radius);
        let t=centre+0.5*(a+b);
        let delta=offset-dir*t;
        let distance=length(delta);
        let stop=distance-max(0.03,abs(node.color.w));
        if stop>0.002 && trace_distance(eye+dir*t,transpose(basis)*delta,stop,4u)<stop {continue;}
        let density=select(0.0012,0.009,abs(node.color.w)>0.035);
        sum+=node.color.rgb*(density*integral*smoothstep(0.,0.9,t)/(1.+0.055*t));
    }
    // Midpoint quadrature for directional shafts, shadowed by the same
    // cutout geometry as the sun. No temporal jitter on a stationary view.
    if u.sun_view_dir.w>0. {
        let mu=dot(dir,to_world(u.sun_view_dir.xyz));
        let phase=0.84/pow(max(0.36,1.16-0.8*mu),1.5);
        let steps=clamp(i32(u.gi.x)+1,2,6);
        let stride=far/f32(steps);
        var lit=0.;
        for(var j=0;j<steps;j++) {
            let t=(f32(j)+0.5)*stride;
            if trace_distance(eye+dir*t,u.sun_view_dir.xyz,80.,4u)>=80. {
                lit+=stride*exp(-0.055*t);
            }
        }
        sum+=u.path.yzw*(0.0018*lit*phase);
    }
    // Only local scattering with an extinction budget in reconstruction.
    let scatter=sum/(1.+22.*max(sum.x,max(sum.y,sum.z)));
    return select(scatter,scatter*0.085,u.study.x>=2.);
}

@if(RAY_FETCH)
fn reflected_light(hit:RayIntersection, point:vec3<f32>, normal:vec3<f32>)->vec3<f32> {
    let m=hit_material(hit);
    let origin=point+0.014*normal;
    var lighting=vec3<f32>(0.06)+local_lighting(origin,normal).rgb;
    let cosine=dot(normal,to_world(u.sun_view_dir.xyz));
    if u.sun_view_dir.w>0. && cosine>0. && trace_distance(origin,u.sun_view_dir.xyz,80.,4u)>=80. {
        lighting+=u.path.yzw*cosine;
    }
    return m.emission+select(vec3<f32>(0.16),m.albedo,m.valid)*lighting;
}

fn material_light(base: vec4<f32>, incident: vec3<f32>, depth: f32, dims: vec2<f32>, work: vec2<f32>) -> vec4<f32> {
    let view=i32(u.study.y);
    let omit=u32(u.study.z);
    let model=i32(u.study.x);
    if base.a>=0. || u.gi.w>0.5 || u.path.x<1.5 { return select(base,vec4<f32>(0.,0.,0.,1.),view!=0); }
    let clean = vec4<f32>(select(base.rgb,vec3<f32>(0.),view!=0),1.);
    if depth<=0. || depth>=40. { return clean; }
    let bits = pack2x16float(vec2<f32>(-base.a,0.)) & 65535u;
    if bits<1024u || bits>=15136u { return clean; }
    let code = bits-1024u;
    let xy = vec2<f32>(f32(code%21u),f32((code/21u)%21u))/10.-1.;
    let z = 1.-abs(xy.x)-abs(xy.y);
    let fold = (1.-abs(xy.yx))*select(vec2<f32>(-1.),vec2<f32>(1.),xy>=vec2<f32>(0.));
    let n = normalize(vec3<f32>(select(xy,fold,z<0.),z));
    let replace = code/441u>=17u;
    let profile = (code/441u)%17u;
    let mat = receiver_material(profile);
    if view==6 {return vec4<f32>(vec3<f32>(mat.roughness),1.);}
    if view==7 {return vec4<f32>(vec3<f32>(mat.metallic),1.);}
    let gloss = 1.-mat.roughness;
    let v = -normalize(incident);
    if dot(n,v)<=0. { return clean; }
    let origin = u.world_from_gtao[3].xyz + incident*depth + n*0.012 + v*0.004;
    let basis = mat3x3<f32>(u.world_from_gtao[0].xyz,u.world_from_gtao[1].xyz,u.world_from_gtao[2].xyz);
    let share=select(0.18,0.55*(1.-smoothstep(14.,28.,length(incident)*depth)),replace);
    var reference=vec3<f32>(0.);
    var key_light=vec3<f32>(0.);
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
        // Concentrate the pool around the source without extending its reach.
        let fraction = dist/reach;
        let attenuation = (1.-smoothstep(0.,1.,fraction))*1.65/(1.+5.*fraction*fraction);
        let w = finish_lobe(n,v,l,mat)*attenuation;
        // Same reconstructed lamp with the legacy radial footprint.
        // Subtracting this estimate preserves hand-painted lighting.
        if node.color.w>=0. {reference+=node.color.rgb*(saturate(dot(n,l))*(1.-smoothstep(0.,1.,fraction)));}
        if w<0.0008 && (!replace || dot(n,l)<=0.) { continue; }
        // Sample opposite edges of a flame so its own holder cannot
        // eclipse the entire pool. Mesh emitters are already distributed.
        let count = select(1,select(2,4,model>=6 || model==5),node.color.w>0.035);
        var visible = 0.;
        for (var j=0; j<count; j++) {
            var delta = d;
            if count>1 {
                let offset = select(-1.,1.,j==1);
                let angle=f32(j)*2.399963;
                let disk=vec3<f32>(cos(angle),0.3+0.4*f32(j%2),sin(angle));
                delta += node.color.w*select(vec3<f32>(0.82*offset,0.48,0.57*offset),disk,count==4);
            }
            let distance = length(delta);
            let stop = distance-min(max(0.02,abs(node.color.w)),0.5*distance);
            if stop<=0.002 || trace_distance(origin,transpose(basis)*(delta/distance),stop,4u)>=stop {
                visible += 1./f32(count);
            }
        }
        if (omit&16u)!=0u {visible=1.;}
        energy += node.color.rgb*(visible*w);
        key_light += node.color.rgb*(visible*saturate(dot(n,l))*attenuation);
    }
    if u.sun_view_dir.w>0. {
        let w = finish_lobe(n,v,to_world(u.sun_view_dir.xyz),mat);
        reference+=u.path.yzw*saturate(dot(n,to_world(u.sun_view_dir.xyz)));
        if (w>0.001 || (replace && dot(n,to_world(u.sun_view_dir.xyz))>0.)) && ((omit&16u)!=0u || trace_distance(origin,u.sun_view_dir.xyz,100.,4u)>=100.) {
            energy += u.path.yzw*w*0.45;
            key_light += u.path.yzw*saturate(dot(n,to_world(u.sun_view_dir.xyz)));
        }
    }
    if u.window_params.x>0. {
        energy += window_light(origin,n,v,profile);
    }
    if view==1 {return vec4<f32>(key_light/(1.+key_light),1.);}
    var spec_delta=vec3<f32>(0.);
    // One stable reflection ray. Prefer the actual shaded scene at
    // verified hits. Outside the frame use the hit material and emission.
    @if(RAY_FETCH) {
        if mat.roughness<0.61 && profile!=16u && depth<18. && (omit&32u)==0u {
            let mirror=reflect(-v,n);
            let rays=select(1,3,model>=6 && mat.roughness>0.22 && depth<12.);
            let axis=select(vec3<f32>(1.,0.,0.),vec3<f32>(0.,1.,0.),abs(mirror.y)<0.95);
            let tangent=normalize(cross(mirror,axis));
            for(var k=0;k<rays;k++){
            let angle=2.094395*f32(k);
            let spread=select(0.,0.48*mat.roughness*mat.roughness,rays>1);
            let dir=normalize(mirror+spread*(cos(angle)*tangent+sin(angle)*cross(mirror,tangent)));
            if dot(dir,n)<=0. {continue;}
            var q: ray_query<vertex_return>;
            rayQueryInitialize(&q,world,RayDesc(0u,255u,0.04,24.,origin,dir));
            while rayQueryProceed(&q) {
                if covered(rayQueryGetCandidateIntersection(&q)) {rayQueryConfirmIntersection(&q);}
            }
            let h = rayQueryGetCommittedIntersection(&q);
            if h.kind!=0u {
                var reflected = vec3<f32>(0.);
                var confidence = 0.;
                let hit = transpose(basis)*(origin+dir*h.t-u.world_from_gtao[3].xyz);
                let uv = 0.5-u.jitter_uv.xy+vec2<f32>(hit.x,-hit.y)/(u.lens_proj.xy*max(hit.z,0.001));
                if hit.z>0. && all(uv>vec2<f32>(0.)) && all(uv<vec2<f32>(1.)) {
                    let coord = u.viewport.xy+uv*u.viewport.zw;
                    let delta = abs(textureLoad(linear_depth_tex,vec2<i32>(coord*work),0).r-hit.z);
                    let border = min(uv,1.-uv);
                    let weight = smoothstep(0.,0.06,min(border.x,border.y))*(1.-smoothstep(0.01,0.04+0.008*hit.z,delta));
                    confidence = weight;
                    reflected = textureLoad(scene_tex,vec2<i32>(coord*dims),0).rgb;
                }
                if confidence<0.999 {
                    let verts=getCommittedHitVertexPositions(&q);
                    let e1=h.object_to_world*vec4<f32>(verts[1]-verts[0],0.);
                    let e2=h.object_to_world*vec4<f32>(verts[2]-verts[0],0.);
                    let g=cross(e1,e2);
                    if dot(g,g)>1e-16 {
                        let normal=normalize(select(g,-g,dot(g,dir)>0.));
                        reflected=mix(reflected_light(h,origin+dir*h.t,normal),reflected,confidence);
                    }
                }
                let grazing=pow(1.-saturate(dot(n,v)),5.);
                let fresnel=mix(0.36+0.53*mat.metallic,1.,grazing);
                let strength=smoothstep(0.31,0.83,gloss)*(1.-smoothstep(12.,18.,depth));
                if model>=6 {
                    let f0=mix(vec3<f32>(mat.f0),clamp(base.rgb*3.,vec3<f32>(0.08),vec3<f32>(0.9)),mat.metallic);
                    let f=mix(f0,vec3<f32>(1.),grazing);
                    spec_delta+=f*(reflected-base.rgb)*strength/f32(rays);
                } else {
                    energy+=max(reflected-base.rgb,vec3<f32>(0.))*strength*fresnel;
                }
            }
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
    // The transport tiles are deliberately low frequency. Never use
    // one as primary albedo: painted recesses and fine trim must modulate
    // direct light at the exact raster pixel. Bound the multiplier in
    // the shadows and roll off the whole RGB triplet together.
    let power = max(key_light.x,max(key_light.y,key_light.z));
    let colour = max(base.rgb,vec3<f32>(0.));
    let detail = colour/(0.115+0.58*y);
    let replacement = detail*key_light*(share*gain/(1.+0.78*power));
    let polish = 1.+0.85*gloss;
    let highlight = energy*response*(gain*polish*limit/((limit+peak*polish)*(1.+3.*y)));
    if model>=2 {
        let fade=1.-smoothstep(14.,28.,length(incident)*depth);
        let source=key_light*u.study.w;
        let peak_in=max(source.x,max(source.y,source.z));
        let guide=colour/(0.13+0.65*y);
        let direct=guide*source/(1.+peak_in);
        let signed_change=(source-reference)/(vec3<f32>(0.42)+source+reference);
        let neutral=dot(signed_change,vec3<f32>(0.2126,0.7152,0.0722));
        let residual=colour*mix(vec3<f32>(neutral),signed_change,0.42);
        var correction=direct*select(0.56,0.35,model==3);
        if model==5 {correction=direct*1.18;}

        if model==4 || model>=6 || !replace {
            correction=residual*select(0.38,0.66,replace);
            if model==7 {
                // Reallocate light within a lamp footprint. The ratio changes sign
                // at equal irradiance. Bound the loss in already dark texels.
                let ratio=(source-reference)/(vec3<f32>(0.10)+source+reference);
                let grey=dot(ratio,vec3<f32>(0.2126,0.7152,0.0722));
                let delta=mix(vec3<f32>(grey),ratio,0.52);
                let budget=select(0.52,1.15,replace);
                correction=colour*clamp(delta*budget,vec3<f32>(-0.52),vec3<f32>(0.92));
            }
            if model>=6 && profile==16u {correction*=0.48;}
        }
        if (omit&1u)!=0u {correction=vec3<f32>(0.);}
        let spec=select(vec3<f32>(0.),0.28*highlight+gain*clamp(spec_delta,-0.25*colour,0.015+0.8*colour),model>=6 && (omit&32u)==0u);
        return vec4<f32>(max(colour+correction*(gain*fade)+spec,vec3<f32>(0.)),1.);
    }
    return vec4<f32>(base.rgb+select(replacement,vec3<f32>(0.),(omit&1u)!=0u)+select(highlight,vec3<f32>(0.),(omit&32u)!=0u),1.);
}

// Independent camera-space primary, world-space secondary transport.
// The opaque input contains linear base colour and a packed normal/profile.
@if(RAY_FETCH)
fn transport_resolve(base:vec4<f32>,incident:vec3<f32>,depth:f32,px:vec2<i32>,dims:vec2<f32>,work:vec2<f32>)->vec4<f32>{
    let mode=i32(u.study.x);
    let debug=i32(u.study.y);
    let omit=u32(u.study.z);
    if debug==3 || debug==4 || debug==9 {return vec4<f32>(select(vec3<f32>(0.),base.rgb,base.a == -1.),1.);}
    let data=debug!=0 && (debug<19 || debug>22);
    if base.a>=0. || (base.a<=-1. && base.a>=-2.) || depth<=0. || depth>=GTAO_SKY_DEPTH {
        return vec4<f32>(select(base.rgb,vec3<f32>(0.),data),1.);
    }
    // Strip the animated receiver flag before decoding the normal and BRDF.
    let payload=pack2x16float(vec2<f32>(-base.a,0.))&65535u;
    let character=(payload&16384u)!=0u;
    let bits=payload&49151u;
    if bits<1024u || bits>=15136u {return base;}
    let code=bits-1024u;
    let n=gloss_normal(code);
    let id=(code/441u)%17u;
    var mat=receiver_material(id);
    if debug==21 {mat=receiver_material(14u);}
    if debug==22 {mat=receiver_material(0u);}
    let v=normalize(-incident);
    let p=u.world_from_gtao[3].xyz+incident*depth;
    let origin=p+0.008*v+0.009*n;
    let basis=transpose(world_basis());
    if debug==6 {return vec4<f32>(vec3<f32>(0.23*mat.roughness*mat.roughness),1.);}
    if debug==7 {return vec4<f32>(vec3<f32>(0.23*mat.metallic),1.);}
    if debug==12 {return vec4<f32>(0.125*(n+1.),1.);}
    if debug==13 {
        var q:ray_query<vertex_return>;
        rayQueryInitialize(&q,world,RayDesc(0u,255u,0.001,0.24,p+v*0.12,-v));
        while rayQueryProceed(&q){if covered(rayQueryGetCandidateIntersection(&q)){rayQueryConfirmIntersection(&q);}}
        let h=rayQueryGetCommittedIntersection(&q);
        if h.kind==0u {return vec4<f32>(0.3,0.,0.,1.);}
        if h.instance_custom_data==1u {return vec4<f32>(0.,0.08,0.32,1.);}
        return vec4<f32>(select(vec3<f32>(0.3,0.15,0.),vec3<f32>(0.,0.26,0.02),h.instance_custom_data>=2u),1.);
    }
    let coord=clamp(vec2<i32>((vec2<f32>(px)+0.5)*work/dims),vec2<i32>(0),vec2<i32>(work)-1);
    var indirect=textureLoad(transported,coord,0).rgb;
    var stored=vec4<f32>(0.);
    if is_baking(){
        if !character {
            stored=cached(cell_key(p,n,false),n,mode==11);
        }
        if mode==11 && stored.w==0. {
            let probe=cached(cell_key(p,n,true),n,true);
            if probe.w>0. {stored=probe;}
        }
        if (omit&16384u)==0u {
            indirect=mix(indirect,stored.rgb,smoothstep(0.,24.,stored.w)*select(0.94,0.65,mode==11));
        }
    }
    if debug==14 {return vec4<f32>(stored.rgb,1.);}
    if debug==2 || debug==10 || debug==11 || (debug>=15 && debug<=17){return vec4<f32>(indirect,1.);}
    let local=local_lighting(origin,n);
    let sun=to_world(u.sun_view_dir.xyz);
    let cosine=max(0.,dot(n,sun));
    var visible=1.;
    var direct=local.rgb;
    var spec=vec3<f32>(0.);
    let albedo=max(base.rgb,vec3<f32>(0.));
    let f0=mix(vec3<f32>(mat.f0),albedo,mat.metallic);
    let fresnel=f0+(1.-f0)*pow(1.-saturate(dot(n,v)),5.);
    if u.sun_view_dir.w>0. && cosine>0. {
        if (omit&16u)==0u && trace_distance(origin,u.sun_view_dir.xyz,160.,4u)<160. {visible=0.;}
        direct+=visible*u.path.yzw*cosine;
        spec+=visible*u.path.yzw*max(0.,finish_lobe(n,v,sun,mat)-0.1*cosine*(1.-mat.metallic));
    }
    if debug==5 {return vec4<f32>(vec3<f32>(0.2*visible*(1.-local.a)),1.);}
    if debug==1 {return vec4<f32>(direct,1.);}
    // Explicit lamp highlights are independent of the Lambertian term.
    var i=0u;
    while i<u32(u.gi.y) && (omit&32u)==0u {
        let node=lamps[i];
        let reach=node.sphere.w;
        if reach<0. {
            let outside=any(origin<node.sphere.xyz)||any(origin>node.color.xyz);
            i+=select(1u,u32(-reach),outside);
            continue;
        }
        i+=1u;
        let d=node.sphere.xyz-origin;
        let len=length(d);
        if len>=reach || len<0.04 {continue;}
        let l=d/len;
        let nl=saturate(dot(l,n));
        let lobe=max(0.,finish_lobe(n,v,l,mat)-(0.082+0.038*mat.roughness)*(1.-mat.metallic)*nl);
        let stop=max(0.005,len-max(0.02,abs(node.color.w)));
        if lobe>0.0006 && ((omit&16u)!=0u || trace_distance(origin,basis*l,stop,4u)>=stop) {
            spec+=node.color.rgb*lobe*lamp_weight(len,reach);
        }
    }
    let work_size=vec2<i32>(work);
    let filtered=mode>=9 && u.figure_fill.w<0.5 &&
        gloss_index(work_size-1,work_size.x)+1u<arrayLength(&transport_cells);
    if filtered && mat.roughness<0.96 && (omit&32u)==0u {
        // Grazing reflection from a rough dielectric cannot be treated
        // as a perfect mirror. Keep the full metal tint and direct lobe.
        let grazing=max(f0,vec3<f32>(1.-mat.roughness));
        let response=f0+(grazing-f0)*pow(1.-saturate(dot(n,v)),5.);
        spec+=response*resolve_gloss(coord,work_size,id,n,mat.roughness);
    } else if mat.roughness<0.96 && (omit&32u)==0u {
        let mirror=reflect(-v,n);
        let phase=fract(dot(vec2<f32>(px),vec2<f32>(0.75487767,0.56984029))+select(0.,u.transport.w*0.618034,mode==8));
        let axis=select(vec3<f32>(1.,0.,0.),vec3<f32>(0.,1.,0.),abs(mirror.y)<0.9);
        let tangent=normalize(cross(axis,mirror));
        let phi=phase*6.2831853;
        let sampled=normalize(mirror+mat.roughness*mat.roughness*(cos(phi)*tangent+sin(phi)*cross(mirror,tangent)));
        if dot(n,sampled)>0. {
            let incoming=path_light(basis*(origin-u.world_from_gtao[3].xyz),basis*sampled,vec2<f32>(phase,fract(phase*31.))).rgb;
            spec+=fresnel*incoming;
        }
    }
    if (omit&32u)!=0u {spec=vec3<f32>(0.);}
    if debug==18 {return vec4<f32>(spec,1.);}
    if (omit&1u)!=0u {direct=vec3<f32>(0.);}
    if (omit&2u)!=0u {indirect=vec3<f32>(0.);}
    let kd=(1.-fresnel)*(1.-mat.metallic);
    let diffuse=albedo*kd*(direct+indirect);
    var light=diffuse+spec;
    if mode==8 {
        light=accumulate(px,u32(dims.x),depth,light);
    }
    if debug==23 {return vec4<f32>(light,1.);}
    let gains=select(vec3<f32>(1.),u.transport.xyz,mode!=8 && (omit&8192u)==0u);
    // Optional residual environment fit. Keep the independent reference and
    // bounce diagnostics free of the artistic term. Test local accessibility
    // in world space so the fill cannot float with the camera.
    let physical=light;
    light*=gains;
    if mode>=9 && (omit&8450u)==0u && any(u.area_fill.rgb>vec3<f32>(0.)) {
        let axis=select(vec3<f32>(0.,1.,0.),vec3<f32>(1.,0.,0.),abs(n.y)>0.92);
        let t=normalize(cross(n,axis));
        let b=cross(n,t);
        var open_sum=0.;
        for(var j=0;j<4;j+=1){
            let offset=select(t,b,j>=2)*select(-1.,1.,(j%2)==0);
            let d=normalize(n+offset);
            open_sum+=smoothstep(0.015,0.85,trace_distance(origin,basis*d,0.85,4u));
        }
        let rig=select(0.75+0.25*n.y,1.+0.7*saturate(dot(n,v)),character);
        light+=albedo*kd*u.area_fill.rgb*rig*(0.12+0.22*open_sum);
    }
    if mode>=9 && (omit&8448u)==0u && character {
        let key=normalize(v+vec3<f32>(0.,0.45,0.));
        light+=albedo*select(kd,vec3<f32>(0.32),mat.metallic>0.5)*u.figure_fill.rgb*(0.22+0.78*saturate(dot(n,key)));
    }
    if debug==24 {return vec4<f32>(abs(light-physical),1.);}
    var scatter=vec3<f32>(0.);
    if (omit&128u)==0u {scatter=air_light(incident,depth)*6.;}
    if debug==8 {return vec4<f32>(scatter*5.,1.);}
    if u.fog_params.y>0. && (omit&32768u)==0u {
        let transmission=clamp(exp(-dot(incident,incident)*depth*depth*u.fog_colour.w),u.fog_params.x,1.);
        let fog_rgb=max(u.fog_colour.rgb,vec3<f32>(0.));
        if mode>=9 && u.area_fill.w>0.5 && (omit&8192u)==0u {
            let encoded=pow(max(light,vec3<f32>(0.)),vec3<f32>(1./2.2));
            light=pow(mix(fog_rgb,encoded,transmission),vec3<f32>(2.2));
        } else {
            light=mix(pow(fog_rgb,vec3<f32>(2.2)),light,transmission);
        }
    }
    return vec4<f32>(light+scatter,1.);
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
    let debug=i32(u.study.y);
    let omit=u32(u.study.z);
    @if(RAY_FETCH) {
        if u.study.x>=8. {
            if u.jitter_uv.z<1.5 {
                return transport_resolve(base,incident,depth,px,dims,work);
            }
            if !water || surface.w>depth+0.015+0.003*surface.w {return base;}
        }
    }
    if debug==2 || debug==5 {return base;}
    if debug==3 || debug==4 || debug==9 {return vec4<f32>(select(vec3<f32>(0.),base.rgb,base.a == -1.),1.);}
    if debug==8 {return vec4<f32>((base.rgb+air_light(incident,depth))*6.,1.);}
    if debug!=0 || !water || surface.w>depth+0.015+0.003*surface.w {
        let lit=material_light(base,incident,depth,dims,work);
        if debug!=0 || (omit&128u)!=0u {return lit;}
        let scatter=air_light(incident,depth);
        let loss=select(0.,min(0.08,10.*max(scatter.x,max(scatter.y,scatter.z))),u.study.x>=2.);
        return vec4<f32>(lit.rgb*(1.-loss)+scatter,lit.a);
    }
    let mist=select(air_light(incident,surface.w),vec3<f32>(0.),(omit&128u)!=0u);
    if (omit&32u)!=0u {return vec4<f32>(base.rgb+mist,base.a);}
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
    if hit.kind==0u {return vec4<f32>(base.rgb+mist,base.a);}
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
        if (u.study.x<8. || u.jitter_uv.z>1.5) && abs(z-v.z)<0.04+0.012*v.z && (water_z<=0. || water_z>z+0.015+0.003*z) {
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
        @if(RAY_FETCH) {
            if u.path.x>1.5 && u.gi.w<0.5 {
                let radiance=reflected_light(hit,point,normal);
                let blend=saturate(weight*0.86)*(1.-smoothstep(75.,120.,hit.t));
                return vec4<f32>(mist+mix(base.rgb,clamp(radiance,vec3<f32>(0.),vec3<f32>(5.)),blend),select(base.a,-hit.t,u.jitter_uv.w>0.));
            }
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
    return vec4<f32>(mist+mix(base.rgb,clamp(reflected,vec3<f32>(0.),vec3<f32>(5.)),amount),select(base.a,-hit.t,u.jitter_uv.w>0.));
}
