package com.ryanheise.just_audio.flickmod;

import androidx.annotation.NonNull;
import io.flutter.plugin.common.BinaryMessenger;
import io.flutter.plugin.common.MethodCall;
import io.flutter.plugin.common.MethodChannel;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * Flick Mod: settings shared between the Flutter effects screen and every
 * {@link PittAudioProcessor}, plus the latest meter readings.
 */
public final class PittEffects {
    private PittEffects() {}

    /** Order matches flickmod::Param in pitt_chain.h. */
    static final String[] KEYS = {
        "bassEnabled", "bassCutoffHz", "bassAmount", "bassDelta",
        "fetEnabled", "fetInputDb", "fetOutputDb", "fetAttackUs", "fetReleaseMs", "fetRatio",
        "fetOversample", "fetDelta",
        "snareEnabled", "snareAmountDb", "snareLengthMs", "snareQ", "snareAutoTune",
        "snareManualHz", "snareSensitivity", "snareTargetRing", "snareDelta",
        "widthEnabled", "widthPercent", "widthDelta",
        "protectionEnabled", "protectionCeilingDb",
    };
    static final float[] DEFAULTS = {
        0, 80, 0.5f, 0,
        0, 0, 0, 250, 300, 0, 8, 0,
        0, 6, 200, 6, 1, 200, 0.75f, 1, 0,
        0, 125, 0,
        1, -1,
    };

    /** Immutable settings snapshot; replaced as a whole. */
    static final class Snapshot {
        final float[] params;
        final boolean anyOn;
        final int version;

        Snapshot(float[] params, int version) {
            this.params = params;
            this.version = version;
            boolean widthActive = params[21] > 0.5f && (params[22] != 100f || params[23] > 0.5f);
            this.anyOn = params[0] > 0.5f || params[4] > 0.5f || params[12] > 0.5f || widthActive;
        }
    }

    private static final AtomicInteger versions = new AtomicInteger();
    static volatile Snapshot current = new Snapshot(DEFAULTS.clone(), 0);
    static final AtomicInteger resetTuningGeneration = new AtomicInteger();

    // Diagnostics shown on the effects screen.
    static volatile String lastFormat = "none yet";
    static volatile String lastSkipReason = "";
    static volatile String lastError = "";
    static volatile long framesProcessed;
    static volatile long framesPassedThrough;
    static volatile long lastBufferAtMs;

    // Latest meters from whichever processor ran last.
    private static final float[] meters = new float[8];
    private static volatile long metersAtMs;

    static void publishMeters(float[] m) {
        synchronized (meters) {
            System.arraycopy(m, 0, meters, 0, 8);
        }
        metersAtMs = System.currentTimeMillis();
    }

    static void set(Map<?, ?> json) {
        float[] p = DEFAULTS.clone();
        for (int i = 0; i < KEYS.length; i++) {
            Object v = json.get(KEYS[i]);
            if (v instanceof Boolean) {
                p[i] = ((Boolean) v) ? 1f : 0f;
            } else if (v instanceof Number) {
                p[i] = ((Number) v).floatValue();
            }
        }
        current = new Snapshot(p, versions.incrementAndGet());
    }

    static Map<String, Object> metersMap() {
        float[] m = new float[8];
        synchronized (meters) {
            System.arraycopy(meters, 0, m, 0, 8);
        }
        boolean live = System.currentTimeMillis() - metersAtMs < 1500;
        Map<String, Object> out = new HashMap<>();
        out.put("live", live && current.anyOn);
        out.put("available", PittNative.AVAILABLE);
        out.put("fetGainReductionDb", (double) (live ? m[0] : 0));
        out.put("fetMakeupDb", (double) m[1]);
        out.put("snareBoostDb", (double) (live ? m[2] : 0));
        out.put("snareLockedHz", (double) m[3]);
        out.put("snareBodyHz", (double) m[4]);
        out.put("snareRingHz", (double) m[5]);
        out.put("snareHits", (int) m[6]);
        out.put("protectionGainReductionDb", (double) (live ? m[7] : 0));
        out.put("diagFormat", lastFormat);
        out.put("diagSkip", lastSkipReason);
        out.put("diagError", lastError);
        out.put("diagProcessed", (double) framesProcessed);
        out.put("diagPassed", (double) framesPassedThrough);
        out.put("diagAudioAgeMs", (double) (lastBufferAtMs == 0 ? -1 : System.currentTimeMillis() - lastBufferAtMs));
        return out;
    }

    /** Registers the "flick_mod/effects" channel used by Flick's effects screen. */
    public static MethodChannel register(BinaryMessenger messenger) {
        MethodChannel channel = new MethodChannel(messenger, "flick_mod/effects");
        channel.setMethodCallHandler((@NonNull MethodCall call, @NonNull MethodChannel.Result result) -> {
            switch (call.method) {
                case "set":
                    if (call.arguments instanceof Map) {
                        set((Map<?, ?>) call.arguments);
                    }
                    result.success(current.anyOn);
                    break;
                case "resetSnareTuning":
                    resetTuningGeneration.incrementAndGet();
                    result.success(null);
                    break;
                case "meters":
                    result.success(metersMap());
                    break;
                default:
                    result.notImplemented();
            }
        });
        return channel;
    }
}
