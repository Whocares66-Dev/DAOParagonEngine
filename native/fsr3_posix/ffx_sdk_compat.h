// POSIX compatibility shims force-included when compiling AMD FidelityFX-SDK's
// Vulkan backend and FSR 3.1 upscaler sources on non-Windows platforms.
#pragma once

#if !defined(_WIN32)

#include <cerrno>
#include <cmath>
#include <codecvt>
#include <cstdarg>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <cwchar>
#include <locale>
#include <math.h>
#include <string.h>

#ifndef _TRUNCATE
#define _TRUNCATE (static_cast<size_t>(-1))
#endif

// Match sdk/include/FidelityFX/host/ffx_util.h identically (ffx_message.cpp uses FFX_UNUSED
// on the `#else` of `#ifdef _WIN32` without including ffx_util.h).
#ifndef FFX_UNUSED
#define FFX_UNUSED(x) ((void)(x))
#endif

template <typename T, size_t N>
constexpr size_t _countof(const T (&)[N]) noexcept
{
    return N;
}

namespace paragon_ffx_posix
{
template <typename CharT>
inline int copy_s(CharT *dst, size_t dst_count, const CharT *src) noexcept
{
    if (!dst || dst_count == 0)
    {
        return EINVAL;
    }
    if (!src)
    {
        dst[0] = CharT(0);
        return EINVAL;
    }
    size_t i = 0;
    while (i + 1 < dst_count && src[i] != CharT(0))
    {
        dst[i] = src[i];
        ++i;
    }
    dst[i] = CharT(0);
    return (src[i] == CharT(0)) ? 0 : ERANGE;
}

inline int vformat_s(char *dst, size_t dst_size, const char *fmt, va_list args) noexcept
{
    if (!dst || dst_size == 0 || !fmt)
    {
        return -1;
    }
    const int n = std::vsnprintf(dst, dst_size, fmt, args);
    if (n < 0 || static_cast<size_t>(n) >= dst_size)
    {
        dst[0] = '\0';
        return -1;
    }
    return n;
}

inline size_t encode_utf8(uint32_t cp, char out[4]) noexcept
{
    if (cp < 0x80)
    {
        out[0] = static_cast<char>(cp);
        return 1;
    }
    if (cp < 0x800)
    {
        out[0] = static_cast<char>(0xC0 | (cp >> 6));
        out[1] = static_cast<char>(0x80 | (cp & 0x3F));
        return 2;
    }
    if (cp < 0x10000)
    {
        out[0] = static_cast<char>(0xE0 | (cp >> 12));
        out[1] = static_cast<char>(0x80 | ((cp >> 6) & 0x3F));
        out[2] = static_cast<char>(0x80 | (cp & 0x3F));
        return 3;
    }
    if (cp <= 0x10FFFF)
    {
        out[0] = static_cast<char>(0xF0 | (cp >> 18));
        out[1] = static_cast<char>(0x80 | ((cp >> 12) & 0x3F));
        out[2] = static_cast<char>(0x80 | ((cp >> 6) & 0x3F));
        out[3] = static_cast<char>(0x80 | (cp & 0x3F));
        return 4;
    }
    out[0] = '?';
    return 1;
}
} // namespace paragon_ffx_posix

inline int strcpy_s(char *dst, size_t dst_size, const char *src) noexcept
{
    return paragon_ffx_posix::copy_s(dst, dst_size, src);
}

template <size_t N>
inline int strcpy_s(char (&dst)[N], const char *src) noexcept
{
    return paragon_ffx_posix::copy_s(dst, N, src);
}

inline int wcscpy_s(wchar_t *dst, size_t dst_count, const wchar_t *src) noexcept
{
    return paragon_ffx_posix::copy_s(dst, dst_count, src);
}

template <size_t N>
inline int wcscpy_s(wchar_t (&dst)[N], const wchar_t *src) noexcept
{
    return paragon_ffx_posix::copy_s(dst, N, src);
}

inline int sprintf_s(char *dst, size_t dst_size, const char *fmt, ...) noexcept
{
    va_list args;
    va_start(args, fmt);
    const int n = paragon_ffx_posix::vformat_s(dst, dst_size, fmt, args);
    va_end(args);
    return n;
}

template <size_t N>
inline int sprintf_s(char (&dst)[N], const char *fmt, ...) noexcept
{
    va_list args;
    va_start(args, fmt);
    const int n = paragon_ffx_posix::vformat_s(dst, N, fmt, args);
    va_end(args);
    return n;
}

inline int wcstombs_s(size_t *out_converted, char *dst, size_t dst_size, const wchar_t *src, size_t max_count) noexcept
{
    if (out_converted)
    {
        *out_converted = 0;
    }
    if (!src)
    {
        if (dst && dst_size > 0)
        {
            dst[0] = '\0';
        }
        return EINVAL;
    }
    if (!dst)
    {
        if (dst_size != 0)
        {
            return EINVAL;
        }
        size_t needed = 0;
        char scratch[4];
        for (size_t i = 0; src[i] != L'\0'; ++i)
        {
            needed += paragon_ffx_posix::encode_utf8(static_cast<uint32_t>(src[i]), scratch);
        }
        if (out_converted)
        {
            *out_converted = needed + 1;
        }
        return 0;
    }
    if (dst_size == 0)
    {
        return EINVAL;
    }

    const size_t limit = (max_count == _TRUNCATE || max_count >= dst_size) ? (dst_size - 1) : max_count;
    size_t out_pos = 0;
    for (size_t i = 0; src[i] != L'\0'; ++i)
    {
        char buf[4];
        const size_t n = paragon_ffx_posix::encode_utf8(static_cast<uint32_t>(src[i]), buf);
        if (out_pos + n > limit)
        {
            dst[out_pos] = '\0';
            if (out_converted)
            {
                *out_converted = out_pos + 1;
            }
            return (max_count == _TRUNCATE) ? 0 : ERANGE;
        }
        for (size_t b = 0; b < n; ++b)
        {
            dst[out_pos++] = buf[b];
        }
    }
    dst[out_pos] = '\0';
    if (out_converted)
    {
        *out_converted = out_pos + 1;
    }
    return 0;
}

#endif
