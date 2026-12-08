// Portable implementation of dao::core::dds::Normals on macOS/Unix, where
// DAOLib's DdsWrite.cpp (which requires DirectXTex for DDS encoding) is excluded.
#include "dao/core/Dds.h"

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>

namespace dao::core::dds
{

Image Normals(const Image &decoded)
{
    Image out = decoded;
    for (std::size_t p = 0; p + 3 < out.rgba.size(); p += 4)
    {
        const float x = (static_cast<float>(decoded.rgba[p + 3]) / 127.5F) - 1;
        const float y = (static_cast<float>(decoded.rgba[p + 1]) / 127.5F) - 1;
        const float z = std::sqrt(std::max(0.0F, 1 - (x * x) - (y * y)));
        out.rgba[p] = decoded.rgba[p + 3];
        out.rgba[p + 1] = decoded.rgba[p + 1];
        out.rgba[p + 2] = static_cast<std::uint8_t>(std::lround((z + 1) * 127.5F));
        out.rgba[p + 3] = 255;
    }
    return out;
}

} // namespace dao::core::dds
