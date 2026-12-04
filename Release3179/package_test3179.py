"""Package exact verified candidate bytes for an isolated, user-owned Windows test."""
import argparse
import hashlib
import json
from pathlib import Path
import zipfile

from native_validation3179 import APP, RUNNER
from release_package3179 import verify_evidence
from prepare_overlay3179 import inventory, require, sha, tree_hash, write_new


LAUNCHER = r'''@echo off
setlocal EnableExtensions DisableDelayedExpansion
cd /d "%~dp0" || exit /b 1
set "PIANINO_PROFILE_ROOT=%~dp0TestProfile"
set "PIANINO_SETTINGS_PROFILE=%PIANINO_PROFILE_ROOT%\settings"
set "PIANINO_PLAYLIST_PROFILE=%PIANINO_PROFILE_ROOT%\playlist"
set "PIANINO_BROWSER_PROFILE=%PIANINO_PROFILE_ROOT%\browser"
set "PIANINO_LOGS_PROFILE=%PIANINO_PROFILE_ROOT%\logs"
set "PIANINO_LEGACY_SONGS=%PIANINO_PROFILE_ROOT%\empty-legacy"
set "PIANINO_OFFLINE_METADATA="
for %%D in ("%PIANINO_PROFILE_ROOT%" "%PIANINO_SETTINGS_PROFILE%\updates" "%PIANINO_PLAYLIST_PROFILE%" "%PIANINO_BROWSER_PROFILE%" "%PIANINO_LOGS_PROFILE%" "%PIANINO_LEGACY_SONGS%") do (
  if not exist "%%~D\" mkdir "%%~D"
  if not exist "%%~D\" goto write_error
)
if not exist "%PIANINO_SETTINGS_PROFILE%\updates\channel.json" (
  >"%PIANINO_SETTINGS_PROFILE%\updates\channel.json" echo {"SchemaVersion":1,"Mode":2,"ChannelOrigin":"official"}
)
if not exist "%PIANINO_SETTINGS_PROFILE%\updates\channel.json" goto write_error
start "" /wait "%~dp0Tower Unite Instrument Autoplayer.exe"
set "PIANINO_TEST_EXIT=%ERRORLEVEL%"
if not "%PIANINO_TEST_EXIT%"=="0" (
  echo Pianino test exited with code %PIANINO_TEST_EXIT%.
  pause
)
exit /b %PIANINO_TEST_EXIT%
:write_error
echo Cannot create the isolated test profile in this application folder.
echo Extract the archive into a separate writable folder and try again.
pause
exit /b 1
'''


README = '''# Pianino Studio 3.17.9.0 — тестовая сборка

## Запуск

1. Распакуйте весь архив в новую отдельную папку, например `Pianino_Test_3179`. Не распаковывайте поверх рабочей установки и не запускайте прямо из ZIP.
2. Откройте `App\\Start_QA_Test.cmd` и подтвердите обычное авторское предупреждение.
3. Приложение использует отдельный профиль `App\\TestProfile`. При первом запуске автоматическое обновление этого тестового профиля выключено. Рабочий профиль не переносится и не изменяется.

## Что изменено

- На главной рядом с прослушиванием добавлена громкость 0–100%. Она меняет текущий звук без перезапуска, синхронизируется с существующим регулятором и сохраняется при обычном закрытии.
- Для дополнительных повторов в Majestic нужен интервал не менее 2 секунд и запас не менее 2,25 секунды до окончания MIDI-ноты. Исходные атаки сохраняются; короткие ноты повторов не получают.
- Повторы согласованы с музыкальными долями и активными аккордами; в плотных местах они пропускаются. При ускорении удаляются только собственные повторы, которым перестало хватать времени.
- Новые подготовленные партии сохраняют происхождение повторов. В старых партиях 3.17.8 удаляются только точно воспроизведённые программные повторы; пользовательские правки не определяются по догадке об интервалах.
- Сохранение и повторное открытие файла или плейлиста сохраняют подготовленную партию. Исходный MIDI остаётся целым. Кнопки «Подготовить к игре» и «Сохранить в плейлист» остаются на главной.

## Короткая самостоятельная проверка, если будет возможность

Откройте копию MIDI, включите прослушивание на компьютере и измените громкость на главной: позиция и воспроизведение должны продолжиться. Нажмите «Подготовить к игре», прослушайте предлагаемый вариант и примените его либо оставьте исходный. Сохраните в плейлист, откройте запись снова и перезапустите тестовую сборку. Выбранная громкость и сохранённая партия должны сохраниться. У игры звук отдельный: регулятор управляет только прослушиванием на компьютере.

Обязательные для этой сборки автоматические результаты, точная среда и ограничения приведены в отдельном отчёте. Новый звук в Majestic и реальный системный масштаб Windows 125%/150% этим архивом не объявляются проверенными.

Это отдельный тестовый архив, а не пакет обновления стабильного канала. Не копируйте его файлы в рабочую установку. Для удаления теста сначала сохраните нужные результаты из `App\\TestProfile`, затем удалите только отдельную тестовую папку.
'''


