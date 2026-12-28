// Immutable UVs follow BLAS primitive order. Each unique set of texture
// bindings shares one compact, mip-filtered tile for diffuse transport.
struct Job {
    mesh: vec4<u32>,
    layout_info: vec4<u32>,
    tile: vec4<u32>,
    dims: vec4<f32>,
    inside: vec4<f32>,
    scales: array<vec4<f32>,2>,
}
@group(0) @binding(0) var<storage,read> verts: array<u32>;
@group(0) @binding(1) var<storage,read> indices: array<u32>;
@group(0) @binding(2) var<storage,read> job: Job;
@group(0) @binding(3) var<storage,read_write> words: array<u32>;
@group(0) @binding(4) var base_map: texture_2d<f32>;
@group(0) @binding(5) var map_a: texture_2d<f32>;
@group(0) @binding(6) var map_b: texture_2d<f32>;
@group(0) @binding(7) var map_c: texture_2d<f32>;

fn tex(t:texture_2d<f32>, uv:vec2<f32>, level:u32)->vec4<f32>{
    let mip=min(level,textureNumLevels(t)-1u);
    let size=textureDimensions(t,mip);
    return textureLoad(t,vec2<i32>(min(vec2<u32>(uv*vec2<f32>(size)),size-1u)),i32(mip));
}
fn terrain(uv:vec2<f32>)->vec3<f32>{
    let layers=tex(map_a,uv,0u).rgb;
    let a=tex(map_b,uv,0u);
    let b=tex(map_c,uv,0u);
    var sum=vec3<f32>(0.);
    var total=0.;
    for(var i=0u;i<3u;i++){
        let v=layers[i];
        let k=min(7u,u32(round(v*7.5)));
        let w=select(a[k%4u],b[k%4u],k>=4u);
        let scale=job.scales[k/4u][k%4u];
        let across=v*job.dims.z;
        let cell=floor(vec2<f32>(across,fract(across)*job.dims.w));
        let at=cell*job.dims.xy+job.inside.xy+fract(uv*scale)*job.inside.zw;
        let span=f32(textureDimensions(base_map).x)*job.inside.z*scale/f32(job.tile.x);
        sum+=tex(base_map,at,u32(log2(max(1.,span)))).rgb*w;
        total+=w;
    }
    return sum/max(0.0001,total);
}
@compute @workgroup_size(64)
fn prepare(@builtin(global_invocation_id) gid:vec3<u32>){
    let i=gid.x;
    let addr=job.layout_info.z;
    let tile=job.layout_info.w;
    let size=job.tile.x;
    let kind=job.tile.y;
    if i==0u {
        words[addr]=tile;
        words[addr+1u]=size;
    }
    if i<job.mesh.w {
        let idx=job.mesh.z+i;
        var index=0u;
        if job.layout_info.y!=0u {index=(indices[idx/2u]>>((idx&1u)*16u))&65535u;}
        else {index=indices[idx];}
        let pos=job.mesh.x+job.mesh.y*index+job.layout_info.x;
        let uv=bitcast<vec2<f32>>(vec2<u32>(verts[pos],verts[pos+1u]));
        words[addr+2u+i]=pack2x16float(uv);
    }
    if job.tile.z==0u || i>=size*size {return;}
    let uv=(vec2<f32>(f32(i%size),f32(i/size))+0.5)/f32(size);
    let mip=u32(log2(max(1.,f32(textureDimensions(base_map).x)/f32(size))));
    var base=tex(base_map,uv,mip).rgb;
    var emission=vec3<f32>(0.);
    var metal=0.;
    if kind==1u {base=terrain(uv);}
    if (kind&2u)!=0u {emission=tex(map_a,uv,mip).rgb;}
    if (kind&4u)!=0u {metal=tex(map_b,uv,mip).b;}
    words[tile+2u*i]=pack4x8unorm(vec4<f32>(base,metal));
    words[tile+2u*i+1u]=pack4x8unorm(vec4<f32>(emission,1.));
}
