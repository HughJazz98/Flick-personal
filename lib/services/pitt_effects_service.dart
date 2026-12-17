import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'package:flick/services/player_service.dart';

/// Flick Mod effect settings (PittPlayer-style chain).
@immutable
class PittEffects {
  const PittEffects({
    this.bassEnabled = false,
    this.bassCutoffHz = 80,
    this.bassAmount = 0.5,
    this.bassDelta = false,
    this.fetEnabled = false,
    this.fetInputDb = 0,
    this.fetOutputDb = 0,
    this.fetAttackUs = 250,
    this.fetReleaseMs = 300,
    this.fetRatio = 0,
    this.fetOversample = 8,
    this.fetDelta = false,
    this.snareEnabled = false,
    this.snareAmountDb = 6,
    this.snareLengthMs = 200,
    this.snareQ = 6,
    this.snareAutoTune = true,
    this.snareManualHz = 200,
    this.snareSensitivity = 0.75,
    this.snareTargetRing = true,
    this.snareDelta = false,
    this.widthEnabled = false,
    this.widthPercent = 125,
    this.widthDelta = false,
    this.protectionEnabled = true,
    this.protectionCeilingDb = -1,
  });

  final bool bassEnabled;
  final double bassCutoffHz;
  final double bassAmount;
  final bool bassDelta;
  final bool fetEnabled;
  final double fetInputDb;
  final double fetOutputDb;
  final double fetAttackUs;
  final double fetReleaseMs;

  /// 0 = 4:1, 1 = 8:1, 2 = 12:1, 3 = 20:1, 4 = All buttons in.
  final int fetRatio;
  final int fetOversample;
  final bool fetDelta;
  final bool snareEnabled;
  final double snareAmountDb;
  final double snareLengthMs;
  final double snareQ;
  final bool snareAutoTune;
  final double snareManualHz;
  final double snareSensitivity;
  final bool snareTargetRing;
  final bool snareDelta;
  final bool widthEnabled;
  final double widthPercent;
  final bool widthDelta;
  final bool protectionEnabled;
  final double protectionCeilingDb;

  bool get anyEffectEnabled =>
      bassEnabled ||
      fetEnabled ||
      snareEnabled ||
      (widthEnabled && (widthPercent != 100 || widthDelta));

  Map<String, Object> toJson() => {
    'bassEnabled': bassEnabled,
    'bassCutoffHz': bassCutoffHz,
    'bassAmount': bassAmount,
    'bassDelta': bassDelta,
    'fetEnabled': fetEnabled,
    'fetInputDb': fetInputDb,
    'fetOutputDb': fetOutputDb,
    'fetAttackUs': fetAttackUs,
    'fetReleaseMs': fetReleaseMs,
    'fetRatio': fetRatio,
    'fetOversample': fetOversample,
    'fetDelta': fetDelta,
    'snareEnabled': snareEnabled,
    'snareAmountDb': snareAmountDb,
    'snareLengthMs': snareLengthMs,
    'snareQ': snareQ,
    'snareAutoTune': snareAutoTune,
    'snareManualHz': snareManualHz,
    'snareSensitivity': snareSensitivity,
    'snareTargetRing': snareTargetRing,
    'snareDelta': snareDelta,
    'widthEnabled': widthEnabled,
    'widthPercent': widthPercent,
    'widthDelta': widthDelta,
    'protectionEnabled': protectionEnabled,
    'protectionCeilingDb': protectionCeilingDb,
  };

  factory PittEffects.fromJson(Map<String, dynamic> j) {
    const d = PittEffects();
    bool b(String k, bool v) => j[k] is bool ? j[k] as bool : v;
    double n(String k, double v) => j[k] is num ? (j[k] as num).toDouble() : v;
    int i(String k, int v) => j[k] is num ? (j[k] as num).toInt() : v;
    return PittEffects(
      bassEnabled: b('bassEnabled', d.bassEnabled),
      bassCutoffHz: n('bassCutoffHz', d.bassCutoffHz),
      bassAmount: n('bassAmount', d.bassAmount),
      bassDelta: b('bassDelta', d.bassDelta),
      fetEnabled: b('fetEnabled', d.fetEnabled),
      fetInputDb: n('fetInputDb', d.fetInputDb),
      fetOutputDb: n('fetOutputDb', d.fetOutputDb),
      fetAttackUs: n('fetAttackUs', d.fetAttackUs),
      fetReleaseMs: n('fetReleaseMs', d.fetReleaseMs),
      fetRatio: i('fetRatio', d.fetRatio),
      fetOversample: i('fetOversample', d.fetOversample),
      fetDelta: b('fetDelta', d.fetDelta),
      snareEnabled: b('snareEnabled', d.snareEnabled),
      snareAmountDb: n('snareAmountDb', d.snareAmountDb),
      snareLengthMs: n('snareLengthMs', d.snareLengthMs),
      snareQ: n('snareQ', d.snareQ),
      snareAutoTune: b('snareAutoTune', d.snareAutoTune),
      snareManualHz: n('snareManualHz', d.snareManualHz),
      snareSensitivity: n('snareSensitivity', d.snareSensitivity),
      snareTargetRing: b('snareTargetRing', d.snareTargetRing),
      snareDelta: b('snareDelta', d.snareDelta),
      widthEnabled: b('widthEnabled', d.widthEnabled),
      widthPercent: n('widthPercent', d.widthPercent),
      widthDelta: b('widthDelta', d.widthDelta),
      protectionEnabled: b('protectionEnabled', d.protectionEnabled),
      protectionCeilingDb: n('protectionCeilingDb', d.protectionCeilingDb),
    );
  }

