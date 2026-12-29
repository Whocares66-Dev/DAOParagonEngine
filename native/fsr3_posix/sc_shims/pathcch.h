// Minimal pathcch.h shim for compiling FidelityFX-SDK's ffx_sc.cpp natively on POSIX.
#pragma once

#include "Windows.h"
#include "utils.h"

#include <algorithm>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <string>

constexpr DWORD PATHCCH_ALLOW_LONG_PATHS = 1;
constexpr DWORD PATHCCH_ENSURE_TRAILING_SLASH = 2;

namespace paragon_ffx_sc_posix
{
inline wchar_t *alloc_wstring(const std::wstring &ws)
{
    auto *buf = static_cast<wchar_t *>(std::malloc((ws.size() + 1) * sizeof(wchar_t)));
    if (!buf)
    {
        return nullptr;
    }
    std::memcpy(buf, ws.c_str(), (ws.size() + 1) * sizeof(wchar_t));
    return buf;
}

inline std::string to_posix_utf8(const wchar_t *raw)
{
    std::string s = raw ? WCharToUTF8(raw) : std::string();
    std::replace(s.begin(), s.end(), '\\', '/');
    return s;
}
} // namespace paragon_ffx_sc_posix

inline HRESULT PathAllocCanonicalize(LPCWSTR path_in, DWORD flags, PWSTR *path_out)
{
    if (!path_in || !path_out)
    {
        return E_FAIL;
    }
    std::string utf8 = paragon_ffx_sc_posix::to_posix_utf8(path_in);
    std::filesystem::path p = utf8.empty() ? std::filesystem::current_path() : std::filesystem::path(utf8);
    std::error_code ec;
    std::filesystem::create_directories(p, ec);
    std::filesystem::path canon = std::filesystem::weakly_canonical(std::filesystem::absolute(p, ec), ec);
    std::string result = ec ? p.generic_string() : canon.generic_string();
    if ((flags & PATHCCH_ENSURE_TRAILING_SLASH) != 0 && !result.empty() && result.back() != '/')
    {
        result.push_back('/');
    }
    *path_out = paragon_ffx_sc_posix::alloc_wstring(UTF8ToWChar(result));
    return *path_out ? S_OK : E_FAIL;
}

inline HRESULT PathCchSkipRoot(LPCWSTR, PWSTR *)
{
    // PathAllocCanonicalize already created the full directory chain above.
    return E_FAIL;
}

inline HRESULT PathAllocCombine(LPCWSTR path_in, LPCWSTR path_more, DWORD, PWSTR *path_out)
{
    if (!path_out)
    {
        return E_FAIL;
    }
    std::filesystem::path combined =
        std::filesystem::path(paragon_ffx_sc_posix::to_posix_utf8(path_in)) /
        std::filesystem::path(paragon_ffx_sc_posix::to_posix_utf8(path_more));
    *path_out = paragon_ffx_sc_posix::alloc_wstring(UTF8ToWChar(combined.generic_string()));
    return *path_out ? S_OK : E_FAIL;
}
