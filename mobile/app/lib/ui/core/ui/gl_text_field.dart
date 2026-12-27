import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_motion.dart';
import '../themes/app_text_styles.dart';

class GlTextField extends StatefulWidget {
  const GlTextField({
    super.key,
    required this.label,
    this.controller,
    this.placeholder,
    this.helper,
    this.error,
    this.prefix,
    this.labelAction,
    this.isPassword = false,
    this.isLocked = false,
    this.maxLines = 1,
    this.maxLength,
    this.keyboardType,
    this.textInputAction,
    this.autofillHints,
    this.inputFormatters,
    this.onChanged,
    this.onSubmitted,
    this.focusNode,
  });

  final String label;
  final TextEditingController? controller;
  final String? placeholder;
  final String? helper;

  /// Replaces [helper] and is announced.
  final String? error;

  /// Fixed text before the input, e.g. `+62`.
  final String? prefix;

  /// Link at the right end of the label.
  final Widget? labelAction;
  final bool isPassword;
  final bool isLocked;
  final int maxLines;
  final int? maxLength;
  final TextInputType? keyboardType;
  final TextInputAction? textInputAction;
  final Iterable<String>? autofillHints;
  final List<TextInputFormatter>? inputFormatters;
  final ValueChanged<String>? onChanged;
  final ValueChanged<String>? onSubmitted;
  final FocusNode? focusNode;

  @override
  State<GlTextField> createState() => _GlTextFieldState();
}

class _GlTextFieldState extends State<GlTextField> {
  FocusNode? _ownFocus;
  bool _isRevealed = false;

  FocusNode get _focus => widget.focusNode ?? (_ownFocus ??= FocusNode());

  @override
  void dispose() {
    _ownFocus?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final styles = context.textStyles;
    final error = widget.error;
    final input = TextField(
      controller: widget.controller,
      focusNode: _focus,
      readOnly: widget.isLocked,
      obscureText: widget.isPassword && !_isRevealed,
      // A password never enters the keyboard's dictionary.
      autocorrect: !widget.isPassword,
      enableSuggestions: !widget.isPassword,
      maxLines: widget.maxLines,
      minLines: widget.maxLines > 1 ? widget.maxLines : null,
      maxLength: widget.maxLength,
      buildCounter: (_, {required currentLength, required isFocused, required maxLength}) => null,
      keyboardType: widget.keyboardType,
      textInputAction: widget.textInputAction,
      autofillHints: widget.autofillHints,
      inputFormatters: widget.inputFormatters,
      onChanged: widget.onChanged,
      onSubmitted: widget.onSubmitted,
      style: styles.body.sized(15).colored(widget.isLocked ? colors.textMedium : colors.text),
      decoration: InputDecoration(
        isCollapsed: true,
        border: InputBorder.none,
        hintText: widget.placeholder,
        hintMaxLines: widget.maxLines,
        hintStyle: styles.body.sized(15).colored(colors.textMuted),
        contentPadding: const EdgeInsets.symmetric(vertical: 13),
      ),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Row(
          children: [
            Expanded(
              child: ExcludeSemantics(
                child: Text(
                  widget.label,
                  style: styles.body.medium.copyWith(fontSize: 13, height: 18 / 13, color: colors.textMedium),
                ),
              ),
            ),
            ?widget.labelAction,
          ],
        ),
        if (widget.labelAction == null) const SizedBox(height: 6),
        ListenableBuilder(
          listenable: _focus,
          builder: (_, child) {
            final isFocused = _focus.hasFocus && !widget.isLocked;
            return AnimatedContainer(
              duration: AppMotion.of(context).press,
              constraints: const BoxConstraints(minHeight: 48),
              padding: const EdgeInsets.only(left: AppDimens.cardGap),
              decoration: BoxDecoration(
                color: widget.isLocked ? colors.fillStrong : colors.surface,
                borderRadius: AppDimens.radiusField,
                border: Border.all(
                  width: isFocused ? 1.5 : 1,
                  color: error != null
                      ? colors.danger
                      : isFocused
                      ? colors.accent
                      : widget.isLocked
                      ? colors.border
                      : colors.fieldBorder,
                ),
                boxShadow: isFocused ? [BoxShadow(color: colors.focusRing, spreadRadius: 4)] : null,
              ),
              child: child,
            );
          },
          child: Row(
            children: [
              if (widget.prefix != null) ...[
                Text(widget.prefix!, style: styles.body.medium.sized(15).colored(colors.textMedium)),
                const SizedBox(width: AppDimens.space2),
              ],
              Expanded(
                child: Semantics(label: widget.label, child: input),
              ),
              if (widget.isPassword)
                IconButton(
                  onPressed: () => setState(() => _isRevealed = !_isRevealed),
                  tooltip: _isRevealed ? 'Sembunyikan kata sandi' : 'Tampilkan kata sandi',
                  icon: Icon(
                    _isRevealed ? LucideIcons.eyeOff : LucideIcons.eye,
                    size: 20,
                    color: colors.textMuted,
                  ),
                )
              else if (widget.isLocked)
                Padding(
                  padding: const EdgeInsets.only(right: AppDimens.cardGap),
                  child: Icon(LucideIcons.lock, size: 16, color: colors.textMuted),
                )
              else
                const SizedBox(width: AppDimens.cardGap),
            ],
          ),
        ),
        if (error ?? widget.helper case final note?) ...[
          const SizedBox(height: 6),
          InlineMessage(note, isError: error != null),
        ],
      ],
    );
  }
}

/// Note under a field or form. An error is announced as soon as it appears.
class InlineMessage extends StatelessWidget {
  const InlineMessage(this.message, {super.key, this.isError = true});

  final String message;
  final bool isError;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    return Semantics(
      liveRegion: isError,
      child: Text(
        message,
        style: context.textStyles.caption.sized(13).colored(isError ? colors.dangerInk : colors.textMuted),
      ),
    );
  }
}
