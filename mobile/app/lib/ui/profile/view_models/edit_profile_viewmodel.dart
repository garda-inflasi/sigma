import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/view_models/form_status.dart';
import '../../core/view_models/profile_viewmodel.dart';

final editProfileViewModelProvider = NotifierProvider.autoDispose<EditProfileViewModel, FormStatus>(
  EditProfileViewModel.new,
);

class EditProfileViewModel extends Notifier<FormStatus> with FormSubmission {
  static bool isNameValid(String name) {
    final length = name.trim().length;
    return length >= 3 && length <= 100;
  }

  /// [phone] follows +62. Empty removes the number.
  static bool isPhoneValid(String phone) =>
      RegExp(r'^([1-9]\d{7,12})?$').hasMatch(phone.replaceAll(RegExp(r'[ -]'), ''));

  Future<bool> save({required String name, required String phone}) => submit(
    () => ref.read(profileViewModelProvider.notifier).save(name: name.trim(), phone: phone),
    offlineMessage: 'Butuh sinyal untuk menyimpan profil.',
  );
}
