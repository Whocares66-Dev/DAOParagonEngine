// Bink video for Paragon: FFmpeg's Bink 1 demuxer and its video and audio decoders (libavformat's
// bink, libavcodec's bink, binkaudio_dct and binkaudio_rdft; LGPL, statically linked from vcpkg,
// whose ffmpeg is built with avcodec and avformat alone). The game's movies (.bik) are read here
// and handed to Rust as RGBA frames and interleaved float samples, each with its time; the player
// (crates/paragon/src/video.rs) does the rest.
#include "paragon_native.h"

extern "C"
{
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/channel_layout.h>
#include <libavutil/error.h>
#include <libavutil/log.h>
#include <libavutil/mem.h>
}

#include <algorithm>
#include <cmath>
#include <cstring>
#include <deque>
#include <exception>
#include <memory>
#include <string>
#include <type_traits>
#include <vector>

namespace
{

thread_local std::string lastError;

bool Fail(const std::string &what, int code = 0) noexcept
{
    try
    {
        lastError = what;
        if (code < 0)
        {
            char text[AV_ERROR_MAX_STRING_SIZE] = {};
            av_strerror(code, text, sizeof text);
            lastError += std::string(": ") + text;
        }
    }
    catch (...)
    {
    }
    return false;
}

template <class F, class R = std::invoke_result_t<F>>
    requires(!std::is_void_v<R>)
R VideoGuard(F &&body, R fallback = R{}) noexcept
{
    try
    {
        return body();
    }
    catch (const std::exception &e)
    {
        Fail(e.what());
    }
    catch (...)
    {
        Fail("an unknown C++ exception");
    }
    return fallback;
}

template <class F>
    requires std::is_void_v<std::invoke_result_t<F>>
void VideoGuard(F &&body) noexcept
{
    try
    {
        body();
    }
    catch (const std::exception &e)
    {
        Fail(e.what());
    }
    catch (...)
    {
        Fail("an unknown C++ exception");
    }
}

// A memory source for avformat.
struct Memory
{
    std::vector<uint8_t> bytes;
    size_t at = 0;
};

int ReadMemory(void *opaque, uint8_t *buffer, int size)
{
    auto *memory = static_cast<Memory *>(opaque);
    const size_t left = memory->bytes.size() - memory->at;
    if (left == 0)
        return AVERROR_EOF;
    const size_t n = std::min(left, static_cast<size_t>(size));
    std::memcpy(buffer, memory->bytes.data() + memory->at, n);
    memory->at += n;
    return static_cast<int>(n);
}

int64_t SeekMemory(void *opaque, int64_t offset, int whence)
{
    auto *memory = static_cast<Memory *>(opaque);
    const int64_t size = static_cast<int64_t>(memory->bytes.size());
    if (whence == AVSEEK_SIZE)
        return size;
    int64_t to;
    switch (whence & ~AVSEEK_FORCE)
    {
    case SEEK_SET:
        to = offset;
        break;
    case SEEK_CUR:
        to = static_cast<int64_t>(memory->at) + offset;
        break;
    case SEEK_END:
        to = size + offset;
        break;
    default:
        return -1;
    }
    if (to < 0 || to > size)
        return -1;
    memory->at = static_cast<size_t>(to);
    return to;
}

struct Item
{
    int kind = 0; // 1 video, 2 audio
    double time = 0;
    std::vector<uint8_t> rgba;
    std::vector<float> samples;
};

// One output channel of binkAlpha.psh / binkNoAlpha.psh (shaders.erf; `fxc /dumpbin`: ps_2_0, `dp4 c, (Y, cR, cB, 1)` with the
// rows c1, c2 and c3 the listing defines), and the 8-bit back buffer's clamp and round of what the pixel shader writes.
inline uint8_t Channel(float y, float cr, float cb, float kY, float kCr, float kCb, float k1)
{
    float v = kY * y + kCr * cr + kCb * cb + k1;
    v = v < 0.0f ? 0.0f : (v > 1.0f ? 1.0f : v);
    return static_cast<uint8_t>(v * 255.0f + 0.5f);
}

// DrawFrame (0x004D6C50) samples the half-size planes bilinearly with clamped edges.
// At luma pixel x the chroma coordinate is x/2 - 0.25. Between samples a and b,
// the odd pixel is a quarter of the way across, the next even pixel three quarters.
// Keep the horizontal results in floats so the vertical pass has no extra rounding.
void ChromaRow(const uint8_t *row, int width, float *out)
{
    float a = row[0] / 255.0f;
    out[0] = a;
    for (int x = 2; x < width; x += 2)
    {
        const float b = row[x / 2] / 255.0f;
        out[x - 1] = a * 0.75f + b * 0.25f;
        out[x] = a * 0.25f + b * 0.75f;
        a = b;
    }
    if (width % 2 == 0)
        out[width - 1] = a;
}

bool SupportedPixelFormat(int fmt)
{
    return fmt == AV_PIX_FMT_YUV420P || fmt == AV_PIX_FMT_YUVJ420P || fmt == AV_PIX_FMT_YUVA420P ||
           fmt == AV_PIX_FMT_GRAY8;
}

// A planar 4:2:0 frame (with or without alpha) or 8-bit grayscale frame as RGBA, as the game's Bink pixel shaders make
// it (binkAlpha.psh, binkNoAlpha.psh): the one matrix and offsets their listings define whatever range the frame says,
// the chroma read bilinearly, and the alpha the alpha plane's (at the draw alpha of 1.0 `MoviePlayerInternal::Draw`
// gives), 1 where there is none. Returns false and records an error for unsupported formats or missing planes.
bool ToRgba(const AVFrame *f, std::vector<uint8_t> &out)
{
    if (!f || f->width <= 0 || f->height <= 0)
        return Fail("invalid video frame dimensions");
    if (!SupportedPixelFormat(f->format))
        return Fail("unsupported video pixel format");
    const bool alpha = f->format == AV_PIX_FMT_YUVA420P;
    const bool gray = f->format == AV_PIX_FMT_GRAY8;
    if (!f->data[0] || (!gray && (!f->data[1] || !f->data[2])) || (alpha && !f->data[3]))
        return Fail("video frame is missing required image planes");
    const int w = f->width, h = f->height;
    out.resize(static_cast<size_t>(w) * h * 4);
    // Only two chroma rows contribute at a time. Each row is expanded once for
    // all four luma rows that sample it. Grayscale keeps both rows neutral.
    std::vector<float> rows(static_cast<size_t>(w) * 4, 128.0f / 255.0f);
    auto load = [&](int index) {
        float *line = rows.data() + static_cast<size_t>(index % 2) * w * 2;
        if (!gray)
        {
            ChromaRow(f->data[1] + static_cast<ptrdiff_t>(index) * f->linesize[1], w, line);
            ChromaRow(f->data[2] + static_cast<ptrdiff_t>(index) * f->linesize[2], w, line + w);
        }
        return line;
    };
    const float *bottom = load(0);
    const float *top = bottom;
    for (int y = 0; y < h; ++y)
    {
        if (y % 2)
        {
            top = bottom;
            if (y + 1 < h)
                bottom = load(y / 2 + 1);
        }
        const float t = y % 2 ? 0.25f : 0.75f;
        const uint8_t *py = f->data[0] + static_cast<ptrdiff_t>(y) * f->linesize[0];
        const uint8_t *pa = alpha ? f->data[3] + static_cast<ptrdiff_t>(y) * f->linesize[3] : nullptr;
        uint8_t *o = out.data() + static_cast<size_t>(y) * w * 4;
        for (int x = 0; x < w; ++x)
        {
            const float lum = static_cast<float>(py[x]) / 255.0f;
            // The shader's cR (sampler 1) is the frame's V plane and its cB (sampler 2) the U plane.
            const float cr = top[w + x] * (1.0f - t) + bottom[w + x] * t;
            const float cb = top[x] * (1.0f - t) + bottom[x] * t;
            o[0] = Channel(lum, cr, cb, 1.16412354f, 1.59579468f, 0.0f, -0.87065506f);
            o[1] = Channel(lum, cr, cb, 1.16412354f, -0.813476562f, -0.391448975f, 0.529705048f);
            o[2] = Channel(lum, cr, cb, 1.16412354f, 0.0f, 2.01782227f, -1.08166885f);
            o[3] = pa ? pa[x] : 255;
            o += 4;
        }
    }
    return true;
}

// The decoded samples as interleaved floats. Returns false and records an error for invalid parameters or formats.
bool Interleaved(const AVFrame *f, std::vector<float> &out)
{
    const int channels = f->ch_layout.nb_channels;
    const int n = f->nb_samples;
    if (channels <= 0 || n <= 0)
        return Fail("invalid audio frame dimensions");
    if (!f->extended_data)
        return Fail("audio frame is missing sample buffers");
    out.resize(static_cast<size_t>(n) * static_cast<size_t>(channels));
    switch (f->format)
    {
    case AV_SAMPLE_FMT_FLTP:
        for (int c = 0; c < channels; ++c)
        {
            if (!f->extended_data[c])
                return Fail("audio frame is missing channel plane");
            const float *src = reinterpret_cast<const float *>(f->extended_data[c]);
            for (int i = 0; i < n; ++i)
                out[static_cast<size_t>(i) * static_cast<size_t>(channels) + static_cast<size_t>(c)] = src[i];
        }
        return true;
    case AV_SAMPLE_FMT_FLT:
        if (!f->extended_data[0])
            return Fail("audio frame is missing sample buffer");
        std::memcpy(out.data(), f->extended_data[0], out.size() * sizeof(float));
        return true;
    case AV_SAMPLE_FMT_S16:
        if (!f->extended_data[0])
            return Fail("audio frame is missing sample buffer");
        for (size_t i = 0; i < out.size(); ++i)
            out[i] = reinterpret_cast<const int16_t *>(f->extended_data[0])[i] / 32768.0f;
        return true;
    case AV_SAMPLE_FMT_S16P:
        for (int c = 0; c < channels; ++c)
        {
            if (!f->extended_data[c])
                return Fail("audio frame is missing channel plane");
            const int16_t *src = reinterpret_cast<const int16_t *>(f->extended_data[c]);
            for (int i = 0; i < n; ++i)
                out[static_cast<size_t>(i) * static_cast<size_t>(channels) + static_cast<size_t>(c)] =
                    src[i] / 32768.0f;
        }
        return true;
    default:
        out.clear();
        return Fail("unsupported audio sample format");
    }
}

} // namespace

