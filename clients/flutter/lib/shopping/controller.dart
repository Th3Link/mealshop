import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:flutter/foundation.dart';

import '../connection/nextcloud.dart';
import '../connection/vault.dart';
import 'models.dart';

class ShoppingController extends ChangeNotifier {
  ShoppingController(this.api, this.vault);
  final Nextcloud api;
  final Vault vault;
  Credential? credential;
  bool get isDevice => credential?.isDevice == true;

  /// Internal, never displayed and not localized: on-device use has one implicit household.
  static const deviceHomeName = 'Home';

  /// On-device data has no household concept unless an older dataset already holds several.
  bool get showsHomes => !isDevice || homes.length > 1;
  List<Home> homes = [], invitations = [];
  String? selected, error;
  String language = 'en';
  String destination = 'shopping';
  bool imageInterrupted = false;
  void photoInterrupted() {
    imageInterrupted = true;
    notifyListeners();
  }

  void dismissPhotoNotice() {
    imageInterrupted = false;
    notifyListeners();
  }

  bool initialized = false,
      busy = false,
      online = false,
      storageBlocked = false;
  int _epoch = 0, _offset = 0;
  bool _selectionRequired = false;
  Json _records = {};
  Json _drafts = {};

  /// Device-local start-assistant state per household: `done`, `started`, `main_person`.
  Json _assistant = {};
  Json get _assist => object(_assistant[selected] ?? const <String, dynamic>{});
  bool get assistantDone => _assist['done'] == true;
  bool get assistantStarted => _assist['started'] == true;

  /// The person using this device. Deliberately not a household record: each device has its own.
  String? get mainPerson => _assist['main_person'] as String?;
  Future<void> setAssistant({
    bool? done,
    bool? started,
    String? mainPerson,
    bool clearMainPerson = false,
  }) async {
    if (credential == null || selected == null || storageBlocked) {
      throw const ApiFailure('storage_failed');
    }
    final next = {..._assist};
    if (done != null) next['done'] = done;
    if (started != null) next['started'] = started;
    if (mainPerson != null) next['main_person'] = mainPerson;
    if (clearMainPerson) next.remove('main_person');
    _assistant[selected!] = next;
    await _save();
    notifyListeners();
  }

  /// Wording version of the public-sharing question (F41 adrs D3).
  static const sharingWording = 1;

  /// Append-only, device-local decisions about sharing own recipes publicly. Never transmitted.
  List<Json> get sharingRecords =>
      (_assist['sharing'] as List? ?? const []).map(object).toList();

  /// `null` until the question was answered; a later record replaces an earlier one.
  bool? get sharingAgreed =>
      sharingRecords.isEmpty ? null : sharingRecords.last['agreed'] == true;
  Future<void> recordSharing(bool agreed) async {
    if (credential == null || selected == null || storageBlocked) {
      throw const ApiFailure('storage_failed');
    }
    _assistant[selected!] = {
      ..._assist,
      'sharing': [
        ...sharingRecords,
        {
          'agreed': agreed,
          'at': DateTime.now().toUtc().toIso8601String(),
          'wording': sharingWording,
          'language': language,
        },
      ],
    };
    await _save();
    notifyListeners();
  }

  Timer? _timer;
  Future<void>? _refreshing;
  Future<void>? _clearing;
  Future<void> _storageTail = Future<void>.value();
  Home? get home => homes.where((h) => h.id == selected).firstOrNull;
  Json? get _record => selected == null ? null : _records[selected] as Json?;
  Shopping? get shopping => _record?['shopping'] == null
      ? null
      : Shopping(object(_record!['shopping']));
  DateTime? get syncedAt => _record?['synced_at'] == null
      ? null
      : DateTime.fromMillisecondsSinceEpoch(
          (_record!['synced_at'] as int) * 1000,
        );
  List<Pending> get pending => (_record?['pending'] as List? ?? [])
      .map((v) => Pending.parse(object(v)))
      .toList();
  Map<String, IngredientGroup> get ingredientGroups =>
      object(_record?['ingredient_groups'] ?? <String, dynamic>{})
          .map((id, value) => MapEntry(id, IngredientGroup(object(value))));
  bool get writable =>
      home?.writable == true && shopping != null && !storageBlocked;
  String get _domain => '/api/households/$selected/domain/api/household';

