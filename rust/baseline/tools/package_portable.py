"""Package exactly the binary that passed the Windows portable startup probe.

No publishing or signing. The stock bank and Rust decoder licenses are bundled.
"""
import argparse
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import re
import stat
import struct
import sys
import tempfile
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from p09_receipt import verify_native_receipt as verify_p09_receipt
from notifications_receipt import verify_native_receipt as verify_notifications_receipt
from catalog_receipt import verify_native_receipt as verify_catalog_receipt
from catalog_material_receipt import verify_native_receipt as verify_material_receipt
from catalog_virtual_receipt import verify_native_receipt as verify_virtual_receipt
from catalog_download_receipt import verify_native_receipt as verify_download_receipt
from catalog_virtual_download_receipt import verify_native_receipt as verify_virtual_download_receipt
from data_receipt import verify_native_receipt as verify_data_receipt
from browser_receipt import verify_native_receipt as verify_browser_receipt
from document_loading_receipt import verify_native_receipt as verify_loading_receipt
from legacy_recovery_receipt import verify_native_receipt as verify_legacy_receipt
from desktop_settings_receipt import verify as verify_desktop_receipt
from preparation_settings_receipt import verify as verify_preparation_receipt
from midi_import_settings_receipt import verify as verify_midi_import_receipt
from keyboard_timing_settings_receipt import verify as verify_keyboard_timing_receipt
from accessibility_receipt import verify as verify_accessibility_receipt
from accessibility_versions_receipt import verify as verify_accessibility_versions_receipt
from accessibility_text_receipt import verify as verify_accessibility_text_receipt
from settings_search_receipt import verify as verify_settings_search_receipt
from draft_recovery_receipt import verify as verify_draft_recovery_receipt
from draft_transfer_receipt import verify as verify_draft_transfer_receipt
from history_transfer_receipt import verify as verify_history_transfer_receipt
from saved_draft_receipt import verify as verify_saved_draft_receipt
from draft_profile_native_receipt import verify as verify_draft_profile_receipt
from pending_recovery_receipt import verify as verify_pending_recovery_receipt
from appearance_receipt import verify as verify_appearance_receipt
from selection_tracks_receipt import verify as verify_selection_tracks_receipt
from text_scale_receipt import verify as verify_text_scale_receipt
from midi_output_receipt import verify as verify_midi_output_receipt
from builtin_bank_receipt import verify as verify_builtin_bank_receipt
from attempt_review_receipt import verify as verify_attempt_review_receipt
from update_settings_receipt import verify as verify_update_settings_receipt
from acapella_transfer_receipt import verify as verify_acapella_transfer_receipt
from native_checkboxes_receipt import verify as verify_native_checkboxes_receipt
from playback_repeat_receipt import verify as verify_playback_repeat_receipt
from legacy_timing_receipt import verify as verify_legacy_timing_receipt
from legacy_timing_oracle import verify_artifact as verify_legacy_timing_oracle
from catalog_transfer_receipt import verify as verify_catalog_transfer_receipt
from recognition_studio_receipt import verify as verify_recognition_studio_receipt
from webview2_loader import verified as verified_webview2_loader, LOADER_SHA256

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "Release3187Package"))
from rust_contract import (CURRENT_SCHEMA as PORTABLE_SCHEMA, FONT_ASSETS,
                           PAYLOAD_LIMITS, bounded_file, inspect_portable)
from current_delivery import pin_prepared as pin_current_bundle