struct dl_video
{
    Memory memory;
    AVFormatContext *format = nullptr;
    AVIOContext *io = nullptr;
    AVCodecContext *video = nullptr;
    AVCodecContext *audio = nullptr;
    int videoStream = -1;
    int audioStream = -1;
    AVPacket *packet = nullptr;
    AVFrame *frame = nullptr;
    std::deque<Item> queue;
    Item current;
    int64_t audioSamples = 0; // frames of audio produced so far, for the audio's clock
    bool flushed = false;
    bool hasTerminalError = false;
    std::string terminalError;

    void RecordError(const std::string &what, int code = 0)
    {
        if (!hasTerminalError)
        {
            Fail(what, code);
            hasTerminalError = true;
            terminalError = lastError;
        }
    }

    ~dl_video()
    {
        avcodec_free_context(&video);
        avcodec_free_context(&audio);
        avformat_close_input(&format);
        if (io)
        {
            av_freep(&io->buffer);
            avio_context_free(&io);
        }
        av_packet_free(&packet);
        av_frame_free(&frame);
    }

    bool OpenDecoder(int stream, AVCodecContext *&out)
    {
        const AVStream *s = format->streams[stream];
        const AVCodec *codec = avcodec_find_decoder(s->codecpar->codec_id);
        if (!codec)
            return Fail("no decoder for the stream");
        out = avcodec_alloc_context3(codec);
        if (!out)
            return Fail("cannot allocate decoder context");
        const int copy = avcodec_parameters_to_context(out, s->codecpar);
        if (copy < 0)
            return Fail("cannot copy decoder parameters", copy);
        const int r = avcodec_open2(out, codec, nullptr);
        return r < 0 ? Fail("cannot open the decoder", r) : true;
    }

