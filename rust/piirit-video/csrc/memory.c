/*
 * FFmpeg's allocator (MALLOC_PREFIX, build.rs): libc's, plus a limit on what
 * one thread may hold while it reads a file someone sent.
 *
 * Why: opening MP4 fills an index as long as header says, 24 bytes a sample, for
 * each track, whatever the file weighs. av_max_alloc bounds one allocation, not
 * their sum, and decoder's frames too.
 */
#include "recode.h"

#include <malloc.h>
#include <stdlib.h>

#include <libavformat/avformat.h>

/* Up to 80 bytes a sample at the peak: about 6 hours of 60 pictures a second with
 * sound, 12 of sound alone. */
#define MOST_HELD ((size_t)128 << 20)

static _Thread_local struct {
    int on;
    int refused;
    size_t held;
} reading;

/* Room for `size` in place of `old`. */
static int fits(void *old, size_t size)
{
    size_t freed = old ? malloc_usable_size(old) : 0;
    size_t held = reading.held > freed ? reading.held - freed : 0;

    if (!reading.on || (size <= MOST_HELD && held <= MOST_HELD - size)) {
        return 1;
    }
    reading.refused = 1;
    return 0;
}

static void *taken(void *ptr)
{
    if (reading.on && ptr) {
        reading.held += malloc_usable_size(ptr);
    }
    return ptr;
}

static void given(size_t size)
{
    reading.held = reading.held > size ? reading.held - size : 0;
}

/* Names FFmpeg's libavutil/mem.c calls. */
void *piirit_av_malloc(size_t size);
int piirit_av_posix_memalign(void **ptr, size_t align, size_t size);
void *piirit_av_memalign(size_t align, size_t size);
void *piirit_av_realloc(void *ptr, size_t size);
void piirit_av_free(void *ptr);

void *piirit_av_malloc(size_t size)
{
    return fits(NULL, size) ? taken(malloc(size)) : NULL;
}

int piirit_av_posix_memalign(void **ptr, size_t align, size_t size)
{
    int ret = fits(NULL, size) ? posix_memalign(ptr, align, size) : AVERROR(ENOMEM);
    if (ret == 0) {
        taken(*ptr);
    }
    return ret;
}

void *piirit_av_memalign(size_t align, size_t size)
{
    void *ptr = NULL;
    return piirit_av_posix_memalign(&ptr, align, size) == 0 ? ptr : NULL;
}

void *piirit_av_realloc(void *ptr, size_t size)
{
    size_t before = ptr ? malloc_usable_size(ptr) : 0;
    void *moved = fits(ptr, size) ? realloc(ptr, size) : NULL;

    if (moved) {
        given(before);
        taken(moved);
    }
    return moved;
}

void piirit_av_free(void *ptr)
{
    if (reading.on && ptr) {
        given(malloc_usable_size(ptr));
    }
    free(ptr);
}

void piirit_limit(void)
{
    reading.on = 1;
    reading.refused = 0;
    reading.held = 0;
}

int piirit_open(AVFormatContext **format, const char *path)
{
    int ret;

    piirit_limit();
    ret = avformat_open_input(format, path, NULL, NULL);
    /* FFmpeg opens without the index it could not have: no samples, no error. */
    if (ret >= 0 && reading.refused) {
        avformat_close_input(format);
        ret = AVERROR(ENOMEM);
    }
    return ret;
}

int piirit_opened(void)
{
    reading.on = 0;
    return reading.refused ? AVERROR(ENOMEM) : 0;
}
