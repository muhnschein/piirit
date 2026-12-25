/*
 * Still WebP picture to pixels: phone's Qt has no plugin for it.
 */
#include "recode.h"

#include <limits.h>
#include <string.h>

#include <libavcodec/avcodec.h>
#include <libswscale/swscale.h>

static int draw(const AVFrame *frame, uint8_t *pixels, int32_t stride)
{
    uint8_t *lines[4] = {pixels};
    int strides[4] = {stride};
    int drawn;
    struct SwsContext *scale =
        sws_getContext(frame->width, frame->height, frame->format, frame->width, frame->height,
                       AV_PIX_FMT_BGRA, SWS_BILINEAR | SWS_ACCURATE_RND | SWS_FULL_CHR_H_INT,
                       NULL, NULL, NULL);

    if (!scale) {
        return PIIRIT_FAILED;
    }
    drawn = sws_scale(scale, (const uint8_t *const *)frame->data, frame->linesize, 0,
                      frame->height, lines, strides);
    sws_freeContext(scale);
    return drawn == frame->height ? PIIRIT_OK : PIIRIT_FAILED;
}

int piirit_webp(const uint8_t *data, size_t len, uint8_t *pixels, int32_t width,
                int32_t height, int32_t stride)
{
    int result = PIIRIT_FAILED;
    AVCodecContext *dec;
    AVPacket *packet;
    AVFrame *frame;

    if (len > INT_MAX - AV_INPUT_BUFFER_PADDING_SIZE) {
        return PIIRIT_FAILED;
    }
    av_log_set_level(AV_LOG_QUIET);
    piirit_limit();
    dec = avcodec_alloc_context3(avcodec_find_decoder(AV_CODEC_ID_WEBP));
    packet = av_packet_alloc();
    frame = av_frame_alloc();
    if (dec && packet && frame) {
        /* Limit counts this thread only. */
        dec->thread_count = 1;
        /* Whole blocks, so a little more than the picture. */
        dec->max_pixels = ((int64_t)width + 64) * (height + 64);
        if (avcodec_open2(dec, NULL, NULL) >= 0 && av_new_packet(packet, (int)len) >= 0) {
            memcpy(packet->data, data, len);
            if (avcodec_send_packet(dec, packet) >= 0 && avcodec_receive_frame(dec, frame) >= 0 &&
                frame->width == width && frame->height == height) {
                result = draw(frame, pixels, stride);
            }
        }
    }
    av_frame_free(&frame);
    av_packet_free(&packet);
    avcodec_free_context(&dec);
    if (piirit_opened() < 0) {
        result = PIIRIT_FAILED;
    }
    return result;
}
