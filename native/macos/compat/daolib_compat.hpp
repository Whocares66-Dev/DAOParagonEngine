// Apple libc++ C++20/17 gaps needed by DAOLib's core:
//   - floating-point std::from_chars (float, double)
//   - std::jthread (auto-joining wrapper around std::thread)
//   - std::execution::par + std::sort(std::execution::par, ...)
#pragma once

#include <algorithm>
#include <cerrno>
#include <charconv>
#include <cstdlib>
#include <cstring>
#include <string>
#include <thread>

namespace std
{

inline from_chars_result from_chars(const char *first, const char *last, double &value,
                                    chars_format = chars_format::general) noexcept
{
    if (!first || first >= last)
        return {first, errc::invalid_argument};
    // Reject leading whitespace (std::from_chars does not skip whitespace, unlike strtod).
    const unsigned char c0 = static_cast<unsigned char>(*first);
    if (c0 == ' ' || c0 == '\t' || c0 == '\n' || c0 == '\r' || c0 == '\v' || c0 == '\f' || c0 == '+')
        return {first, errc::invalid_argument};

    const size_t len = static_cast<size_t>(last - first);
    char stack_buf[128];
    string heap_buf;
    const char *src = stack_buf;
    if (len < sizeof(stack_buf))
    {
        memcpy(stack_buf, first, len);
        stack_buf[len] = '\0';
    }
    else
    {
        heap_buf.assign(first, len);
        src = heap_buf.c_str();
    }

    char *end = nullptr;
    errno = 0;
    const double parsed = strtod(src, &end);
    if (end == src)
        return {first, errc::invalid_argument};
    const char *ptr = first + (end - src);
    if (errno == ERANGE)
        return {ptr, errc::result_out_of_range};
    value = parsed;
    return {ptr, errc{}};
}

inline from_chars_result from_chars(const char *first, const char *last, float &value,
                                    chars_format fmt = chars_format::general) noexcept
{
    double tmp = 0.0;
    const auto res = from_chars(first, last, tmp, fmt);
    if (res.ec == errc{})
        value = static_cast<float>(tmp);
    return res;
}

#ifndef __cpp_lib_jthread
class jthread : public thread
{
public:
    using thread::thread;
    jthread() noexcept = default;
    jthread(jthread &&) noexcept = default;
    jthread &operator=(jthread &&other) noexcept
    {
        if (joinable())
            join();
        thread::operator=(std::move(other));
        return *this;
    }
    ~jthread()
    {
        if (joinable())
            join();
    }
};
#endif

#ifndef __cpp_lib_execution
#ifdef _LIBCPP_BEGIN_NAMESPACE_STD
} // namespace std
_LIBCPP_BEGIN_NAMESPACE_STD
#endif
namespace execution
{
struct parallel_policy
{
};
inline constexpr parallel_policy par{};
} // namespace execution

template <class RandomIt, class Compare>
inline void sort(execution::parallel_policy, RandomIt first, RandomIt last, Compare comp)
{
    std::sort(first, last, comp);
}

template <class RandomIt>
inline void sort(execution::parallel_policy, RandomIt first, RandomIt last)
{
    std::sort(first, last);
}
#ifdef _LIBCPP_END_NAMESPACE_STD
_LIBCPP_END_NAMESPACE_STD
namespace std
{
#endif
#endif

} // namespace std
