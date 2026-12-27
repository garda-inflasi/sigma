import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/officer_profile.dart';
import '../../core/formatters.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/motion.dart';
import '../../core/ui/page_header.dart';
import '../../core/ui/states.dart';
import '../../core/view_models/profile_viewmodel.dart';
import '../view_models/edit_profile_viewmodel.dart';
import 'initials_avatar.dart';

class EditProfileScreen extends ConsumerWidget {
  const EditProfileScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final profile = ref.watch(profileViewModelProvider).value;
    return profile == null
        ? PushedPage(
            title: 'Edit profil',
            children: [
              ErrorCard(
                message: 'Data akun belum pernah dimuat.',
                onRetry: () => ref.read(profileViewModelProvider.notifier).refresh(),
              ),
            ],
          )
        : _EditProfileForm(profile);
  }
}

class _EditProfileForm extends ConsumerStatefulWidget {
  const _EditProfileForm(this.profile);

  final OfficerProfile profile;

  @override
  ConsumerState<_EditProfileForm> createState() => _EditProfileFormState();
}

class _EditProfileFormState extends ConsumerState<_EditProfileForm> {
  late final _name = TextEditingController(text: widget.profile.name);
  late final _email = TextEditingController(text: widget.profile.email);
  late final _phone = TextEditingController(text: formatLocalPhone(widget.profile.localPhone));

  @override
  void dispose() {
    _name.dispose();
    _phone.dispose();
    _email.dispose();
    super.dispose();
  }

  bool get _isPhoneValid => EditProfileViewModel.isPhoneValid(_phone.text);
  bool get _isNameValid => EditProfileViewModel.isNameValid(_name.text);

  Future<void> _save() async {
    final toasts = ToastHost.of(context);
    if (!_isNameValid || !_isPhoneValid) {
      return toasts.show('Periksa nama dan nomor telepon', kind: ToastKind.error);
    }
    final viewModel = ref.read(editProfileViewModelProvider.notifier);
    if (!await viewModel.save(name: _name.text, phone: _phone.text)) return;
    if (mounted) await Navigator.maybePop(context);
    toasts.show('Profil diperbarui', kind: ToastKind.success);
  }

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(editProfileViewModelProvider);
    final styles = context.textStyles;
    final profile = widget.profile;
    final name = OfficerProfile(name: _name.text);
    return PushedPage(
      title: 'Edit profil',
      footer: GlButton(
        label: 'Simpan perubahan',
        isBusy: status.isBusy,
        isEnabled: !status.isWaiting,
        onPressed: _save,
      ),
      children: [
        Column(
          spacing: AppDimens.space2,
          children: [
            InitialsAvatar(name.initials, size: 84),
            Text('Inisial dibuat otomatis dari nama', style: styles.caption),
          ],
        ),
        Shake(
          count: status.errorCount,
          child: GlCard(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: AppDimens.cardGap,
              children: [
                GlTextField(
                  label: 'Nama lengkap',
                  controller: _name,
                  maxLength: 100,
                  error: _isNameValid ? null : 'Nama 3 sampai 100 karakter',
                  autofillHints: const [AutofillHints.name],
                  textInputAction: TextInputAction.next,
                  onChanged: (_) => setState(() {}),
                ),
                GlTextField(
                  label: 'Nomor telepon',
                  prefix: '+62',
                  controller: _phone,
                  helper: 'Disimpan dalam format internasional (+62812…)',
                  error: _isPhoneValid ? null : 'Nomor terlihat belum lengkap',
                  keyboardType: TextInputType.phone,
                  autofillHints: const [AutofillHints.telephoneNumberNational],
                  inputFormatters: [
                    FilteringTextInputFormatter.allow(RegExp(r'[\d -]')),
                    LengthLimitingTextInputFormatter(17),
                  ],
                  textInputAction: TextInputAction.done,
                  onChanged: (_) => setState(() {}),
                  onSubmitted: (_) => _save(),
                ),
                GlTextField(
                  label: 'Email',
                  controller: _email,
                  isLocked: true,
                  helper: 'Email hanya bisa diubah oleh koordinator',
                ),
                if (status.message case final message?) InlineMessage(message),
              ],
            ),
          ),
        ),
        GlCard(
          child: Column(
            spacing: AppDimens.space2,
            children: [
              Row(
                children: [
                  Expanded(child: Text('Peran & wilayah', style: styles.sectionTitle)),
                  Text('Diatur admin', style: styles.caption),
                ],
              ),
              _Fact('Peran', value: Text(profile.role, style: styles.body.medium)),
              _Fact(
                'Wilayah tugas',
                value: Text(formatRegion(profile.regencyName ?? 'Semua wilayah'), style: styles.body.medium),
              ),
              if (profile.mayRecord)
                _Fact(
                  'Izin',
                  value: Container(
                    padding: const EdgeInsets.symmetric(horizontal: AppDimens.space2, vertical: 3),
                    decoration: BoxDecoration(
                      color: context.tones.accent.soft,
                      borderRadius: AppDimens.radiusTag,
                    ),
                    child: Text('harga.input', style: styles.code.colored(context.tones.accent.ink)),
                  ),
                ),
            ],
          ),
        ),
      ],
    );
  }
}

class _Fact extends StatelessWidget {
  const _Fact(this.label, {required this.value});

  final String label;
  final Widget value;

  @override
  Widget build(BuildContext context) => Row(
    mainAxisAlignment: MainAxisAlignment.spaceBetween,
    spacing: AppDimens.space3,
    children: [
      Text(label, style: context.textStyles.body.colored(context.colors.textMuted)),
      Flexible(child: value),
    ],
  );
}
