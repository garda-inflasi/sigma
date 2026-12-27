import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_motion.dart';
import '../themes/app_text_styles.dart';
import 'motion.dart';

/// Six boxes over one hidden field, so paste, autofill and screen readers see a single code.
class OtpField extends StatefulWidget {
  const OtpField({
    super.key,
    required this.controller,
    this.onChanged,
    this.onSubmitted,
    this.hasError = false,
    this.boxHeight = 56,
    this.autofocus = false,
  });

  static const length = 6;

  final TextEditingController controller;
  final ValueChanged<String>? onChanged;
  final VoidCallback? onSubmitted;
  final bool hasError;

  /// 56 when signing in, 52 when setting up.
  final double boxHeight;
  final bool autofocus;

  @override
  State<OtpField> createState() => _OtpFieldState();
}

class _OtpFieldState extends State<OtpField> {
  final _focus = FocusNode();

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Stack(
    children: [
      ExcludeSemantics(
        child: ListenableBuilder(
          listenable: Listenable.merge([widget.controller, _focus]),
          builder: (_, _) => Row(
            spacing: AppDimens.space2,
            children: [for (var index = 0; index < OtpField.length; index++) Expanded(child: _box(index))],
          ),
        ),
      ),
      Positioned.fill(
        child: Semantics(
          label: 'Kode 6 digit',
          child: TextField(
            controller: widget.controller,
            focusNode: _focus,
            autofocus: widget.autofocus,
            keyboardType: TextInputType.number,
            textInputAction: TextInputAction.done,
            autofillHints: const [AutofillHints.oneTimeCode],
            inputFormatters: [
              FilteringTextInputFormatter.digitsOnly,
              LengthLimitingTextInputFormatter(OtpField.length),
            ],
            onChanged: widget.onChanged,
            onSubmitted: (_) => widget.onSubmitted?.call(),
            showCursor: false,
            enableInteractiveSelection: true,
            expands: true,
            maxLines: null,
            style: context.textStyles.body.colored(Colors.transparent),
            decoration: const InputDecoration(border: InputBorder.none, isCollapsed: true),
          ),
        ),
      ),
    ],
  );

  Widget _box(int index) {
    final colors = context.colors;
    final code = widget.controller.text;
    final isActive = _focus.hasFocus && index == code.length.clamp(0, OtpField.length - 1);
    final digit = index < code.length ? code[index] : '';
    return AnimatedContainer(
      duration: AppMotion.of(context).press,
      height: widget.boxHeight,
      alignment: Alignment.center,
      decoration: BoxDecoration(
        color: colors.surface,
        borderRadius: widget.boxHeight >= 56 ? AppDimens.radiusMedium : AppDimens.radiusField,
        border: Border.all(
          width: isActive ? 1.5 : 1,
          color: widget.hasError
              ? colors.danger
              : isActive
              ? colors.accent
              : colors.fieldBorder,
        ),
        boxShadow: isActive ? [BoxShadow(color: colors.focusRing, spreadRadius: 4)] : null,
      ),
      child: digit.isEmpty && isActive
          ? const Caret(height: 24)
          : MediaQuery.withNoTextScaling(child: Text(digit, style: context.textStyles.keypadDigit.sized(24))),
    );
  }
}
