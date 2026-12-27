import 'dart:math';

import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/location.dart';
import '../../../domain/models/reference_data.dart';
import '../../core/formatters.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/gl_bottom_sheet.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/mini_map.dart';
import '../../core/ui/pills.dart';
import '../../core/ui/text_link.dart';
import '../view_models/price_entry_viewmodel.dart';

Future<void> showLocationSheet(BuildContext context) =>
    showGlBottomSheet(context, label: 'Lokasi pencatatan', builder: (_) => const LocationSheet());

class LocationSheet extends ConsumerWidget {
  const LocationSheet({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final state = ref.watch(priceEntryViewModelProvider);
    final viewModel = ref.read(priceEntryViewModelProvider.notifier);
    final market = state.market!;
    final location = state.location;
    final distance = viewModel.distance;
    final problem = state.isLocating ? null : state.locationProblem;
    return GlBottomSheet(
      footer: [
        switch (problem) {
          LocationProblem.notAsked || LocationProblem.denied => GlButton(
            label: 'Izinkan lokasi',
            onPressed: () => viewModel.locate(mayAsk: true),
          ),
          LocationProblem.deniedForever => GlButton(
            label: 'Buka pengaturan',
            onPressed: viewModel.openSettings,
          ),
          LocationProblem.unavailable => GlButton(
            label: 'Cari ulang',
            onPressed: () => viewModel.locate(mayAsk: true),
          ),
          null => GlButton(
            label: 'Gunakan lokasi ini',
            isEnabled: location != null,
            onPressed: location == null ? null : () => Navigator.pop(context),
          ),
        },
      ],
      children: [
        Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Semantics(
                    header: true,
                    child: Text('Lokasi pencatatan', style: context.textStyles.sheetTitle),
                  ),
                  Text(
                    '${market.name} · geofence ${market.radiusMeters} m',
                    style: context.textStyles.body.sized(13).colored(context.colors.textMuted),
                  ),
                ],
              ),
            ),
            GlIconButton(
              icon: LucideIcons.refreshCw,
              semanticLabel: 'Perbarui lokasi',
              size: 40,
              isSoft: true,
              isSpinning: state.isLocating,
              onPressed: state.isLocating ? null : () => viewModel.locate(mayAsk: true),
            ),
          ],
        ),
        MiniMap(
          radiusMeters: market.radiusMeters.toDouble(),
          isSearching: state.isLocating,
          position: location == null || distance == null ? null : _position(market, location, distance),
          semanticLabel: state.isLocating
              ? 'Mencari titik GPS'
              : distance == null
              ? 'Posisi Anda belum diketahui'
              : 'Posisi Anda ${_spokenDistance(distance.meters)} dari titik pusat, '
                    '${distance.isWithinRadius ? 'di area pasar' : 'di luar area pasar'}',
        ),
        if (problem != null)
          Text(switch (problem) {
            LocationProblem.notAsked || LocationProblem.denied =>
              'Lokasi dipakai untuk menunjukkan harga dicatat di area pasar. '
                  'Hanya diambil saat Anda mencatat.',
            LocationProblem.deniedForever => 'Izin lokasi dimatikan. Buka pengaturan HP untuk menyalakannya.',
            LocationProblem.unavailable => 'GPS belum mendapat titik. Coba di tempat terbuka.',
          }, style: context.textStyles.body.colored(context.colors.textMedium)),
        if (location != null && distance != null) ...[
          _Chips(location: location, distance: distance),
          Row(
            children: [
              Expanded(
                child: Text(
                  '${formatDistance(distance.meters)} dari titik pusat',
                  style: context.textStyles.body.sized(13).colored(context.colors.textMuted),
                ),
              ),
              TextLink(label: 'Buka di peta ↗', onPressed: viewModel.openMap),
            ],
          ),
          if (!distance.isWithinRadius)
            Text(
              'Harga tetap bisa disimpan. Validator melihat bahwa lokasinya di luar area.',
              style: context.textStyles.caption.colored(context.colors.dangerInk),
            ),
        ],
      ],
    );
  }

  /// The distance and direction on the plane around the market; good to a metre at this scale.
  static MapPosition _position(Market market, RecordedLocation location, MarketDistance distance) {
    final north = location.latitude - market.latitude;
    final east = (location.longitude - market.longitude) * cos(market.latitude * pi / 180);
    final length = sqrt(north * north + east * east);
    final scale = length == 0 ? 0.0 : distance.meters / length;
    return MapPosition(east: east * scale, north: north * scale, isInside: distance.isWithinRadius);
  }

  static String _spokenDistance(double meters) => formatDistance(
    meters,
  ).replaceFirst(RegExp(r' m$'), ' meter').replaceFirst(RegExp(r' km$'), ' kilometer');
}

class _Chips extends StatelessWidget {
  const _Chips({required this.location, required this.distance});

  final RecordedLocation location;
  final MarketDistance distance;

  @override
  Widget build(BuildContext context) {
    final tones = context.tones;
    return Wrap(
      spacing: AppDimens.space2,
      runSpacing: AppDimens.space2,
      children: [
        LocationTag(latitude: location.latitude, longitude: location.longitude, isChip: true),
        _TextChip('±${location.accuracyMeters.round()} m', tones.neutral),
        StatusPill(
          label: distance.isWithinRadius
              ? 'Di area pasar'
              : 'Di luar area · ${formatDistance(distance.meters)}',
          tone: distance.isWithinRadius ? tones.success : tones.danger,
          height: 30,
        ),
        if (location.source == LocationSource.simulated) _TextChip('Simulasi', tones.info),
      ],
    );
  }
}

class _TextChip extends StatelessWidget {
  const _TextChip(this.label, this.tone);

  final String label;
  final Tone tone;

  @override
  Widget build(BuildContext context) => Container(
    constraints: const BoxConstraints(minHeight: 30),
    padding: const EdgeInsets.symmetric(horizontal: 10),
    decoration: BoxDecoration(color: tone.soft, borderRadius: AppDimens.radiusFull),
    child: Row(
      mainAxisSize: MainAxisSize.min,
      children: [Text(label, style: context.textStyles.caption.semiBold.colored(tone.ink))],
    ),
  );
}
