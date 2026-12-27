import '../../../domain/models/code_of_conduct.dart';
import '../../../domain/models/location.dart';
import '../../../domain/models/price_entry.dart';
import '../../../domain/models/reference_data.dart';
import '../../../domain/models/sync_overview.dart';
import '../../../domain/models/task.dart';
import 'generated/api/code_of_conduct.dart' as sdk;
import 'generated/api/price.dart' as sdk;
import 'generated/api/reference_data.dart' as sdk;
import 'generated/api/sync.dart' as sdk;
import 'generated/api/tasks.dart' as sdk;

/// Times cross the bridge as milliseconds since 1970.
DateTime _time(int milliseconds) => DateTime.fromMillisecondsSinceEpoch(milliseconds, isUtc: true);
DateTime? _optionalTime(int? milliseconds) => milliseconds == null ? null : _time(milliseconds);

extension ReferenceDataConverter on sdk.ReferenceData {
  ReferenceData toDomain() => ReferenceData(
    markets: [
      for (final market in markets)
        Market(
          id: market.id,
          name: market.name,
          regencyCode: market.regencyCode,
          latitude: market.latitude,
          longitude: market.longitude,
          radiusMeters: market.radiusMeters,
        ),
    ],
    commodities: [
      for (final commodity in commodities)
        Commodity(id: commodity.id, name: commodity.name, unit: commodity.unit),
    ],
  );
}

extension CodeOfConductConverter on sdk.CodeOfConduct {
  CodeOfConduct toDomain() => CodeOfConduct(
    version: version,
    title: title,
    points: [for (final point in points) CodeOfConductPoint(point.text, title: point.title)],
    acceptedAt: _optionalTime(acceptedAt),
  );
}

extension PriceTypeConverter on PriceType {
  sdk.PriceType toSdk() => switch (this) {
    PriceType.retail => sdk.PriceType.retail,
    PriceType.producer => sdk.PriceType.producer,
  };
}

extension SdkPriceTypeConverter on sdk.PriceType {
  PriceType toDomain() => switch (this) {
    sdk.PriceType.retail => PriceType.retail,
    sdk.PriceType.producer => PriceType.producer,
  };
}

extension ServerStatusConverter on sdk.ServerStatus {
  ServerStatus toDomain() => switch (this) {
    sdk.ServerStatus.draft => ServerStatus.draft,
    sdk.ServerStatus.submitted => ServerStatus.submitted,
    sdk.ServerStatus.validated => ServerStatus.validated,
    sdk.ServerStatus.published => ServerStatus.published,
    sdk.ServerStatus.rejected => ServerStatus.rejected,
    sdk.ServerStatus.conflict => ServerStatus.conflict,
  };
}

extension RecordedLocationConverter on RecordedLocation {
  sdk.Location toSdk() => sdk.Location(
    latitude: latitude,
    longitude: longitude,
    accuracyMeters: accuracyMeters,
    source: switch (source) {
      LocationSource.gps => sdk.LocationSource.gps,
      LocationSource.network => sdk.LocationSource.network,
      LocationSource.simulated => sdk.LocationSource.simulated,
    },
  );
}

extension NewPriceConverter on NewPrice {
  sdk.NewPriceEntry toSdk() => sdk.NewPriceEntry(
    marketId: marketId,
    commodityId: commodityId,
    priceType: priceType.toSdk(),
    price: price,
    location: location?.toSdk(),
    taskId: taskId,
    photoPath: photoPath,
    replaces: replaces,
  );
}

