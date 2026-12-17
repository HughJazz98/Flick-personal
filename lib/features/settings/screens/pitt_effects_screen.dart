import 'dart:async';

import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import 'package:flick/core/constants/app_constants.dart';
import 'package:flick/core/theme/adaptive_color_provider.dart';
import 'package:flick/core/theme/app_colors.dart';
import 'package:flick/features/settings/widgets/settings_widgets.dart';
import 'package:flick/services/pitt_effects_service.dart';
import 'package:flick/services/player_service.dart';

/// Flick Mod: PittPlayer-lite effect chain.
/// Order: Psychoacoustic Bass -> (Flick EQ) -> FET Compressor ->
/// Snare Resonance -> Stereo Width -> Sound Protection.
class PittEffectsScreen extends StatefulWidget {
  const PittEffectsScreen({super.key});

  @override
  State<PittEffectsScreen> createState() => _PittEffectsScreenState();
}

class _PittEffectsScreenState extends State<PittEffectsScreen> {
  final _service = PittEffectsService.instance;
  Timer? _meterTimer;
  PittMeters? _meters;

  @override
  void initState() {
    super.initState();
    _meterTimer = Timer.periodic(const Duration(milliseconds: 120), (_) async {
      final m = await _service.meters();
      if (mounted && m != null) setState(() => _meters = m);
    });
  }

  @override
  void dispose() {
    _meterTimer?.cancel();
    super.dispose();
  }

  void _set(Map<String, Object> changes) {
    _service.update(_service.settings.value.copyWithValues(changes));
  }

