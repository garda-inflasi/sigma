import 'package:clock/clock.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../data/repositories/price/price_repository.dart';
import '../../../data/repositories/reference_data/reference_data_repository.dart';
import '../../../data/repositories/sync/sync_repository.dart';
import '../../../data/repositories/tasks/task_repository.dart';
import '../../../domain/models/app_failure.dart';
import '../../../domain/models/evidence_photo.dart';
import '../../../domain/models/location.dart';
import '../../../domain/models/price_entry.dart';
import '../../../domain/models/reference_data.dart';
import '../../../domain/models/sync_overview.dart';
import '../../../domain/models/task.dart';
import '../../core/formatters.dart';
import '../../core/themes/app_motion.dart';
import '../../core/view_models/app_lock_viewmodel.dart';
import '../../core/view_models/profile_viewmodel.dart';

/// A market to record in, with its task if the coordinator gave one.
class MarketChoice {
  const MarketChoice(this.market, {this.task});

  final Market market;
  final FieldTask? task;
}

class CommodityChoice {
  const CommodityChoice(
    this.commodity, {
    this.price,
    this.recordedAt,
    this.localId,
    this.serverId,
    this.isRejected = false,
  });

  final Commodity commodity;

  /// Recorded before; null when there is nothing yet, or when only the server knows the price.
  final int? price;
  final DateTime? recordedAt;
  final String? localId;
  final String? serverId;

  /// Has to be recorded again.
  final bool isRejected;

  bool get isRecorded => !isRejected && (price != null || localId != null || serverId != null);
}

class PriceEntryState {
  const PriceEntryState({
    this.isLoading = true,
    this.markets = const [],
    this.market,
    this.task,
    this.priceType = PriceType.retail,
    this.commodities = const [],
    this.commodityId,
    this.replaces,
    this.digits = '',
    this.shakeCount = 0,
    this.location,
    this.isLocating = false,
    this.locationProblem,
    this.photo,
    this.isCompressing = false,
    this.isSaving = false,
  });

  static const highestPrice = 100000000;

  final bool isLoading;
  final List<MarketChoice> markets;
  final Market? market;
  final FieldTask? task;
  final PriceType priceType;
  final List<CommodityChoice> commodities;
  final String? commodityId;

  /// Local id of the entry that is being changed.
  final String? replaces;

  /// What was typed, without separators.
  final String digits;
  final int shakeCount;
  final RecordedLocation? location;
  final bool isLocating;
  final LocationProblem? locationProblem;
  final EvidencePhoto? photo;
  final bool isCompressing;
  final bool isSaving;

  int get price => int.tryParse(digits) ?? 0;

  CommodityChoice? get choice =>
      commodities.where((choice) => choice.commodity.id == commodityId).firstOrNull;

  /// Position in the checklist, from 1.
  int get position => commodities.indexWhere((choice) => choice.commodity.id == commodityId) + 1;

  PriceEntryState copyWith({
    bool? isLoading,
    List<MarketChoice>? markets,
    List<CommodityChoice>? commodities,
    FieldTask? Function()? task,
    String? digits,
    int? shakeCount,
    RecordedLocation? Function()? location,
    bool? isLocating,
    LocationProblem? Function()? locationProblem,
    EvidencePhoto? Function()? photo,
    bool? isCompressing,
    bool? isSaving,
  }) => PriceEntryState(
    isLoading: isLoading ?? this.isLoading,
    markets: markets ?? this.markets,
    market: market,
    task: task == null ? this.task : task(),
    priceType: priceType,
    commodities: commodities ?? this.commodities,
    commodityId: commodityId,
    replaces: replaces,
    digits: digits ?? this.digits,
    shakeCount: shakeCount ?? this.shakeCount,
    location: location == null ? this.location : location(),
    isLocating: isLocating ?? this.isLocating,
    locationProblem: locationProblem == null ? this.locationProblem : locationProblem(),
    photo: photo == null ? this.photo : photo(),
    isCompressing: isCompressing ?? this.isCompressing,
    isSaving: isSaving ?? this.isSaving,
  );
}

sealed class SaveOutcome {
  const SaveOutcome();
}

class SaveRefused extends SaveOutcome {
  const SaveRefused(this.message);

  final String message;
}

/// The code of conduct comes first; what was typed stays.
class SaveNeedsAcceptance extends SaveOutcome {
  const SaveNeedsAcceptance();
}

class SaveDone extends SaveOutcome {
  const SaveDone(this.localId, {this.taskId, this.isChange = false, this.isClockAhead = false});

