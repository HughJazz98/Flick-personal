#include <jni.h>

#include "pitt_chain.h"

using flickmod::Chain;
using flickmod::Settings;

static Chain* chain(jlong h) { return reinterpret_cast<Chain*>(h); }

extern "C" {

JNIEXPORT jlong JNICALL
Java_com_ryanheise_just_1audio_flickmod_PittNative_create(JNIEnv*, jclass, jint sampleRate,
                                                           jint channels, jfloatArray params) {
  (void)params;
  auto* c = new Chain();
  c->prepare(static_cast<double>(sampleRate), channels);
  return reinterpret_cast<jlong>(c);
}

JNIEXPORT void JNICALL
Java_com_ryanheise_just_1audio_flickmod_PittNative_destroy(JNIEnv*, jclass, jlong h) {
  delete chain(h);
}

JNIEXPORT void JNICALL
Java_com_ryanheise_just_1audio_flickmod_PittNative_apply(JNIEnv* env, jclass, jlong h,
                                                          jfloatArray params) {
  if (!h || !params) return;
  const jsize n = env->GetArrayLength(params);
  float p[flickmod::kParamCount] = {};
  if (n < flickmod::kParamCount) return;
  env->GetFloatArrayRegion(params, 0, flickmod::kParamCount, p);
  chain(h)->apply(Settings::fromArray(p, flickmod::kParamCount));
}

JNIEXPORT void JNICALL
Java_com_ryanheise_just_1audio_flickmod_PittNative_reset(JNIEnv*, jclass, jlong h) {
  if (h) chain(h)->reset();
}

JNIEXPORT void JNICALL
Java_com_ryanheise_just_1audio_flickmod_PittNative_resetTuning(JNIEnv*, jclass, jlong h) {
  if (h) chain(h)->resetTuning();
}

// `buffer` is a direct ByteBuffer of native-order float32, interleaved.
JNIEXPORT jboolean JNICALL
Java_com_ryanheise_just_1audio_flickmod_PittNative_process(JNIEnv* env, jclass, jlong h,
                                                            jobject buffer, jint frames) {
  if (!h || !buffer || frames <= 0) return JNI_TRUE;
  auto* data = static_cast<float*>(env->GetDirectBufferAddress(buffer));
  if (!data) return JNI_FALSE;
  return chain(h)->process(data, frames) ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT void JNICALL
Java_com_ryanheise_just_1audio_flickmod_PittNative_meters(JNIEnv* env, jclass, jlong h,
                                                           jfloatArray out) {
  if (!h || !out || env->GetArrayLength(out) < 8) return;
  const auto m = chain(h)->meters();
  const float v[8] = {m.fetGr, m.fetMakeup, m.snareBoost, m.snareLocked,
                      m.snareBody, m.snareRing, m.snareHits, m.protectGr};
  env->SetFloatArrayRegion(out, 0, 8, v);
}

}  // extern "C"
