// NRD 4.x Vulkan front/back ends. Normal encoding 2, linear roughness.
struct Params {
 lens:vec4f, viewport:vec4f, params:vec4f, sun:vec4f, lamp:vec4f, lighting:vec4f,
 fog:vec4f, fog_params:vec4f, world:mat4x4f, path:vec4f, gi:vec4f, jitter:vec4f,
}
@group(0) @binding(0) var<uniform> u:Params;
@group(0) @binding(1) var raw: texture_2d<f32>;
@group(0) @binding(2) var depth: texture_2d<f32>;
@group(0) @binding(3) var zbuf: texture_storage_2d<r32float,write>;
@group(0) @binding(4) var normals: texture_storage_2d<rgba16float,write>;
@group(0) @binding(5) var diffuse: texture_storage_2d<rgba16float,write>;
@group(0) @binding(6) var spec: texture_storage_2d<rgba16float,write>;
@group(0) @binding(7) var velocity: texture_2d<f32>;
@group(0) @binding(8) var motion: texture_storage_2d<rgba16float,write>;
@group(0) @binding(9) var diffout: texture_2d<f32>;
@group(0) @binding(10) var specout: texture_2d<f32>;
@group(0) @binding(11) var result: texture_storage_2d<rgba16float,write>;
@group(0) @binding(12) var init_diff: texture_storage_2d<rgba16float,write>;
@group(0) @binding(13) var init_spec: texture_storage_2d<rgba16float,write>;
@group(0) @binding(14) var direct: texture_2d<f32>;
const water = WATER_PASS;
const reblur = REBLUR_MODE;
const has_mv = HAS_MOTION;
fn point(p:vec2i)->vec3f {
 let dim=vec2i(textureDimensions(depth));
 let q=clamp(p,vec2i(0),dim-1);
 let z=textureLoad(depth,q,0).r;
 let uv=((vec2f(q)+0.5)/vec2f(dim)-u.viewport.xy)/u.viewport.zw+u.jitter.xy;
 return vec3f((uv-0.5)*u.lens.xy*vec2f(1.,-1.)*z,z);
}
fn slope(a:vec3f,b:vec3f)->vec3f {return select(a,b,abs(a.z)>abs(b.z));}
fn pack(c:vec3f)->vec3f {
 return select(c,vec3f(dot(c,vec3f(.25,.5,.25)),(c.r-c.b)*.5,dot(c,vec3f(-.25,.5,-.25))),reblur);
}
fn unpack(c:vec3f)->vec3f {
 let t=c.x-c.z;
 return max(vec3f(0.),select(c,vec3f(t+c.y,c.x+c.z,t-c.y),reblur));
}
@compute @workgroup_size(8,8)
fn prepare(@builtin(global_invocation_id) id:vec3u) {
 let p=vec2i(id.xy);
 if any(id.xy>=textureDimensions(raw)){return;}
 let c=textureLoad(raw,p,0);
 var n=vec3f(0.,1.,0.);
 var z=0.;
 var a=c.rgb;
 var b=vec3f(1.-c.a);
 var rough=1.;
 var hit=1.;
 if water {
    let w=textureLoad(depth,p,0);
    z=w.w;
    if z<=0. || length(w.xyz)<0.002 || c.a>=0. {z=1e6;}
    else {n=normalize(w.xyz);}
    rough=.22;
    a=vec3f(0.);
    b=c.rgb;
    hit=max(0.001,-c.a);
 } else {
    // Direct shadow boundaries must never enter NRD history.
    let light=textureLoad(direct,p,0);
    a=max(c.rgb-light.rgb,vec3f(0.));
    b=vec3f(1.-(light.a%64.)/63.);
    let v=point(p);
    z=v.z;
    let x=vec2i(1,0);
    let y=vec2i(0,1);
    let dx=slope(v-point(p-x),point(p+x)-v);
    let dy=slope(v-point(p-y),point(p+y)-v);
    let normal=cross(dx,dy);
    if dot(normal,normal)>1e-14 {n=normalize((u.world*vec4f(select(normal,-normal,dot(normal,v)>0.),0.)).xyz);}
    if u.gi.w>0.5 { b=vec3f(0.); }
 }
 n/=max(.0001,dot(abs(n),vec3f(1.)));
 textureStore(zbuf,p,vec4f(z));
 textureStore(normals,p,vec4f(.5+.5*(n.y+n.x),.5+.5*(n.y-n.x),.5+.5*select(rough,-rough,n.z<0.),0.));
 let distance = select(24., -c.a, !water && c.a<0.);
 textureStore(diffuse,p,vec4f(pack(a),select(distance,clamp(distance/(3.+.1*z),.001,1.),reblur)));
 textureStore(spec,p,vec4f(pack(max(b,vec3f(0.))),select(hit,clamp(hit/(3.+.1*z),.001,1.),reblur)));
}
@compute @workgroup_size(8,8)
fn vectors(@builtin(global_invocation_id) id:vec3u) {
 let dim=textureDimensions(motion);
 if any(id.xy>=dim){return;}
 // Register both output writes with wgpu before the native command buffer.
 textureStore(init_diff,id.xy,vec4f(0.));
 textureStore(init_spec,id.xy,vec4f(0.));
 let q=(id.xy*2u+1u)*textureDimensions(velocity)/(dim*2u);
 let mv=textureLoad(velocity,q,0).xy;
 textureStore(motion,id.xy,vec4f(select(vec2f(0.),-mv,has_mv),0.,0.));
}
@compute @workgroup_size(8,8)
fn resolve(@builtin(global_invocation_id) id:vec3u) {
 let p=vec2i(id.xy);
 if any(id.xy>=textureDimensions(raw)){return;}
 let c=textureLoad(raw,p,0);
 var value=c;
 let s=unpack(textureLoad(specout,p,0).xyz);
 let d=unpack(textureLoad(diffout,p,0).xyz);
 if water {
    if c.a<0. {value=vec4f(mix(c.rgb,s,.75),1.);}
 } else if textureLoad(depth,p,0).r<500. {
    // Direct light is filtered once in the shared depth-aware resolve.
    let light=textureLoad(direct,p,0);
    let contact=floor(light.a/64.)/31.;
    value=vec4f(d+light.rgb,select(min(contact,saturate(1.-s.r)),0.,u.gi.w>0.5));
 }
 textureStore(result,p,value);
}