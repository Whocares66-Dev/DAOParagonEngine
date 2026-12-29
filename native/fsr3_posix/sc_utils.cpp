// POSIX replacement for FidelityFX-SDK's ffx_shader_compiler/src/utils.cpp + main() entry point.
#include "utils.h"

#include <cstdint>
#include <string>
#include <vector>

std::string WCharToUTF8(const std::wstring &wstr)
{
    std::string out;
    out.reserve(wstr.size());
    for (wchar_t wc : wstr)
    {
        const uint32_t cp = static_cast<uint32_t>(wc);
        if (cp < 0x80)
        {
            out.push_back(static_cast<char>(cp));
        }
        else if (cp < 0x800)
        {
            out.push_back(static_cast<char>(0xC0 | (cp >> 6)));
            out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
        }
        else if (cp < 0x10000)
        {
            out.push_back(static_cast<char>(0xE0 | (cp >> 12)));
            out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
            out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
        }
        else if (cp <= 0x10FFFF)
        {
            out.push_back(static_cast<char>(0xF0 | (cp >> 18)));
            out.push_back(static_cast<char>(0x80 | ((cp >> 12) & 0x3F)));
            out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
            out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
        }
    }
    return out;
}

std::wstring UTF8ToWChar(const std::string &str)
{
    std::wstring out;
    out.reserve(str.size());
    size_t i = 0;
    const size_t n = str.size();
    while (i < n)
    {
        const uint8_t b0 = static_cast<uint8_t>(str[i]);
        if (b0 < 0x80)
        {
            out.push_back(static_cast<wchar_t>(b0));
            i += 1;
        }
        else if ((b0 & 0xE0) == 0xC0 && i + 1 < n)
        {
            const uint32_t cp = ((b0 & 0x1Fu) << 6) | (static_cast<uint8_t>(str[i + 1]) & 0x3Fu);
            out.push_back(static_cast<wchar_t>(cp));
            i += 2;
        }
        else if ((b0 & 0xF0) == 0xE0 && i + 2 < n)
        {
            const uint32_t cp = ((b0 & 0x0Fu) << 12) | ((static_cast<uint8_t>(str[i + 1]) & 0x3Fu) << 6) |
                                (static_cast<uint8_t>(str[i + 2]) & 0x3Fu);
            out.push_back(static_cast<wchar_t>(cp));
            i += 3;
        }
        else if ((b0 & 0xF8) == 0xF0 && i + 3 < n)
        {
            const uint32_t cp = ((b0 & 0x07u) << 18) | ((static_cast<uint8_t>(str[i + 1]) & 0x3Fu) << 12) |
                                ((static_cast<uint8_t>(str[i + 2]) & 0x3Fu) << 6) |
                                (static_cast<uint8_t>(str[i + 3]) & 0x3Fu);
            out.push_back(static_cast<wchar_t>(cp));
            i += 4;
        }
        else
        {
            out.push_back(static_cast<wchar_t>(b0));
            i += 1;
        }
    }
    return out;
}

extern int wmain(int argc, wchar_t **argv);

int main(int argc, char **argv)
{
    std::vector<std::wstring> owned;
    owned.reserve(static_cast<size_t>(argc));
    for (int i = 0; i < argc; ++i)
    {
        owned.push_back(UTF8ToWChar(argv[i] ? argv[i] : ""));
    }
    std::vector<wchar_t *> wargv;
    wargv.reserve(static_cast<size_t>(argc) + 1);
    for (auto &arg : owned)
    {
        wargv.push_back(arg.data());
    }
    wargv.push_back(nullptr);
    return wmain(argc, wargv.data());
}