  final String localId;
  final String? taskId;

  /// An existing entry got another price.
  final bool isChange;
  final bool isClockAhead;
}

/// Lives as long as the session, so a half-typed price survives a visit to another tab.
final priceEntryViewModelProvider = NotifierProvider<PriceEntryViewModel, PriceEntryState>(
  PriceEntryViewModel.new,
);

class PriceEntryViewModel extends Notifier<PriceEntryState> {
  static const _maxDigits = 9;

  ReferenceData? _data;
  String? _regencyCode;

  /// Grows with every selection, so a slow answer for the previous one is dropped.
  int _selection = 0;
  int _search = 0;

  @override
  PriceEntryState build() {
    ref.watch(sessionProvider.select((session) => session.accountId));
    _data = null;
    ref.listen(syncQueueProvider, (_, _) => _refreshCommodities());
    Future.microtask(refresh);
    return const PriceEntryState();
  }

  /// Reads markets, tasks and what was recorded. Runs whenever Input comes into view.
  Future<void> refresh() async {
    try {
      final tasks = ref.read(taskRepositoryProvider);
      _data = await ref.read(referenceDataRepositoryProvider).cached();
      _regencyCode = (await ref.read(profileViewModelProvider.future))?.regencyCode;
      final open = [
        for (final task in await tasks.cached() ?? const <FieldTask>[])
          if (task.status != TaskStatus.completed) task,
      ];
      if (!ref.mounted) return;
      state = state.copyWith(isLoading: false, markets: _markets(open));
    } on AppFailure {
      if (ref.mounted) state = state.copyWith(isLoading: false);
      return;
    }
    final first = state.markets.firstOrNull;
    if (state.market == null && first != null) {
      await selectMarket(first);
    } else {
      await _refreshCommodities();
      locateAgainIfOld();
    }
  }

  /// Opens Input for one commodity, e.g. from the checklist of a task.
  Future<void> open(PriceEntryRequest request) async {
    if (state.isLoading) await refresh();
    final market = _data?.market(request.marketId);
    if (market == null) return;
    final task = await _taskOf(request);
    await _select(
      market,
      task: task,
      priceType: request.priceType,
      commodityId: request.commodityId,
      replaces: request.replaces,
      price: request.price,
    );
  }

  /// The task that was asked for, or else the open one whose checklist has this commodity.
  Future<FieldTask?> _taskOf(PriceEntryRequest request) async {
    final tasks = state.markets.map((choice) => choice.task).nonNulls;
    if (request.taskId case final taskId?) return tasks.where((task) => task.id == taskId).firstOrNull;
    final repository = ref.read(taskRepositoryProvider);
    for (final task in tasks) {
      if (task.marketId != request.marketId || task.priceType != request.priceType) continue;
      try {
        final detail = await repository.cachedDetail(task.id);
        if (detail?.items.any((item) => item.commodityId == request.commodityId) ?? false) return task;
      } on AppFailure {
        // The price can be recorded without a task.
      }
    }
    return null;
  }

  Future<void> selectMarket(MarketChoice choice) =>
      _select(choice.market, task: choice.task, priceType: choice.task?.priceType ?? PriceType.retail);

  void selectCommodity(String commodityId) {
    final market = state.market;
    if (market == null || commodityId == state.commodityId) return;
    _select(market, task: state.task, priceType: state.priceType, commodityId: commodityId).ignore();
  }

  void typeKey(String key) {
    final digits = '${state.digits}$key'.replaceFirst(RegExp('^0+'), '');
    if (digits.length <= _maxDigits) state = state.copyWith(digits: digits);
  }

  void deleteDigit() {
    final digits = state.digits;
    if (digits.isNotEmpty) state = state.copyWith(digits: digits.substring(0, digits.length - 1));
  }

  void clearDigits() => state = state.copyWith(digits: '');

  MedianReference? get median {
    final (market, commodityId) = (state.market, state.commodityId);
    if (market == null || commodityId == null) return null;
    return ref.read(referenceDataRepositoryProvider).findMedian(market.id, commodityId, state.priceType);
  }

  PriceDeviation? deviationFrom(MedianReference median) => state.price == 0
      ? null
      : ref.read(referenceDataRepositoryProvider).compareWithMedian(state.price, median.median);

  MarketDistance? get distance {
    final (market, location) = (state.market, state.location);
    if (market == null || location == null) return null;
    return ref
        .read(referenceDataRepositoryProvider)
        .measureDistance(location.latitude, location.longitude, market);
  }

