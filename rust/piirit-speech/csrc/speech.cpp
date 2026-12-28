/*
 * whisper.cpp behind speech.h. Built into libpiirit-speech*.so with whisper.cpp
 * and ggml (build.rs); only speech.h's three functions exported.
 *
 * No C++ exception crosses into Rust: every entry point catches.
 */
#include "speech.h"

#include <whisper.h>

#include <sched.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <unistd.h>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <exception>
#include <new>
#include <string>
#include <vector>

#define EXPORT extern "C" __attribute__((visibility("default")))

struct piirit_speech {
    whisper_context *context;
    whisper_vad_context *vad;
};

namespace {

/* Shortest clip whisper.cpp transcribes (it skips under 100 ms). */
constexpr int32_t SHORTEST = WHISPER_SAMPLE_RATE / 10;

constexpr int32_t MOST_PASSES = 5;
/* Whisper's times: 20 ms apart. */
constexpr int32_t TIME_STEP = WHISPER_SAMPLE_RATE / 50;

/* whisper.cpp's last error line on this thread: the reason behind a NULL. */
thread_local char last_error[256];

void keep_errors(enum ggml_log_level level, const char *text, void *)
{
    if (level != GGML_LOG_LEVEL_ERROR || !text) {
        return;
    }
    snprintf(last_error, sizeof last_error, "%s", text);
    size_t end = strlen(last_error);
    while (end > 0 && (last_error[end - 1] == '\n' || last_error[end - 1] == ' ')) {
        last_error[--end] = '\0';
    }
}

void say(char *error, size_t error_len, const char *what)
{
    if (!error || error_len == 0) {
        return;
    }
    if (last_error[0]) {
        snprintf(error, error_len, "%s (%s)", what, last_error);
    } else {
        snprintf(error, error_len, "%s", what);
    }
}

/* Hooks plus whether a stop was asked: whisper.cpp's error after an abort is
 * just "failed to encode". */
struct run_state {
    const piirit_speech_hooks *hooks;
    bool stopped;
    /* Window being decoded, and how often so far. */
    piirit_speech_window window;
    int32_t passes;
    /* Tries at this pass: whisper.cpp starts over, less strictly, on poor text. */
    int32_t tries;
    /* Sample this pass starts at, and last time whisper wrote in it: next one's start. */
    int32_t from;
    int32_t last_time;
    /* Sample whisper wants to end message at in this pass, with speech left; else -1. */
    int32_t closing;
    /* It did in a pass before. */
    bool held;
    /* Whisper had nothing to say from there on: window is done. */
    bool done;
};

bool stop_asked(void *data)
{
    auto *run = static_cast<run_state *>(data);
    if (!run->stopped && run->hooks->cancelled(run->hooks->context) != 0) {
        run->stopped = true;
    }
    return run->stopped;
}

/* whisper.cpp's times: 10 ms from window's start; past its end (30 s) for phrase left open. */
int32_t sample(const run_state *run, int64_t time)
{
    const int64_t at = time * WHISPER_SAMPLE_RATE / 100;
    return run->window.start +
           static_cast<int32_t>(at < run->window.n_samples ? at : run->window.n_samples);
}

/* With timestamps whisper.cpp decodes on from last phrase's end, up to 100 ms before window's:
 * mostly silence, for which it says "Thank you." (FLEURS), at a second encode's cost. */
bool encoder_may_begin(whisper_context *, whisper_state *, void *data)
{
    if (stop_asked(data)) {
        return false;
    }
    auto *run = static_cast<run_state *>(data);
    run->tries = 0;
    run->from = run->last_time;
    run->held = run->held || run->closing >= 0;
    /* Song: whisper.cpp may creep on by a second a pass. */
    if (run->done || ++run->passes > MOST_PASSES) {
        return false;
    }
    return run->passes == 1 ||
           run->hooks->more(run->hooks->context, run->from,
                            run->window.start + run->window.n_samples, 0) != 0;
}

void allow_only(float *logits, whisper_context *context, whisper_token token)
{
    std::fill_n(logits, whisper_n_vocab(context), -INFINITY);
    logits[token] = 0.0f;
}

/* Whisper ends message after a phrase ended at `time`: that is likelier than all times still
 * to come together, as whisper.cpp weighs them. */
bool wants_to_end(whisper_context *context, const float *logits, whisper_token time)
{
    const float over = logits[whisper_token_eot(context)];
    float times = 0.0f;
    for (int i = time; i < whisper_n_vocab(context); i++) {
        times += std::exp(logits[i] - over);
    }
    return times < 1.0f;
}

/* Before each token. Message ending after a phrase makes whisper.cpp skip rest of window
 * (#622). Speech left there: phrase's end written twice instead, so a new pass starts at it.
 * What this pass wrote stays as it is. */
void before_token(whisper_context *context, whisper_state *, const whisper_token_data *tokens,
                  int n_tokens, float *logits, void *data)
{
    auto *run = static_cast<run_state *>(data);
    const int first_time = whisper_token_beg(context);
    const int end = whisper_token_eot(context);
    if (n_tokens == 0) {
        run->closing = -1;
        /* No speech after all: no more tries at it. */
        if (++run->tries > 1 && run->held) {
            allow_only(logits, context, end);
        }
        return;
    }
    int last = n_tokens - 1;
    std::string text;
    while (last >= 0 && tokens[last].id < first_time) {
        text.insert(0, whisper_token_to_str(context, tokens[last].id));
        last--;
    }
    if (last < 0) {
        return;
    }
    const int32_t start = run->from + (tokens[last].id - first_time) * TIME_STEP;
    const int32_t window_end = run->window.start + run->window.n_samples;
    run->last_time = start;
    if (last < n_tokens - 1) {
        if (run->tries == 1) {
            float *times = logits + tokens[last].id;
            run->hooks->hold(run->hooks->context, text.c_str(), start, window_end, logits + end,
                             times,
                             static_cast<int32_t>(logits + whisper_n_vocab(context) - times));
        }
    } else if (start == run->closing) {
        allow_only(logits, context, end);
    } else if (last > 0 && tokens[last - 1].id < first_time &&
               wants_to_end(context, logits, tokens[last].id) &&
               run->hooks->more(run->hooks->context, start, window_end, 1) != 0) {
        run->closing = start;
        allow_only(logits, context, tokens[last].id);
    }
}

/* Mean log probability of a phrase's words. */
float sureness(whisper_context *context, whisper_state *state, int phrase)
{
    float sum = 0.0f;
    int words = 0;
    for (int i = 0; i < whisper_full_n_tokens_from_state(state, phrase); i++) {
        const whisper_token_data token = whisper_full_get_token_data_from_state(state, phrase, i);
        if (token.id < whisper_token_eot(context)) {
            sum += token.plog;
            words++;
        }
    }
    return sum / static_cast<float>(std::max(words, 1));
}

void on_segments(whisper_context *context, whisper_state *state, int n_new, void *data)
{
    auto *run = static_cast<run_state *>(data);
    const int count = whisper_full_n_segments_from_state(state);
    for (int i = std::max(count - n_new, 0); i < count && !run->done; i++) {
        run->done = run->hooks->segment(
                        run->hooks->context, whisper_full_get_segment_text_from_state(state, i),
                        sample(run, whisper_full_get_segment_t0_from_state(state, i)),
                        sample(run, whisper_full_get_segment_t1_from_state(state, i)),
                        run->held, sureness(context, state, i)) == 0;
    }
}

/* Calling thread onto `cpus`, threads ggml starts inherit it. Not undone:
 * caller runs this on a thread of its own. Failure (cores offline) leaves it. */
void pin(const int32_t *cpus, int32_t n_cpus)
{
    cpu_set_t set;
    bool any = false;
    CPU_ZERO(&set);
    for (int32_t i = 0; cpus && i < n_cpus; i++) {
        if (cpus[i] >= 0 && cpus[i] < CPU_SETSIZE) {
            CPU_SET(cpus[i], &set);
            any = true;
        }
    }
    if (any) {
        sched_setaffinity(0, sizeof set, &set);
    }
}

/* Nice 19 on this thread only (Linux nice is per thread); unprivileged can't
 * raise it back, hence own thread. */
void lower()
{
    setpriority(PRIO_PROCESS, static_cast<id_t>(syscall(SYS_gettid)), 19);
}

struct state_guard {
    whisper_state *state;
    ~state_guard()
    {
        if (state) {
            whisper_free_state(state);
        }
    }
};

/* Window before left these positions: 1500 is no multiple of 256, whisper.cpp pads
 * it to 1536 unmasked, so it would read what a shorter window wrote there. State's
 * buffers start zeroed: new one. */
bool renew(whisper_context *context, state_guard *guard, int32_t *audio_ctx, int32_t wanted)
{
    if (wanted > *audio_ctx) {
        /* Freed first: two would not fit a small phone. */
        whisper_free_state(guard->state);
        guard->state = nullptr;
        guard->state = whisper_init_state(context);
        if (!guard->state) {
            return false;
        }
    }
    *audio_ctx = wanted;
    return true;
}

/* Behind plan's `ear`. */
struct ear_state {
    whisper_vad_context *vad;
    const piirit_speech_job *job;
    run_state *run;
};

const float *listen(void *data, int32_t start, int32_t n_samples, int32_t *n)
{
    auto *ear = static_cast<ear_state *>(data);
    *n = 0;
    if (start < 0 || n_samples <= 0 || start >= ear->job->n_samples || stop_asked(ear->run)) {
        return nullptr;
    }
    const int32_t left = ear->job->n_samples - start;
    if (!whisper_vad_detect_speech(ear->vad, ear->job->samples + start,
                                   n_samples < left ? n_samples : left)) {
        return nullptr;
    }
    *n = whisper_vad_n_probs(ear->vad);
    return whisper_vad_probs(ear->vad);
}

bool refuse(whisper_context *, whisper_state *, void *) { return false; }

/* Detects language; choose() sets `params.language` or STOPPED. Only API that sets
 * state's audio_ctx is whisper_full: run it, refused before encoding, so detection
 * sees that window, not 30 s. FLEURS, 9 languages: sentences same pick, twice as
 * fast; 1-2 s cuts 5x faster, up to 4 % more wrong picks. */
int pick_language(whisper_context *context, whisper_state *state,
                  const piirit_speech_job *job, const piirit_speech_window &window,
                  run_state *run, whisper_full_params *params, char *error,
                  size_t error_len)
{
    whisper_full_params prime = *params;
    prime.language = "en";
    prime.audio_ctx = window.audio_ctx;
    prime.new_segment_callback = nullptr;
    prime.encoder_begin_callback = refuse;
    if (whisper_full_with_state(context, state, prime, job->samples + window.start,
                                window.n_samples) != 0) {
        say(error, error_len, "could not read the sound");
        return PIIRIT_SPEECH_FAILED;
    }
    last_error[0] = '\0';
    if (stop_asked(run)) {
        return PIIRIT_SPEECH_CANCELLED;
    }
    const int count = whisper_lang_max_id() + 1;
    std::vector<float> probs(static_cast<size_t>(count), 0.0f);
    std::vector<const char *> codes(static_cast<size_t>(count));
    for (int id = 0; id < count; id++) {
        codes[static_cast<size_t>(id)] = whisper_lang_str(id);
    }
    if (whisper_lang_auto_detect_with_state(context, state, 0, job->threads,
                                            probs.data()) < 0) {
        say(error, error_len, "could not tell the language");
        return PIIRIT_SPEECH_FAILED;
    }
    if (stop_asked(run)) {
        return PIIRIT_SPEECH_CANCELLED;
    }
    const int32_t chosen = run->hooks->choose(run->hooks->context, codes.data(),
                                              probs.data(), count);
    if (chosen < 0 || chosen >= count) {
        return PIIRIT_SPEECH_STOPPED;
    }
    params->language = codes[static_cast<size_t>(chosen)];
    return PIIRIT_SPEECH_OK;
}

int run(piirit_speech *speech, const piirit_speech_job *job,
        const piirit_speech_hooks *hooks, char *language, size_t language_len,
        char *error, size_t error_len)
{
    run_state run = {};
    run.hooks = hooks;
    last_error[0] = '\0';
    if (language && language_len > 0) {
        language[0] = '\0';
    }
    pin(job->cpus, job->n_cpus);
    if (job->background) {
        lower();
    }
    if (job->n_samples < SHORTEST) {
        return PIIRIT_SPEECH_OK;
    }
    if (!whisper_vad_detect_speech(speech->vad, job->samples, job->n_samples)) {
        say(error, error_len, "could not listen for speech");
        return PIIRIT_SPEECH_FAILED;
    }
    if (stop_asked(&run)) {
        return PIIRIT_SPEECH_CANCELLED;
    }
    ear_state heard = {speech->vad, job, &run};
    const piirit_speech_ear ear = {&heard, listen};
    const piirit_speech_plan plan =
        hooks->plan(hooks->context, whisper_vad_probs(speech->vad),
                    whisper_vad_n_probs(speech->vad), &ear);
    if (stop_asked(&run)) {
        return PIIRIT_SPEECH_CANCELLED;
    }
    if (plan.n_windows <= 0) {
        return PIIRIT_SPEECH_STOPPED;
    }
    int64_t total = 0;
    for (int32_t i = 0; i < plan.n_windows; i++) {
        total += plan.windows[i].n_samples;
    }
    state_guard guard = {whisper_init_state(speech->context)};
    if (!guard.state) {
        say(error, error_len, "could not start the engine");
        return PIIRIT_SPEECH_FAILED;
    }

    whisper_full_params params = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
    params.n_threads = job->threads > 0 ? job->threads : 1;
    params.no_context = true;
    /* Phrase times: on_segments. */
    params.no_timestamps = false;
    params.print_special = false;
    params.print_progress = false;
    params.print_realtime = false;
    params.print_timestamps = false;
    params.greedy.best_of = 1;
    params.suppress_blank = true;
    params.suppress_nst = true;
    /* Silero decided speech is there: whisper's own no-speech skip (> 0.6 and
     * avg logprob < -1) dropped 4 of 100 short FLEURS clips whole. */
    params.no_speech_thold = 1.0f;
    params.new_segment_callback = on_segments;
    params.new_segment_callback_user_data = &run;
    params.encoder_begin_callback = encoder_may_begin;
    params.encoder_begin_callback_user_data = &run;
    params.abort_callback = stop_asked;
    params.abort_callback_user_data = &run;

    const piirit_speech_window &clearest = plan.windows[plan.clearest];
    int result = pick_language(speech->context, guard.state, job, clearest, &run,
                               &params, error, error_len);
    if (result != PIIRIT_SPEECH_OK) {
        return result;
    }
    params.logits_filter_callback = before_token;
    params.logits_filter_callback_user_data = &run;
    int32_t audio_ctx = clearest.audio_ctx;
    int64_t done = 0;
    for (int32_t i = 0; i < plan.n_windows; i++) {
        /* Own samples per window, not offset_ms: encoder reads 30 s from there on,
         * so sound past window's end would come out twice. */
        const piirit_speech_window &window = plan.windows[i];
        hooks->progress(hooks->context, static_cast<int32_t>(done * 1000 / total));
        if (!renew(speech->context, &guard, &audio_ctx, window.audio_ctx)) {
            say(error, error_len, "could not start the engine");
            return PIIRIT_SPEECH_FAILED;
        }
        params.audio_ctx = window.audio_ctx;
        run.window = window;
        run.passes = 0;
        run.done = false;
        run.last_time = window.start;
        run.closing = -1;
        run.held = false;
        const int code = whisper_full_with_state(speech->context, guard.state, params,
                                                 job->samples + window.start,
                                                 window.n_samples);
        if (run.stopped) {
            return PIIRIT_SPEECH_CANCELLED;
        }
        if (code != 0) {
            char what[64];
            snprintf(what, sizeof what, "the engine stopped (%d)", code);
            say(error, error_len, what);
            return PIIRIT_SPEECH_FAILED;
        }
        /* encoder_may_begin's refusal is logged as one. */
        last_error[0] = '\0';
        done += window.n_samples;
    }
    hooks->progress(hooks->context, 1000);
    const char *spoken = whisper_lang_str(whisper_full_lang_id_from_state(guard.state));
    if (language && language_len > 0 && spoken) {
        snprintf(language, language_len, "%s", spoken);
    }
    return PIIRIT_SPEECH_OK;
}

}  // namespace