BANK = "32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6"
README = """Pianino Studio 3.18.7 Rust — внутренняя тестовая сборка

Распакуйте архив целиком. Запустите Pianino_Studio.exe двойным щелчком.
bank.bin должен лежать рядом с программой. Внешний MIDI для старта не нужен.
WebView2Loader.dll нужен для встроенных страниц Online Sequencer и Virtual Piano.
Среда Microsoft WebView2 должна быть уже установлена в Windows; Studio не
устанавливает её автоматически. Профили двух сайтов хранятся отдельно.
«На сайте» открывает встроенное окно. После чтения композиции нажмите «В каталог».
При недоступной среде используйте кнопку «Внешний браузер» в этом окне.
Кнопка «Открыть» позволяет выбрать собственную композицию.
Для пустого текстового черновика используйте «+ Новая партия» или --new.
Для старой текстовой партитуры используйте «Ноты → Текст с паузами».
Кнопка «Паузы и темп» (в узком окне «Паузы…») открывает отдельный черновик правил; «Применить»
добавляет одну правку в общую историю Undo. Сохраните проект .pianino,
чтобы продолжить после перезапуска. Для изменения звучащей партии
примените текст в основном редакторе. Исходный .autoplay сохраняется.
Флажок совместного изменения пауз относится к следующему явному нажатию
темпа; перенос прежнего выбора сам не изменяет таблицу и не включает звук.
В текстовом редакторе нажмите «Каталог…», выберите карточку Virtual Piano
и подготовьте её. «В старый текст…» открывает просмотр: замените текст либо
добавьте к нему карточку и нажмите «Перенести в черновик». Текст и правила
попадают в одну команду Undo/Redo. Ручные паузы сохраняются; при добавлении
к существующей партии остаются её шаги и паузы. Страница без рекомендации
времени меняет только текст. Сохраните проект; для изменения звучащей партии
отдельно примените текст в редакторе. Перенос сам не запускает воспроизведение.
Тестовая сборка без цифровой подписи, не установщик и не официальное обновление.
Не заменяйте исходную программу. Пользовательские данные Rust хранятся отдельно
в %LOCALAPPDATA%\\PianinoStudio\\NeonPreview.
При первом запуске студия пуста. Встроенный этюд доступен через --demo.
Штатный звуковой банк: FreePats Upright Piano KW (CC0-1.0).
Лицензия: https://creativecommons.org/publicdomain/zero/1.0/
Шрифты Manrope и Unbounded входят в папку fonts вместе с лицензиями OFL.
Сохраняйте эту папку рядом с программой при переносе всей сборки.
Физический вывод звука и приём игры ещё требуют отдельной проверки.
Колокольчик открывает историю уведомлений; правая кнопка мыши — настройки.
Обе команды также доступны через поиск Ctrl+K и редактор сочетаний.
Всплывающий показ и история настраиваются отдельно; звук по умолчанию выключен.
Настройка HUD сохраняет положение, масштаб, прозрачность и уменьшение движения
по команде «Сохранить»; Esc отменяет черновик. При запуске программы HUD выключен.
«Прежний HUD…» открывает manual-overlay31710.json или его резерв для просмотра.
Сохраняются прежние размеры, положение, масштаб, прозрачность и время «Вперёд».
«Все 61 клавиша» задаёт полный диапазон ручного HUD; без него диапазон определяется
всей партией. При обычном прослушивании также видны ноты за пределами ручной раскладки.
«Автопоказ» действует со следующего ручного сеанса. Сам импорт не начинает игру
и не включает постоянный показ. «Сохранить» применяет параметры; «Отмена» оставляет
прежние. Если исходный файл изменился после просмотра, выберите его заново.
В «Звучание → Аудиовыход» выберите «Запомнить при применении: да», подтвердите
выход и нажмите «Применить» в «Звучании», чтобы запомнить выход и громкость.
Без этого выбора изменение действует только до закрытия программы.
Недоступный сохранённый выход показывается отдельно и не заменяется другим.
В «Звучание → Выход → Прежний звук…» можно выбрать старый preview-audio.json
либо его резерв. Сверьте прежнее устройство и громкость, явно выберите
текущий аудиовыход, затем нажмите «Применить». Старый идентификатор устройства
не выбирает новый выход автоматически; «Отмена» оставляет настройки на месте.
«Управление → Данные → Параметры подготовки» показывает текущий режим клавиш
и разрешение изменения темпа. Предложение из старого профиля переносится
в черновик отдельно; «Сохранить» применяет его к следующим подготовкам,
«Отмена» оставляет текущие значения. Уже подготовленная партия не меняется.
«Управление → Данные → Тайминги клавиш» задаёт автоматическую подготовку либо
ручные интервалы нажатия, Shift и разделения аккорда. Настройки и предложение
из прежнего профиля сохраняются отдельно и действуют при следующей подготовке.
Применённые интервалы видны в подготовке Majestic. Ручной вариант проходит
проверку выполнимости; неподходящие интервалы не запускают исполнение.
«Управление → Данные → Импорт MIDI» задаёт октаву аранжировки следующего
открываемого MIDI: автоматически или вручную от −3 до +3. Открытая композиция
сохраняет свои параметры. Исходный MIDI и его оригинальное прослушивание
остаются без переноса; рабочее прослушивание использует новую аранжировку.
Канал ударных остаётся без переноса. Сохранённые проекты, библиотека,
возобновление сеанса и результаты распознавания сохраняют свои аранжировки.
В «Управление» поиск Ctrl+K находит команды и настройки по нескольким словам:
«импорт октава», «ручные интервалы», «подготовка темп». Стрелки выбирают результат,
Enter открывает найденную настройку. Для команды клавиши Enter по-прежнему
только выбирает строку назначения. Несохранённые назначения нужно сохранить
или отменить перед открытием другой панели; поиск сам ничего не записывает.
«Управление → Данные → Повтор прослушивания» или Ctrl+K «повтор фрагмент»
открывает настройку обычного прослушивания. Сохраните выбор и отдельно
нажмите «Играть» или «Слушать»: захваченная композиция либо выбранный участок
повторяется до «Стоп». Перезапуск программы сам не включает воспроизведение.
Очередь и тренировки используют собственные настройки повтора; этот флажок
не включает повтор внешнего игрового ввода или акапеллы P09.
После завершённой или остановленной тренировки откройте разбор и нажмите
«Сохранить разбор». В «Сохранённых разборах» можно открыть музыкальные
события попытки после перезапуска, увидеть пропуски, лишние атаки и места
для повтора. Старые сводки не содержат этих подробностей задним числом.
Если партия или профиль ввода изменились, сохранённая попытка остаётся
историческим просмотром. Её открытие не запускает музыку и не меняет партию.
«Удалить подробности…» требует отдельного подтверждения и сохраняет общую
историю и фиксированные рекорды. Разборы хранятся в Practice/AttemptReviews
внутри выбранного профиля; перенос всей папки профиля сохраняет доступ к ним.
«Управление → Обновления» сохраняет один из трёх режимов. «Только уведомлять»
проверяет наличие новой версии; «Загружать автоматически» также получает
проверенный пакет для следующего запуска; «Не проверять» отключает фоновые
проверки. Ручная команда «Проверить сейчас» доступна при настроенном канале.
Для получения и установки нужен связанный мастер Current, через который
запущена Studio. Отдельный Portable не выбирает мастер или источник сам.
После ручной проверки нажмите «Загрузить обновление», затем отдельно
«Перезапустить и обновить». Обычное закрытие окна настроек не подтверждает
перезапуск. «Отменить запрос» или «Отменить обновление» отзывает текущую
операцию; сохранение другого режима отзывает её прежний результат.
При автоматическом получении работающая Studio продолжает работу. Пакет
повторно проверяется перед установкой при следующем запуске через Current.
В этом внутреннем комплекте публичный канал не настроен: режим сохраняется,
но сетевые проверки, загрузка и автоматическая установка недоступны.
Основные экраны предоставляют Windows UI Automation имена, состояния,
фокус и действия: главная, транспорт, список музыки, поиск, разбор нот и HUD.
Scroll и ScrollItem позволяют прокручивать музыку и исходные ноты без смены
выбранной строки, затем возвращать выбранную строку в видимую область.
В «Версиях» доступны выбор и прокрутка сохранённых копий, ввод имени новой
копии и отдельное восстановление. Tab и Shift+Tab перемещают фокус между
полем имени, списком и доступными действиями; закрытие сохраняет текущую партию.
Текстовый редактор предоставляет полный текст, выделение и видимые строки
через TextPattern. Можно найти фрагмент, выделить его и прокрутить в область
просмотра; кнопки редактора выполняют те же действия, что мышь и клавиатура.
Проверены вызовы стандартных шаблонов из отдельного процесса; ручная работа
с экранным диктором и доступность всех дополнительных панелей ещё открыты.
В «Каталогах» выберите результат Online Sequencer или Virtual Piano и нажмите «Подготовить».
Прослушивание карточки работает отдельно от текущей партии Studio.
Сохраните подготовленную композицию в нужную подборку, затем откройте её
отдельной кнопкой. Исходный .sequence остаётся внутри переносимого проекта
и доступен через экспорт исходника после повторного открытия.
Для Virtual Piano в проекте сохраняются точный HTML страницы и расчётные
задержки нотной записи. Такой ритм приблизителен; это не исходный MIDI.
Чтобы загрузить несколько композиций, нажмите «В очередь» и выберите подборку.
Online Sequencer и Virtual Piano доступны в общей панели очереди.
Загрузка начинается по кнопке «Запустить». «Пауза очереди» даёт текущей композиции
завершиться; закрытие панели не прерывает начатую загрузку.
После перезапуска нажмите «Запустить» снова. Загрузка сохраняет композиции
в выбранные подборки и оставляет текущую партию Studio на месте.
«Данные и место»: откройте «Управление», найдите команду в разделе «Данные»
и нажмите «Открыть данные». Выберите рабочий профиль для просмотра либо
прежнюю переносимую установку для расчёта её кэша. Очистка страниц каталога
и автоматических обложек требует расчёта и отдельного подтверждения.
Занятые или изменившиеся файлы остаются на месте; повтор требует нового расчёта.
Показан логический объём файлов, а не прирост свободного места на диске.
В перенесённой рабочей копии откройте «Моя музыка → Действия… → Сохранённое…».
Отметьте записи прежней корзины и отдельно подтвердите восстановление.
Сохранённая очередь показывается в соседней вкладке и заменяет текущую
только после подтверждения. Режим «Доступные: да» явно пропускает недоступные
ссылки. Перенос не запускает воспроизведение; прежний архив сохраняется.
Для отдельного переноса музыки откройте «Перенос данных → Профиль 3.x → Моя музыка».
Выберите «Старая библиотека» или «Готовый комплект», источник и новую папку.
«Проверить музыку» показывает состав; «Создать копию» записывает отдельный профиль;
«Открыть копию» открывает его в своём окне без запуска музыки.
Этот путь переносит музыку и сохранённую корзину без старого settings.json.
Ошибочные автоматические картинки страницы MIDI не требуются для переноса.
Изображение страницы не назначается обложкой песни само. Для явного выбора
в редакторе обложки просмотрите «Из архива» и нажмите «Применить».
P09: откройте MIDI из «Моя музыка», затем «Подготовить к игре» → «Акапелла и запуск».
Нажмите «Добавить MP3 / WAV» и включите дорожку. Обновите список устройств
и выберите отдельный виртуальный кабель для вокала. «Микр.» и «Старт»
перебирают разрешённые клавиши; настройте ту же кнопку голоса в игре.
Сохраните привязку и профиль. Нажмите «3. Окно игры», выберите окно по
названию и PID, затем «Подготовить». Перейдите в игру и запустите сеанс
клавишей или кнопкой «Старт» на игровой панели. Автоигра P09 требует
включённой дорожки; обычное прослушивание MIDI запускается в студии.
Локальное прослушивание направляется только на выбранный монитор.
Реальный игровой ввод, передача через виртуальный микрофон, задержки
и Windows 10/11 ещё требуют T43. Финальный выпуск не принят и не разрешён.
"""