    bool Setup()
    {
        const int r = avformat_find_stream_info(format, nullptr);
        if (r < 0)
            return Fail("not a readable movie", r);
        videoStream = av_find_best_stream(format, AVMEDIA_TYPE_VIDEO, -1, -1, nullptr, 0);
        if (videoStream < 0)
            return Fail("the movie has no video");
        if (!OpenDecoder(videoStream, video))
            return false;
        if (video->pix_fmt != AV_PIX_FMT_NONE && !SupportedPixelFormat(video->pix_fmt))
            return Fail("unsupported video pixel format");
        audioStream = av_find_best_stream(format, AVMEDIA_TYPE_AUDIO, -1, -1, nullptr, 0);
        if (audioStream >= 0 && !OpenDecoder(audioStream, audio))
        {
            // A movie whose sound cannot be decoded is still shown.
            audioStream = -1;
            avcodec_free_context(&audio);
        }
        for (unsigned i = 0; i < format->nb_streams; ++i)
            if (static_cast<int>(i) != videoStream && static_cast<int>(i) != audioStream)
                format->streams[i]->discard = AVDISCARD_ALL;
        packet = av_packet_alloc();
        frame = av_frame_alloc();
        if (!packet || !frame)
            return Fail("cannot allocate movie packet or frame");
        return true;
    }

