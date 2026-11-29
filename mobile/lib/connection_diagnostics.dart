import 'dart:io';

class ConnectionDiagnostics {
  static final _file = File(
    '${Directory.systemTemp.path}/tapmypc-connection.log',
  );
  static DateTime? until;
  static final _last = <String, String>{};

  static bool get verbose => until?.isAfter(DateTime.now()) ?? false;

  static void clear() {
    if (_file.existsSync()) _file.deleteSync();
    _last.clear();
  }

  static String report() {
    try {
      if (_file.existsSync()) return _file.readAsStringSync();
    } on FileSystemException {
      /* The cache may have been cleared. */
    }
    return 'No connection events recorded.';
  }

  static void record(String target, String event, {bool detail = false}) {
    if (detail && !verbose) return;
    if (!verbose && _last[target] == event) return;
    if (_last.length >= 128) _last.clear();
    if (!detail) _last[target] = event;
    try {
      if (_file.existsSync() && _file.lengthSync() >= 32768) {
        final lines = _file.readAsLinesSync();
        _file.writeAsStringSync(
          '${lines.skip(lines.length ~/ 2).join("\n")}\n',
        );
      }
      final time = DateTime.now().toUtc().toIso8601String();
      _file.writeAsStringSync('$time $target $event\n', mode: FileMode.append);
    } on FileSystemException {
      /* Logging must never interrupt pairing. */
    }
  }
}