def archive(path, files):
    with zipfile.ZipFile(path, 'x', compression=zipfile.ZIP_DEFLATED, compresslevel=9) as output:
        for name, data in sorted(files.items()):
            require(not name.startswith('/') and '..' not in Path(name).parts, 'Unsafe package member')
            info = zipfile.ZipInfo(name, (2026, 12, 5, 0, 0, 0))
            info.compress_type, info.external_attr = zipfile.ZIP_DEFLATED, 0o100644 << 16
            output.writestr(info, data)


def run(args):
    evidence, source, output = args.evidence.resolve(), args.source.resolve(), args.output.resolve()
    require(not output.exists(), 'Choose a new delivery directory')
    identity = json.loads((evidence / 'Build/runtime-identity.json').read_text(encoding='utf-8-sig'))
    regressions = json.loads((evidence / 'regression-report.json').read_text(encoding='utf-8-sig'))
    focused = json.loads((evidence / 'focused-report.json').read_text(encoding='utf-8-sig'))
    require(identity['version'] == '3.17.9.0', 'Unexpected candidate version')
    require(regressions['passed'] and all(g['passed'] for g in regressions['gates']) and focused['passed'],
            'Candidate has failed native functional or interface tests')
    verify_evidence(source, evidence)
    source_identity = json.loads((evidence / 'source-identity.json').read_text(encoding='utf-8-sig'))
    source_files = inventory(source)
    require(source_files == source_identity['source_files_sha256'], 'Source differs from the native candidate')
    require(sha(args.baseline) == '3c66c7b00198270aaaad142658d06c62d68d13879132a07dad33c3db9483c846',
            'The published baseline archive differs')
    with zipfile.ZipFile(args.baseline) as baseline:
        names = {p.filename.removeprefix('App/') for p in baseline.infolist() if p.filename.startswith('App/') and not p.is_dir()}
        channel = baseline.read('App/update-channel.json')
        baseline_bytes = sum(p.file_size for p in baseline.infolist() if p.filename.startswith('App/') and not p.is_dir())
    expected = identity['files']
    require(names - {'update-channel.json'} == set(expected) - {RUNNER, RUNNER + '.config', 'Pianino.RegressionTests.pdb'},
            'Unexpected production runtime membership')
    files = {}
    with zipfile.ZipFile(args.runtime) as runtime:
        require(set(runtime.namelist()) == {'Runtime/' + p for p in expected}, 'Unexpected native runtime archive member')
        for name, digest in expected.items():
            data = runtime.read('Runtime/' + name)
            require(hashlib.sha256(data).hexdigest() == digest, 'Native runtime byte identity differs')
            if name in names:
                files['App/' + name] = data
    files['App/update-channel.json'] = channel
    production_bytes = sum(len(data) for data in files.values())
    files['App/Start_QA_Test.cmd'] = LAUNCHER.replace('\n', '\r\n').encode('ascii')
    files['README_RU.md'] = README.encode('utf-8-sig')
    receipt = {'schema': 'pianino-isolated-test-package3179-v1', 'version': identity['version'],
               'application_sha256': expected[APP], 'source_tree_sha256': tree_hash(source_files),
               'native_runtime_identity_sha256': sha(evidence / 'Build/runtime-identity.json'),
               'production_files': {p: hashlib.sha256(data).hexdigest() for p, data in files.items() if p.startswith('App/') and not p.endswith('.cmd')},
               'baseline_production_bytes': baseline_bytes, 'candidate_production_bytes': production_bytes,
               'production_bytes_difference': production_bytes - baseline_bytes,
               'channel_file_unchanged': True, 'test_profile': 'App/TestProfile', 'stable_published': False,
               'scope': 'Exact Windows-tested executable and production dependencies. No personal data, installed models, native test runner or new release signature.'}
    files['test-package-identity.json'] = (json.dumps(receipt, ensure_ascii=False, indent=2) + '\n').encode()
    output.mkdir(parents=True)
    package = output / 'Pianino_Studio_3.17.9_Test.zip'
    archive(package, files)
    source_archive = output / 'Pianino_Studio_3.17.9_Source.zip'
    archive(source_archive, {'Source/' + p: (source / p).read_bytes() for p in source_files})
    receipt['archives'] = {p.name: {'sha256': sha(p), 'bytes': p.stat().st_size} for p in (package, source_archive)}
    write_new(output / 'test-delivery-identity3179.json', receipt)
    (output / 'README_RU.md').write_text(README, encoding='utf-8-sig')
    print(json.dumps({'created': list(receipt['archives']), 'application_sha256': expected[APP],
                      'production_bytes_difference': receipt['production_bytes_difference']}))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('evidence', 'runtime', 'source', 'baseline', 'output'):
        parser.add_argument('--' + name, type=Path, required=True)
    run(parser.parse_args())
