#include <algorithm>
#include <cstring>
#include <memory>
#include "NRI.h"
#include "Extensions/NRIHelper.h"
#include "Extensions/NRIWrapperVK.h"
#include "NRD.h"
#include "NRDIntegration.hpp"

struct Context {
    nrd::Integration api;
    nrd::CommonSettings settings{};
    unsigned frame = 0;
};
extern "C" __declspec(dllexport) Context* dao_create(void* instance, void* physical, void* device,
    unsigned family, unsigned w, unsigned h, unsigned mode, unsigned quality) {
    auto ctx = std::make_unique<Context>();
    nri::QueueFamilyVKDesc queue{1,nri::QueueType::GRAPHICS,family};
    nri::DeviceCreationVKDesc vk{};
    vk.vkInstance=instance;
    vk.vkPhysicalDevice=physical;
    vk.vkDevice=device;
    vk.queueFamilies=&queue;
    vk.queueFamilyNum=1;
    vk.minorVersion=2;
    vk.unknownFeatures=true;
    nrd::IntegrationCreationDesc desc{};
    desc.resourceWidth=uint16_t(w);
    desc.resourceHeight=uint16_t(h);
    desc.queuedFrameNum=4;
    nrd::DenoiserDesc filter{1,mode==1?nrd::Denoiser::REBLUR_DIFFUSE_SPECULAR:nrd::Denoiser::RELAX_DIFFUSE_SPECULAR};
    nrd::InstanceCreationDesc init{{},&filter,1};
    if(ctx->api.RecreateVK(desc,init,vk)!=nrd::Result::SUCCESS) return nullptr;
    nrd::ReblurSettings rb{};
    nrd::RelaxSettings rx{};
    unsigned frames=quality==0?8:quality==1?16:30;
    rb.maxAccumulatedFrameNum=rx.diffuseMaxAccumulatedFrameNum=rx.specularMaxAccumulatedFrameNum=frames;
    rb.maxFastAccumulatedFrameNum=rx.diffuseMaxFastAccumulatedFrameNum=rx.specularMaxFastAccumulatedFrameNum=4+quality;
    rx.atrousIterationNum=3+quality;
    rb.enableAntiFirefly=rx.enableAntiFirefly=quality>0;
    if(ctx->api.SetDenoiserSettings(1,mode==1?(void*)&rb:(void*)&rx)!=nrd::Result::SUCCESS) return nullptr;
    auto& s=ctx->settings;
    s.rectSize[0]=s.rectSizePrev[0]=s.resourceSize[0]=s.resourceSizePrev[0]=uint16_t(w);
    s.rectSize[1]=s.rectSizePrev[1]=s.resourceSize[1]=s.resourceSizePrev[1]=uint16_t(h);
    s.isMotionVectorInWorldSpace=true;
    s.motionVectorScale[2]=1;
    s.denoisingRange=500;
    return ctx.release();
}
extern "C" __declspec(dllexport) void dao_destroy(Context* ctx) { delete ctx; }
extern "C" __declspec(dllexport) int dao_dispatch(Context* ctx,void* cmd,const uint64_t* images,
    const float* proj,const float* view,const float* jitter,unsigned reset) {
    auto& s=ctx->settings;
    s.isMotionVectorInWorldSpace=(reset & 2)==0;
    s.motionVectorScale[2]=s.isMotionVectorInWorldSpace?1.f:0.f;
    reset=(reset & 1) || ctx->frame==0;
    memcpy(s.viewToClipMatrixPrev,reset?proj:s.viewToClipMatrix,64);
    memcpy(s.worldToViewMatrixPrev,reset?view:s.worldToViewMatrix,64);
    // The half-resolution depth sample has a fixed centre offset. At
    // reflection resolution that offset plus FSR jitter can exceed half a pixel.
    for (int i=0;i<2;i++) {
        float j=std::clamp(jitter[i],-.5f,.5f);
        s.cameraJitterPrev[i]=reset?j:s.cameraJitter[i];
        s.cameraJitter[i]=j;
    }
    memcpy(s.viewToClipMatrix,proj,64);
    memcpy(s.worldToViewMatrix,view,64);
    s.frameIndex=ctx->frame++;
    s.accumulationMode=reset?nrd::AccumulationMode::CLEAR_AND_RESTART:nrd::AccumulationMode::CONTINUE;
    ctx->api.NewFrame();
    if(ctx->api.SetCommonSettings(s)!=nrd::Result::SUCCESS) return 0;
    using R=nrd::ResourceType;
    const R slots[]={R::IN_VIEWZ,R::IN_NORMAL_ROUGHNESS,R::IN_MV,R::IN_DIFF_RADIANCE_HITDIST,R::IN_SPEC_RADIANCE_HITDIST,
                     R::OUT_DIFF_RADIANCE_HITDIST,R::OUT_SPEC_RADIANCE_HITDIST};
    nrd::ResourceSnapshot snap{};
    snap.restoreInitialState=true;
    for(int i=0;i<7;i++) {
        nrd::Resource res{};
        res.vk={images[i],i==0?100:97}; // R32_SFLOAT, R16G16B16A16_SFLOAT
        res.state={nri::AccessBits::SHADER_RESOURCE_STORAGE,nri::Layout::SHADER_RESOURCE_STORAGE,nri::StageBits::COMPUTE_SHADER};
        snap.SetResource(slots[i],res);
    }
    const nrd::Identifier id=1;
    ctx->api.DenoiseVK(&id,1,{cmd,nri::QueueType::GRAPHICS},snap);
    return 1;
}