  Future<void> initialize({String deviceLanguage = 'en'}) async {
    language = deviceLanguage == 'de' ? 'de' : 'en';
    try {
      final value = await vault.read();
      if (value != null) {
        credential = value['credential'] == null
            ? null
            : Credential.parse(object(value['credential']));
        language = value['language'] as String;
        final savedDestination = value['destination'];
        if (const [
          'today',
          'plan',
          'shopping',
          'recipes',
          'more',
        ].contains(savedDestination)) {
          destination = savedDestination as String;
        }
        homes = (value['homes'] as List).map((v) => Home(object(v))).toList();
        selected = value['selected'] as String?;
        _selectionRequired = value['selection_required'] as bool? ?? false;
        _records = object(value['records']);
        _drafts = object(value['drafts'] ?? <String, dynamic>{});
        _assistant = object(value['assistant'] ?? <String, dynamic>{});
        _offset = value['clock_offset'] as int;
        if (isDevice) {
          final local = await api.device.status();
          final generation = local['generation'] as String?;
          if (credential!.generation != generation) {
            // A restore may have committed before the app could discard its old cache/outbox.
            homes = [];
            invitations = [];
            selected = null;
            _records = {};
            _drafts = {};
            _assistant = {};
            _selectionRequired = false;
            credential = Credential.device(generation: generation);
            await _save();
          }
        }
        if (_expireRecords()) await _save();
      }
    } catch (_) {
      storageBlocked = true;
      error = 'storage_failed';
    }
    initialized = true;
    notifyListeners();
    if (!storageBlocked && credential != null) await refresh();
    _timer = Timer.periodic(const Duration(seconds: 20), (_) {
      if (credential != null && !busy && !storageBlocked) unawaited(refresh());
    });
  }

  Json _state() => {
    'version': 1,
    'credential': credential?.toJson(),
    'language': language,
    'destination': destination,
    'homes': homes.map((h) => h.toJson()).toList(),
    'selected': selected,
    'selection_required': _selectionRequired,
    'records': _records,
    'drafts': _drafts,
    'assistant': _assistant,
    'clock_offset': _offset,
  };
  Future<void> _save() async {
    final epoch = _epoch;
    final snapshot = object(jsonDecode(jsonEncode(_state())));
    final write = _storageTail.then((_) => vault.write(snapshot));
    _storageTail = write.catchError((Object _) {});
    try {
      await write;
    } catch (_) {
      if (epoch == _epoch) {
        storageBlocked = true;
        error = 'storage_failed';
        notifyListeners();
      }
      throw const ApiFailure('storage_failed');
    }
  }

  Future<void> signIn(Credential value) async {
    await signOut();
    if (storageBlocked) throw const ApiFailure('storage_failed');
    _epoch++;
    credential = value;
    await _save();
    await refresh();
  }

  Future<void> useOnDevice() async {
    final local = await api.device.status();
    await signIn(Credential.device(generation: local['generation'] as String?));
  }

  Future<void> signOut() => _clearing ??= _clearAccount();
  Future<void> _clearAccount() async {
    final wasDevice = isDevice;
    _epoch++;
    _refreshing = null;
    credential = null;
    homes = [];
    invitations = [];
    selected = null;
    destination = 'shopping';
    _selectionRequired = false;
    _records = {};
    _drafts = {};
    _assistant = {};
    error = null;
    busy = false;
    online = false;
    storageBlocked = false;
    initialized = false;
    notifyListeners();
    try {
      if (wasDevice) {
        try {
          await api.device.stop();
        } on ApiFailure {
          /* Saved local data remains in its own dataset. */
        }
      }
      await _storageTail;
      await vault.clear();
    } catch (_) {
      storageBlocked = true;
      error = 'storage_failed';
    } finally {
      _clearing = null;
      initialized = true;
      notifyListeners();
    }
  }

  Future<void> setLanguage(String value) async {
    language = value;
    await _save();
    notifyListeners();
  }

  Future<void> setDestination(String value) async {
    if (!const [
      'today',
      'plan',
      'shopping',
      'recipes',
      'more',
    ].contains(value)) {
      return;
    }
    destination = value;
    await _save();
  }

