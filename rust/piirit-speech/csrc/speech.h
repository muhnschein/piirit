/*
 * Engine library's whole interface; src/lib.rs mirrors it field for field and
 * finds these by dlsym(). Only plain types cross: whisper.cpp's structs change
 * between releases.
 */
#ifndef PIIRIT_SPEECH_H
#define PIIRIT_SPEECH_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Results. */
#define PIIRIT_SPEECH_OK 0
#define PIIRIT_SPEECH_CANCELLED 1
/* heard() or choose() said not to transcribe. */
#define PIIRIT_SPEECH_STOPPED 2
#define PIIRIT_SPEECH_FAILED (-1)

struct piirit_speech;

/* Part of clip decoded by itself: 30 s at most, whisper's own window. */
struct piirit_speech_window {
    int32_t start;
    int32_t n_samples;
    /* Encoder positions (1500 = 30 s). */
    int32_t audio_ctx;
};

/* Detector afresh on `n_samples` from `start`: `n` probabilities, valid till next
 * use; NULL if stopped or failed. */
struct piirit_speech_ear {
    void *context;
    const float *(*listen)(void *context, int32_t start, int32_t n_samples, int32_t *n);
};

/* Windows to transcribe, in order; none stops. Valid till run returns. */
struct piirit_speech_plan {
    const struct piirit_speech_window *windows;
    int32_t n_windows;
    /* Window language is detected on. */
    int32_t clearest;
};

/* Called on the running thread. */
struct piirit_speech_hooks {
    void *context;
    /* Once, first: speech probability (Silero VAD) of each of clip's `n` 32 ms,
     * valid till `ear` is used. */
    struct piirit_speech_plan (*plan)(void *context, const float *speech, int32_t n,
                                      const struct piirit_speech_ear *ear);
    /* Once, from plan's clearest window: probability per language (`n` codes).
     * Index to transcribe in, or negative to stop. */
    int32_t (*choose)(void *context, const char *const *codes,
                      const float *probs, int32_t n);
    /* 0..=1000. */
    void (*progress)(void *context, int32_t permille);
    /* Next phrase, valid during call only, and which of clip's samples it is said in.
     * `held`: whisper wanted to end message before it; `sure`: mean log probability of its
     * words. 0: not said, window is done. */
    int32_t (*segment)(void *context, const char *text, int32_t start, int32_t end,
                       int32_t held, float sure);
    /* Nonzero: speech among these samples, past last phrase; else window is done.
     * `ending`: whisper wants to end message at `start`. */
    int32_t (*more)(void *context, int32_t start, int32_t end, int32_t ending);
    /* Before each token of a phrase: its `text` so far, sample it `start`s at, window's `end`;
     * likelihood of message being over, and of phrase ending at each time, 20 ms apart from
     * `start`: -INFINITY forbids. */
    void (*hold)(void *context, const char *text, int32_t start, int32_t end,
                 float *over, float *times, int32_t n_times);
    /* Nonzero stops; polled before each compute step. */
    int32_t (*cancelled)(void *context);
};

struct piirit_speech_job {
    /* 16 kHz mono. */
    const float *samples;
    int32_t n_samples;
    /* Cores calling thread is pinned to; none = left as is. */
    const int32_t *cpus;
    int32_t n_cpus;
    int32_t threads;
    /* Calling thread to lowest priority, for good. */
    int32_t background;
};

/* `model`: whisper, `vad_model`: Silero VAD, both ggml. NULL on failure, reason
 * in `error`. */
struct piirit_speech *piirit_speech_load(const char *model, const char *vad_model,
                                         char *error, size_t error_len);

void piirit_speech_free(struct piirit_speech *speech);

/* Pins and may lower calling thread for good: call on a thread of its own.
 * Spoken language's code to `language`. Structs changed: new name, as an app updated while
 * running loads new library with its own old ones. */
int piirit_speech_run_held(struct piirit_speech *speech,
                           const struct piirit_speech_job *job,
                           const struct piirit_speech_hooks *hooks,
                           char *language, size_t language_len,
                           char *error, size_t error_len);

#ifdef __cplusplus
}
#endif

#endif