extension QueuedEntryConverter on sdk.QueuedEntry {
  PriceEntry toDomain() => PriceEntry(
    localId: localId,
    serverId: serverId,
    marketId: marketId,
    marketName: marketName,
    commodityId: commodityId,
    commodityName: commodityName,
    unit: unit,
    priceType: priceType.toDomain(),
    price: price,
    recordedAt: _time(recordedAt),
    location: switch (location) {
      final location? => RecordedLocation(
        latitude: location.latitude,
        longitude: location.longitude,
        accuracyMeters: location.accuracyMeters,
        source: switch (location.source) {
          sdk.LocationSource.gps => LocationSource.gps,
          sdk.LocationSource.network => LocationSource.network,
          sdk.LocationSource.simulated => LocationSource.simulated,
        },
        foundAt: _time(recordedAt),
      ),
      null => null,
    },
    taskId: taskId,
    state: switch (state) {
      sdk.EntryState.pending => EntryState.pending,
      sdk.EntryState.sending => EntryState.sending,
      sdk.EntryState.photoPending => EntryState.photoPending,
      sdk.EntryState.done => EntryState.done,
      sdk.EntryState.conflict => EntryState.conflict,
      sdk.EntryState.rejected => EntryState.rejected,
    },
    photoState: switch (photoState) {
      sdk.PhotoState.none => PhotoState.none,
      sdk.PhotoState.local => PhotoState.local,
      sdk.PhotoState.waitingForWifi => PhotoState.waitingForWifi,
      sdk.PhotoState.failed => PhotoState.failed,
      sdk.PhotoState.uploaded => PhotoState.uploaded,
    },
    serverStatus: serverStatus?.toDomain(),
    conflict: switch (conflict) {
      final conflict? => PriceConflict(
        otherPrice: conflict.otherPrice,
        otherRecordedAt: _optionalTime(conflict.otherRecordedAt),
        median: conflict.median,
        acceptsNote: conflict.acceptsNote,
      ),
      null => null,
    },
    problem: problem,
  );
}

extension SyncOverviewConverter on sdk.SyncOverview {
  SyncOverview toDomain() => SyncOverview(
    entries: [for (final entry in entries) entry.toDomain()],
    isRunning: isRunning,
    sent: sent,
    total: total,
    unsentCount: unsentCount,
    waitingJobCount: waitingJobCount,
    conflictCount: conflictCount,
    lastSyncedAt: _optionalTime(lastSyncedAt),
    isAutomatic: isAutomatic,
    doPhotosNeedWifi: doPhotosNeedWifi,
    isAcceptanceRequired: isAcceptanceRequired,
  );
}

extension SyncTriggerConverter on SyncTrigger {
  sdk.SyncTrigger toSdk() => switch (this) {
    SyncTrigger.manual => sdk.SyncTrigger.manual,
    SyncTrigger.automatic => sdk.SyncTrigger.automatic,
    SyncTrigger.signalRestored => sdk.SyncTrigger.signalRestored,
    SyncTrigger.background => sdk.SyncTrigger.background,
  };
}

extension SyncSummaryConverter on sdk.SyncSummary {
  SyncResult toDomain() => SyncResult(
    switch (outcome) {
      sdk.SyncOutcome.finished => SyncOutcome.finished,
      sdk.SyncOutcome.interrupted => SyncOutcome.interrupted,
      sdk.SyncOutcome.skipped => SyncOutcome.skipped,
    },
    notices: notices,
    message: error?.message,
  );
}

extension TaskConverter on sdk.Task {
  FieldTask toDomain() => FieldTask(
    id: id,
    marketId: marketId,
    marketName: marketName,
    priceType: priceType.toDomain(),
    status: switch (status) {
      sdk.TaskStatus.notStarted => TaskStatus.notStarted,
      sdk.TaskStatus.inProgress => TaskStatus.inProgress,
      sdk.TaskStatus.overdue => TaskStatus.overdue,
      sdk.TaskStatus.completed => TaskStatus.completed,
    },
    completedCount: completedCount,
    target: target,
    dueAt: _time(dueAt),
    isCompletionQueued: isCompletionQueued,
  );
}

extension TaskDetailConverter on sdk.TaskDetail {
  TaskDetail toDomain() => TaskDetail(task.toDomain(), [for (final item in items) item.toDomain()]);
}

extension TaskItemConverter on sdk.TaskItem {
  TaskItem toDomain() => TaskItem(
    commodityId: commodityId,
    name: name,
    unit: unit,
    state: switch (state) {
      sdk.TaskItemState_NotFilled() => TaskItemState.notFilled,
      sdk.TaskItemState_Rejected() => TaskItemState.rejected,
      sdk.TaskItemState_OnPhone() => TaskItemState.onPhone,
      sdk.TaskItemState_PhotoPending() => TaskItemState.photoPending,
      sdk.TaskItemState_OnServer() => TaskItemState.onServer,
    },
    serverStatus: switch (state) {
      sdk.TaskItemState_OnServer(:final field0) => field0.toDomain(),
      _ => null,
    },
    price: price,
    localId: localId,
    serverId: serverId,
  );
}
