#!/usr/bin/env python3
"""Aturan R1-R3 (PRD §14.3) dan larangan nilai desain langsung di mobile/app/lib. Tanpa argumen: periksa semua berkas."""
import posixpath
import re
import sys
from pathlib import Path

LIB = Path(__file__).resolve().parents[2] / "mobile/app/lib"
IMPORT = re.compile(r"""^\s*(?:import|export)\s+['"]([^'"]+)['"]""", re.M)
# Paket yang boleh dipakai di luar data/. Selain ini dianggap plugin perangkat.
UI_PACKAGES = {"clock", "flutter", "flutter_localizations", "flutter_riverpod", "go_router", "lucide_icons_flutter", "qr_flutter"}
GENERATED = "data/services/sdk/generated/"
LITERALS = [
    (re.compile(r"\bColor\(0x|\bColor\.from|\bColors\.(?!transparent\b)"), "warna langsung; pakai AppColors atau AppTones"),
    (re.compile(r"\bDuration\("), "durasi langsung; pakai AppMotion"),
    (re.compile(r"\bBorderRadius\.circular\(|\bRadius\.circular\("), "radius langsung; pakai AppDimens"),
]


def feature(path):
    parts = path.split("/")
    return parts[1] if len(parts) > 2 and parts[0] == "ui" and parts[1] != "core" else None


def check_import(path, uri):
    if uri.startswith("dart:"):
        return None
    if uri.startswith("package:") and not uri.startswith("package:garda_lapangan/"):
        package = uri[8:].split("/")[0]
        if path.startswith("data/services/") or package in UI_PACKAGES:
            return None
        if package == "freezed_annotation" and path.startswith("domain/"):
            return None
        return f"R2: plugin {package} hanya untuk data/services"
    if uri.startswith("package:"):
        target = uri.split("/", 1)[1]
    else:
        target = posixpath.normpath(posixpath.join(posixpath.dirname(path), uri))
    if target.startswith(GENERATED) and not path.startswith("data/"):
        return "R2: SDK hanya untuk data/"
    if path.startswith("domain/") and not target.startswith("domain/"):
        return "domain/ hanya mengimpor domain/"
    if path.startswith("data/") and target.startswith(("ui/", "routing/")):
        return "data/ tidak mengimpor ui/ atau routing/"
    if path.startswith("ui/") and target.startswith("data/"):
        if "/view_models/" not in path:
            return "R1: view tidak mengimpor data/"
        if not target.startswith("data/repositories/"):
            return "R1: view model hanya mengimpor data/repositories"
    if path.startswith("ui/") and feature(target) and feature(target) != feature(path):
        return "R3: fitur tidak saling mengimpor"
    return None


def check_source(path, text):
    problems = [f"{path}: {p} ({uri})" for uri in IMPORT.findall(text) if (p := check_import(path, uri))]
    if path.startswith("ui/") and not path.startswith("ui/core/themes/"):
        for number, line in enumerate(text.splitlines(), 1):
            code = line.split("//")[0]
            problems += [f"{path}:{number}: {reason}" for pattern, reason in LITERALS if pattern.search(code)]
    return problems


def self_test():
    """Setiap aturan harus benar-benar menolak; penjaga yang diam lebih buruk daripada tidak ada."""
    view, model = "ui/tasks/widgets/tasks_screen.dart", "ui/tasks/view_models/tasks_viewmodel.dart"
    for path, text, expected in [
        (view, "import '../../../data/repositories/task/task_repository.dart';", 1),
        (view, "import 'package:garda_lapangan/data/services/sdk/sdk_service.dart';", 1),
        (view, "import '../../../data/services/sdk/generated/api/sdk.dart';", 1),
        (view, "import 'package:geolocator/geolocator.dart';", 1),
        (view, "import '../../history/widgets/history_screen.dart';", 1),
        (view, "import '../view_models/tasks_viewmodel.dart';\nimport '../../core/ui/gl_button.dart';", 0),
        (model, "import '../../../data/repositories/task/task_repository.dart';", 0),
        (model, "import '../../../data/services/device/photo_service.dart';", 1),
        ("ui/core/ui/gl_button.dart", "import '../../tasks/widgets/tasks_screen.dart';", 1),
        ("domain/models/task.dart", "import '../../data/services/sdk/generated/api/sdk.dart';", 1),
        ("data/repositories/a/a.dart", "import '../../services/sdk/generated/api/sdk.dart';", 0),
        ("data/repositories/a/a.dart", "import 'package:geolocator/geolocator.dart';", 1),
        (view, "final a = Color(0xFF000000);", 1),
        (view, "final a = Duration(seconds: 1);", 1),
        (view, "final a = BorderRadius.circular(4);", 1),
        (view, "// Color(0xFF000000)\nfinal a = Colors.transparent;", 0),
        ("ui/core/themes/app_colors.dart", "final a = Color(0xFF000000);", 0),
    ]:
        assert len(check_source(path, text)) == expected, (path, text)


if __name__ == "__main__":
    self_test()
    problems = []
    for file in sorted(LIB.rglob("*.dart")):
        path = file.relative_to(LIB).as_posix()
        if not path.startswith(GENERATED):
            problems += check_source(path, file.read_text())
    print("\n".join(problems) or "[OK]   impor dan nilai desain mobile/app")
    sys.exit(bool(problems))