  @override
  Widget build(BuildContext context) {
    return SettingsScaffold(
      title: 'Flick Mod Effects',
      body: ValueListenableBuilder<PittEffects>(
        valueListenable: _service.settings,
        builder: (context, s, _) {
          final m = _meters;
          return Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              _EngineNotice(active: s.anyEffectEnabled, meters: m),
              const SizedBox(height: AppConstants.spacingLg),
              ..._bass(s),
              const SizedBox(height: AppConstants.spacingLg),
              ..._fet(s, m),
              const SizedBox(height: AppConstants.spacingLg),
              ..._snare(s, m),
              const SizedBox(height: AppConstants.spacingLg),
              ..._width(s),
              const SizedBox(height: AppConstants.spacingLg),
              ..._protection(s, m),
              const SizedBox(height: AppConstants.spacingLg),
              _Diagnostics(meters: m),
              const SizedBox(height: AppConstants.spacingLg),
              SettingsCard(
                children: [
                  ActionButton(
                    icon: LucideIcons.rotateCcw,
                    title: 'Reset all effects',
                    subtitle: 'Back to defaults (everything off)',
                    onTap: _service.reset,
                  ),
                ],
              ),
              const SizedBox(height: AppConstants.navBarHeight + 40),
            ],
          );
        },
      ),
    );
  }

  List<Widget> _bass(PittEffects s) => [
    const SettingsSectionHeader('Psychoacoustic Bass'),
    SettingsCard(
      children: [
        ToggleSetting(
          icon: LucideIcons.speaker,
          title: 'Psychoacoustic Bass',
          subtitle: 'Adds harmonics so small speakers imply the low end',
          value: s.bassEnabled,
          onChanged: (v) => _set({'bassEnabled': v}),
        ),
        if (s.bassEnabled) ...[
          const SettingsDivider(),
          _ChoiceRow(
            label: 'Cutoff',
            options: const ['60 Hz', '80 Hz', '120 Hz'],
            selected: s.bassCutoffHz <= 70
                ? 0
                : s.bassCutoffHz <= 100
                ? 1
                : 2,
            onSelected: (i) => _set({'bassCutoffHz': const [60, 80, 120][i]}),
          ),
          SliderSetting(
            icon: LucideIcons.audioWaveform,
            title: 'Amount',
            subtitle: 'How much harmonic bass is added',
            value: s.bassAmount,
            displayValue: '${(s.bassAmount * 100).round()}%',
            min: 0,
            max: 1,
            divisions: 100,
            onChanged: (v) => _set({'bassAmount': v}),
          ),
          _DeltaToggle(
            value: s.bassDelta,
            text: 'Delta: hear only the added harmonics',
            onChanged: (v) => _set({'bassDelta': v}),
          ),
        ],
      ],
    ),
  ];

  List<Widget> _fet(PittEffects s, PittMeters? m) => [
    const SettingsSectionHeader('FET Compressor'),
    SettingsCard(
      children: [
        ToggleSetting(
          icon: LucideIcons.gauge,
          title: 'FET Compressor',
          subtitle: '1176-style, auto makeup, oversampled',
          value: s.fetEnabled,
          onChanged: (v) => _set({'fetEnabled': v}),
        ),
        if (s.fetEnabled) ...[
          _MeterLine(
            text: m == null
                ? 'Gain reduction —'
                : 'Gain reduction ${m.fetGainReductionDb.toStringAsFixed(1)} dB'
                      ' · makeup +${m.fetMakeupDb.toStringAsFixed(1)} dB',
            level: m == null ? 0 : (m.fetGainReductionDb / 20).clamp(0, 1),
          ),
          const SettingsDivider(),
          _ChoiceRow(
            label: 'Ratio',
            options: const ['4', '8', '12', '20', 'All'],
            selected: s.fetRatio.clamp(0, 4),
            onSelected: (i) => _set({'fetRatio': i}),
          ),
          _ChoiceRow(
            label: 'Oversampling',
            options: const ['1x', '2x', '4x', '8x'],
            selected: const [1, 2, 4, 8].indexOf(s.fetOversample).clamp(0, 3),
            onSelected: (i) => _set({'fetOversample': const [1, 2, 4, 8][i]}),
          ),
          SliderSetting(
            icon: LucideIcons.arrowDown,
            title: 'Input',
            subtitle: 'Drive into the fixed threshold',
            value: s.fetInputDb.clamp(-24, 36),
            displayValue: '${s.fetInputDb.toStringAsFixed(1)} dB',
            min: -24,
            max: 36,
            divisions: 120,
            onChanged: (v) => _set({'fetInputDb': v}),
          ),
          SliderSetting(
            icon: LucideIcons.arrowUp,
            title: 'Output',
            subtitle: 'Trim after compression',
            value: s.fetOutputDb.clamp(-24, 24),
            displayValue: '${s.fetOutputDb.toStringAsFixed(1)} dB',
            min: -24,
            max: 24,
            divisions: 96,
            onChanged: (v) => _set({'fetOutputDb': v}),
          ),
          SliderSetting(
            icon: LucideIcons.timer,
            title: 'Attack',
            subtitle: '20–800 µs',
            value: s.fetAttackUs.clamp(20, 800),
            displayValue: '${s.fetAttackUs.round()} µs',
            min: 20,
            max: 800,
            divisions: 78,
            onChanged: (v) => _set({'fetAttackUs': v}),
          ),
          SliderSetting(
            icon: LucideIcons.timerReset,
            title: 'Release',
            subtitle: '50–1100 ms',
            value: s.fetReleaseMs.clamp(50, 1100),
            displayValue: '${s.fetReleaseMs.round()} ms',
            min: 50,
            max: 1100,
            divisions: 105,
            onChanged: (v) => _set({'fetReleaseMs': v}),
          ),
          _DeltaToggle(
            value: s.fetDelta,
            text: 'Delta: hear only what the compressor removes',
            onChanged: (v) => _set({'fetDelta': v}),
          ),
        ],
      ],
    ),
  ];

  List<Widget> _snare(PittEffects s, PittMeters? m) {
    String readout() {
      if (m == null) return 'Waiting for audio…';
      final body = m.snareBodyHz > 0 ? '${m.snareBodyHz.round()} Hz' : '—';
      final ring = m.snareRingHz > 0 ? '${m.snareRingHz.round()} Hz' : '—';
      final hits = '${m.snareHits} hits';
      if (m.snareLockedHz > 0) {
        return 'Boosting ${m.snareLockedHz.round()} Hz '
            '(found body $body · ring $ring) · $hits';
      }
      return 'Listening for snare hits… (body $body · ring $ring) · $hits';
    }

    return [
      const SettingsSectionHeader('Snare Resonance'),
      SettingsCard(
        children: [
          ToggleSetting(
            icon: LucideIcons.disc3,
            title: 'Snare Resonance',
            subtitle: 'Learns each song\'s snare and boosts its ring on hits',
            value: s.snareEnabled,
            onChanged: (v) => _set({'snareEnabled': v}),
          ),
          if (s.snareEnabled) ...[
            _MeterLine(
              text: readout(),
              level: m == null ? 0 : (m.snareBoostDb / 18).clamp(0, 1),
            ),
            const SettingsDivider(),
            _ChoiceRow(
              label: 'Boost',
              options: const ['Ring', 'Body'],
              selected: s.snareTargetRing ? 0 : 1,
              onSelected: (i) => _set({'snareTargetRing': i == 0}),
            ),
            SliderSetting(
              icon: LucideIcons.zap,
              title: 'Amount',
              subtitle: 'Boost on each hit',
              value: s.snareAmountDb.clamp(0, 18),
              displayValue: '+${s.snareAmountDb.toStringAsFixed(1)} dB',
              min: 0,
              max: 18,
              divisions: 36,
              onChanged: (v) => _set({'snareAmountDb': v}),
            ),
            SliderSetting(
              icon: LucideIcons.hourglass,
              title: 'Length',
              subtitle: 'How long the ring is held up',
              value: s.snareLengthMs.clamp(30, 600),
              displayValue: '${s.snareLengthMs.round()} ms',
              min: 30,
              max: 600,
              divisions: 57,
              onChanged: (v) => _set({'snareLengthMs': v}),
            ),
            SliderSetting(
              icon: LucideIcons.spline,
              title: 'Q',
              subtitle: 'Narrow = just the ring, wide = more body',
              value: s.snareQ.clamp(0.5, 20),
              displayValue: s.snareQ.toStringAsFixed(1),
              min: 0.5,
              max: 20,
              divisions: 39,
              onChanged: (v) => _set({'snareQ': v}),
            ),
            SliderSetting(
              icon: LucideIcons.activity,
              title: 'Sensitivity',
              subtitle: 'Higher catches softer hits (75–80% suits most)',
              value: s.snareSensitivity.clamp(0, 1),
              displayValue: '${(s.snareSensitivity * 100).round()}%',
              min: 0,
              max: 1,
              divisions: 100,
              onChanged: (v) => _set({'snareSensitivity': v}),
            ),
            const SettingsDivider(),
            ToggleSetting(
              icon: LucideIcons.scanSearch,
              title: 'Auto-tune',
              subtitle: 'Find the snare frequency for each song',
              value: s.snareAutoTune,
              onChanged: (v) => _set({'snareAutoTune': v}),
            ),
            if (!s.snareAutoTune)
              SliderSetting(
                icon: LucideIcons.music4,
                title: 'Frequency',
                subtitle: 'Manual boost frequency',
                value: s.snareManualHz.clamp(100, 1200),
                displayValue: '${s.snareManualHz.round()} Hz',
                min: 100,
                max: 1200,
                divisions: 220,
                onChanged: (v) => _set({'snareManualHz': v}),
              )
            else
              ActionButton(
                icon: LucideIcons.refreshCw,
                title: 'Relearn this song',
                subtitle: 'Forget the found frequency and listen again',
                onTap: _service.relearnSnare,
              ),
            _DeltaToggle(
              value: s.snareDelta,
              text: 'Delta: hear only the boost',
              onChanged: (v) => _set({'snareDelta': v}),
            ),
          ],
        ],
      ),
    ];
  }

  List<Widget> _width(PittEffects s) => [
    const SettingsSectionHeader('Stereo Width'),
    SettingsCard(
      children: [
        ToggleSetting(
          icon: LucideIcons.moveHorizontal,
          title: 'Stereo Width',
          subtitle: 'Mid/side widening',
          value: s.widthEnabled,
          onChanged: (v) => _set({'widthEnabled': v}),
        ),
        if (s.widthEnabled) ...[
          SliderSetting(
            icon: LucideIcons.arrowLeftRight,
            title: 'Width',
            subtitle: '100% = unchanged, 0% = mono',
            value: s.widthPercent.clamp(0, 200),
            displayValue: '${s.widthPercent.round()}%',
            min: 0,
            max: 200,
            divisions: 40,
            onChanged: (v) => _set({'widthPercent': v}),
          ),
          _DeltaToggle(
            value: s.widthDelta,
            text: 'Delta: hear only the side change',
            onChanged: (v) => _set({'widthDelta': v}),
          ),
        ],
      ],
    ),
  ];

  List<Widget> _protection(PittEffects s, PittMeters? m) => [
    const SettingsSectionHeader('Sound Protection'),
    SettingsCard(
      children: [
        ToggleSetting(
          icon: LucideIcons.shieldCheck,
          title: 'Sound Protection',
          subtitle: 'Look-ahead limiter so the effects never clip',
          value: s.protectionEnabled,
          onChanged: (v) => _set({'protectionEnabled': v}),
        ),
        if (s.protectionEnabled) ...[
          _MeterLine(
            text: m == null
                ? 'Limiting —'
                : 'Limiting ${m.protectionGainReductionDb.toStringAsFixed(1)} dB',
            level: m == null
                ? 0
                : (m.protectionGainReductionDb / 12).clamp(0, 1),
          ),
          SliderSetting(
            icon: LucideIcons.ruler,
            title: 'Ceiling',
            subtitle: 'Highest peak allowed',
            value: s.protectionCeilingDb.clamp(-12, 0),
            displayValue: '${s.protectionCeilingDb.toStringAsFixed(1)} dBFS',
            min: -12,
            max: 0,
            divisions: 24,
            onChanged: (v) => _set({'protectionCeilingDb': v}),
          ),
        ],
      ],
    ),
  ];
}

