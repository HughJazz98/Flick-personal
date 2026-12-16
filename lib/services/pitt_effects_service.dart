import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'package:flick/services/pitt_engine_hint.dart';
import 'package:flick/services/player_service.dart';
import 'package:flick/src/rust/api/pitt_api.dart' as pitt;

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

  pitt.PittEffectsConfig toConfig() => pitt.PittEffectsConfig(
    bassEnabled: bassEnabled,
    bassCutoffHz: bassCutoffHz,
    bassAmount: bassAmount,
    bassDelta: bassDelta,
    fetEnabled: fetEnabled,
    fetInputDb: fetInputDb,
    fetOutputDb: fetOutputDb,
    fetAttackUs: fetAttackUs,
    fetReleaseMs: fetReleaseMs,
    fetRatio: fetRatio,
    fetOversample: fetOversample,
    fetDelta: fetDelta,
    snareEnabled: snareEnabled,
    snareAmountDb: snareAmountDb,
    snareLengthMs: snareLengthMs,
    snareQ: snareQ,
    snareAutoTune: snareAutoTune,
    snareManualHz: snareManualHz,
    snareSensitivity: snareSensitivity,
    snareTargetRing: snareTargetRing,
    snareDelta: snareDelta,
    widthEnabled: widthEnabled,
    widthPercent: widthPercent,
    widthDelta: widthDelta,
    protectionEnabled: protectionEnabled,
    protectionCeilingDb: protectionCeilingDb,
  );
}

/// Owns the Flick Mod effect settings: persists them, pushes them to the Rust
/// engine, keeps playback on the Rust engine while an effect is on, and makes
/// the snare tuner relearn on every new track.
class PittEffectsService {
  PittEffectsService._();

  static final PittEffectsService instance = PittEffectsService._();

  static const _prefsKey = 'flick_mod_pitt_effects_v1';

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
      try {
        pitt.pittResetSnareTuning();
      } catch (_) {}
    });
  }

  void update(PittEffects next) {
    final wasActive = settings.value.anyEffectEnabled;
    settings.value = next;
    _push(next);
    _saveTimer?.cancel();
    _saveTimer = Timer(const Duration(milliseconds: 400), _save);
    if (wasActive != next.anyEffectEnabled) {
      unawaited(
        PlayerService()
            .applyEffectsRouteChange(
              reason: next.anyEffectEnabled
                  ? 'Flick Mod effects on'
                  : 'Flick Mod effects off',
            )
            .catchError((Object e) {
              debugPrint('[FlickMod] engine switch failed: $e');
            }),
      );
    }
  }

  void reset() => update(const PittEffects());

  void relearnSnare() {
    try {
      pitt.pittResetSnareTuning();
    } catch (_) {}
  }

  pitt.PittEffectsMeters? meters() {
    try {
      return pitt.pittGetMeters();
    } catch (_) {
      return null;
    }
  }

  void _push(PittEffects s) {
    PittEngineHint.active = s.anyEffectEnabled;
    try {
      pitt.pittSetEffects(config: s.toConfig());
    } catch (e) {
      debugPrint('[FlickMod] could not apply effect settings: $e');
    }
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
