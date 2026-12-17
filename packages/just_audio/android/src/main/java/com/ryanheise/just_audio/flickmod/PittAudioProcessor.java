package com.ryanheise.just_audio.flickmod;

import android.util.Log;
import androidx.media3.common.C;
import androidx.media3.common.audio.AudioProcessor;
import androidx.media3.common.audio.BaseAudioProcessor;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;

/**
 * Flick Mod effects inside Media3's audio sink, so they run in the same
 * player that already plays local files and Navidrome streams. With every
 * effect off the audio passes through untouched (byte for byte).
 */
public final class PittAudioProcessor extends BaseAudioProcessor {
    private static final String TAG = "FlickMod";

    private long handle;
    private int preparedRate;
    private int preparedChannels;
    private int seenVersion = -1;
    private int seenResetGeneration = PittEffects.resetTuningGeneration.get();
    private ByteBuffer work = ByteBuffer.allocateDirect(0).order(ByteOrder.nativeOrder());
    private final float[] meterScratch = new float[8];
    private boolean failed;
    private int dither = 0x2545F491;

    @Override
    protected AudioFormat onConfigure(AudioFormat input) throws UnhandledAudioFormatException {
        PittEffects.lastFormat = input.sampleRate + " Hz, " + input.channelCount + " ch, "
            + encodingName(input.encoding);
        Log.i(TAG, "configure: " + PittEffects.lastFormat);
        if (!PittNative.AVAILABLE) {
            PittEffects.lastSkipReason = "effects library not loaded";
            return AudioFormat.NOT_SET;
        }
        boolean pcm = input.encoding == C.ENCODING_PCM_16BIT || input.encoding == C.ENCODING_PCM_FLOAT;
        if (!pcm || input.channelCount < 1 || input.channelCount > 2) {
            PittEffects.lastSkipReason = "unsupported format, passing through";
            return AudioFormat.NOT_SET; // leave anything else alone
        }
        PittEffects.lastSkipReason = "";
        return input; // same format out: no conversion when effects are off
    }

    @Override
    protected void onFlush() {
        int rate = inputAudioFormat.sampleRate;
        int channels = inputAudioFormat.channelCount;
        if (rate <= 0 || channels <= 0) {
            return;
        }
        try {
            if (handle == 0 || rate != preparedRate || channels != preparedChannels) {
                releaseNative();
                PittEffects.Snapshot s = PittEffects.current;
                handle = PittNative.create(rate, channels, s.params);
                PittNative.apply(handle, s.params);
                seenVersion = s.version;
                preparedRate = rate;
                preparedChannels = channels;
            } else {
                PittNative.reset(handle); // seek: clear tails, keep the snare tuning
            }
            failed = false;
        } catch (Throwable t) {
            Log.e(TAG, "effects setup failed; passing audio through", t);
            PittEffects.lastError = "setup: " + t;
            failed = true;
        }
    }

    private static String encodingName(int encoding) {
        switch (encoding) {
            case C.ENCODING_PCM_16BIT: return "16-bit";
            case C.ENCODING_PCM_24BIT: return "24-bit";
            case C.ENCODING_PCM_32BIT: return "32-bit";
            case C.ENCODING_PCM_FLOAT: return "float";
            case C.ENCODING_PCM_8BIT: return "8-bit";
            default: return "encoding " + encoding;
        }
    }

    @Override
    protected void onReset() {
        releaseNative();
    }

    private void releaseNative() {
        if (handle != 0) {
            PittNative.destroy(handle);
            handle = 0;
        }
        preparedRate = 0;
        preparedChannels = 0;
    }

    @Override
    public void queueInput(ByteBuffer input) {
        int start = input.position();
        int bytes = input.limit() - start;
        if (bytes <= 0) {
            return;
        }
        ByteBuffer out = replaceOutputBuffer(bytes);
        PittEffects.Snapshot s = PittEffects.current;
        PittEffects.lastBufferAtMs = System.currentTimeMillis();
        if (!s.anyOn || handle == 0 || failed) {
            if (s.anyOn) {
                PittEffects.lastSkipReason = failed ? "stopped after an error" : "not prepared";
            }
            PittEffects.framesPassedThrough += bytes / Math.max(1, inputAudioFormat.bytesPerFrame);
            out.put(input);
            out.flip();
            return;
        }
        try {
            process(input, out, s);
        } catch (Throwable t) {
            Log.e(TAG, "effects failed; passing audio through", t);
            PittEffects.lastError = "process: " + t;
            failed = true;
            input.position(start);
            out.clear();
            out.put(input);
        }
        out.flip();
    }

    private void process(ByteBuffer input, ByteBuffer out, PittEffects.Snapshot s) {
        if (s.version != seenVersion) {
            PittNative.apply(handle, s.params);
            seenVersion = s.version;
        }
        int generation = PittEffects.resetTuningGeneration.get();
        if (generation != seenResetGeneration) {
            PittNative.resetTuning(handle);
            seenResetGeneration = generation;
        }
        int channels = inputAudioFormat.channelCount;
        boolean is16 = inputAudioFormat.encoding == C.ENCODING_PCM_16BIT;
        int bytesPerSample = is16 ? 2 : 4;
        int samples = (input.limit() - input.position()) / bytesPerSample;
        int frames = samples / channels;
        if (work.capacity() < samples * 4) {
            work = ByteBuffer.allocateDirect(Math.max(samples * 4, 64 * 1024)).order(ByteOrder.nativeOrder());
        }
        work.clear();
        ByteBuffer in = input.order() == ByteOrder.nativeOrder() ? input : input.duplicate().order(ByteOrder.nativeOrder());
        int base = input.position();
        for (int i = 0; i < samples; i++) {
            float v = is16 ? in.getShort(base + i * 2) / 32768f : in.getFloat(base + i * 4);
            work.putFloat(i * 4, v);
        }
        input.position(base + samples * bytesPerSample);
        if (!PittNative.process(handle, work, frames)) {
            PittEffects.lastError = "bad output detected; block passed through";
        }
        PittEffects.framesProcessed += frames;
        out.order(ByteOrder.nativeOrder());
        if (is16) {
            for (int i = 0; i < samples; i++) {
                // TPDF dither (±1 LSB) when going back to 16 bit.
                dither = dither * 1664525 + 1013904223;
                float r1 = (dither >>> 8) / 16777216f;
                dither = dither * 1664525 + 1013904223;
                float r2 = (dither >>> 8) / 16777216f;
                float v = work.getFloat(i * 4) * 32767f + (r1 - r2);
                int q = Math.round(v);
                if (q > 32767) q = 32767;
                if (q < -32768) q = -32768;
                out.putShort((short) q);
            }
        } else {
            for (int i = 0; i < samples; i++) {
                out.putFloat(work.getFloat(i * 4));
            }
        }
        // Odd trailing bytes (never expected) go through unchanged.
        while (input.hasRemaining()) {
            out.put(input.get());
        }
        PittNative.meters(handle, meterScratch);
        PittEffects.publishMeters(meterScratch);
    }
}
