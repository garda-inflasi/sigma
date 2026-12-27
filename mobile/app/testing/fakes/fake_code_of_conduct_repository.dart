import 'package:garda_lapangan/data/repositories/code_of_conduct/code_of_conduct_repository.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/code_of_conduct.dart';

import '../models/sample_data.dart';

class FakeCodeOfConductRepository implements CodeOfConductRepository {
  CodeOfConduct? current = SampleData.codeOfConduct;
  AppFailure? failure;
  final accepted = <String>[];

  @override
  Future<CodeOfConduct?> cached() async => current;

  @override
  Future<CodeOfConduct?> load() async => failure == null ? current : throw failure!;

  @override
  Future<void> accept(String version) async {
    accepted.add(version);
    final code = current!;
    current = CodeOfConduct(
      version: code.version,
      title: code.title,
      points: code.points,
      acceptedAt: SampleData.today(8, 10),
    );
  }
}