  Future<void> select(String id) async {
    if (!homes.any((h) => h.id == id)) return;
    _epoch++;
    _refreshing = null;
    busy = false;
    selected = id;
    _selectionRequired = false;
    error = null;
    await _save();
    notifyListeners();
    await refresh();
  }

  bool _expireRecords() {
    var changed = false;
    final now = DateTime.now().millisecondsSinceEpoch ~/ 1000;
    _drafts.removeWhere((key, value) {
      // Cooking owns its boot-relative cache horizon. Never erase an uncertain request on a wall-clock edit.
      if (key.endsWith(':cooking.v1') || key.endsWith(':capture.v1')) {
        return false;
      }
      final saved = object(value)['saved_at'] as int;
      final expired = now - saved > 604800 || now < saved - 300;
      changed = changed || expired;
      return expired;
    });
    _records.removeWhere((_, value) {
      final synced = object(value)['synced_at'] as int;
      final expired = now - synced > 604800 || now < synced - 300;
      changed = changed || expired;
      return expired;
    });
    for (final record in _records.values.map(object)) {
      final previous = record['pending'] as List;
      final retained = previous
          .where(
            (value) =>
                now + _offset - (object(value)['issued_at'] as int) <= 604800,
          )
          .toList();
      changed = changed || retained.length != previous.length;
      record['pending'] = retained;
    }
    return changed;
  }

  Future<void> refresh() {
    if (_refreshing != null) return _refreshing!;
    final run = _refreshOnce();
    _refreshing = run;
    return run.whenComplete(() {
      if (identical(_refreshing, run)) _refreshing = null;
    });
  }

  Future<void> _refreshOnce() async {
    final who = credential;
    if (who == null || busy || storageBlocked) return;
    final epoch = _epoch;
    if (_expireRecords()) {
      await _save();
      notifyListeners();
    }
    if (epoch != _epoch) return;
    busy = true;
    notifyListeners();
    try {
      var membership = await api.api(who, '/api/households');
      if (epoch != _epoch) return;
      if (who.isDevice &&
          membership['user'] == who.user &&
          (membership['households'] as List).isEmpty) {
        await api.api(
          who,
          '/api/households',
          method: 'POST',
          body: {'name': deviceHomeName},
        );
        if (epoch != _epoch) return;
        membership = await api.api(who, '/api/households');
        if (epoch != _epoch) return;
      }
      if (membership['user'] != who.user) {
        throw const ApiFailure('invalid_response');
      }
      homes = (membership['households'] as List)
          .map((v) => Home(object(v)))
          .toList();
      invitations = (membership['invitations'] as List)
          .map((v) => Home(object(v)))
          .toList();
      final allowed = homes.map((h) => h.id).toSet();
      final removed = selected != null && !allowed.contains(selected);
      _records.removeWhere((key, _) => !allowed.contains(key));
      _drafts.removeWhere((key, _) => !allowed.contains(key.split(':').first));
      _assistant.removeWhere((key, _) => !allowed.contains(key));
      if (!allowed.contains(selected)) {
        if (selected != null) {
          _selectionRequired = true;
          error = 'access_removed';
        }
        selected = !_selectionRequired && homes.length == 1
            ? homes.single.id
            : null;
      }
      if (selected != null) {
        final cap = await api.api(who, '$_domain/shopping/mobile');
        if (epoch != _epoch) return;
        if (cap['version'] != 1 || cap['max_operation_age_seconds'] != 604800) {
          throw const ApiFailure('mobile_upgrade_required');
        }
        final role = cap['role'] as String;
        homes = homes
            .map(
              (h) => h.id == selected ? Home({...h.toJson(), 'role': role}) : h,
            )
            .toList();
        final list = Shopping(object(cap['shopping']));
        _offset =
            (cap['server_now'] as int) -
            DateTime.now().millisecondsSinceEpoch ~/ 1000;
        final record =
            _records[selected] as Json? ??
            <String, dynamic>{'pending': <Object?>[]};
        record['shopping'] = list.json;
        record['ingredient_groups'] = object(
          cap['ingredient_groups'] ?? <String, dynamic>{},
        );
        record['synced_at'] = DateTime.now().millisecondsSinceEpoch ~/ 1000;
        _records[selected!] = record;
      }
      online = true;
      error = removed ? 'access_removed' : null;
      await _save();
      if (home?.writable == true) await _flush(epoch);
    } on ApiFailure catch (e) {
      if (epoch != _epoch) return;
      online = false;
      error = e.code;
      if (e.denied) {
        if (e.status == 401) {
          _records = {};
          _drafts = {};
          error = 'login_expired';
        } else if (selected != null) {
          _records.remove(selected);
          _drafts.removeWhere((key, _) => key.startsWith('$selected:'));
          error = 'access_removed';
        }
        await _save();
      }
    } catch (_) {
      if (epoch == _epoch) {
        online = false;
        error = 'connection_failed';
      }
    } finally {
      if (epoch == _epoch) {
        busy = false;
        notifyListeners();
      }
    }
  }

