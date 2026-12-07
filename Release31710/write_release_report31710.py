#!/usr/bin/env python3
"""Write a public Russian report from the final verified release evidence."""
import argparse
import hashlib
import json
from pathlib import Path


def read(path):
    return json.loads(Path(path).read_text(encoding='utf-8-sig'))


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def require(value, message):
    if not value:
        raise ValueError(message)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('native-artifacts', 'package-identity', 'visual-review',
                 'upgrade-acceptance', 'bundled-audit', 'output'):
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--upgrade-run-id', required=True)
    parser.add_argument('--release-folder-url', required=True)
    args = parser.parse_args()
    evidence = args.native_artifacts / 'Evidence'
    source = read(evidence / 'source-identity.json')
    native = read(evidence / 'candidate-report.json')
    focused = read(evidence / 'focused-report.json')
    package = read(args.package_identity)
    visual = read(args.visual_review)
    upgrade = read(args.upgrade_acceptance)
    audit = read(args.bundled_audit)
    require(not args.output.exists(), 'Preserve the previous report; use a fresh output path')
    require(package['schema'] == 'pianino-release-package31710-v1'
            and package['version'] == '3.17.10.0', 'Unexpected package identity')
    require(native.get('passed') is True and focused.get('passed') is True
            and visual.get('passed') is True and upgrade.get('passed') is True,
            'Final evidence is incomplete')
    require(package['native_candidate_report_sha256'] == sha(evidence / 'candidate-report.json')
            and package['native_build_identity_sha256'] == sha(evidence / 'Build/build-identity.json')
            and package['source_tree_sha256'] == source['candidate_tree_sha256']
            and str(package['native_run_id']) == str(source['run_id'])
            and package['commit'] == source['repository_commit'], 'Native identity differs')
    require(upgrade['package_sha256'] == package['package_sha256']
            and upgrade['package_bytes'] == package['package_bytes']
            and upgrade['application_sha256'] == package['application_sha256']
            and upgrade['candidate_source_tree_sha256'] == package['source_tree_sha256']
            and upgrade['candidate_native_report_sha256'] == package['native_candidate_report_sha256']
            and upgrade['candidate_build_identity_sha256'] == package['native_build_identity_sha256']
            and upgrade['native_checks'] == 53, 'Upgrade evidence is for a different candidate')
    require(str(args.upgrade_run_id).isdigit()
            and args.release_folder_url.startswith('https://drive.google.com/drive/folders/'),
            'Use actual public release locations')
    full_gates, focus_gates = native['gates'], focused['gates']
    require(len(full_gates) == 49 and len(focus_gates) == 12
            and all(g['passed'] is True and g['failures'] == 0 for g in full_gates + focus_gates),
            'A mandatory regression set failed')
    require(audit['bundled_documents'] == 128 and audit['bundled_midi_documents'] == 98
            and audit['bundled_legacy_text_documents'] == 30
            and all(audit[k] == 0 for k in ('bundled_unsupported_prepared_notes',
                'bundled_character_mismatches', 'bundled_declared_skipped', 'bundled_accounting_failures')),
            'Bundled playlist audit failed')
    full_count = sum(g['checks'] for g in full_gates)
    focus_count = sum(g['checks'] for g in focus_gates)
    gate_table = '\n'.join('| ' + g['name'] + ' | ' + str(g['checks']) + ' | 0 |'
                           for g in focus_gates)
    public = 'https://github.com/joker1228550/Pianino-Autoplay'
    capture = ('недоступен на данном runner; это явно отражено в отчёте, успешная запись не заявляется'
               if native.get('native_capture_unavailable') is True else
               'проверен на синтетическом источнике отдельного процесса')
    merged = audit['bundled_source_attacks'] - audit['bundled_prepared_notes']
    text = f'''# Pianino Studio 3.17.10 — протокол проверки выпуска

Дата: 7 декабря 2026 года. Версия приложения: **3.17.10.0**.

## Что входит в обновление

- Пауза F3 и продолжение с сохранённой позиции; полная остановка F4. Старые стандартные назначения мигрируют на F2/F3/F4, собственные назначения сохраняются.
- Ручная игра на главной и в предпросмотре с ожиданием правильной ноты или всех нот текущего аккорда. Неверный ввод не продвигает композицию. Частичный прогресс остаётся красным после отпускания клавиши; порядок нот аккорда не важен.
- Повтор ноты в следующей группе требует нового физического нажатия. Удержание, системный автоповтор и явная пауза не засчитывают будущие события. Длительное ожидание исключается из музыкального времени.
- Внешний HUD с падающими нотами, полной клавиатурой C2–C7, трёхсекундным начальным отсчётом, красной подсветкой и состоянием ожидания. Положение, размер, масштаб и прозрачность настраиваются.
- HUD рисуется собственным прозрачным окном Windows; мышь проходит к игре, фокус не перехватывается. Ручная ветка наблюдает физический ввод и не отправляет ноты в игру. DLL-инъекция и доступ к памяти игры для HUD не используются.
- Громкость прослушивания доступна на главной и применяется к локальному ручному пианино.

## Проверки окончательной Windows-сборки

Приложение собрано дважды на Windows; выходные файлы совпали побайтно. Все приведённые ниже результаты привязаны к указанным исходникам и EXE. В полный дистрибутив и пакет обновления помещаются эти же файлы, без последующей пересборки.

| Этап | Результат |
|---|---|
| Две независимые сборки | Совпадающие детерминированные результаты |
| Основной функциональный прогон | {len(full_gates)} наборов, {full_count} проверок, 0 ошибок |
| Целевой повтор новых функций и прежнего интерфейса | {len(focus_gates)} наборов, {focus_count} проверок, 0 ошибок |
| Просмотр реальных экранных снимков | Пройден для этой сборки |
| Обновление 3.17.9 → 3.17.10 и настоящий откат | 53 проверки, 0 ошибок |
| Плейлист полного дистрибутива | Все 128 исходных файлов сохранены |

Часть проверок намеренно повторяется в разных наборах. Суммы выше обозначают выполненные проверки, а не количество различных пользовательских сценариев.

### Целевой повтор

| Набор | Проверок | Ошибок |
|---|---:|---:|
{gate_table}

Проверены физические клавиши и Shift, аккорды, повторные ноты, ранний ввод, длительное ожидание, F3/F4, отмена и повторный запуск, изоляция текстовых полей, очистка звука, отказы аудиоустройства, подготовка всех 61 нот через настоящий MIDI-импорт, собственное окно HUD, проход мыши, фокус, разные геометрии и масштаб интерфейса. Полный прогон также проверяет прежние каталог, плейлисты, редактор, подготовку, распознавание, диагностику, настройки и хранение.

Модуль распознавания не изменён. В CI выполнено настоящее локальное распознавание синтетического музыкального примера и проверка компактного Dettato. Захват звука процесса: {capture}.

## Проверка обновления и данных

Использован опубликованный полный дистрибутив 3.17.9. Его штатный клиент проверил подпись и скачал точный новый пакет. Затем был запущен настоящий updater, новая версия открыла основное окно и подтвердила состояние работоспособности. После штатного закрытия выполнен реальный откат и запуск восстановленной 3.17.9.

Проверены сохранность MIDI и плейлиста, записей, настроек, параметров исполнения, моделей и незавершённых анализов. Отдельно проверены миграция стандартных клавиш на F2/F3/F4, сохранение пользовательского Start F6 / Stop F3 с выбором свободной F4 для паузы и побайтная сохранность настроек HUD. Испытания выполнялись в отдельном временном профиле; реальная установка пользователя не изменялась.

## Полнота нот в поставляемой библиотеке

Проверены {audit['bundled_documents']} композиций: {audit['bundled_midi_documents']} документов с MIDI-данными и {audit['bundled_legacy_text_documents']} старых текстовых партитур. Для MIDI-документов проверены {audit['bundled_source_attacks']} исходных атак и {audit['bundled_prepared_notes']} подготовленных нот; {merged} одновременных унисонов явно учтены как объединения. Неподдерживаемых подготовленных высот, расхождений клавиш, необъяснённых пропусков и нарушений баланса не найдено.

Ноты вне C2–C7 переносятся по октавам существующим адаптером. Оригиналы не перезаписываются. Проверка личных MIDI и возможные исправленные копии предоставляются владельцу отдельно и не входят в общедоступный релиз.

## Точные идентификаторы

| Объект | Значение |
|---|---|
| Commit | `{package['commit']}` |
| Дерево исходников SHA-256 | `{package['source_tree_sha256']}` |
| EXE SHA-256 | `{package['application_sha256']}` |
| ZIP обновления SHA-256 | `{package['package_sha256']}` |
| ZIP обновления, байт | {package['package_bytes']} |
| Native report SHA-256 | `{package['native_candidate_report_sha256']}` |
| Upgrade acceptance SHA-256 | `{sha(args.upgrade_acceptance)}` |

[Windows-прогон]({public}/actions/runs/{package['native_run_id']}) · [Обновление и откат]({public}/actions/runs/{args.upgrade_run_id}) · [Файлы выпуска]({args.release_folder_url}). Контрольные суммы полных архивов находятся в `Pianino_Studio_3.17.10_SHA256SUMS.txt`; подробные результаты и снимки — в архиве Windows Evidence. Проверка постоянного канала старым клиентом оформляется отдельным отчётом после публикации подписанного feed.

## Границы проверки

Windows-проверки выполнены с собственным тестовым окном, моделируемыми нажатиями клавиш и синтетическими музыкальными примерами. Majestic в этой среде не запускался; слышимый результат внутри конкретной игры не заявляется проверенным. HUD рассчитан на оконный или безрамочный режим. Положение привязано к окну и может настраиваться; автоматического слежения за персонажем нет.

## Как установить и поделиться

Для новой установки распакуйте весь `Pianino_Studio_3.17.10_Full.zip` и запустите `Start_Portable.cmd`. Передавайте полный архив либо ссылку на папку выпуска. Отдельного EXE недостаточно: ему нужны остальные файлы приложения. Для уже установленной версии используйте прежний подписанный канал обновления.

Краткая инструкция по ручной игре и HUD находится в `README_3.17.10_RU.md`. В режиме ожидания сыграйте указанную ноту или все ноты текущего аккорда; F3 ставит явную паузу, F4 завершает сессию.
'''
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(text, encoding='utf-8')
    print(json.dumps({'report': str(args.output), 'bytes': args.output.stat().st_size,
                      'full_checks': full_count, 'focused_checks': focus_count}, ensure_ascii=False))


if __name__ == '__main__':
    main()
