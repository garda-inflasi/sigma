import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/data/repositories/app_version/app_version_repository.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/app_version.dart';
import 'package:garda_lapangan/main.dart';

import '../../../testing/fakes/fake_app_version_repository.dart';

void main() {
  Future<void> pumpApp(WidgetTester tester, FakeAppVersionRepository repository) async {
    await tester.pumpWidget(
      ProviderScope(
        overrides: [appVersionRepositoryProvider.overrideWithValue(repository)],
        child: const GardaLapanganApp(),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('a required update is announced', (tester) async {
    await pumpApp(tester, FakeAppVersionRepository(() async => const AppVersion(isUpdateRequired: true)));
    expect(find.text('Perbarui aplikasi untuk melanjutkan.'), findsOneWidget);
  });

  testWidgets('a failure shows its message and can be retried', (tester) async {
    final repository = FakeAppVersionRepository(() async => throw const AppFailure('Tidak ada koneksi.'));
    await pumpApp(tester, repository);
    expect(find.text('Tidak ada koneksi.'), findsOneWidget);

    repository.onCheck = () async => const AppVersion(isUpdateRequired: false);
    await tester.tap(find.text('Coba lagi'));
    await tester.pumpAndSettle();
    expect(find.text('Garda Lapangan'), findsOneWidget);
  });
}