  Future<void> _flush(int epoch) async {
    while (pending.isNotEmpty && home?.writable == true) {
      final queue = pending;
      final entry = queue.first;
      if (entry.error != null && entry.error != 'connection_failed') break;
      if (DateTime.now().millisecondsSinceEpoch ~/ 1000 +
              _offset -
              entry.issuedAt >
          604800) {
        entry.error = 'shopping_operation_expired';
        _setQueue(queue);
        await _save();
        break;
      }
      entry.expected ??= shopping!.revision;
      entry.attempted = true;
      _replaceEntry(entry);
      await _save(); // Persist the immutable request BEFORE it can reach the network.
      if (epoch != _epoch) return;
      try {
        final result = await api.api(
          credential!,
          '$_domain/shopping/mobile',
          method: 'POST',
          body: {
            'operation_id': entry.id,
            'issued_at': entry.issuedAt,
            'expected_revision': entry.expected,
            'command': entry.command,
          },
        );
        if (epoch != _epoch) return;
        if (result['version'] != 1 ||
            result['operation_id'] != entry.id ||
            result['applied_revision'] != entry.expected! + 1 ||
            result['replayed'] is! bool) {
          throw const ApiFailure('invalid_response');
        }
        _record!['shopping'] = Shopping(object(result['shopping'])).json;
        _record!['ingredient_groups'] = object(
          result['ingredient_groups'] ?? <String, dynamic>{},
        );
        _setQueue(pending.where((p) => p.id != entry.id).toList());
        await _save();
        notifyListeners();
      } on ApiFailure catch (e) {
        if (epoch != _epoch) return;
        if (e.denied) rethrow;
        final rejected =
            (e.status == 409 || e.status == 422) &&
            e.code != 'invalid_response';
        entry.error = rejected ? e.code : 'connection_failed';
        _replaceEntry(entry);
        await _save();
        if (!rejected) {
          online = false;
          error = 'connection_failed';
        }
        break;
      }
    }
  }

  void _replaceEntry(Pending entry) =>
      _setQueue(pending.map((p) => p.id == entry.id ? entry : p).toList());
  void _setQueue(List<Pending> entries) {
    _record!['pending'] = entries.map((p) => p.toJson()).toList();
  }

