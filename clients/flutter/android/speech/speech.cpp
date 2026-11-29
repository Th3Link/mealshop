// On-device dictation: a minimal bridge to the pinned whisper.cpp. No file, network or log output.
#include <jni.h>
#include <algorithm>
#include <string>
#include <vector>
#include "whisper.h"

namespace {
void quiet(ggml_log_level, const char *, void *) {}
}  // namespace

extern "C" JNIEXPORT jstring JNICALL
Java_org_mealshop_pocket_dev_DeviceDictation_transcribe(JNIEnv *env, jclass, jstring model,
                                                        jfloatArray audio, jstring language,
                                                        jint threads) {
    // Recognised speech can be health data: the engine must never write it to the system log.
    whisper_log_set(quiet, nullptr);
    const char *path = env->GetStringUTFChars(model, nullptr);
    if (path == nullptr) return nullptr;
    whisper_context_params context_params = whisper_context_default_params();
    context_params.use_gpu = false;
    whisper_context *context = whisper_init_from_file_with_params(path, context_params);
    env->ReleaseStringUTFChars(model, path);
    if (context == nullptr) return nullptr;
    const jsize count = env->GetArrayLength(audio);
    std::vector<float> samples(static_cast<size_t>(count));
    env->GetFloatArrayRegion(audio, 0, count, samples.data());
    const char *spoken = env->GetStringUTFChars(language, nullptr);
    if (spoken == nullptr) {
        whisper_free(context);
        return nullptr;
    }
    whisper_full_params params = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
    params.language = spoken;
    params.translate = false;
    params.n_threads = threads;
    params.no_context = true;
    params.no_timestamps = true;
    params.print_progress = false;
    params.print_realtime = false;
    params.print_special = false;
    params.print_timestamps = false;
    params.suppress_blank = true;
    const int failed = whisper_full(context, params, samples.data(), static_cast<int>(count));
    env->ReleaseStringUTFChars(language, spoken);
    std::fill(samples.begin(), samples.end(), 0.0f);
    std::string text;
    if (failed == 0) {
        const int segments = whisper_full_n_segments(context);
        for (int index = 0; index < segments; ++index) {
            text += whisper_full_get_segment_text(context, index);
        }
    }
    whisper_free(context);
    if (failed != 0) return nullptr;
    // NewStringUTF needs modified UTF-8; hand the bytes over and decode them in Kotlin instead.
    jbyteArray bytes = env->NewByteArray(static_cast<jsize>(text.size()));
    if (bytes == nullptr) return nullptr;
    env->SetByteArrayRegion(bytes, 0, static_cast<jsize>(text.size()),
                            reinterpret_cast<const jbyte *>(text.data()));
    jclass string_class = env->FindClass("java/lang/String");
    jmethodID constructor = env->GetMethodID(string_class, "<init>", "([BLjava/lang/String;)V");
    jstring charset = env->NewStringUTF("UTF-8");
    return static_cast<jstring>(env->NewObject(string_class, constructor, bytes, charset));
}