class _EngineNotice extends StatelessWidget {
  const _EngineNotice({required this.active, required this.meters});

  final bool active;
  final PittMeters? meters;

  @override
  Widget build(BuildContext context) {
    final player = PlayerService();
    return ValueListenableBuilder<bool>(
      valueListenable: player.usingRustBackendNotifier,
      builder: (context, onRust, _) {
        final m = meters;
        final String text;
        var good = false;
        if (m != null && !m.available) {
          text = 'The effects library failed to load on this phone.';
        } else if (onRust) {
          text =
              'Flick is using its Rust/bit-perfect engine right now. The '
              'effects run in Flick\'s standard engine, so they are bypassed '
              'until playback is back on it.';
        } else if (!active) {
          text =
              'Turn on any effect below. They run inside Flick\'s standard '
              'player, for local files and Navidrome streams alike.';
        } else if (m != null && m.live) {
          text = 'Effects are running.';
          good = true;
        } else {
          text = 'Effects are on. They start working as soon as music plays.';
        }
        return Container(
          width: double.infinity,
          padding: const EdgeInsets.all(AppConstants.spacingMd),
          decoration: BoxDecoration(
            color: AppColors.glassBackgroundStrong,
            borderRadius: BorderRadius.circular(12),
          ),
          child: Row(
            children: [
              Icon(
                good ? LucideIcons.circleCheck : LucideIcons.info,
                size: 18,
                color: context.adaptiveTextSecondary,
              ),
              const SizedBox(width: AppConstants.spacingSm),
              Expanded(
                child: Text(
                  text,
                  style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                    color: context.adaptiveTextSecondary,
                  ),
                ),
              ),
            ],
          ),
        );
      },
    );
  }
}