  /// Copy with some values replaced, by JSON key (keeps the class short).
  PittEffects copyWithValues(Map<String, Object> changes) =>
      PittEffects.fromJson({...toJson(), ...changes});
}

/// Meter readings from the audio processor inside Flick's standard player.
@immutable
class PittMeters {
  const PittMeters({
    this.live = false,
    this.available = true,
    this.fetGainReductionDb = 0,
    this.fetMakeupDb = 0,
    this.snareBoostDb = 0,
    this.snareLockedHz = 0,
    this.snareBodyHz = 0,
    this.snareRingHz = 0,
    this.snareHits = 0,
    this.protectionGainReductionDb = 0,
    this.diagFormat = '',
    this.diagSkip = '',
    this.diagError = '',
    this.diagProcessed = 0,
    this.diagPassed = 0,
    this.diagAudioAgeMs = -1,
  });

  /// Audio is flowing through the effects right now.
  final bool live;

  /// The effects library loaded on this phone.
  final bool available;
  final double fetGainReductionDb;
  final double fetMakeupDb;
  final double snareBoostDb;
  final double snareLockedHz;
  final double snareBodyHz;
  final double snareRingHz;
  final int snareHits;
  final double protectionGainReductionDb;

  /// Diagnostics: what the processor last saw and did.
  final String diagFormat;
  final String diagSkip;
  final String diagError;
  final double diagProcessed;
  final double diagPassed;
  final double diagAudioAgeMs;

  factory PittMeters.fromMap(Map<dynamic, dynamic> m) {
    double d(String k) => (m[k] as num?)?.toDouble() ?? 0;
    return PittMeters(
      live: m['live'] == true,
      available: m['available'] != false,
      fetGainReductionDb: d('fetGainReductionDb'),
      fetMakeupDb: d('fetMakeupDb'),
      snareBoostDb: d('snareBoostDb'),
      snareLockedHz: d('snareLockedHz'),
      snareBodyHz: d('snareBodyHz'),
      snareRingHz: d('snareRingHz'),
      snareHits: (m['snareHits'] as num?)?.toInt() ?? 0,
      protectionGainReductionDb: d('protectionGainReductionDb'),
      diagFormat: (m['diagFormat'] as String?) ?? '',
      diagSkip: (m['diagSkip'] as String?) ?? '',
      diagError: (m['diagError'] as String?) ?? '',
      diagProcessed: d('diagProcessed'),
      diagPassed: d('diagPassed'),
      diagAudioAgeMs: (m['diagAudioAgeMs'] as num?)?.toDouble() ?? -1,
    );
  }
}

/// Owns the Flick Mod effect settings: persists them and hands them to the
/// effect processor inside Flick's standard player (Media3/ExoPlayer, the
/// engine Flick uses by default), and makes the snare tuner relearn on every
/// new track. No engine switching: the effects run where playback already is.
class PittEffectsService {
  PittEffectsService._();

  static final PittEffectsService instance = PittEffectsService._();

  static const _prefsKey = 'flick_mod_pitt_effects_v1';
  static const _channel = MethodChannel('flick_mod/effects');

  final ValueNotifier<PittEffects> settings = ValueNotifier(
    const PittEffects(),
  );

  Timer? _saveTimer;
  bool _initialized = false;
  String? _lastSongId;

  /// Load saved settings and hand them to Rust before any engine starts.
  Future<void> initialize() async {
    if (_initialized) return;
    _initialized = true;
    try {
      final prefs = await SharedPreferences.getInstance();
      final raw = prefs.getString(_prefsKey);
      if (raw != null) {
        final decoded = jsonDecode(raw);
        if (decoded is Map<String, dynamic>) {
          settings.value = PittEffects.fromJson(decoded);
        }
      }
    } catch (e) {
      debugPrint('[FlickMod] could not load effect settings: $e');
    }
    _push(settings.value);
  }

  /// Start following track changes (snare tuning is per song).
  void attachToPlayer(PlayerService player) {
    player.currentSongNotifier.addListener(() {
      final id = player.currentSongNotifier.value?.id;
      if (id == null || id == _lastSongId) return;
      _lastSongId = id;
      relearnSnare();
    });
  }

  void update(PittEffects next) {
    settings.value = next;
    _push(next);
    _saveTimer?.cancel();
    _saveTimer = Timer(const Duration(milliseconds: 400), _save);
  }

  void reset() => update(const PittEffects());

  void relearnSnare() {
    _channel.invokeMethod<void>('resetSnareTuning').catchError((Object e) {
      debugPrint('[FlickMod] relearn failed: $e');
    });
  }

  Future<PittMeters?> meters() async {
    try {
      final m = await _channel.invokeMethod<Map<dynamic, dynamic>>('meters');
      return m == null ? null : PittMeters.fromMap(m);
    } catch (_) {
      return null;
    }
  }

  void _push(PittEffects s) {
    _channel.invokeMethod<bool>('set', s.toJson()).catchError((Object e) {
      debugPrint('[FlickMod] could not apply effect settings: $e');
      return false;
    });
  }

  Future<void> _save() async {
    try {
      final prefs = await SharedPreferences.getInstance();
      await prefs.setString(_prefsKey, jsonEncode(settings.value.toJson()));
    } catch (e) {
      debugPrint('[FlickMod] could not save effect settings: $e');
    }
  }
}