    bool Drain(AVCodecContext *ctx, bool isVideo)
    {
        for (;;)
        {
            const int r = avcodec_receive_frame(ctx, frame);
            if (r == AVERROR(EAGAIN) || r == AVERROR_EOF)
                return true;
            if (r < 0)
            {
                RecordError(isVideo ? "video decoding failed" : "audio decoding failed", r);
                return false;
            }
            Item item;
            if (isVideo)
            {
                item.kind = 1;
                const int64_t pts = frame->best_effort_timestamp;
                item.time = pts == AV_NOPTS_VALUE ? -1.0 : pts * av_q2d(format->streams[videoStream]->time_base);
                if (!ToRgba(frame, item.rgba))
                {
                    RecordError(lastError);
                    av_frame_unref(frame);
                    return false;
                }
            }
            else
            {
                const int rate = frame->sample_rate > 0 ? frame->sample_rate : ctx->sample_rate;
                if (rate <= 0 || frame->ch_layout.nb_channels <= 0 || frame->nb_samples <= 0)
                {
                    RecordError("invalid audio frame parameters");
                    av_frame_unref(frame);
                    return false;
                }
                item.kind = 2;
                item.time = static_cast<double>(audioSamples) / static_cast<double>(rate);
                audioSamples += frame->nb_samples;
                if (!Interleaved(frame, item.samples))
                {
                    RecordError(lastError);
                    av_frame_unref(frame);
                    return false;
                }
            }
            queue.push_back(std::move(item));
            av_frame_unref(frame);
        }
    }

    bool SendAndDrain(AVCodecContext *ctx, const AVPacket *pkt, bool isVideo)
    {
        for (;;)
        {
            const int sent = avcodec_send_packet(ctx, pkt);
            if (sent == 0)
                return Drain(ctx, isVideo);
            if (sent == AVERROR(EAGAIN))
            {
                const size_t before = queue.size();
                if (!Drain(ctx, isVideo))
                    return false;
                if (queue.size() == before)
                {
                    RecordError(isVideo ? "video decoder stalled" : "audio decoder stalled", sent);
                    return false;
                }
                continue;
            }
            if (sent == AVERROR_EOF && pkt == nullptr)
                return Drain(ctx, isVideo);
            RecordError(isVideo ? "video decoder rejected packet" : "audio decoder rejected packet", sent);
            return false;
        }
    }

    // 0 the end, 1 a frame, 2 audio, -1 failure.
    int Step()
    {
        for (;;)
        {
            if (!queue.empty())
            {
                current = std::move(queue.front());
                queue.pop_front();
                return current.kind;
            }
            if (hasTerminalError)
            {
                lastError = terminalError;
                return -1;
            }
            if (flushed)
                return 0;
            const int r = av_read_frame(format, packet);
            if (r < 0)
            {
                flushed = true;
                if (r != AVERROR_EOF)
                    RecordError("the movie could not be read", r);
                SendAndDrain(video, nullptr, true);
                if (audio)
                    SendAndDrain(audio, nullptr, false);
                continue;
            }
            if (packet->stream_index == videoStream)
                SendAndDrain(video, packet, true);
            else if (audio && packet->stream_index == audioStream)
                SendAndDrain(audio, packet, false);
            av_packet_unref(packet);
        }
    }
};

