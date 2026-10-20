// Bink video for Paragon: FFmpeg's Bink 1 demuxer and its video and audio decoders (libavformat's
// bink, libavcodec's bink, binkaudio_dct and binkaudio_rdft; LGPL, statically linked from vcpkg,
// whose ffmpeg is built with avcodec and avformat alone). The game's movies (.bik) are read here
// and handed to Rust as RGBA frames and interleaved float samples, each with its time; the player
// (crates/paragon/src/video.rs) does the rest.
#include "daolib_shim.h"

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
#include <cstring>
#include <deque>
#include <memory>
#include <string>
#include <vector>

namespace
{

thread_local std::string lastError;

bool Fail(const std::string &what, int code = 0)
{
    lastError = what;
    if (code < 0)
    {
        char text[AV_ERROR_MAX_STRING_SIZE] = {};
        av_strerror(code, text, sizeof text);
        lastError += std::string(": ") + text;
    }
    return false;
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

uint8_t Clamp(int v)
{
    return static_cast<uint8_t>(v < 0 ? 0 : (v > 255 ? 255 : v));
}

// A planar 4:2:0 frame (with or without alpha) as RGBA: BT.601, in the range the frame says.
void ToRgba(const AVFrame *f, std::vector<uint8_t> &out)
{
    const int w = f->width, h = f->height;
    out.resize(static_cast<size_t>(w) * h * 4);
    const bool full = f->color_range == AVCOL_RANGE_JPEG || f->format == AV_PIX_FMT_YUVJ420P;
    const bool alpha = f->format == AV_PIX_FMT_YUVA420P;
    const bool gray = f->format == AV_PIX_FMT_GRAY8;
    for (int y = 0; y < h; ++y)
    {
        const uint8_t *py = f->data[0] + static_cast<ptrdiff_t>(y) * f->linesize[0];
        const uint8_t *pu = gray ? nullptr : f->data[1] + static_cast<ptrdiff_t>(y / 2) * f->linesize[1];
        const uint8_t *pv = gray ? nullptr : f->data[2] + static_cast<ptrdiff_t>(y / 2) * f->linesize[2];
        const uint8_t *pa = alpha ? f->data[3] + static_cast<ptrdiff_t>(y) * f->linesize[3] : nullptr;
        uint8_t *o = out.data() + static_cast<size_t>(y) * w * 4;
        for (int x = 0; x < w; ++x)
        {
            int c = py[x];
            const int d = gray ? 0 : pu[x / 2] - 128;
            const int e = gray ? 0 : pv[x / 2] - 128;
            int r, g, b;
            if (full)
            {
                r = c + ((91881 * e) >> 16);
                g = c - ((22554 * d + 46802 * e) >> 16);
                b = c + ((116130 * d) >> 16);
            }
            else
            {
                c = ((c - 16) * 76309) >> 16;
                r = c + ((104597 * e) >> 16);
                g = c - ((25675 * d + 53279 * e) >> 16);
                b = c + ((132201 * d) >> 16);
            }
            o[0] = Clamp(r);
            o[1] = Clamp(g);
            o[2] = Clamp(b);
            o[3] = pa ? pa[x] : 255;
            o += 4;
        }
    }
}

// The decoded samples as interleaved floats.
std::vector<float> Interleaved(const AVFrame *f)
{
    const int channels = f->ch_layout.nb_channels;
    const int n = f->nb_samples;
    std::vector<float> out(static_cast<size_t>(n) * channels);
    switch (f->format)
    {
    case AV_SAMPLE_FMT_FLTP:
        for (int c = 0; c < channels; ++c)
        {
            const float *src = reinterpret_cast<const float *>(f->extended_data[c]);
            for (int i = 0; i < n; ++i)
                out[static_cast<size_t>(i) * channels + c] = src[i];
        }
        break;
    case AV_SAMPLE_FMT_FLT:
        std::memcpy(out.data(), f->extended_data[0], out.size() * sizeof(float));
        break;
    case AV_SAMPLE_FMT_S16:
        for (size_t i = 0; i < out.size(); ++i)
            out[i] = reinterpret_cast<const int16_t *>(f->extended_data[0])[i] / 32768.0f;
        break;
    case AV_SAMPLE_FMT_S16P:
        for (int c = 0; c < channels; ++c)
            for (int i = 0; i < n; ++i)
                out[static_cast<size_t>(i) * channels + c] =
                    reinterpret_cast<const int16_t *>(f->extended_data[c])[i] / 32768.0f;
        break;
    default:
        out.clear();
    }
    return out;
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
            return false;
        avcodec_parameters_to_context(out, s->codecpar);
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
        return packet && frame;
    }

    void Drain(AVCodecContext *ctx, bool isVideo)
    {
        while (avcodec_receive_frame(ctx, frame) >= 0)
        {
            Item item;
            if (isVideo)
            {
                item.kind = 1;
                const int64_t pts = frame->best_effort_timestamp;
                item.time = pts == AV_NOPTS_VALUE ? -1.0 : pts * av_q2d(format->streams[videoStream]->time_base);
                ToRgba(frame, item.rgba);
            }
            else
            {
                item.kind = 2;
                item.time = static_cast<double>(audioSamples) / ctx->sample_rate;
                audioSamples += frame->nb_samples;
                item.samples = Interleaved(frame);
            }
            queue.push_back(std::move(item));
            av_frame_unref(frame);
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
            if (flushed)
                return 0;
            const int r = av_read_frame(format, packet);
            if (r < 0)
            {
                flushed = true;
                avcodec_send_packet(video, nullptr);
                Drain(video, true);
                if (audio)
                {
                    avcodec_send_packet(audio, nullptr);
                    Drain(audio, false);
                }
                if (r != AVERROR_EOF && queue.empty())
                {
                    Fail("the movie could not be read", r);
                    return -1;
                }
                continue;
            }
            if (packet->stream_index == videoStream)
            {
                if (avcodec_send_packet(video, packet) >= 0)
                    Drain(video, true);
            }
            else if (audio && packet->stream_index == audioStream)
            {
                if (avcodec_send_packet(audio, packet) >= 0)
                    Drain(audio, false);
            }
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
        return nullptr;
    if (!path)
    {
        unsigned char *buffer = static_cast<unsigned char *>(av_malloc(1 << 16));
        v->io = avio_alloc_context(buffer, 1 << 16, 0, &v->memory, ReadMemory, nullptr, SeekMemory);
        if (!v->io)
            return nullptr;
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
        if (!utf8 || !*utf8)
        {
            Fail("no movie named");
            return nullptr;
        }
        return Opened(std::make_unique<dl_video>(), utf8);
    }

    dl_video *dl_video_open_bytes(const uint8_t *data, size_t len)
    {
        auto v = std::make_unique<dl_video>();
        v->memory.bytes.assign(data, data + len);
        return Opened(std::move(v), nullptr);
    }

    void dl_video_free(dl_video *video)
    {
        delete video;
    }

    int dl_video_info(const dl_video *video, dl_video_info_t *out)
    {
        if (!video || !out)
            return 0;
        out->width = static_cast<uint32_t>(video->video->width);
        out->height = static_cast<uint32_t>(video->video->height);
        const AVRational rate = av_guess_frame_rate(video->format, video->format->streams[video->videoStream], nullptr);
        out->fps = rate.den ? av_q2d(rate) : 0.0;
        out->duration = video->format->duration > 0 ? video->format->duration / static_cast<double>(AV_TIME_BASE) : 0.0;
        out->audio_rate = video->audio ? static_cast<uint32_t>(video->audio->sample_rate) : 0;
        out->audio_channels = video->audio ? static_cast<uint32_t>(video->audio->ch_layout.nb_channels) : 0;
        return 1;
    }

    int dl_video_step(dl_video *video)
    {
        return video ? video->Step() : -1;
    }

    double dl_video_time(const dl_video *video)
    {
        return video->current.time;
    }

    int dl_video_rgba(const dl_video *video, uint8_t *out, size_t capacity)
    {
        const auto &rgba = video->current.rgba;
        if (rgba.empty() || capacity < rgba.size())
            return 0;
        std::memcpy(out, rgba.data(), rgba.size());
        return 1;
    }

    size_t dl_video_audio(const dl_video *video, float *out, size_t capacity)
    {
        const auto &s = video->current.samples;
        if (!out)
            return s.size();
        const size_t n = std::min(capacity, s.size());
        std::memcpy(out, s.data(), n * sizeof(float));
        return n;
    }
}