  /// [mayAsk] lets the system ask for permission; only after the officer read why.
  Future<void> locate({bool mayAsk = false}) async {
    if (state.market == null) return;
    final search = ++_search;
    state = state.copyWith(isLocating: true, locationProblem: () => null);
    RecordedLocation? found;
    LocationProblem? problem;
    try {
      found = await ref.read(priceRepositoryProvider).findLocation(mayAsk: mayAsk);
    } on LocationException catch (error) {
      problem = error.problem;
    }
    if (!ref.mounted || search != _search) return;
    state = state.copyWith(isLocating: false, location: () => found, locationProblem: () => problem);
  }

  void locateAgainIfOld() {
    final location = state.location;
    final isFresh = location != null && clock.now().difference(location.foundAt) <= AppMotion.locationReuse;
    if (!isFresh && !state.isLocating) locate().ignore();
  }

  Future<void> openMap() async {
    if (state.location case final location?) {
      await ref.read(priceRepositoryProvider).openMap(location.latitude, location.longitude);
    }
  }

  Future<void> openSettings() => ref.read(priceRepositoryProvider).openSettings();

  /// The new photo, or null when the officer changed their mind. Throws a [PhotoException].
  Future<EvidencePhoto?> takePhoto(PhotoOrigin origin) async {
    final repository = ref.read(priceRepositoryProvider);
    final appLock = ref.read(appLockViewModelProvider.notifier);
    final path = await appLock.runErrand(() => repository.pickPhoto(origin));
    if (path == null || !ref.mounted) return null;
    final commodityId = state.commodityId;
    state = state.copyWith(isCompressing: true);
    try {
      final photo = await repository.compressPhoto(path);
      if (!ref.mounted) return null;
      if (commodityId != state.commodityId) {
        await repository.deletePhoto(photo);
        return null;
      }
      final previous = state.photo;
      state = state.copyWith(photo: () => photo);
      if (previous != null) await repository.deletePhoto(previous);
      return photo;
    } finally {
      if (ref.mounted) state = state.copyWith(isCompressing: false);
    }
  }

  void removePhoto() {
    final photo = state.photo;
    if (photo == null) return;
    state = state.copyWith(photo: () => null);
    ref.read(priceRepositoryProvider).deletePhoto(photo).ignore();
  }

  /// Null when a price is being saved already: two quick taps make one entry.
  Future<SaveOutcome?> save() async {
    final (market, commodityId, choice) = (state.market, state.commodityId, state.choice);
    if (state.isSaving || state.isCompressing || market == null || commodityId == null) return null;
    if (state.price == 0) return _refuse('Masukkan harga dulu');
    if (state.price > PriceEntryState.highestPrice) {
      return _refuse('Harga paling tinggi ${formatRupiah(PriceEntryState.highestPrice)}');
    }
    state = state.copyWith(isSaving: true);
    final repository = ref.read(priceRepositoryProvider);
    try {
      var replaces = state.replaces;
      final isOnlyOnServer = choice != null && choice.isRecorded && choice.localId == null;
      if (replaces == null && isOnlyOnServer) {
        replaces = (await repository.openServerEntry(choice.serverId!)).localId;
      }
      final saved = await repository.save(
        NewPrice(
          marketId: market.id,
          commodityId: commodityId,
          priceType: state.priceType,
          price: state.price,
          location: state.location,
          taskId: state.task?.id,
          photoPath: state.photo?.path,
          replaces: replaces,
        ),
      );
      final outcome = SaveDone(
        saved.entry.localId,
        taskId: state.task?.id,
        isChange: replaces != null,
        isClockAhead: saved.isClockAhead,
      );
      if (ref.mounted) await _continueAfterSaving();
      return outcome;
    } on AppFailure catch (failure) {
      if (failure.action case OpenScreen(name: 'kode-etik')) return const SaveNeedsAcceptance();
      return SaveRefused(failure.message);
    } finally {
      if (ref.mounted) state = state.copyWith(isSaving: false);
    }
  }

  /// Starts sending; tells within three seconds what became of the price.
  Future<DeliveryState> deliver(String localId) async {
    try {
      return await ref.read(syncRepositoryProvider).sendSoon(localId);
    } on AppFailure {
      return DeliveryState.waiting;
    }
  }

  SaveRefused _refuse(String message) {
    state = state.copyWith(shakeCount: state.shakeCount + 1);
    return SaveRefused(message);
  }