namespace
{

dl_video *Opened(std::unique_ptr<dl_video> v, const char *path)
{
    av_log_set_level(AV_LOG_ERROR);
    v->format = avformat_alloc_context();
    if (!v->format)
    {
        Fail("cannot allocate movie format context");
        return nullptr;
    }
    if (!path)
    {
        unsigned char *buffer = static_cast<unsigned char *>(av_malloc(1 << 16));
        if (!buffer)
        {
            Fail("cannot allocate movie I/O buffer");
            return nullptr;
        }
        v->io = avio_alloc_context(buffer, 1 << 16, 0, &v->memory, ReadMemory, nullptr, SeekMemory);
        if (!v->io)
        {
            av_freep(&buffer);
            Fail("cannot allocate movie I/O context");
            return nullptr;
        }
        v->format->pb = v->io;
    }
    const int r = avformat_open_input(&v->format, path, nullptr, nullptr);
    if (r < 0)
    {
        Fail("cannot open the movie", r);
        return nullptr;
    }
    return v->Setup() ? v.release() : nullptr;
}

} // namespace

extern "C"
{

    const char *dl_video_last_error(void)
    {
        return lastError.c_str();
    }

    dl_video *dl_video_open_path(const char *utf8)
    {
        return VideoGuard(
            [&]() -> dl_video * {
                if (!utf8 || !*utf8)
                {
                    Fail("no movie named");
                    return nullptr;
                }
                return Opened(std::make_unique<dl_video>(), utf8);
            },
            static_cast<dl_video *>(nullptr));
    }

    dl_video *dl_video_open_bytes(const uint8_t *data, size_t len)
    {
        return VideoGuard(
            [&]() -> dl_video * {
                if (len > 0 && !data)
                {
                    Fail("null movie data");
                    return nullptr;
                }
                auto v = std::make_unique<dl_video>();
                if (len > 0)
                    v->memory.bytes.assign(data, data + len);
                return Opened(std::move(v), nullptr);
            },
            static_cast<dl_video *>(nullptr));
    }

    void dl_video_free(dl_video *video)
    {
        VideoGuard([&] { delete video; });
    }

    int dl_video_info(const dl_video *video, dl_video_info_t *out)
    {
        return VideoGuard(
            [&]() -> int {
                if (!video || !video->video || !video->format || !out)
                    return 0;
                out->width = video->video->width > 0 ? static_cast<uint32_t>(video->video->width) : 0;
                out->height = video->video->height > 0 ? static_cast<uint32_t>(video->video->height) : 0;
                const AVRational rate =
                    av_guess_frame_rate(video->format, video->format->streams[video->videoStream], nullptr);
                out->fps = rate.den ? av_q2d(rate) : 0.0;
                out->duration =
                    video->format->duration > 0 ? video->format->duration / static_cast<double>(AV_TIME_BASE) : 0.0;
                out->audio_rate = (video->audio && video->audio->sample_rate > 0)
                                      ? static_cast<uint32_t>(video->audio->sample_rate)
                                      : 0;
                out->audio_channels = (video->audio && video->audio->ch_layout.nb_channels > 0)
                                          ? static_cast<uint32_t>(video->audio->ch_layout.nb_channels)
                                          : 0;
                return 1;
            },
            0);
    }

    int dl_video_step(dl_video *video)
    {
        return VideoGuard(
            [&]() -> int {
                if (!video)
                {
                    Fail("null video handle");
                    return -1;
                }
                return video->Step();
            },
            -1);
    }

    double dl_video_time(const dl_video *video)
    {
        return VideoGuard([&]() -> double { return video ? video->current.time : -1.0; }, -1.0);
    }

    int dl_video_rgba(const dl_video *video, uint8_t *out, size_t capacity)
    {
        return VideoGuard(
            [&]() -> int {
                if (!video || !out)
                    return 0;
                const auto &rgba = video->current.rgba;
                if (rgba.empty() || capacity < rgba.size())
                    return 0;
                std::memcpy(out, rgba.data(), rgba.size());
                return 1;
            },
            0);
    }

    size_t dl_video_audio(const dl_video *video, float *out, size_t capacity)
    {
        return VideoGuard(
            [&]() -> size_t {
                if (!video)
                    return 0;
                const auto &s = video->current.samples;
                if (!out)
                    return s.size();
                const size_t n = std::min(capacity, s.size());
                if (n > 0)
                    std::memcpy(out, s.data(), n * sizeof(float));
                return n;
            },
            size_t{0});
    }
}
