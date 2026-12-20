"""One deterministic native Full: verified Portable, Setup and initial music.

No compilation, signing, installation, trust override or public publishing.
The existing signed Portable contract is unchanged. The new PNFULL1 selector
only chooses the resource pin already inside that Portable's build metadata.
"""
from __future__ import annotations

import argparse
import io
import json
import os
from pathlib import Path
import tempfile
from zipfile import BadZipFile, ZIP_STORED, ZipFile, ZipInfo

if __package__:
    from . import current_delivery as current
    from . import rust_contract as contract
else:
    import current_delivery as current
    import rust_contract as contract

SCHEMA = "pianino-native-full-v1"
PERSONAL_SCHEMA = "pianino-native-full-v2"
SELECTOR = "Pianino_Full.pnfull"
SETUP = "Pianino_Studio_Setup.exe"
PORTABLE = "portable.zip"
MAX_FULL = 544 << 20
SETUP_LIMITS = {SETUP: 16 << 20, "README_RU.md": 128 << 10,
                "build.json": 8 << 10, "SHA256SUMS.txt": 4096}
LIMITS = {SETUP: SETUP_LIMITS[SETUP], "SETUP_RU.md": SETUP_LIMITS["README_RU.md"],
          "setup-build.json": SETUP_LIMITS["build.json"], SELECTOR: 1024,
          PORTABLE: contract.MAX_ZIP, "README_RU.txt": 64 << 10,
          "full.json": 64 << 10, "SHA256SUMS.txt": 4096,
          f"{current.RESOURCE_DIRECTORY}/{current.MANIFEST}": current.MAX_MANIFEST,
          f"{current.RESOURCE_DIRECTORY}/{current.ARCHIVE}": current.MAX_ARCHIVE}
KIT_FIELDS = {"schema", "setup_commit", "channel_configured", "publisher_signature_verified",
              "public_release", "payload_included", "runtime_trust_override"}
README = """Pianino Studio 3.18.7 Rust · полный комплект для отдельной папки

Распакуйте весь ZIP. Откройте Pianino_Studio_Setup.exe.
Мастер предложит Pianino_Full.pnfull рядом с собой. Выберите отдельный каталог
приложения и профиль; сначала проверьте план, затем явно подтвердите его.

При доступном доверенном канале начальная музыка создаётся только если в
выбранном профиле ещё нет PianinoStudio/NeonPreview/Music. Существующая Music
сохраняется целиком: ни слияния, ни замены песен. Другие настройки сохраняются.
План показывает число партий и выбранное действие. Ошибка начального импорта
останавливает установку до запуска Studio. Новая библиотека публикуется
целиком; при сбое частичная подготовка остаётся отдельно и не открывается.

После импорта Studio запускается без воспроизведения. Откройте «Моя музыка»
для фактической проверки готовности и штатно закройте приложение. Следующий
запуск выполняется сохранённым мастером в каталоге установки. Обычный Portable
и Update не добавляют начальную музыку; повтор установки не перезаписывает её.

Этот обычный комплект пока UNCONFIGURED: доверенный издатель и production-канал
не заданы. Он не устанавливает неподписанный Portable. Файлы ключа рядом с ZIP
не создают доверие; включения канала флагом или редактированием JSON нет.
PNFULL1 и SHA256SUMS проверяют состав, но не заменяют подпись издателя.
Подпись, публичный выпуск и физическая приёмка остаются отдельными условиями.

portable.zip содержит точные ранее проверенные приложение, companion, банк,
шрифты, лицензии и справку. Для отдельного тестового запуска распакуйте его
в другую папку целиком. Начальную музыку там можно импортировать явно через
«Моя музыка → Импорт», выбрав resources/current-bundle/current.pianino.zip.
Полная инструкция мастера находится в SETUP_RU.md. setup-build.json описывает
исходный обычный Setup-kit; full.json описывает состав этого полного комплекта.
В комплект не входят модели распознавания, журналы, профили и секреты.

Изменения полного комплекта: нативный мастер находится рядом с точным Portable;
план явно предлагает начальную библиотеку; первый профиль получает проверенную
Music целиком; существующие профили сохраняются. Прежняя команда «Актуальный
комплект» также читает этот Full и создаёт отдельную копию архива.
"""

