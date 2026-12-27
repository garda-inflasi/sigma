import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// Settings that live in several files and must say the same thing.
void main() {
  Map<String, dynamic> config(String name) =>
      jsonDecode(File('config/$name.json').readAsStringSync()) as Map<String, dynamic>;
  final manifest = File('android/app/src/main/AndroidManifest.xml').readAsStringSync();
  final infoPlist = File('ios/Runner/Info.plist').readAsStringSync();
  final project = File('ios/Runner.xcodeproj/project.pbxproj').readAsStringSync();

  test('links: https, two pages, no scheme of our own, and never handled by Flutter itself', () {
    Iterable<String?> values(String attribute) =>
        RegExp('<data android:$attribute="([^"]+)"').allMatches(manifest).map((match) => match.group(1));
    expect(values('scheme'), ['https']);
    expect(values('path'), ['/reset-password', '/aktivasi']);
    expect(manifest, contains(RegExp(r'flutter_deeplinking_enabled"\s+android:value="false"')));
    expect(infoPlist, contains(RegExp(r'FlutterDeepLinkingEnabled</key>\s+<false/>')));
    expect(infoPlist, isNot(contains('CFBundleURLSchemes')));
  });

  test('the site of the emails is the same for Dart, Android and iOS', () {
    for (final (flavor, name) in [('staging', 'Garda Staging'), ('prod', 'Garda Lapangan')]) {
      final hosts = RegExp(
        'APP_DISPLAY_NAME = "$name";[^}]*?PUBLIC_HOST = "([^"]*)"',
      ).allMatches(project).map((match) => match.group(1));
      expect(hosts.toSet(), {config(flavor)['PUBLIC_HOST']}, reason: flavor);
    }
  });

  test('no notifications are prepared before somebody signs in', () {
    expect(manifest, contains(RegExp(r'firebase_messaging_auto_init_enabled"\s+android:value="false"')));
    expect(infoPlist, contains(RegExp(r'FirebaseMessagingAutoInitEnabled</key>\s+<false/>')));
  });

  test('the template has every setting the app reads, without a value', () {
    final read = RegExp(r"fromEnvironment\('(\w+)'\)")
        .allMatches(File('lib/config/app_config.dart').readAsStringSync())
        .map((match) => match.group(1))
        .toSet();
    final template = config('local.example');
    expect({...template.keys, ...config('staging').keys}, read);
    expect(template.values.toSet(), {''});
  });

  test('no key or project file is in git', () {
    final tracked = Process.runSync('git', ['ls-files', '.']).stdout as String;
    expect(
      tracked,
      isNot(
        contains(
          RegExp(
            r'google-services\.json|GoogleService-Info|\.local\.json|\.jks|\.keystore|\.p8|\.p12|key\.properties',
          ),
        ),
      ),
    );
  });
}
