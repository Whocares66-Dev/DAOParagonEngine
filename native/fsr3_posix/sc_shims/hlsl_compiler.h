// Stub HLSLCompiler header for POSIX builds of FidelityFX_SC (only the GLSL/Vulkan backend is used).
#pragma once

#include "compiler.h"
#include <stdexcept>

class HLSLCompiler : public ICompiler
{
public:
    enum ShaderCompilerType
    {
        DXC,
        GDK_SCARLETT_X64,
        GDK_XBOXONE_X64,
        FXC
    };

    HLSLCompiler(ShaderCompilerType,
                 const std::string &,
                 const std::string &shaderPath,
                 const std::string &shaderName,
                 const std::string &shaderFileName,
                 const std::string &outputPath,
                 bool disableLogs,
                 bool debugCompile)
        : ICompiler(shaderPath, shaderName, shaderFileName, outputPath, disableLogs, debugCompile)
    {
        throw std::runtime_error("HLSL shader compilation is not supported in POSIX FidelityFX_SC");
    }

    bool Compile(Permutation &, const std::vector<std::string> &, std::mutex &) override { return false; }
    bool ExtractReflectionData(Permutation &) override { return false; }
    void WriteBinaryHeaderReflectionData(FILE *, const Permutation &, std::mutex &) override {}
    void WritePermutationHeaderReflectionStructMembers(FILE *) override {}
    void WritePermutationHeaderReflectionData(FILE *, const Permutation &) override {}
};
