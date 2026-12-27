import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/motion.dart';
import '../../core/ui/otp_field.dart';
import '../../core/ui/text_link.dart';
import '../view_models/sign_in_viewmodel.dart';
import '../view_models/two_factor_viewmodel.dart';
import 'auth_page.dart';

class TwoFactorScreen extends ConsumerStatefulWidget {
  const TwoFactorScreen({super.key});

  @override
  ConsumerState<TwoFactorScreen> createState() => _TwoFactorScreenState();
}

class _TwoFactorScreenState extends ConsumerState<TwoFactorScreen> {
  final _code = TextEditingController();
  late final TwoFactorViewModel _viewModel;
  bool _isBackupCode = false;

  @override
  void initState() {
    super.initState();
    _viewModel = ref.read(twoFactorViewModelProvider.notifier);
  }

  @override
  void dispose() {
    _code.dispose();
    super.dispose();
  }

  Future<void> _verify() async {
    final toasts = ToastHost.of(context);
    final step = await _viewModel.verify(_code.text, isBackupCode: _isBackupCode);
    switch (step) {
      case TwoFactorStep.refused:
        // An incomplete code may still be finished.
        if (mounted && (_isBackupCode || _code.text.length == OtpField.length)) setState(_code.clear);
      case TwoFactorStep.expired:
        if (mounted) context.pop();
      case TwoFactorStep.signedIn:
        if (_viewModel.greeting.isNotEmpty) toasts.show(_viewModel.greeting, kind: ToastKind.success);
    }
  }

  void _switchKind() => setState(() {
    _isBackupCode = !_isBackupCode;
    _code.clear();
    _viewModel.clearError();
  });

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(twoFactorViewModelProvider);
    final email = ref.watch(signInViewModelProvider.notifier).email;
    final isComplete = _isBackupCode ? _code.text.trim().isNotEmpty : _code.text.length == OtpField.length;
    return PopScope(
      onPopInvokedWithResult: (didPop, _) {
        if (didPop) _viewModel.cancel();
      },
      child: AuthPage(
        icon: LucideIcons.shieldCheck,
        title: 'Verifikasi 2 langkah',
        message: _isBackupCode
            ? 'Masukkan salah satu kode cadangan Anda. Satu kode hanya berlaku sekali.'
            : 'Masukkan 6 digit dari aplikasi autentikator${email.isEmpty ? '' : ' untuk $email'}.',
        footer: [
          GlButton(
            label: 'Verifikasi',
            isBusy: status.isBusy,
            isEnabled: isComplete && !status.isWaiting,
            onPressed: _verify,
          ),
        ],
        children: [
          Shake(
            count: status.errorCount,
            child: _isBackupCode
                ? GlTextField(
                    label: 'Kode cadangan',
                    controller: _code,
                    textInputAction: TextInputAction.done,
                    onChanged: (_) => setState(() {}),
                    onSubmitted: (_) => _verify(),
                  )
                : OtpField(
                    controller: _code,
                    autofocus: true,
                    hasError: status.error != null,
                    onChanged: (_) {
                      _viewModel.clearError();
                      setState(() {});
                    },
                    onSubmitted: _verify,
                  ),
          ),
          if (status.message case final message?) InlineMessage(message),
          Align(
            alignment: Alignment.centerLeft,
            child: TextLink(
              label: _isBackupCode ? 'Pakai kode autentikator' : 'Pakai kode cadangan',
              onPressed: _switchKind,
            ),
          ),
        ],
      ),
    );
  }
}