  Pending _intent(Json command, String? original, {int? expectedRevision}) {
    final random = Random.secure();
    final id = List.generate(
      24,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
    return Pending(
      id,
      DateTime.now().millisecondsSinceEpoch ~/ 1000 + _offset,
      command,
      expected:
          command['operation'] == 'add_manual' && command['source_id'] == null
          ? null
          : expectedRevision ?? shopping!.revision,
      original: original,
    );
  }

  Future<void> replaceReviewed(
    String id,
    Json command, {
    String? original,
    int? expectedRevision,
  }) async {
    if (!writable || busy) throw const ApiFailure('online_required');
    final queue = pending;
    final previous = queue.firstWhere((p) => p.id == id);
    if (previous.uncertain || (previous.attempted && previous.error == null)) {
      throw const ApiFailure('outcome_unknown');
    }
    queue[queue.indexOf(previous)] = _intent(
      command,
      original,
      expectedRevision: expectedRevision,
    );
    _setQueue(queue);
    await _save();
    notifyListeners();
    unawaited(refresh());
  }

  Future<void> enqueue(
    Json command, {
    String? original,
    bool offline = false,
    int? expectedRevision,
  }) async {
    if (!writable || (busy && !offline) || (!online && !offline)) {
      throw const ApiFailure('online_required');
    }
    final queue = pending;
    if (queue.length >= 100) throw const ApiFailure('outbox_capacity');
    queue.add(_intent(command, original, expectedRevision: expectedRevision));
    _setQueue(queue);
    await _save();
    notifyListeners();
    unawaited(refresh());
  }

  Future<void> markPending(String id, bool purchased) async {
    if (!writable) throw const ApiFailure('online_required');
    final entries = pending;
    final entry = entries.firstWhere((p) => p.id == id);
    if (entry.attempted ||
        entry.command['operation'] != 'add_manual' ||
        entry.command['source_id'] != null) {
      throw const ApiFailure('outcome_unknown');
    }
    entry.command['purchased'] = purchased;
    _setQueue(entries);
    await _save();
    notifyListeners();
  }

  Future<void> discard(String id) async {
    final queue = pending;
    final entry = queue.firstWhere((p) => p.id == id);
    if (entry.uncertain) throw const ApiFailure('outcome_unknown');
    queue.removeWhere((p) => p.id == id);
    _setQueue(queue);
    await _save();
    notifyListeners();
    await refresh();
  }

  Future<void> retryReviewed(String id, {int? expectedRevision}) async {
    final entry = pending.firstWhere((p) => p.id == id);
    if (!online || entry.uncertain || entry.error == null) {
      throw const ApiFailure('online_required');
    }
    await replaceReviewed(
      id,
      entry.command,
      original: entry.original,
      expectedRevision: expectedRevision,
    );
  }

  Json? draft(String key) {
    final record = _drafts['$selected:$key'];
    return record == null ? null : object(object(record)['value']);
  }

  Future<void> saveDraft(String key, Json? value) async {
    if (credential == null || selected == null || storageBlocked) {
      throw const ApiFailure('storage_failed');
    }
    final id = '$selected:$key';
    if (value == null) {
      _drafts.remove(id);
    } else {
      if (!_drafts.containsKey(id) && _drafts.length >= 25) {
        throw const ApiFailure('cache_capacity');
      }
      final candidate = {
        ..._drafts,
        id: {
          'saved_at': DateTime.now().millisecondsSinceEpoch ~/ 1000,
          'value': value,
        },
      };
      if (utf8.encode(jsonEncode(candidate)).length > 262144) {
        throw const ApiFailure('cache_capacity');
      }
      _drafts = candidate;
    }
    await _save();
  }

  Future<void> createHome(String name) async {
    final who = credential;
    if (who == null) return;
    final epoch = _epoch;
    final refreshing = _refreshing;
    if (refreshing != null) await refreshing;
    if (epoch != _epoch || !identical(credential, who)) {
      throw const ApiFailure('access_removed', 403);
    }
    if (storageBlocked) throw const ApiFailure('storage_failed');
    if (busy) throw const ApiFailure('request_failed');
    busy = true;
    notifyListeners();
    try {
      final result = await api.api(
        who,
        '/api/households',
        method: 'POST',
        body: {'name': name},
      );
      if (epoch != _epoch) return;
      selected = result['id'] as String;
    } finally {
      if (epoch == _epoch) {
        busy = false;
        notifyListeners();
      }
    }
    if (epoch == _epoch) await refresh();
  }

  Future<void> invitation(String id, bool accept) async {
    await api.api(
      credential!,
      '/api/households/$id/invitation',
      method: 'PUT',
      body: {'accept': accept},
    );
    await refresh();
  }

  Future<List<Json>> ingredients() async {
    final response = await api.api(credential!, '$_domain/ingredients');
    return (response['ingredients'] as List).map(object).toList();
  }

  Future<Json?> lookup(String barcode) async {
    if (!online || pending.isNotEmpty) {
      throw const ApiFailure('online_required');
    }
    final result = await api.api(
      credential!,
      '$_domain/shopping/lookup',
      method: 'POST',
      body: {
        'expected_revision': shopping!.revision,
        'barcode': barcode,
        'consent': true,
      },
    );
    await refresh();
    return result['candidate'] == null ? null : object(result['candidate']);
  }

  void foreground(bool active) {
    if (active) {
      unawaited(refresh());
    } else {
      _timer?.cancel();
    }
    if (active && !(_timer?.isActive ?? false)) {
      _timer = Timer.periodic(
        const Duration(seconds: 20),
        (_) => unawaited(refresh()),
      );
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    api.close();
    super.dispose();
  }
}
