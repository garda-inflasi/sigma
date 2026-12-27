import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import '../../../routing/routes.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/ui/brand.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/motion.dart';
import '../../core/ui/private_screen.dart';
import '../../core/ui/text_link.dart';
import '../view_models/sign_in_viewmodel.dart';

class SignInScreen extends ConsumerStatefulWidget {
  const SignInScreen({super.key, this.unlockButton});

  /// Shown only while a stored session is locked.
  final Widget? unlockButton;

  @override
  ConsumerState<SignInScreen> createState() => _SignInScreenState();
}

class _SignInScreenState extends ConsumerState<SignInScreen> {
  final _email = TextEditingController();
  final _password = TextEditingController();

  @override
  void initState() {
    super.initState();
    _fillEmail();
  }

  @override
  void dispose() {
    _email.dispose();
    _password.dispose();
    super.dispose();
  }

  Future<void> _fillEmail() async {
    final email = await ref.read(signInViewModelProvider.notifier).lastEmail();
    if (mounted && email != null && _email.text.isEmpty) _email.text = email;
  }

  Future<void> _signIn() async {
    final viewModel = ref.read(signInViewModelProvider.notifier);
    if (ref.read(signInViewModelProvider).isBusy) return;
    FocusScope.of(context).unfocus();
    final step = await viewModel.signIn(_email.text, _password.text);
    if (!mounted) return;
    // The password never outlives a try: not after a refusal, not behind the code screen.
    if (_password.text.isNotEmpty) _password.clear();
    await _goOn(step);
  }

  Future<void> _signInWithGoogle() async {
    if (ref.read(signInViewModelProvider).isBusy) return;
    ToastHost.of(context).show('Membuka pilihan akun Google…');
    FocusScope.of(context).unfocus();
    final step = await ref.read(signInViewModelProvider.notifier).signInWithGoogle();
    if (mounted) await _goOn(step);
  }

  Future<void> _goOn(SignInStep step) async {
    final viewModel = ref.read(signInViewModelProvider.notifier);
    final toasts = ToastHost.of(context);
    switch (step) {
      case SignInStep.refused || SignInStep.cancelled:
        break;
      case SignInStep.needsCode:
        if (mounted) await context.push(Routes.verifyTwoFactor);
      case SignInStep.signedIn:
        TextInput.finishAutofillContext();
        if (viewModel.greeting.isNotEmpty) toasts.show(viewModel.greeting, kind: ToastKind.success);
    }
  }

  @override
  Widget build(BuildContext context) => PrivateScreen(
    child: Scaffold(
      body: SafeArea(
        child: ContentWidth(
          child: CustomScrollView(
            slivers: [
              SliverFillRemaining(
                hasScrollBody: false,
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(
                    AppDimens.signInPadding,
                    AppDimens.signInPadding,
                    AppDimens.signInPadding,
                    AppDimens.space4,
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      const _Welcome(),
                      const SizedBox(height: 26),
                      RiseIn(index: 2, child: _form()),
                      if (widget.unlockButton case final button?) ...[const SizedBox(height: 26), button],
                      const SizedBox(height: AppDimens.space6),
                      const Spacer(),
                      const _Footer(),
                    ],
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    ),
  );

  Widget _form() {
    final status = ref.watch(signInViewModelProvider);
    return Shake(
      count: status.errorCount,
      child: GlCard(
        padding: const EdgeInsets.all(AppDimens.space5),
        borderRadius: AppDimens.radiusLarge,
        shadow: AppDimens.heroShadow,
        child: AutofillGroup(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: AppDimens.cardGap,
            children: [
              GlTextField(
                label: 'Email',
                controller: _email,
                keyboardType: TextInputType.emailAddress,
                textInputAction: TextInputAction.next,
                autofillHints: const [AutofillHints.username, AutofillHints.email],
              ),
              GlTextField(
                label: 'Kata sandi',
                placeholder: 'Masukkan kata sandi',
                controller: _password,
                isPassword: true,
                textInputAction: TextInputAction.done,
                autofillHints: const [AutofillHints.password],
                onSubmitted: (_) => _signIn(),
                labelAction: TextLink(
                  label: 'Lupa kata sandi?',
                  onPressed: () => context.push(Routes.forgotPassword, extra: _email.text),
                ),
              ),
              if (status.message case final message?) InlineMessage(message),
              GlButton(
                label: 'Masuk',
                isBusy: status.isBusy,
                isEnabled: !status.isWaiting,
                onPressed: _signIn,
              ),
              if (ref.watch(googleAvailabilityProvider).value ?? false) ...[
                const _Or(),
                GlButton(
                  label: 'Masuk dengan Google',
                  variant: GlButtonVariant.secondary,
                  leading: const GoogleIcon(),
                  isEnabled: !status.isBusy && !status.isWaiting,
                  onPressed: _signInWithGoogle,
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

class _Or extends StatelessWidget {
  const _Or();

  @override
  Widget build(BuildContext context) {
    final line = Expanded(
      child: ColoredBox(color: context.colors.border, child: const SizedBox(height: 1)),
    );
    return Row(
      spacing: AppDimens.space3,
      children: [
        line,
        Text('atau', style: context.textStyles.caption),
        line,
      ],
    );
  }
}

class _Welcome extends StatelessWidget {
  const _Welcome();

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final styles = context.textStyles;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const AppLogo(size: 56),
        const SizedBox(height: 18),
        RiseIn(
          index: 1,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: 6,
            children: [
              Text(
                'AI GARDA INFLASI',
                semanticsLabel: 'AI Garda Inflasi',
                style: styles.caption.semiBold.colored(colors.accentInk).copyWith(letterSpacing: 0.96),
              ),
              Semantics(header: true, child: Text('Garda Lapangan', style: styles.signInTitle)),
              Text(
                'Catat harga pasar dengan cepat, bahkan tanpa sinyal.',
                style: styles.body.colored(colors.textMuted),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

class _Footer extends StatelessWidget {
  const _Footer();

  @override
  Widget build(BuildContext context) {
    final style = context.textStyles.caption.colored(context.colors.textMuted);
    return Column(
      children: [
        Wrap(
          alignment: WrapAlignment.center,
          crossAxisAlignment: WrapCrossAlignment.center,
          spacing: AppDimens.space1,
          children: [
            Text('Petugas baru?', style: style.sized(13)),
            TextLink(
              label: 'Aktifkan kode undangan',
              onPressed: () => ToastHost.of(context).show('Buka tautan undangan dari email koordinator'),
            ),
          ],
        ),
        Text('FMIPA USK × Kanwil DJPb Aceh', textAlign: TextAlign.center, style: style),
      ],
    );
  }
}