class _Diagnostics extends StatelessWidget {
  const _Diagnostics({required this.meters});

  final PittMeters? meters;

  @override
  Widget build(BuildContext context) {
    final m = meters;
    String secs(double frames) =>
        frames <= 0 ? '0' : (frames / 48000).toStringAsFixed(0);
    final lines = m == null
        ? ['No answer from the player yet.']
        : [
            'Last format: ${m.diagFormat.isEmpty ? '—' : m.diagFormat}',
            'Audio last seen: ${m.diagAudioAgeMs < 0 ? 'never' : m.diagAudioAgeMs < 1500 ? 'now' : '${(m.diagAudioAgeMs / 1000).round()} s ago'}',
            'Processed ≈${secs(m.diagProcessed)} s · passed through ≈${secs(m.diagPassed)} s',
            if (m.diagSkip.isNotEmpty) 'Skipping: ${m.diagSkip}',
            if (m.diagError.isNotEmpty) 'Error: ${m.diagError}',
          ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const SettingsSectionHeader('Diagnostics'),
        Container(
          width: double.infinity,
          padding: const EdgeInsets.all(AppConstants.spacingMd),
          decoration: BoxDecoration(
            color: AppColors.glassBackgroundStrong,
            borderRadius: BorderRadius.circular(12),
          ),
          child: SelectableText(
            lines.join('\n'),
            style: Theme.of(context).textTheme.bodySmall?.copyWith(
              color: context.adaptiveTextSecondary,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
        ),
      ],
    );
  }
}

class _MeterLine extends StatelessWidget {
  const _MeterLine({required this.text, required this.level});