  /// Ready for the next commodity that still needs a price.
  Future<void> _continueAfterSaving() async {
    final market = state.market!;
    final saved = state.commodityId;
    // The saved photo belongs to the entry now.
    state = state.copyWith(digits: '', photo: () => null);
    await _refreshCommodities();
    if (!ref.mounted) return;
    final next = state.commodities
        .where((choice) => !choice.isRecorded && choice.commodity.id != saved)
        .firstOrNull;
    await _select(
      market,
      task: state.task,
      priceType: state.priceType,
      commodityId: next?.commodity.id ?? saved,
    );
  }

  Future<void> _select(
    Market market, {
    required FieldTask? task,
    required PriceType priceType,
    String? commodityId,
    String? replaces,
    int? price,
  }) async {
    final selection = ++_selection;
    final commodities = await _commodities(market, task, priceType);
    if (!ref.mounted || selection != _selection) return;
    final isSameMarket = state.market?.id == market.id;
    final chosen =
        commodityId ??
        (commodities.where((choice) => !choice.isRecorded).firstOrNull ?? commodities.firstOrNull)
            ?.commodity
            .id;
    // A photo of chillies must not go out with rice.
    if (!isSameMarket || chosen != state.commodityId) removePhoto();
    if (!isSameMarket) _search++;
    state = PriceEntryState(
      isLoading: false,
      markets: state.markets,
      market: market,
      task: task,
      priceType: priceType,
      commodities: commodities,
      commodityId: chosen,
      replaces: replaces,
      digits: price == null ? '' : '$price',
      shakeCount: state.shakeCount,
      location: isSameMarket ? state.location : null,
      isLocating: isSameMarket && state.isLocating,
      locationProblem: isSameMarket ? state.locationProblem : null,
      photo: state.photo,
      isSaving: state.isSaving,
    );
    locateAgainIfOld();
  }

  Future<void> _refreshCommodities() async {
    final (market, selection) = (state.market, _selection);
    if (market == null) return;
    final commodities = await _commodities(market, state.task, state.priceType);
    if (ref.mounted && selection == _selection) state = state.copyWith(commodities: commodities);
  }

  /// With a task: its checklist. Without one: everything that can be recorded, and what was recorded today.
  Future<List<CommodityChoice>> _commodities(Market market, FieldTask? task, PriceType priceType) async {
    final queue = ref.read(syncQueueProvider).value ?? const SyncOverview();
    final now = clock.now();
    PriceEntry? recorded(String commodityId) => queue.entries
        .where(
          (entry) =>
              entry.marketId == market.id &&
              entry.commodityId == commodityId &&
              entry.priceType == priceType &&
              isSameDay(entry.recordedAt, now),
        )
        .lastOrNull;
    if (task != null) {
      try {
        final tasks = ref.read(taskRepositoryProvider);
        final detail = await tasks.cachedDetail(task.id) ?? await tasks.loadDetail(task.id);
        return [
          for (final item in detail.items)
            CommodityChoice(
              Commodity(id: item.commodityId, name: item.name, unit: item.unit),
              price: item.price,
              recordedAt: recorded(item.commodityId)?.recordedAt,
              localId: item.localId,
              serverId: item.serverId,
              isRejected: item.state == TaskItemState.rejected,
            ),
        ];
      } on AppFailure {
        // The checklist was never loaded; any commodity can still be recorded for the task.
      }
    }
    return [
      for (final commodity in _data?.commodities ?? const <Commodity>[])
        if (recorded(commodity.id) case final entry?)
          CommodityChoice(
            commodity,
            price: entry.price,
            recordedAt: entry.recordedAt,
            localId: entry.localId,
            serverId: entry.serverId,
            isRejected: entry.state == EntryState.rejected || entry.serverStatus == ServerStatus.rejected,
          )
        else
          CommodityChoice(commodity),
    ];
  }

  List<MarketChoice> _markets(List<FieldTask> tasks) {
    final data = _data;
    if (data == null) return const [];
    final withTask = [
      for (final task in tasks)
        if (data.market(task.marketId) case final market?) MarketChoice(market, task: task),
    ];
    if (withTask.isNotEmpty) return withTask;
    // Codes appear with and without a dot: "11.71" and "1171".
    String plain(String code) => code.replaceAll('.', '');
    final regency = _regencyCode;
    final nearby = [
      for (final market in data.markets)
        if (regency != null && plain(market.regencyCode) == plain(regency)) MarketChoice(market),
    ];
    return nearby.isNotEmpty ? nearby : [for (final market in data.markets) MarketChoice(market)];
  }
}