PERSONAL_README = """Pianino Studio 3.18.7 Rust · Full с музыкальными данными

Распакуйте весь ZIP и откройте Pianino_Studio_Setup.exe. Выберите
Pianino_Full.pnfull, отдельный каталог приложения и нужный профиль.
Проверьте план: он показывает активные партии и сохранённые записи корзины.
Создание библиотеки выполняется только после вашего подтверждения.

Если Music уже существует, она сохраняется целиком без слияния или замены.
Для нового профиля активная музыка и её источник публикуются вместе.
Корзина и прежняя очередь сохраняются неактивными; записи восстанавливаются
по отдельной команде в окне сохранённой корзины. Повторная установка и Update
не восстанавливают удалённые записи и не перезаписывают существующую Music.
После установки Studio открывается без воспроизведения и отправки в игру.

В Music/MusicTransferOrigin остаётся проверенный музыкальный источник:
активные партии, оригинальные MIDI, метаданные с резервными версиями,
сохранённая корзина и данные очереди. Его нужно переносить вместе с Music.
Метаданные могут содержать личные названия и пути; этот комплект предназначен
для владельца выбранной библиотеки. Настройки приложения, устройства,
голосовая клавиша, модели распознавания и старые исполняемые среды не входят
в музыкальный перенос. Наличие метаданных вокала не заменяет выбор его аудио.

При ошибке установка прекращается до запуска Studio. Частичная подготовка
остаётся отдельно; готовая Music не заменяется. После устранения причины
откройте и проверьте план заново. Подробные инструкции мастера — в SETUP_RU.md.

Этот обычный комплект UNCONFIGURED: производственный издатель и канал
не заданы. Мастер использует существующую проверку подписанного Portable.
PNFULL2 и SHA256SUMS описывают состав и не заменяют подпись издателя.
Публичный выпуск и полная приёмка выбранного пользовательского профиля
подтверждаются отдельно; full.json не объявляет их завершёнными.

portable.zip содержит точные проверенные исполняемые файлы, банк, шрифты,
лицензии и справку. Для отдельного запуска распакуйте его целиком в другую
папку. В нём нет автоматического импорта музыкального источника Full.
Команда «Актуальный комплект» в приложении создаёт отдельную копию
закреплённого ресурса; музыка не запускается без вашего действия.
"""


def _personal(summary):
    return "package_manifest_sha256" in summary


def _readme(summary):
    return PERSONAL_README if _personal(summary) else README