EXPORT piirit_speech *piirit_speech_load(const char *model, const char *vad_model,
                                         char *error, size_t error_len)
{
    try {
        last_error[0] = '\0';
        /* No one reads stderr on phone; errors kept for `error`. */
        whisper_log_set(keep_errors, nullptr);
        whisper_context_params params = whisper_context_default_params();
        params.use_gpu = false;
        params.flash_attn = true;
        whisper_context *context =
            whisper_init_from_file_with_params_no_state(model, params);
        if (!context) {
            say(error, error_len, "not a whisper model");
            return nullptr;
        }
        whisper_vad_context_params vad_params = whisper_vad_default_context_params();
        /* One thread fastest: 30 s in 0.3 s on x86, two 0.4 s, four 0.9 s. */
        vad_params.n_threads = 1;
        vad_params.use_gpu = false;
        whisper_vad_context *vad = whisper_vad_init_from_file_with_params(vad_model, vad_params);
        if (!vad) {
            whisper_free(context);
            say(error, error_len, "not a speech detector model");
            return nullptr;
        }
        auto *speech = new (std::nothrow) piirit_speech{context, vad};
        if (!speech) {
            whisper_vad_free(vad);
            whisper_free(context);
            say(error, error_len, "out of memory");
        }
        return speech;
    } catch (const std::exception &failure) {
        say(error, error_len, failure.what());
    } catch (...) {
        say(error, error_len, "the engine failed");
    }
    return nullptr;
}

EXPORT void piirit_speech_free(piirit_speech *speech)
{
    if (speech) {
        whisper_vad_free(speech->vad);
        whisper_free(speech->context);
        delete speech;
    }
}

EXPORT int piirit_speech_run_held(piirit_speech *speech,
                                  const piirit_speech_job *job,
                                  const piirit_speech_hooks *hooks,
                                  char *language, size_t language_len,
                                  char *error, size_t error_len)
{
    try {
        return run(speech, job, hooks, language, language_len, error, error_len);
    } catch (const std::exception &failure) {
        say(error, error_len, failure.what());
    } catch (...) {
        say(error, error_len, "the engine failed");
    }
    return PIIRIT_SPEECH_FAILED;
}