  final String text;
  final double level;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(
        AppConstants.spacingLg,
        0,
        AppConstants.spacingLg,
        AppConstants.spacingMd,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            text,
            style: Theme.of(context).textTheme.bodySmall?.copyWith(
              color: context.adaptiveTextSecondary,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
          const SizedBox(height: 6),
          ClipRRect(
            borderRadius: BorderRadius.circular(3),
            child: LinearProgressIndicator(
              value: level,
              minHeight: 4,
              backgroundColor: AppColors.glassBackgroundStrong,
              valueColor: AlwaysStoppedAnimation<Color>(
                AppColors.textPrimary.withValues(alpha: 0.85),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _ChoiceRow extends StatelessWidget {
  const _ChoiceRow({
    required this.label,
    required this.options,
    required this.selected,
    required this.onSelected,
  });

  final String label;
  final List<String> options;
  final int selected;
  final ValueChanged<int> onSelected;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(
        AppConstants.spacingLg,
        AppConstants.spacingSm,
        AppConstants.spacingLg,
        AppConstants.spacingSm,
      ),
      child: Row(
        children: [
          SizedBox(
            width: 96,
            child: Text(
              label,
              style: Theme.of(context).textTheme.titleSmall?.copyWith(
                color: context.adaptiveTextPrimary,
              ),
            ),
          ),
          Expanded(
            child: Wrap(
              spacing: 6,
              runSpacing: 6,
              children: [
                for (var i = 0; i < options.length; i++)
                  GestureDetector(
                    onTap: () => onSelected(i),
                    child: AnimatedContainer(
                      duration: const Duration(milliseconds: 150),
                      padding: const EdgeInsets.symmetric(
                        horizontal: 12,
                        vertical: 7,
                      ),
                      decoration: BoxDecoration(
                        color: i == selected
                            ? AppColors.textPrimary.withValues(alpha: 0.9)
                            : AppColors.glassBackgroundStrong,
                        borderRadius: BorderRadius.circular(8),
                      ),
                      child: Text(
                        options[i],
                        style: TextStyle(
                          fontSize: 13,
                          fontWeight: FontWeight.w600,
                          color: i == selected
                              ? Colors.black
                              : context.adaptiveTextSecondary,
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _DeltaToggle extends StatelessWidget {
  const _DeltaToggle({
    required this.value,
    required this.text,
    required this.onChanged,
  });

  final bool value;
  final String text;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(
        AppConstants.spacingLg,
        0,
        AppConstants.spacingMd,
        AppConstants.spacingSm,
      ),
      child: Row(
        children: [
          Expanded(
            child: Text(
              text,
              style: Theme.of(context).textTheme.bodySmall?.copyWith(
                color: context.adaptiveTextTertiary,
              ),
            ),
          ),
          CustomSwitch(value: value, onChanged: onChanged),
        ],
      ),
    );
  }
}