def _canonical(value):
    return (json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")) + "\n").encode()


def selector(portable, manifest, summary):
    value = current.resource_manifest(manifest)
    fields = (portable.sha256, len(manifest), contract.digest(manifest), value["archive_bytes"],
              value["archive_sha256"], summary["tracks"], summary["originals"], summary["covers"], summary["bytes"])
    header = "PNFULL2" if _personal(summary) else "PNFULL1"
    if _personal(summary):
        fields += (summary["trash"], summary["optional_auto_missing"], summary["metadata_files"],
                   summary["package_manifest_sha256"])
    return (header + "\n" + "".join(f"{item}\n" for item in fields) + f"END {header}\n").encode("ascii")


def _kit_metadata(raw, commit):
    contract.hex_value(commit, 40, "invalid expected Setup commit")
    value = contract.read_json(raw)
    contract.require(set(value) == KIT_FIELDS and value["schema"] == "pianino.rust-setup.kit.v1"
                     and value["setup_commit"] == commit, "unexpected Setup-kit identity")
    for name in KIT_FIELDS - {"schema", "setup_commit"}:
        contract.require(value[name] is False, "Full requires the ordinary unconfigured Setup-kit")
    return value


def _sum_bytes(files):
    return "".join(f"{contract.digest(raw)}  {name}\n" for name, raw in sorted(files.items())).encode("ascii")


def read_kit(directory, expected_sha, commit):
    directory = Path(directory)
    guards = current._closed_directory(directory, dict.fromkeys(SETUP_LIMITS, False))
    files = {name: contract.bounded_file(directory / name, maximum) for name, maximum in SETUP_LIMITS.items()}
    _kit_metadata(files["build.json"], commit)
    contract.hex_value(expected_sha, 64, "invalid independently pinned Setup SHA")
    contract.require(contract.digest(files[SETUP]) == expected_sha, "Setup executable differs from independent pin")
    contract._pe(files[SETUP])
    # Preserve the existing producer's documented (not alphabetical) order.
    sums = "".join(f"{contract.digest(files[name])}  {name}\n" for name in (SETUP, "README_RU.md", "build.json")).encode("ascii")
    contract.require(files["SHA256SUMS.txt"] == sums, "Setup-kit inventory differs")
    current._unchanged(guards)
    return files


def _metadata(files, portable, setup_commit, summary):
    return _canonical({"schema": PERSONAL_SCHEMA if _personal(summary) else SCHEMA,
        "kind": "full", "application": portable.binding(),
        "setup": {"source_commit": setup_commit, "sha256": contract.digest(files[SETUP]), "bytes": len(files[SETUP])},
        "current_bundle": current.package_pin(portable.files["build.json"]), "initial_music": summary,
        "initial_policy": "only-new-music-directory", "channel_configured": False,
        "publisher_signature_verified": False, "public_release": False, "full_release_accepted": False,
        "files": [{"path": name, "bytes": len(raw), "sha256": contract.digest(raw)}
                  for name, raw in sorted(files.items()) if name not in ("full.json", "SHA256SUMS.txt")]})


def inspect(raw, expected_sha, app_commit, setup_sha, setup_commit):
    contract.hex_value(expected_sha, 64, "invalid external Full SHA")
    contract.require(0 < len(raw) <= MAX_FULL and contract.digest(raw) == expected_sha, "Full archive identity differs")
    files = read_archive(raw)
    _kit_metadata(files["setup-build.json"], setup_commit)
    contract.hex_value(setup_sha, 64, "invalid expected Setup SHA")
    contract.require(contract.digest(files[SETUP]) == setup_sha, "Full Setup differs from pinned native kit")
    contract._pe(files[SETUP])
    portable = contract.inspect_portable(files[PORTABLE], contract.digest(files[PORTABLE]), app_commit)
    contract.require(portable.schema == contract.CURRENT_SCHEMA, "Full requires the fifteen-file Portable")
    manifest = files[f"{current.RESOURCE_DIRECTORY}/{current.MANIFEST}"]
    archive = files[f"{current.RESOURCE_DIRECTORY}/{current.ARCHIVE}"]
    summary = current.inspect_resources(portable.files["build.json"], manifest, archive)
    contract.require(files[SELECTOR] == selector(portable, manifest, summary), "Full selector differs from pinned inputs")
    contract.require(files["README_RU.txt"] == _readme(summary).encode("utf-8"), "Full help/consent differs")
    contract.require(files["full.json"] == _metadata(files, portable, setup_commit, summary), "Full inventory or role differs")
    contract.require(files["SHA256SUMS.txt"] == _sum_bytes({n: b for n, b in files.items() if n != "SHA256SUMS.txt"}),
                     "Full checksum inventory differs")
    return {"schema": PERSONAL_SCHEMA if _personal(summary) else SCHEMA,
        "passed": True, "sha256": expected_sha, "bytes": len(raw),
        "application": portable.binding(), "setup_sha256": setup_sha, "setup_commit": setup_commit,
        "initial_music": summary, "files": sorted(files), "channel_configured": False,
        "installed": False, "full_release_accepted": False}, files


def archive_bytes(files):
    stream = io.BytesIO()
    with ZipFile(stream, "w", compression=ZIP_STORED) as archive:
        for name, raw in sorted(files.items()):
            info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.compress_type, info.create_system, info.create_version, info.extract_version = ZIP_STORED, 0, 20, 20
            info.external_attr = 0x20
            archive.writestr(info, raw)
    return stream.getvalue()


def read_archive(raw):
    """Full has its own size bound; never widen the Portable ZIP reader."""
    contract.require(0 < len(raw) <= MAX_FULL, "Full archive exceeds its bound")
    try:
        with ZipFile(io.BytesIO(raw)) as archive:
            items = archive.infolist()
            contract.require([item.filename for item in items] == sorted(LIMITS)
                             and not archive.comment, "Full member set or order differs")
            contract.require(sum(item.file_size for item in items) <= MAX_FULL, "Full expansion limit")
            files = {}
            for item in items:
                contract.require(0 < item.file_size <= LIMITS[item.filename]
                    and item.compress_type == ZIP_STORED and item.compress_size == item.file_size
                    and item.flag_bits == 0 and not item.extra and not item.comment
                    and item.date_time == (1980, 1, 1, 0, 0, 0)
                    and item.create_system == 0 and item.create_version == item.extract_version == 20
                    and item.external_attr == 0x20, "Full ZIP member metadata differs")
                with archive.open(item) as stream:
                    data = stream.read(LIMITS[item.filename] + 1)
                contract.require(len(data) == item.file_size, "Full ZIP member length differs")
                files[item.filename] = data
            # Reject prefixes, trailers, alternative local headers and hidden
            # extra records. This is the exact cross-platform deterministic ZIP.
            contract.require(archive_bytes(files) == raw, "Full ZIP serialization differs")
            return files
    except (BadZipFile, RuntimeError, NotImplementedError, EOFError) as error:
        raise contract.CandidateError("invalid Full ZIP") from error


def create(software, software_sha, app_commit, setup_kit, setup_sha, setup_commit, resources, output):
    output = Path(output).absolute()
    guards = current._ordinary(output.parent)
    contract.require(not os.path.lexists(output), "Full output already exists")
    for source in (Path(setup_kit).absolute(), Path(resources).absolute()):
        contract.require(not output.is_relative_to(source), "Full output must be outside its inputs")
    checked = current._checked_candidate(software, software_sha, app_commit, "full", None, None, 0)
    kit = read_kit(setup_kit, setup_sha, setup_commit)
    manifest, archive = current.prepared_resources(resources)
    portable = checked.portable
    summary = current.inspect_resources(portable.files["build.json"], manifest, archive)
    # Only the exact verified companion may prove semantic completeness.
    current._semantic_verify(portable.files["pianino-profile.exe"], portable.files["build.json"], manifest, archive, summary)
    files = {SETUP: kit[SETUP], "SETUP_RU.md": kit["README_RU.md"], "setup-build.json": kit["build.json"],
        SELECTOR: selector(portable, manifest, summary), PORTABLE: portable.raw,
        f"{current.RESOURCE_DIRECTORY}/{current.MANIFEST}": manifest,
        f"{current.RESOURCE_DIRECTORY}/{current.ARCHIVE}": archive,
        "README_RU.txt": _readme(summary).encode("utf-8")}
    files["full.json"] = _metadata(files, portable, setup_commit, summary)
    files["SHA256SUMS.txt"] = _sum_bytes(files)
    raw = archive_bytes(files)
    expected = contract.digest(raw)
    receipt, _ = inspect(raw, expected, app_commit, setup_sha, setup_commit)
    with tempfile.TemporaryDirectory(prefix=".pianino-full-", dir=output.parent) as temporary:
        stage = Path(temporary) / "Full.zip"
        current._write_new(stage, raw)
        contract.require(contract.bounded_file(stage, MAX_FULL) == raw, "Full staged readback differs")
        current._unchanged(guards)
        # Same-volume hard-link publication refuses every existing file and
        # directory; no os.replace fallback may overwrite the user's output.
        os.link(stage, output)
        contract.require(contract.bounded_file(output, MAX_FULL) == raw, "Published Full readback differs")
        current._unchanged(guards)
    return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operation", choices=("create", "verify"))
    parser.add_argument("source", type=Path)
    parser.add_argument("--source-sha256", required=True, help="external candidate SHA for create, Full SHA for verify")
    parser.add_argument("--app-commit", required=True)
    parser.add_argument("--setup-sha256", required=True)
    parser.add_argument("--setup-commit", required=True)
    parser.add_argument("--setup-kit", type=Path)
    parser.add_argument("--resources", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    try:
        if args.operation == "create":
            contract.require(all(value is not None for value in (args.setup_kit, args.resources, args.output)),
                             "Full create requires Setup-kit, prepared resources and a new output")
            result = create(args.source, args.source_sha256, args.app_commit, args.setup_kit,
                args.setup_sha256, args.setup_commit, args.resources, args.output)
        else:
            contract.require(all(value is None for value in (args.setup_kit, args.resources, args.output)),
                             "Full verify is read-only")
            result, _ = inspect(contract.bounded_file(args.source, MAX_FULL), args.source_sha256,
                args.app_commit, args.setup_sha256, args.setup_commit)
        print(json.dumps(result, ensure_ascii=False, sort_keys=True))
    except (contract.CandidateError, OSError) as error:
        print(f"native Full refused: {error}", file=__import__("sys").stderr)
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
