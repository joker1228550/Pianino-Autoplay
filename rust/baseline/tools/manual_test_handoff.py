#!/usr/bin/env python3
"""Only package exact already verified bytes; this does not sign or release."""
import argparse
import hashlib
import json
from pathlib import Path
import re

from accessibility_receipt import require
from portable_journal_receipt import input_pin
from portable_soak_receipt import read_file
from portable_zip_receipt import portable_input

WORKFLOWS = {
    ".github/workflows/pianino-rust3187.yml",
    ".github/workflows/pianino-combined-rust.yml",
    ".github/workflows/pianino-diagnostic-cycles.yml",
}
FILENAME = "Pianino_Studio_3.18.7_Rust_Portable.zip"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def verify_gates(gates, commit):
    require(set(gates) == {"schema","source_commit","repository","gates"}
            and gates["schema"] == "pianino.manual-test-gates.v1"
            and gates["source_commit"] == commit
            and gates["repository"] == "joker1228550/Pianino-Autoplay"
            and isinstance(gates["gates"],list) and len(gates["gates"]) == len(WORKFLOWS)
            and {r["workflow"] for r in gates["gates"]} == WORKFLOWS,
            "Manual candidate gate inventory")
    for row in gates["gates"]:
        require(set(row) == {"workflow","run_id","run_attempt","source_commit","status","conclusion"}
                and row["source_commit"] == commit and row["status"] == "completed"
                and row["conclusion"] == "success"
                and all(type(row[k]) is int and row[k] > 0 for k in ("run_id","run_attempt")),
                "Manual candidate independent gate not successful")


def verify_preflight(report, pin):
    require(report.get("schema") == "pianino.t24.manual-journal-readback.v1"
            and report.get("source_commit") == pin["source_commit"]
            and report.get("portable_sha256") == pin["sha256"]
            and report.get("manual_recording_verified") is True
            and report.get("resource_screen_passed") is True
            and report.get("hosted_long_journal_verified") is False
            and report.get("full_T24_accepted") is False
            and report.get("physical_accepted") is False
            and report.get("release_accepted") is False
            and 600 <= report["actual_seconds"] <= 615
            and 118 <= report["cycles"] <= 122
            and report["resources"]["private_growth_within_10_percent"] is True
            and report["resources"]["handle_medians_not_increased"] is True,
            "Manual candidate actual short workload not accepted")
    pair=report["paired_600s_observation"]
    require(pair["same_archive"] is True and pair["one_pair_only"] is True
            and pair["production_performance_accepted"] is False,
            "Manual candidate paired evidence differs")


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for name in ("archive","pin","preflight","gates","output"):
        p.add_argument("--"+name,type=Path,required=True)
    p.add_argument("--commit",required=True)
    p.add_argument("--run-id",type=int,required=True)
    p.add_argument("--run-attempt",type=int,required=True)
    a=p.parse_args()
    pin=input_pin(a.archive,a.pin,a.commit,a.run_id,a.run_attempt)
    gate_bytes=read_file(a.gates,8192)
    preflight_bytes=read_file(a.preflight,2*1024*1024)
    gates=json.loads(gate_bytes)
    preflight=json.loads(preflight_bytes)
    verify_gates(gates,a.commit)
    verify_preflight(preflight,pin)
    portable=portable_input(a.archive,a.commit)
    require(portable.sha256==pin["sha256"],"Manual package identity changed")
    exe=portable.files["Pianino_Studio.exe"]
    require(exe[:2]==b"MZ", "Manual package lacks actual Windows executable")
    a.output.mkdir(parents=True,exist_ok=False)
    (a.output/FILENAME).write_bytes(portable.raw)
    require(sha((a.output/FILENAME).read_bytes())==pin["sha256"],"Manual package copy differs")
    receipt=dict(schema="pianino.manual-test-handoff.v1",
                 source_commit=a.commit,run_id=a.run_id,run_attempt=a.run_attempt,
                 portable_file=FILENAME,portable_sha256=pin["sha256"],portable_bytes=pin["bytes"],
                 exe_file="Pianino_Studio.exe",exe_sha256=sha(exe),
                 inventory_sha256=portable.inventory_sha256,
                 gate_receipt_sha256=sha(gate_bytes),preflight_sha256=sha(preflight_bytes),
                 internal_manual_candidate=True,public_release=False,
                 publisher_signature_verified=False,full_T24_accepted=False,
                 physical_game=False,physical_audio=False,physical_midi=False,
                 musical_acceptance=False)
    (a.output/"manual-test.json").write_text(json.dumps(receipt,indent=2,allow_nan=False)+"\n",encoding="utf-8")
    (a.output/"gates.json").write_bytes(gate_bytes)
    (a.output/"preflight.json").write_bytes(preflight_bytes)
    (a.output/"SHA256SUMS.txt").write_text(f'{pin["sha256"]}  {FILENAME}\n',encoding="ascii")
    instructions = f"""# Pianino Studio 3.18.7 — кандидат для ручной проверки

Сборка: {a.commit}
SHA-256 ZIP: {pin['sha256']}
SHA-256 Pianino_Studio.exe: {sha(exe)}

Распакуйте ВЕСЬ архив {FILENAME} в новую отдельную папку на диске D.
Запустите Pianino_Studio.exe обычным способом, без аргументов --ci.
Не переносите один EXE отдельно: ему нужны файлы этого же комплекта.
До запуска сделайте резервную копию рабочего профиля. Не заменяйте им действующую стабильную установку.

Пройдены обязательные программные проверки этого точного комплекта:
M0/Portable, полная матрица Rust Windows/Linux, объединённый нативный сценарий,
T34 и два отдельных 600-секундных прогона с выключенным/включённым журналом.
Имена и результаты точных прогонов находятся в gates.json и preflight.json.

Для ручной приёмки: проверьте обычное открытие MIDI, библиотеку, настройки
и масштаб 100/110/125%, перемотку, F2/F3/F4, физические MIDI/аудиоустройства,
переключение выхода, в разрешённом игровом сценарии MIDI-only и P09 с вокалом,
аварийный Stop и восстановление. В настройках через поиск «диагностика отчёт»
начните запись с выбранными маршрутами, отметьте сбой и завершите запись.
Экспортируйте локальный отчёт отдельно, проверив его состав перед передачей.

Это внутренний кандидат без подтверждённой издательской подписи.
Он не означает итоговую музыкальную, аппаратную или игровую приёмку.
Длительный T24 на 21000 секунд остаётся отдельным обязательным испытанием;
его результат не заявлен в этом комплекте. Публичный релиз не произведён.
"""
    (a.output/"README_RU.md").write_text(instructions,encoding="utf-8")
    print(json.dumps(receipt,ensure_ascii=False),flush=True)

if __name__=="__main__":
    main()