def digest(data):
    return sha256(data).hexdigest()


def build_metadata(value):
    # Layout receipts contain many small rows. Pretty indentation alone made
    # the actual 93eadf7 metadata 95,918 bytes, beyond the 64 KiB contract.
    # Keep every value while using bounded compact UTF-8 JSON for delivery.
    # Receipt maps may be assembled from sets. Preserve their values without
    # letting process-specific insertion order change the delivered bytes.
    raw = (json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")) + "\n").encode("utf-8")
    if len(raw) > PAYLOAD_LIMITS["build.json"]:
        raise ValueError("Portable build.json exceeds its 64 KiB member limit")
    return raw


def packaged_fonts(exe_path):
    """Carry exactly the private font files used by the tested executable."""
    root = Path(exe_path).parent / "fonts"
    meta = root.lstat()
    if (not stat.S_ISDIR(meta.st_mode) or root.is_symlink()
            or getattr(meta, "st_file_attributes", 0) & 0x400):
        raise ValueError("tested font directory is not an ordinary local directory")
    expected = {Path(name).name for name in FONT_ASSETS}
    if {path.name for path in root.iterdir()} != expected:
        raise ValueError("tested font directory has missing or unexpected entries")
    files = {}
    for name, pin in FONT_ASSETS.items():
        raw = bounded_file(root / Path(name).name, pin["bytes"])
        if len(raw) != pin["bytes"] or digest(raw) != pin["sha256"]:
            raise ValueError("tested font/license/provenance bytes differ: " + name)
        files[name] = raw
    return files


def validate(exe, bank, proof, commit):
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("invalid commit")
    if len(exe) < 64 or exe[:2] != b"MZ":
        raise ValueError("expected a Windows EXE")
    offset, = struct.unpack_from("<I", exe, 60)
    if offset > len(exe) - 26 or exe[offset:offset + 4] != b"PE\0\0":
        raise ValueError("invalid PE header")
    if struct.unpack_from("<H", exe, offset + 4)[0] != 0x8664:
        raise ValueError("expected Windows x64")
    if struct.unpack_from("<H", exe, offset + 24)[0] != 0x20B:
        raise ValueError("expected PE32+")
    if digest(bank) != BANK or not bank.startswith(b"PNPIANO1"):
        raise ValueError("wrong stock bank")
    if (proof.get("commit") != commit or proof.get("passed") is not True
            or proof.get("closed_cleanly") is not True
            or proof.get("exe_sha256", "").lower() != digest(exe)
            or proof.get("bank_sha256", "").lower() != BANK):
        raise ValueError("binary, bank or commit does not match the successful window receipt")
    startup = proof.get("portable_startup", {})
    if (startup.get("ordinary_launch") is not True
            or startup.get("external_midi") is not False
            or startup.get("bank_sha256", "").lower() != BANK
            or startup.get("exe_sha256", "").lower() != digest(exe)
            or startup.get("clean_ci_exits") != 6
            or startup.get("rejected") != ["MissingScore", "WrongBank", "MissingBank", "NewWithScore"]):
        raise ValueError("missing successful two-file startup evidence")
    modes = [dict(stage=stage, mode=mode, exit_code=code) for stage, mode, code in (
        ("MissingScore", "visible-empty-failure", 0), ("WrongBank", "pre-window-exit", 1),
        ("MissingBank", "pre-window-exit", 1), ("NewWithScore", "pre-window-exit", 1))]
    if startup.get("rejection_modes") != modes or any(
            type(row.get("exit_code")) is not int for row in startup.get("rejection_modes", [])):
        raise ValueError("startup rejection modes or clean failure close differ")
    observed = startup.get("observations", [])
    expected = {
        f"Portable {stage} {kind}": (metric, value)
        for stage, notes in [("Default", 0), ("New", 0), ("BankOnly", 0), ("Explicit", 6), ("Demo", 83)]
        for kind, metric, value in [("notes", 70, notes), ("silent", 43, 0), ("home", 315, int(notes == 0))]
    }
    expected.update({
        "Portable independent draft": (175, 1),
        "Portable blank draft": (162, 0),
        "Portable cancelled blank draft": (30, 0),
        "Portable cancelled draft notes": (70, 0),
        "Portable empty duration": (316, 0),
        "Portable empty position": (0, 0),
        "Portable new from home": (175, 1),
        "Portable home after cancel": (315, 1),
        "Portable library from home": (190, 1),
        "Portable library imported": (191, 1),
        "Portable library idle": (198, 0),
        "Portable back from library": (315, 1),
        "Portable closed library": (190, 0),
        "Portable reopened library": (190, 1),
        "Portable real document": (315, 0),
        "Portable opened six notes": (70, 6),
        "Portable opened silent": (0, 0),
    })
    if (len(observed) != len(expected) or startup.get("checks") != len(expected)
            or {row["step"]: (row["metric"], row["value"]) for row in observed} != expected):
        raise ValueError("incomplete or unexpected startup observations")
    loading = proof.get("drops", {}).get("loading", {})
    samples = loading.get("responsive_roundtrips_ms", [])
    if (any(loading.get(key) is not True for key in (
            "bounded_real_read", "held_after_decode", "cancelled_without_install", "opened_after_cancel"))
            or loading.get("current_notes_after_cancel") != 21
            or len(samples) != 6
            or any(type(value) not in (int, float) or not math.isfinite(value) or value < 0 for value in samples)):
        raise ValueError("missing native local-reader responsiveness and cancellation evidence")


def write_portable_zip(destination, files):
    """Keep container metadata independent of the packer's clock and host.

    The caller supplies its already ordered, exact payload. No member content
    is changed; the normal bounded contract still reads the resulting archive.
    """
    with ZipFile(destination, "x", compression=ZIP_DEFLATED, compresslevel=6) as archive:
        for name, data in files.items():
            info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.create_system = 0
            info.external_attr = 0o600 << 16
            archive.writestr(info, data, compress_type=ZIP_DEFLATED, compresslevel=6)


def package(exe_path, bank_path, receipt, commit, output, worker_path=None, worker_receipt=None,
            current_bundle_path=None, current_bundle_fixture=False):
    if current_bundle_fixture and current_bundle_path is None:
        raise ValueError("public fixture scope requires its actual current bundle")
    exe = exe_path.read_bytes()
    bank = bank_path.read_bytes()
    fonts = packaged_fonts(exe_path)
    proof = json.loads(receipt.read_text(encoding="utf-8-sig"))
    validate(exe, bank, proof, commit)
    p09 = verify_p09_receipt(proof, receipt.parent)
    notifications = verify_notifications_receipt(proof, receipt.parent)
    catalog = verify_catalog_receipt(proof, receipt.parent)
    material = verify_material_receipt(proof, receipt.parent)
    virtual = verify_virtual_receipt(proof, receipt.parent)
    downloads = verify_download_receipt(proof, receipt.parent)
    virtual_downloads = verify_virtual_download_receipt(proof, receipt.parent)
    data = verify_data_receipt(proof, receipt.parent)
    browser = verify_browser_receipt(proof, receipt.parent)
    document_loading = verify_loading_receipt(proof, receipt.parent)
    legacy_recovery = verify_legacy_receipt(proof, receipt.parent)
    desktop_settings = verify_desktop_receipt(receipt.parent / "desktop-settings-check.json", exe_path, commit)
    preparation_settings = verify_preparation_receipt(receipt.parent, exe_path, commit)
    midi_import_settings = verify_midi_import_receipt(receipt.parent, exe_path, commit)
    keyboard_timing_settings = verify_keyboard_timing_receipt(receipt.parent, exe_path, commit)
    accessibility = verify_accessibility_receipt(receipt.parent, exe_path, commit)
    accessibility_versions = verify_accessibility_versions_receipt(receipt.parent, exe_path, commit)
    accessibility_text = verify_accessibility_text_receipt(receipt.parent, exe_path, commit)
    settings_search = verify_settings_search_receipt(receipt.parent, exe_path, commit)
    draft_recovery = verify_draft_recovery_receipt(receipt.parent, exe_path, commit)
    acapella_transfer = verify_acapella_transfer_receipt(receipt.parent, exe_path, commit)
    native_checkboxes = verify_native_checkboxes_receipt(receipt.parent, exe_path, commit)
    playback_repeat = verify_playback_repeat_receipt(receipt.parent, exe_path, commit)
    legacy_timing = verify_legacy_timing_receipt(receipt.parent, exe_path, commit)
    legacy_timing_oracle = verify_legacy_timing_oracle(receipt.parent.parent / "legacy-timing-oracle.json", commit)
    catalog_transfer = verify_catalog_transfer_receipt(receipt.parent, exe_path, commit)
    loader, loader_license = verified_webview2_loader()
    if (exe_path.parent / "WebView2Loader.dll").read_bytes() != loader:
        raise ValueError("tested executable directory contains a different WebView2 loader")
    if worker_path is None:
        raise ValueError("T22 requires the tested maintenance companion in the portable package")
    worker = worker_path.read_bytes()
    if digest(worker) != data["companion_sha256"]:
        raise ValueError("maintenance companion differs from the exact T22 window proof")
    if digest(worker) != legacy_recovery["companion_sha256"]:
        raise ValueError("maintenance companion differs from the legacy restoration window proof")
    draft_transfer = verify_draft_transfer_receipt(
        receipt.parent / "draft-transfer/check.json", exe_path, worker_path, commit)
    if any(draft_transfer[key] != digest(raw) for key, raw in (
            ("exe_sha256", exe), ("worker_sha256", worker), ("bank_sha256", bank))):
        raise ValueError("Portable bytes differ from the exact draft-transfer proof")
    history_transfer = verify_history_transfer_receipt(
        receipt.parent / "history-transfer/check.json", exe_path, worker_path, commit)
    if any(history_transfer[key] != digest(raw) for key, raw in (
            ("exe_sha256", exe), ("worker_sha256", worker), ("bank_sha256", bank))):
        raise ValueError("Portable bytes differ from the exact history-transfer proof")
    saved_draft = verify_saved_draft_receipt(
        receipt.parent / "saved-draft/check.json", exe_path, worker_path, commit)
    if any(saved_draft[key] != digest(raw) for key, raw in (
            ("exe_sha256", exe), ("worker_sha256", worker), ("bank_sha256", bank))):
        raise ValueError("Portable bytes differ from the exact saved-archive proof")
    draft_profile = verify_draft_profile_receipt(
        receipt.parent / "draft-profile/check.json", exe_path, worker_path, commit)
    if any(draft_profile[key] != digest(raw) for key, raw in (
            ("exe_sha256", exe), ("worker_sha256", worker), ("bank_sha256", bank))):
        raise ValueError("Portable bytes differ from the exact separate profile proof")
    pending_recovery = verify_pending_recovery_receipt(
        receipt.parent / "pending-recovery/check.json", exe_path, worker_path, commit)
    if any(pending_recovery[key] != digest(raw) for key, raw in (
            ("exe_sha256", exe), ("worker_sha256", worker), ("bank_sha256", bank))):
        raise ValueError("Portable bytes differ from the exact pending edit recovery proof")
    appearance = verify_appearance_receipt(
        receipt.parent / "appearance/check.json", exe_path, bank_path, commit)
    if appearance.get("main_window_bound") is not True:
        raise ValueError("Portable appearance proof is not bound to the main native run")
    selection_tracks = verify_selection_tracks_receipt(
        receipt.parent / "selection-tracks/check.json", exe_path, worker_path, commit)
    if any(selection_tracks[key] != digest(raw) for key, raw in (
            ("exe_sha256", exe), ("worker_sha256", worker), ("bank_sha256", bank))):
        raise ValueError("Portable bytes differ from the exact selection and tracks proof")
    text_scale = verify_text_scale_receipt(
        receipt.parent / "text-scale", exe_path, bank_path, commit, require_main_window=True)
    if text_scale.get("main_window_bound") is not True or any(
            text_scale[key] != digest(raw) for key, raw in (("exe_sha256", exe), ("bank_sha256", bank))):
        raise ValueError("Portable bytes differ from the exact text scale proof")
    midi_output = verify_midi_output_receipt(
        receipt.parent / "midi-output", exe_path, bank_path, commit, require_main_window=True)
    if midi_output.get("main_window_bound") is not True or any(
            midi_output[key] != digest(raw) for key, raw in (
                ("exe_sha256", exe), ("worker_sha256", worker), ("bank_sha256", bank))):
        raise ValueError("Portable bytes differ from the exact MIDI output proof")
    builtin_bank = verify_builtin_bank_receipt(
        receipt.parent / "builtin-bank", exe_path, bank_path, commit)
    if any(builtin_bank[key] != digest(raw) for key, raw in (
            ("exe_sha256", exe), ("worker_sha256", worker), ("bank_sha256", bank))):
        raise ValueError("Portable bytes differ from the exact built-in bank proof")
    attempt_review = verify_attempt_review_receipt(
        receipt.parent / "attempt-review", exe_path, bank_path, commit, require_main_window=True)
    if attempt_review.get("main_window_bound") is not True or any(
            attempt_review[key] != digest(raw) for key, raw in (
                ("exe_sha256", exe), ("bank_sha256", bank))):
        raise ValueError("Portable bytes differ from the exact saved attempt review proof")
    update_settings = verify_update_settings_receipt(
        receipt.parent / "update-settings", exe_path, bank_path, commit, require_main_window=True)
    if update_settings.get("main_window_bound") is not True or any(
            update_settings[key] != digest(raw) for key, raw in (
                ("exe_sha256", exe), ("bank_sha256", bank))):
        raise ValueError("Portable bytes differ from the exact update settings proof")
    files = {
        "Pianino_Studio.exe": exe,
        "bank.bin": bank,
        "WebView2Loader.dll": loader,
        "README_RU.txt": README.encode("utf-8"),
        "build.json": build_metadata({
            "version": "3.18.7",
            "portable_schema": PORTABLE_SCHEMA,
            "font_assets": {name: digest(raw) for name, raw in fonts.items()},
            "commit": commit,
            "unsigned": True,
            "ordinary_start_without_external_midi": True,
            "window_receipt_sha256": digest(receipt.read_bytes()),
            "exe_sha256": digest(exe),
            "bank_sha256": BANK,
            "p09": p09,
            "notifications": notifications,
            "catalog": catalog,
            "browser": browser,
            "webview2_loader_sha256": LOADER_SHA256,
            "local_loading": proof["drops"]["loading"],
            "document_loading": document_loading,
            "legacy_recovery": legacy_recovery,
            "desktop_settings": desktop_settings,
            "preparation_settings": preparation_settings,
            "midi_import_settings": midi_import_settings,
            "keyboard_timing_settings": keyboard_timing_settings,
            "accessibility": accessibility,
            "accessibility_versions": accessibility_versions,
            "accessibility_text": accessibility_text,
            "settings_search": settings_search,
            "draft_recovery": draft_recovery,
            "draft_transfer": draft_transfer,
            "history_transfer": history_transfer,
            "saved_draft": saved_draft,
            "draft_profile": draft_profile,
            "pending_recovery": pending_recovery,
            "appearance": appearance,
            "selection_tracks": selection_tracks,
            "text_scale": text_scale,
            "midi_output": midi_output,
            "builtin_bank": builtin_bank,
            "attempt_review": attempt_review,
            "update_settings": update_settings,
            "acapella_transfer": acapella_transfer,
            "native_checkboxes": native_checkboxes,
            "playback_repeat": playback_repeat,
            "legacy_timing": legacy_timing,
            "legacy_timing_oracle": legacy_timing_oracle,
            "catalog_transfer": catalog_transfer,
            "catalog_material": material,
            "catalog_virtual": virtual,
            "catalog_download": downloads,
            "catalog_virtual_download": virtual_downloads,
            "data": data,
            "release_accepted": False,
        }),
    }
    files.update(fonts)
    if (worker_path is None) != (worker_receipt is None):
        raise ValueError("worker and recognition receipt must be supplied together")
    if worker_path is not None:
        native = json.loads(worker_receipt.read_text(encoding="utf-8-sig"))
        ui = native.get("native_ui", {})
        if (native.get("passed") is not True or native.get("notes") != 53
                or ui.get("passed") is not True or ui.get("closed_cleanly") is not True
                or ui.get("exact_result") is not True or ui.get("auto_activation") is not False
                or ui.get("tamper_refused") is not True
                or ui.get("external_recovery") is not True
                or not 1 <= ui.get("inference_windows", 0) <= 1100
                or native.get("attempts") != 3
                or ui.get("geometry", {}).get("controls") != 38
                or ui.get("geometry", {}).get("overlaps") != 0
                or ui.get("geometry", {}).get("labels_fitted") != 28
                or ui.get("geometry", {}).get("fonts_checked") != 38
                or ui.get("clicks", 0) < 14
                or ui.get("neon_sha256") != digest(exe)
                or ui.get("worker_sha256") != digest(worker)):
            raise ValueError("missing exact native recognition window/worker receipt")
        probe = native.get("checkpoint_probe", {})
        if (probe.get("passed") is not True or probe.get("computed_windows") != 1
                or probe.get("restored_windows") != 1 or probe.get("recomputed_windows") != 0
                or probe.get("tamper_refused") is not True or probe.get("source_unchanged") is not True
                or probe.get("ui_new_and_resume") is not True or probe.get("ui_tamper_refused") is not True):
            raise ValueError("missing native checkpoint inference evidence")
        music = ui.get("checkpoint_music", {})
        if (music.get("passed") is not True or music.get("preserved_prefix") is not True
                or music.get("total") != ui.get("inference_windows")
                or music.get("total") != 7 or not 1 <= music.get("restored", 0) < 7
                or music.get("computed") != 7 - music["restored"]):
            raise ValueError("missing exact interrupted musical checkpoint evidence")
        previews = ui.get("layout_previews", [])
        if ([p.get("layout_dpi") for p in previews] != [96, 120, 144]
                or any(p.get("preview_only") is not True or p.get("controls") != 38
                       or p.get("overlaps") != 0 or p.get("labels_fitted") != 28
                       or p.get("fonts_checked") != 38
                       or p.get("client") != [764 * p["layout_dpi"] // 96,
                                               570 * p["layout_dpi"] // 96]
                       for p in previews)):
            raise ValueError("missing recognition layout preview evidence")
        dettato = native.get("dettato_ui_probe", {})
        from recognition_selection_receipt import verify as verify_selection
        selected_input = verify_selection(worker_receipt.parent / "recognition-selection", digest(exe), digest(worker))
        if native.get("selected_input_probe") != selected_input:
            raise ValueError("missing independently verified native source-range preparation")
        from recognition_audio_receipt import verify as verify_audio
        compressed_input = verify_audio(worker_receipt.parent / "recognition-compressed", digest(exe), digest(worker))
        if native.get("compressed_input_probe") != compressed_input:
            raise ValueError("missing independently verified native compressed-source preparation")
        geometry = dettato.get("geometry", {})
        if (dettato.get("passed") is not True or dettato.get("native_rate") != 48000
                or dettato.get("synthetic_receipt") is not True
                or dettato.get("real_model_inference") is not False
                or dettato.get("restart_and_retry") is not True
                or dettato.get("missing_weights_refused") is not True
                or dettato.get("tamper_refused") is not True or dettato.get("no_midi") is not True
                or dettato.get("closed_cleanly") is not True
                or dettato.get("neon_sha256") != digest(exe)
                or dettato.get("worker_sha256") != digest(worker)
                or geometry.get("controls") != 38 or geometry.get("overlaps") != 0
                or geometry.get("labels_fitted") != 28 or geometry.get("fonts_checked") != 38
                or not re.fullmatch(r"[0-9a-f]{64}", dettato.get("source_sha256", ""))
                or not re.fullmatch(r"[0-9a-f]{64}", dettato.get("checkpoint_sha256", ""))):
            raise ValueError("missing exact experimental Dettato window and refusal evidence")
        captures = ui.get("captures", [])
        if [p.get("file") for p in captures] != ["recognition-queued.png", "recognition-ready.png"]:
            raise ValueError("missing recognition window frames")
        dettato_captures = dettato.get("captures", [])
        if [p.get("file") for p in dettato_captures] != [
                "recognition-dettato-queued.png", "recognition-dettato-cache.png"]:
            raise ValueError("missing experimental Dettato window frames")
        for p in captures + dettato_captures:
            data = (worker_receipt.parent / p["file"]).read_bytes()
            if (len(data) < 24 or not data.startswith(b"\x89PNG\r\n\x1a\n")
                    or digest(data) != p.get("sha256")
                    or p.get("theme") not in ("neon", "system-high-contrast")
                    or p.get("colors", 0) < 8
                    or struct.unpack_from(">II", data, 16) != (p.get("width"), p.get("height"))):
                raise ValueError("recognition window frame does not match receipt")
        if len(worker) < 64 or worker[:2] != b"MZ":
            raise ValueError("expected Windows recognition worker")
        offset, = struct.unpack_from("<I", worker, 60)
        if (offset > len(worker) - 26 or worker[offset:offset + 4] != b"PE\0\0"
                or struct.unpack_from("<H", worker, offset + 4)[0] != 0x8664
                or struct.unpack_from("<H", worker, offset + 24)[0] != 0x20B):
            raise ValueError("expected Windows x64 recognition worker")
        files["pianino-profile.exe"] = worker
        files["README_RU.txt"] += ("\nРаспознавание открывается с главной страницы Студии. "
            "Оставьте pianino-profile.exe рядом. Выберите отдельный корень, "
            "локальный WAV, MP3, FLAC или OGG/Vorbis и закреплённую Basic Pitch ONNX; модель не входит в архив. "
            "При необходимости задайте фрагмент в полях «От, с» и «До, с», затем проверьте подготовку. "
            "Исходник сохраняется отдельно; смена файла или границ требует новой проверки. "
            "Dettato доступен только в отдельной экспериментальной очереди; "
            "четыре закреплённые модели не входят в архив, музыкальная приёмка не завершена. "
            "Запуск и экспорт только по явной команде. Автовоспроизведение выключено.\n"
            "«Модели…» → «Выбрать ZIP…» → «Проверить пакет» показывает подписанный пакет; "
            "«Установить» или «Восстановить» создаёт новую проверенную копию, "
            "а «Использовать» отдельно выбирает её без запуска анализа. "
            "Для этого нужно настроенное доверие издателю моделей; обычная тестовая поставка "
            "не принимает неизвестный ключ. Прежний выбор закреплённой модели из файла сохраняется.\n"
            "После «Проверить MIDI» нажмите «В Студию»: готовый результат откроется без повторного распознавания.\n"
            "Для продолжения сеанса: «Моя музыка» → «Действия…» → «Из студии…» → «Подтвердить».\n"
            "После нового запуска: «Моя музыка» → «Сеанс» → «Продолжить». «Сохранить проект» создаёт отдельный .pianino.\n\n"
            "Перенос данных открывается с главной страницы. Оставьте pianino-profile.exe рядом. "
            "Выберите старую папку App и место для отдельной копии. Проверьте клавиши перед подтверждением. "
            "Для повреждённых индексов разрешите нужные .bak вручную. Активации нет. "
            "На вкладке комплектных нот укажите папку playlist с исходными 128 партиями. "
            "На вкладке результатов выберите каталог с neon-performance-results3187.json. "
            "При ошибке основной истории результатов будет использована проверенная .bak. "
            "Копии Pianino128 и PianinoResults создаются в выбранной папке без перезаписи. "
            "Tab перемещает фокус, Enter выбирает, Esc отменяет подтверждение или возвращает назад.\n\n"
            "Для прежних черновиков: «Перенос данных» → «Профиль 3.x» → «Черновики прежней версии». "
            "Режим «История версий» читает history.json либо отдельно выбранный history.json.bak. "
            "Выберите одну версию по её ID, папку архива и проверьте предложение. "
            "Основной и резервный индексы не подменяют друг друга автоматически. "
            "После создания архива отдельно выберите основной или резервный проект и новое имя рабочей копии. "
            "Для готового архива V2 включите «Сохранённый архив», выберите его папку и нажмите «Проверить архив». "
            "Прежняя папка профиля для этого не нужна; проект и новый рабочий файл выбираются отдельно. "
            "Исходные файлы и архив сохраняются; незавершённый текст не применяется к партии автоматически. "
            "PageUp/PageDown меняют страницу списка, Enter выбирает строку, Esc возвращает из плана к списку.\n\n"
            "Чтобы собрать проекты нескольких архивов в отдельную студию, включите «Пакет профиля». "
            "Выберите опубликованную основу переноса и место для новой папки, затем через «Добавить из архива…» "
            "проверьте архивы и отметьте нужные проекты. Просмотрите план, нажмите «Создать профиль», "
            "затем «Открыть профиль». В новом пустом окне откройте «Версии» и явно восстановите выбранный проект. "
            "Свои правки и новые версии сохраняются в этой отдельной папке. Для повторного открытия выберите "
            "«Готовый профиль…». После закрытия его окна можно перенести всю папку целиком; прежняя основа "
            "и архивы для повторного открытия не нужны. Поддерживаются до 8 архивов, 32 проектов и 128 МиБ "
            "выбранных данных. Открытие профиля само не запускает музыку или голос.\n\n"
            "Для ручной диагностики WASAPI есть консольная команда pianino-profile.exe --capture-loopback "
            "<новый каталог с именем GUID без дефисов> <1–30 секунд>. Будет записан звук всех программ "
            "выбранного выхода. Закройте другие приложения. Выберите устройство и введите RECORD только "
            "при согласии. Enter отменяет отсчёт или останавливает запись. Проверьте локальные файлы "
            "capture.wav и take.json. На физических устройствах режим пока не подтверждён.\n").encode("utf-8")
        build = json.loads(files["build.json"])
        build["recognition_worker_sha256"] = digest(worker)
        build["recognition_receipt_sha256"] = digest(worker_receipt.read_bytes())
        build["recognition_studio"] = verify_recognition_studio_receipt(
            native, worker_receipt.parent, digest(exe), digest(worker), digest(bank))
        from recognition_options_native_receipt import verify as verify_options
        options = verify_options(worker_receipt.parent / "recognition-options", digest(exe),
                                 digest(worker), digest(bank), commit, native)
        if native.get("options_probe") != options:
            raise ValueError("missing independently verified native options and concurrent ready actions")
        build["recognition_options"] = options
        build["dettato_experimental_ui_verified"] = True
        build["dettato_real_model_accepted"] = False
        files["build.json"] = build_metadata(build)
    if current_bundle_path is not None:
        if "pianino-profile.exe" not in files:
            raise ValueError("current bundle requires the verified packaged companion")
        files["build.json"] = pin_current_bundle(
            files["build.json"], current_bundle_path, files["pianino-profile.exe"])
        personal_music = (json.loads(files["build.json"])["current_bundle"]["schema"]
                          == "pianino-current-bundle-v2")
        if current_bundle_fixture:
            build = json.loads(files["build.json"])
            build["current_bundle_scope"] = (
                "public-music-only-full-native-fixture-v2"
                if build["current_bundle"]["schema"] == "pianino-current-bundle-v2"
                else "public-one-song-native-proof-fixture"
            )
            files["build.json"] = build_metadata(build)
            fixture_detail = ("одна искусственная активная партия, две записи сохранённой корзины "
                              "и исходные MIDI с метаданными" if personal_music
                              else "одна искусственная учебная партия")
            files["README_RU.txt"] += (
                f"\nНачальный комплект этой CI-сборки — {fixture_detail} для "
                "проверки установки Full. Это не личная библиотека владельца и не подтверждение "
                "переноса его активных и удалённых записей. Личные данные не входят в CI.\n"
            ).encode("utf-8")
        copy_instruction = (
            "Новая папка PianinoCurrent содержит current.pianino.zip с полным музыкальным источником: "
            "активными партиями, сохранённой корзиной и метаданными. Для начальной установки всего "
            "комплекта выберите Pianino_Full.pnfull в установщике Full. Корзина восстанавливается "
            "отдельно по вашему выбору. Чтобы импортировать только активные партии в существующую "
            "библиотеку, распакуйте current.pianino.zip и выберите находящийся внутри library.pianino.zip "
            "через «Моя музыка» → «Импорт».\n" if personal_music else
            "Новая папка PianinoCurrent содержит current.pianino.zip; его можно явно открыть "
            "через «Моя музыка» → «Импорт». Существующая библиотека не заменяется.\n"
        )
        files["README_RU.txt"] += (
            "\nВ этой сборке закреплён актуальный комплект нот. Поставка Full содержит его отдельно "
            "от программного кандидата; Update включает только программу. "
            "Для проверки: «Перенос данных» → «Комплектные ноты» → «Актуальный комплект». "
            "Выберите папку Full, нажмите «Проверить комплект», затем «Создать копию». "
            + copy_instruction
        ).encode("utf-8")
    vendor = Path(__file__).resolve().parents[2] / "vendor"
    notices = ["Pianino Studio — bundled Rust Vorbis decoder and Microsoft WebView2 SDK loader\n",
               (vendor / "webview2-loader" / "UPSTREAM.json").read_text(encoding="utf-8"),
               "\n--- Microsoft.Web.WebView2 / LICENSE.txt ---\n", loader_license]
    for name, license_files in (
        ("lewton", ("LICENSE",)),
        ("byteorder", ("COPYING", "LICENSE-MIT", "UNLICENSE")),
        ("tinyvec", ("LICENSE-APACHE.md", "LICENSE-MIT.md", "LICENSE-ZLIB.md")),
        ("tinyvec_macros", ("LICENSE-APACHE.md", "LICENSE-MIT.md", "LICENSE-ZLIB.md")),
    ):
        notices.append((vendor / name / "UPSTREAM.json").read_text(encoding="utf-8"))
        for filename in license_files:
            notices.append(f"\n--- {name}/{filename} ---\n")
            notices.append((vendor / name / filename).read_text(encoding="utf-8"))
    notices.append("\n--- Packaged private fonts ---\n"
                   "Manrope: fonts/Manrope-OFL.txt\n"
                   "Unbounded: fonts/Unbounded-OFL.txt\n"
                   "Pinned source provenance: fonts/font-provenance.json\n")
    files["THIRD_PARTY_NOTICES.txt"] = "\n".join(notices).encode("utf-8")
    expected = set(PAYLOAD_LIMITS) - {"SHA256SUMS.txt"}
    if set(files) != expected:
        raise ValueError("incomplete fifteen-file Portable payload")
    files = {name: files[name] for name in PAYLOAD_LIMITS if name != "SHA256SUMS.txt"}
    files["SHA256SUMS.txt"] = "".join(
        f"{digest(data)}  {name}\n" for name, data in files.items()
    ).encode("ascii")
    if output.exists():
        raise FileExistsError(output)
    # Publish only after the ZIP has been read back and verified. A hard link
    # refuses to overwrite an existing file even if it appears during packing.
    with tempfile.TemporaryDirectory(dir=output.parent) as folder:
        temporary = Path(folder) / "portable.zip"
        write_portable_zip(temporary, files)
        with ZipFile(temporary) as archive:
            if archive.namelist() != list(files) or archive.testzip() is not None:
                raise ValueError("invalid portable ZIP")
            for name, data in files.items():
                if digest(archive.read(name)) != digest(data):
                    raise ValueError("portable ZIP member mismatch")
        raw = temporary.read_bytes()
        inspect_portable(raw, digest(raw), commit, schema=PORTABLE_SCHEMA)
        os.link(temporary, output)
    print(f"M1_PORTABLE_PACKAGE {output.name} sha256={digest(output.read_bytes())}")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("exe", type=Path)
    p.add_argument("bank", type=Path)
    p.add_argument("receipt", type=Path)
    p.add_argument("commit")
    p.add_argument("output", type=Path)
    p.add_argument("--recognition-worker", type=Path)
    p.add_argument("--recognition-proof", type=Path)
    p.add_argument("--current-bundle", type=Path, help="semantically verified prepared current bundle directory")
    p.add_argument("--current-bundle-fixture", action="store_true", help="label public synthetic music resources; not a personal Full acceptance")
    a = p.parse_args()
    package(a.exe, a.bank, a.receipt, a.commit, a.output,
            a.recognition_worker, a.recognition_proof, a.current_bundle, a.current_bundle_fixture)
