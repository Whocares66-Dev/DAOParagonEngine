// Minimal Windows.h shim for compiling FidelityFX-SDK's ffx_sc.cpp natively on POSIX.
#pragma once

#include "utils.h"
#include <cerrno>
#include <cstdio>
#include <cstdlib>

using HRESULT = long;
using DWORD = unsigned long;
using PWSTR = wchar_t *;
using LPCWSTR = const wchar_t *;

constexpr HRESULT S_OK = 0;
constexpr HRESULT E_FAIL = -1;

inline void LocalFree(void *ptr) noexcept
{
    std::free(ptr);
}

inline int CreateDirectoryW(const wchar_t *, void *) noexcept
{
    return 1;
}

inline int _wfopen_s(FILE **fp, const wchar_t *path, const wchar_t *mode)
{
    if (!fp || !path || !mode)
    {
        return EINVAL;
    }
    const std::string utf8_path = WCharToUTF8(path);
    const std::string utf8_mode = WCharToUTF8(mode);
    *fp = std::fopen(utf8_path.c_str(), utf8_mode.c_str());
    return *fp ? 0 : errno;
}
