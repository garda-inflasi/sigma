import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/network_state.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/brand.dart';
import '../../core/ui/choices.dart';
import '../../core/ui/floating_nav.dart';
import '../../core/ui/gl_bottom_sheet.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/mini_map.dart';
import '../../core/ui/motion.dart';
import '../../core/ui/otp_field.dart';
import '../../core/ui/password_meter.dart';
import '../../core/ui/photo_tile.dart';
import '../../core/ui/pills.dart';
import '../../core/ui/price_card.dart';
import '../../core/ui/price_keypad.dart';
import '../../core/ui/progress.dart';
import '../../core/ui/states.dart';
import '../../core/ui/task_card.dart';
import '../../core/ui/timeline_step.dart';

/// Every component and variant in one place, to compare with `Mobile App.html`.
class GalleryScreen extends StatefulWidget {
  const GalleryScreen({super.key});

  @override
  State<GalleryScreen> createState() => _GalleryScreenState();
}

class _GalleryScreenState extends State<GalleryScreen> {
  int _tab = 0;
  int _segment = 0;
  bool _isOn = true;
  String _price = '68000';
  final _code = TextEditingController(text: '204');

  @override
  void dispose() {
    _code.dispose();
    super.dispose();
  }

  void _openSheet() => showGlBottomSheet<void>(
    context,
    label: 'Contoh lembar',
    builder: (_) => GlBottomSheet(
      footer: [GlButton(label: 'Pakai', onPressed: () => Navigator.pop(context))],
      children: [
        Text('Pasar Peunayong', style: context.textStyles.sheetTitle),
        for (var index = 1; index <= 12; index++) Text('Baris $index', style: context.textStyles.body),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) => Scaffold(
    body: SafeArea(
      bottom: false,
      child: ContentWidth(
        child: ListView(
          padding: const EdgeInsets.all(AppDimens.screenPadding),
          children: [
            for (final MapEntry(key: title, value: widgets) in gallerySections(context).entries) ...[
              Padding(
                padding: const EdgeInsets.only(top: AppDimens.space5, bottom: AppDimens.space2),
                child: Text(title, style: context.textStyles.sectionTitle),
              ),
              for (final widget in widgets)
                Padding(
                  padding: const EdgeInsets.only(bottom: AppDimens.space2),
                  child: Align(alignment: Alignment.centerLeft, child: widget),
                ),
            ],
            const SizedBox(height: AppDimens.space5),
            Text('Interaktif', style: context.textStyles.sectionTitle),
            OtpField(controller: _code),
            const SizedBox(height: AppDimens.space3),
            GlSegmented(
              labels: const ['Semua', 'Di perangkat', 'Di server'],
              selectedIndex: _segment,
              onSelected: (index) => setState(() => _segment = index),
            ),
            GlSwitchRow(
              title: 'Foto hanya lewat Wi-Fi',
              description: 'Harga tetap dikirim lewat data seluler',
              isOn: _isOn,
              onChanged: (value) => setState(() => _isOn = value),
            ),
            GlButton(label: 'Buka lembar', onPressed: _openSheet, variant: GlButtonVariant.secondary),
            for (final kind in ToastKind.values)
              GlButton(
                label: 'Toast ${kind.name}',
                variant: GlButtonVariant.text,
                onPressed: () => ToastHost.of(context).show('Harga terkirim · menunggu validasi', kind: kind),
              ),
            Text(_price, style: context.textStyles.price),
            PriceKeypad(
              onKey: (key) => setState(() => _price = '$_price$key'),
              onDelete: () =>
                  setState(() => _price = _price.isEmpty ? '' : _price.substring(0, _price.length - 1)),
              onClear: () => setState(() => _price = ''),
              onCollapse: () => ToastHost.of(context).show('Keypad diciutkan'),
              saveLabel: 'Kirim harga',
              saveIcon: LucideIcons.send,
              onSave: () => ToastHost.of(context).show('Tersimpan', kind: ToastKind.success),
            ),
            const SizedBox(height: AppDimens.space5),
            FloatingNav(
              items: const [
                NavItem(icon: LucideIcons.clipboardCheck, label: 'Tugas'),
                NavItem(icon: LucideIcons.circlePlus, label: 'Input'),
                NavItem(icon: LucideIcons.history, label: 'Riwayat', badge: 3),
                NavItem(icon: LucideIcons.user, label: 'Profil'),
              ],
              selectedIndex: _tab,
              onSelected: (index) => setState(() => _tab = index),
            ),
            const SizedBox(height: 40),
          ],
        ),
      ),
    ),
  );
}

/// Shared with the golden tests, so both always show the same variants.
Map<String, List<Widget>> gallerySections(BuildContext context) {
  final tones = context.tones;
  void nothing() {}
  Widget row(List<Widget> children) =>
      Wrap(spacing: 8, runSpacing: 8, crossAxisAlignment: WrapCrossAlignment.center, children: children);
  return {
    'Merek': [
      row([const AppLogo(size: 56), const AppLogo(), const GoogleIcon()]),
    ],
    'Tombol': [
      GlButton(label: 'Masuk', onPressed: nothing),
      GlButton(label: 'Mengirim', onPressed: nothing, isBusy: true),
      GlButton(label: 'Verifikasi', onPressed: nothing, isEnabled: false),
      GlButton(
        label: 'Masuk dengan Google',
        leading: const GoogleIcon(),
        onPressed: nothing,
        variant: GlButtonVariant.secondary,
      ),
      GlButton(
        label: 'Buka dengan sidik jari',
        leading: const Icon(LucideIcons.fingerprint),
        onPressed: nothing,
        variant: GlButtonVariant.soft,
        size: GlButtonSize.medium,
      ),
      GlButton(
        label: 'Keluar tanpa sinkron',
        onPressed: nothing,
        variant: GlButtonVariant.danger,
        size: GlButtonSize.small,
      ),
      row([
        GlButton(
          label: 'Mulai isi',
          onPressed: nothing,
          variant: GlButtonVariant.soft,
          size: GlButtonSize.compact,
          isExpanded: false,
        ),
        GlButton(
          label: 'Ganti',
          trailingIcon: LucideIcons.chevronDown,
          onPressed: nothing,
          variant: GlButtonVariant.secondary,
          size: GlButtonSize.compact,
          isExpanded: false,
        ),
        GlButton(
          label: 'Lupa kata sandi?',
          onPressed: nothing,
          variant: GlButtonVariant.text,
          size: GlButtonSize.compact,
          isExpanded: false,
        ),
        GlIconButton(icon: LucideIcons.chevronLeft, semanticLabel: 'Kembali', onPressed: nothing),
        GlIconButton(
          icon: LucideIcons.locateFixed,
          semanticLabel: 'Perbarui lokasi',
          onPressed: nothing,
          size: 40,
          isSoft: true,
        ),
      ]),
    ],
    'Pil': [
      row([
        StatusPill(label: 'Selesai', tone: tones.success),
        StatusPill(label: 'Menunggu', tone: tones.warning, height: 24),
        StatusPill(label: 'Ditolak', tone: tones.danger, height: 22),
        StatusPill(label: 'Berjalan', tone: tones.accent, isLive: true),
        StatusPill(label: 'Belum', tone: tones.neutral),
        StatusPill(label: 'Tunggu Wi-Fi', tone: tones.info),
      ]),
      row([
        for (final state in const [
          SyncOffline(3),
          SyncOffline(0),
          SyncSending(2),
          SyncWaiting(4),
          SyncConflicts(1),
          SyncDone(),
        ])
          SyncPill(state: state, onPressed: nothing),
      ]),
      row([for (final state in NetworkState.values) NetworkPill(state: state, onPressed: nothing)]),
      row([
        GlChip(label: 'Semua', count: 4, isSelected: true, onPressed: nothing),
        GlChip(label: 'Berjalan', count: 1, isSelected: false, onPressed: nothing),
        GlChip(label: 'Pasar Peunayong', isSelected: false, onPressed: nothing, height: 34),
      ]),
      row(const [
        LocationTag(latitude: 5.5631, longitude: 95.3218),
        LocationTag(latitude: null, longitude: null),
        LocationTag(latitude: 5.5631, longitude: 95.3218, isChip: true),
      ]),
    ],
    'Isian': [
      const GlTextField(label: 'Email', placeholder: 'nama@contoh.go.id'),
      const GlTextField(label: 'Kata sandi', placeholder: 'Masukkan kata sandi', isPassword: true),
      const GlTextField(label: 'Nomor telepon', prefix: '+62', error: 'Nomor terlihat belum lengkap'),
      const GlTextField(
        label: 'Email',
        placeholder: 'aulia@contoh.go.id',
        isLocked: true,
        helper: 'Email hanya bisa diubah oleh koordinator',
      ),
      for (var score = 0; score <= 4; score++) PasswordMeter(score: score),
      const RequirementRow(label: 'Minimal 12 karakter', isMet: true),
      const RequirementRow(label: 'Mengandung angka', isMet: false),
      row(const [
        GlSwitch(isOn: true),
        GlSwitch(isOn: false),
        GlSwitch(isOn: true, isLocked: true),
        GlRadio(isSelected: true),
        GlRadio(isSelected: false),
      ]),
      GlCheckboxRow(label: 'Saya telah membaca dan menyetujui', isChecked: true, onChanged: (_) {}),
      GlCheckboxRow(label: 'Saya telah membaca dan menyetujui', isChecked: false, onChanged: (_) {}),
    ],
    'Harga': [
      PriceCard(
        commodityName: 'Cabai Merah Keriting',
        commodityDetail: 'CBM-KRT · per kg',
        price: '',
        median: const MedianLine(label: 'Median 7 hari', value: 'Rp 62.500', verdict: 'Ketik harga'),
        onChangeCommodity: nothing,
      ),
      PriceCard(
        commodityName: 'Cabai Merah Keriting',
        commodityDetail: 'CBM-KRT · per kg',
        price: '68.000',
        median: MedianLine(
          label: 'Median 7 hari',
          value: 'Rp 62.500',
          verdict: '+8,8% · Naik tajam',
          tone: tones.sharpRise,
        ),
        note: const PriceNote('Jauh dari median, periksa lagi sebelum kirim.', isWarning: true),
        onChangeCommodity: nothing,
      ),
      PriceCard(
        commodityName: 'Bawang Merah',
        commodityDetail: 'BWM-LKL · per kg',
        price: '100.000.000',
        median: const MedianLine(label: 'Belum ada pembanding'),
        note: const PriceNote('Sudah tercatat Rp 42.000 pukul 09.12 · simpan untuk mengganti'),
        onChangeCommodity: nothing,
        isCompact: true,
      ),
      PriceKeypad(
        onKey: (_) {},
        onDelete: nothing,
        onClear: nothing,
        onCollapse: nothing,
        saveLabel: 'Simpan ke perangkat',
        saveIcon: LucideIcons.save,
        onSave: nothing,
        isCompact: true,
      ),
      KeypadPill(onPressed: nothing),
    ],
    'Lokasi dan foto': [
      const MiniMap(
        radiusMeters: 500,
        position: MapPosition(east: 90, north: 80, isInside: true),
        semanticLabel: 'Posisi Anda 120 meter dari titik pusat, di area pasar',
      ),
      const MiniMap(
        radiusMeters: 500,
        position: MapPosition(east: 1200, north: -200, isInside: false),
        semanticLabel: 'Posisi Anda 1,2 km dari titik pusat, di luar area pasar',
      ),
      const MiniMap(radiusMeters: 500, isSearching: true, semanticLabel: 'Mencari titik GPS'),
      row(const [
        PhotoTile(state: PhotoTileState.none, size: 40),
        PhotoTile(state: PhotoTileState.none, size: 48, name: 'Bawang Merah'),
        PhotoTile(state: PhotoTileState.compressing, size: 40),
        PhotoTile(state: PhotoTileState.failed, size: 48),
      ]),
      const PhotoTile(state: PhotoTileState.none, message: 'Tanpa foto'),
    ],
    'Kemajuan dan perjalanan': [
      row(const [ProgressRing(value: 0.3), ProgressRing(value: 0), ProgressRing(value: 1)]),
      const ProgressBar(value: 0.6),
      const ProgressBar(value: 0.3, height: 6),
      const ProgressBar(value: 0.9, height: 5),
      TaskCard(
        marketName: 'Pasar Peunayong',
        detail: 'BNA-PNY · Harga eceran',
        statusLabel: 'Berjalan',
        tone: tones.accent,
        done: 5,
        total: 8,
        dueLabel: 'Tenggat 11.00',
        onPressed: nothing,
      ),
      TaskCard(
        marketName: 'Pasar Lambaro',
        detail: 'ABR-LMB · Harga eceran',
        statusLabel: 'Terlambat',
        tone: tones.danger,
        done: 2,
        total: 6,
        dueLabel: 'Lewat tenggat 09.00',
        isLate: true,
        onPressed: nothing,
      ),
      const TimelineStep(
        title: 'Disimpan di HP',
        description: '09.12 · ID lokal dibuat',
        state: TimelineState.done,
      ),
      const TimelineStep(
        title: 'Terkirim ke server',
        description: 'Menunggu sinyal',
        state: TimelineState.current,
      ),
      const TimelineStep(
        title: 'Foto belum terunggah',
        description: 'Gagal karena sinyal, bisa diulang',
        state: TimelineState.failed,
      ),
      const TimelineStep(
        title: 'Validasi',
        description: 'Menunggu giliran validasi',
        state: TimelineState.upcoming,
        isLast: true,
      ),
    ],
    'Keadaan': [
      const EmptyState(title: 'Tidak ada tugas dengan status ini.'),
      const EmptyState(
        icon: LucideIcons.check,
        isDone: true,
        title: 'Antrean kosong',
        description: 'Semua harga dan foto sudah di server.',
      ),
      ErrorCard(message: 'Belum ada sinyal. Coba lagi nanti.', requestId: '0190a5b2', onRetry: nothing),
      const Shimmer(height: 80, width: double.infinity, borderRadius: AppDimens.radiusCard),
      for (final kind in ToastKind.values) GlToast(message: 'Harga terkirim · menunggu validasi', kind: kind),
    ],
  };
}
