/// Every address inside the app, and the only place that maps a screen of the contract to one.
abstract final class Routes {
  static const startup = '/';
  static const updateRequired = '/update-required';
  static const initialSync = '/initial-sync';
  static const signIn = '/sign-in';
  static const verifyTwoFactor = '/sign-in/verify';
  static const forgotPassword = '/sign-in/forgot-password';
  static const resetPassword = '/reset-password';
  static const activation = '/activation';
  static const requiredPassword = '/required-password';
  static const requiredTwoFactor = '/required-two-factor';
  static const tasks = '/tasks';
  static const priceEntry = '/price-entry';
  static const history = '/history';
  static const profile = '/profile';
  static const sync = '/sync';
  static const conflicts = '/conflicts';
  static const editProfile = '/profile/edit';
  static const changePassword = '/profile/password';
  static const twoFactor = '/profile/two-factor';
  static const twoFactorSetup = '/profile/two-factor/setup';
  static const appLock = '/profile/app-lock';
  static const devices = '/profile/devices';
  static const signInHistory = '/profile/sign-in-history';
  static const codeOfConduct = '/profile/code-of-conduct';

  static String conflict(String entryId) => '$conflicts/$entryId';

  /// Reachable without a session.
  static const public = {signIn, verifyTwoFactor, forgotPassword, resetPassword, activation};

  /// Address of the `layar` of an error in the contract. Null for a screen this version does not know.
  static String? forContractScreen(String screen) => switch (screen) {
    'perbarui-aplikasi' => updateRequired,
    'masuk' => signIn,
    'ganti-sandi' => requiredPassword,
    'aktifkan-2fa' => requiredTwoFactor,
    'kode-etik' => codeOfConduct,
    'selesaikan-konflik' => conflicts,
    _ => null,
  };
}
