package com.ryanheise.just_audio.flickmod;

import android.util.Log;
import java.nio.ByteBuffer;

/** JNI entry points of libflickmod_dsp (the C++ effect chain). */
final class PittNative {
    private PittNative() {}

    static final boolean AVAILABLE;

    static {
        boolean ok;
        try {
            System.loadLibrary("flickmod_dsp");
            ok = true;
        } catch (Throwable t) {
            Log.e("FlickMod", "could not load the effects library; effects disabled", t);
            ok = false;
        }
        AVAILABLE = ok;
    }

    static native long create(int sampleRate, int channels, float[] params);
    static native void destroy(long handle);
    static native void apply(long handle, float[] params);
    static native void reset(long handle);
    static native void resetTuning(long handle);
    /** Processes interleaved native-order float32 in place. False if it had to bail out. */
    static native boolean process(long handle, ByteBuffer buffer, int frames);
    /** fetGr, fetMakeup, snareBoost, snareLocked, snareBody, snareRing, snareHits, protectGr */
    static native void meters(long handle, float[] out);
}
