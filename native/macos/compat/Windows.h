// Minimal POSIX compatibility shim for DAOLib's core on macOS/Unix.
// Covers the three Win32 APIs used by dao/core (Erf.cpp, ReadAt.cpp, Install.cpp):
//   - CreateFileW / CloseHandle / GetLastError  -> open(2) / close(2) / errno
//   - ReadFile with OVERLAPPED offset           -> pread(2)
//   - RegGetValueW                              -> ERROR_FILE_NOT_FOUND (falls back to install talktables)
#pragma once

#include <cerrno>
#include <cstdint>
#include <fcntl.h>
#include <unistd.h>

using HANDLE = void *;
using DWORD = uint32_t;
using LPDWORD = DWORD *;
using BOOL = int;
using LSTATUS = int32_t;
using HKEY = void *;
using PVOID = void *;
using LPVOID = void *;
using LPCVOID = const void *;

inline HANDLE const INVALID_HANDLE_VALUE = reinterpret_cast<HANDLE>(static_cast<intptr_t>(-1));
inline constexpr BOOL FALSE = 0;
inline constexpr BOOL TRUE = 1;

inline constexpr DWORD GENERIC_READ = 0x80000000U;
inline constexpr DWORD FILE_SHARE_READ = 0x00000001U;
inline constexpr DWORD FILE_SHARE_WRITE = 0x00000002U;
inline constexpr DWORD FILE_SHARE_DELETE = 0x00000004U;
inline constexpr DWORD OPEN_EXISTING = 3U;
inline constexpr DWORD FILE_ATTRIBUTE_NORMAL = 0x00000080U;

inline constexpr DWORD ERROR_SUCCESS = 0U;
inline constexpr DWORD ERROR_FILE_NOT_FOUND = 2U;
inline constexpr DWORD ERROR_IO_PENDING = 997U;

inline constexpr DWORD RRF_RT_REG_SZ = 0x00000002U;
inline constexpr DWORD RRF_SUBKEY_WOW6432KEY = 0x00010000U;
#define HKEY_LOCAL_MACHINE (reinterpret_cast<HKEY>(static_cast<uintptr_t>(0x80000002U)))

struct OVERLAPPED
{
    uintptr_t Internal = 0;
    uintptr_t InternalHigh = 0;
    DWORD Offset = 0;
    DWORD OffsetHigh = 0;
    HANDLE hEvent = 0;
};

inline DWORD GetLastError()
{
    return static_cast<DWORD>(errno);
}

inline HANDLE CreateFileW(const char *path, DWORD, DWORD, void *, DWORD, DWORD, HANDLE)
{
    if (!path)
    {
        errno = EINVAL;
        return INVALID_HANDLE_VALUE;
    }
    int fd;
    do
    {
        fd = ::open(path, O_RDONLY);
    } while (fd < 0 && errno == EINTR);
    return fd < 0 ? INVALID_HANDLE_VALUE : reinterpret_cast<HANDLE>(static_cast<intptr_t>(fd));
}

inline BOOL CloseHandle(HANDLE handle)
{
    if (handle == INVALID_HANDLE_VALUE)
        return FALSE;
    return ::close(static_cast<int>(reinterpret_cast<intptr_t>(handle))) == 0 ? TRUE : FALSE;
}

inline BOOL ReadFile(HANDLE handle, void *buffer, DWORD bytes, LPDWORD read, OVERLAPPED *overlapped)
{
    if (handle == INVALID_HANDLE_VALUE || !buffer || !read)
    {
        errno = EINVAL;
        return FALSE;
    }
    const int fd = static_cast<int>(reinterpret_cast<intptr_t>(handle));
    if (!overlapped)
    {
        ssize_t n;
        do
        {
            n = ::read(fd, buffer, bytes);
        } while (n < 0 && errno == EINTR);
        if (n < 0)
        {
            *read = 0;
            return FALSE;
        }
        *read = static_cast<DWORD>(n);
        return TRUE;
    }
    const uint64_t offset = (static_cast<uint64_t>(overlapped->OffsetHigh) << 32) | overlapped->Offset;
    DWORD total = 0;
    auto *dst = static_cast<uint8_t *>(buffer);
    while (total < bytes)
    {
        ssize_t n;
        do
        {
            n = ::pread(fd, dst + total, bytes - total, static_cast<off_t>(offset + total));
        } while (n < 0 && errno == EINTR);
        if (n < 0)
        {
            *read = total;
            return FALSE;
        }
        if (n == 0)
            break;
        total += static_cast<DWORD>(n);
    }
    *read = total;
    return TRUE;
}

inline BOOL GetOverlappedResult(HANDLE, OVERLAPPED *, LPDWORD, BOOL)
{
    return FALSE;
}

inline LSTATUS RegGetValueW(HKEY, const wchar_t *, const wchar_t *, DWORD, LPDWORD, PVOID, LPDWORD)
{
    return static_cast<LSTATUS>(ERROR_FILE_NOT_FOUND);
}
