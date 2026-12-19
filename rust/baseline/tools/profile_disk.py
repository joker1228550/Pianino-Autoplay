"""Verify direct migration against a synthetic library written by the pinned .NET probe."""
import json
import os
import re
import shutil
import subprocess
import sys
import time
import zipfile
from pathlib import Path

from profile_plan import command, digest, fingerprint, native_receipt, require, revision_receipt, settings, snapshot, verify_native_map, verify_settings_review


def switch_report(text, generation, current, previous):
    def field(name):
        values = re.findall(r"^Switch " + re.escape(name) + r": (.+)$", text, re.MULTILINE)
        require(len(values) == 1, "Incomplete switch report: " + name)
        return values[0]
    require(field("generation") == str(generation), "Wrong committed generation")
    require(field("current") == current and field("previous") == previous, "Wrong selection")
    head = field("HEAD SHA-256")
    require(re.fullmatch(r"[0-9a-f]{64}", head), "Invalid journal HEAD")
    return head


def switch_lab(exe, work, candidate, receipt, first, first_hash, first_start_root):
    lab = work / "Switch-lab"
    command([exe, "--init-switch-lab", lab], 0)
    command([exe, "--init-switch-lab", lab], 3)
    revisions = lab / "revisions"
    a = revisions / "rev-a"
    b = revisions / "rev-b"
    first.rename(a)
    b_hash = native_receipt(command([exe, "--materialize-library", candidate, receipt, b], 0), b)
    a_tag = "rev-a:" + first_hash
    b_tag = "rev-b:" + b_hash
    before = snapshot(revisions)
    journal = lab / "journal"
    zero = "0" * 64
    read = [exe, "--switch-status", lab]
    select = [exe, "--switch-lab", lab]
    rollback = [exe, "--rollback-lab", lab]
    recover = [exe, "--recover-switch-lab", lab]
    require(switch_report(command(read, 0), 0, "-", "-") == zero, "Nonempty initial journal")
    command([*select, "../rev-a", first_hash, zero], 3)
    command([*select, "rev-a", zero, zero], 3)
    require(not list(journal.iterdir()), "Invalid selection published")
    h1 = switch_report(command([*select, "rev-a", first_hash, zero], 0), 1, a_tag, "-")
    require(digest((journal / "00000001.commit").read_bytes()) == h1, "First HEAD differs")
    command([*select, "rev-b", b_hash, zero], 3)
    h2 = switch_report(command([*select, "rev-b", b_hash, h1], 0), 2, b_tag, a_tag)
    require(h1 != h2, "No new selection")
    require(snapshot(revisions) == before, "Switch wrote native data")
    command([*read, h1], 3)
    require(switch_report(command([*read, h2], 0), 2, b_tag, a_tag) == h2, "Wrong reopened HEAD")
    # Simulate a damaged current revision. No automatic fallback is allowed;
    # an explicit rollback may still select the independently verified previous one.
    cover = next((b / "Music").glob("pn-import-*/*.image"))
    original = cover.read_bytes()
    damaged = bytearray(original)
    damaged[0] ^= 1
    cover.write_bytes(damaged)
    command([*read, h2], 3)
    h3 = switch_report(command([*rollback, h2], 0), 3, a_tag, b_tag)
    command([*rollback, h3], 3)
    require(digest((journal / "00000003.commit").read_bytes()) == h3, "Failed rollback changed HEAD")
    cover.write_bytes(original)
    require({p: v[0] for p, v in snapshot(revisions).items()} ==
            {p: v[0] for p, v in before.items()}, "Switch changed native bytes")
    # A partial prepared record survives for explicit recovery; it must
    # never become a selected revision or advance the committed head.
    partial = journal / "pending"
    payload = b"PIANINO-SWITCH-COMMIT-1\\npartial"
    partial.write_bytes(payload)
    pending = digest(payload)
    command([*read, h3], 3)
    command([*rollback, h3], 3)
    unavailable = work / "Pending-first-start"
    command([exe, "--prepare-selected-start", lab, h3, unavailable], 3)
    require(not unavailable.exists(), "Pending journal produced a working copy")
    command([*recover, h3, zero], 3)
    require(partial.read_bytes() == payload, "Rejected recovery changed pending")
    require(switch_report(command([*recover, h3, pending], 0), 3, a_tag, b_tag) == h3,
            "Recovery advanced HEAD")
    require(not partial.exists() and (lab / "recovery" / (pending + ".pending")).read_bytes() == payload,
            "Recovery evidence lost")
    h4 = switch_report(command([*rollback, h3], 0), 4, b_tag, a_tag)
    require(switch_report(command([*read, h4], 0), 4, b_tag, a_tag) == h4, "Reopened rollback differs")
    require(len(list(journal.glob("*.commit"))) == 4, "Unexpected commit count")
    # Internal integrity plus external HEAD: truncation of a valid tail
    # cannot be detected by the chain alone.
    last = journal / "00000004.commit"
    saved = last.read_bytes()
    last.unlink()
    command([*read, h4], 3)
    last.write_bytes(saved)
    command([*read, h4], 0)
    print("M1_SWITCH_LAB_PASS 4 commits, stale HEAD, explicit rollback, damage, partial recovery")
    first_start_root.mkdir()
    initial = snapshot(lab)
    bad = first_start_root / "Invalid"
    prepare = [exe, "--prepare-selected-start", lab]
    command([*prepare, h1, bad], 3)
    require(not bad.exists(), "Stale HEAD produced working copy")
    command([*prepare, h4, lab / "Nested"], 3)
    require(not (lab / "Nested").exists(), "Working copy overlaps switch lab")
    proofs = []
    for name in ("Reference", "Working"):
        output = first_start_root / name
        text = command([*prepare, h4, output], 0)
        hashes = re.findall(r"^Первый запуск SHA-256: ([0-9a-f]{64})$", text, re.MULTILINE)
        require(len(hashes) == 1, "Missing first-start receipt")
        marker = (output / "first-start.manifest").read_bytes()
        require(digest(marker) == hashes[0], "First-start receipt differs")
        require(marker.decode("utf-8").splitlines() == [
            "PIANINO-FIRST-START-1", "native.sha256=" + b_hash,
            "selection=" + h4, "profile=PianinoStudio/NeonPreview",
            "startup=empty-studio", "active-jobs=excluded", "scope=initial-copy-only",
        ], "Wrong first-start origin or scope")
        require((output / "initial-native.manifest").read_bytes() ==
                (b / "native.manifest").read_bytes(), "Initial native receipt changed")
        profile = output / "PianinoStudio/NeonPreview"
        expected = {p: v[0] for p, v in snapshot(b).items() if p != "native.manifest"}
        require({p: v[0] for p, v in snapshot(profile).items()} == expected,
                "Working copy differs from confirmed native files")
        require(not (profile / "Music/studio.pns").exists(), "Old session carried into first start")
        command([exe, "--check-first-start", output, hashes[0]], 0)
        command([exe, "--check-first-start", output, zero], 3)
        command([*prepare, h4, output], 3)
        proofs.append(hashes[0])
    require(proofs[0] == proofs[1], "Copies of one revision have different receipts")
    require(snapshot(lab) == initial, "Preparing a working copy changed the immutable lab")
    print("M1_FIRST_START_COPY_PASS two independent copies, exact origin, stale and pending refused")
    return {"first_start_sha256": proofs[0], "first_start_native_sha256": b_hash,
            "first_start_copies": 2, "first_start_origin_unchanged": True,
            "switch_head": h4, "switch_commits": 4, "stale_rejected": True,
            "corrupt_current_refused": True, "rollback": True, "partial_preserved": True,
            "external_head_truncation_refused": True, "actual_profile_activated": False}


def recovery_offer(exe, work, native, native_hash, profile, rows, native_id, first_start_root):
    # Exercise the actual .NET workspace/session writer. Destructive
    # scenarios use a separate synthetic copy; original is never edited.
    original = snapshot(profile)
    local = work / "Recovery-legacy"
    settings_dir = local / "settings"
    playlist_dir = local / "playlist"
    settings_dir.mkdir(parents=True)
    playlist_dir.mkdir()
    for name in ("lastsession.autoplay", "lastsession.autoplay.bak"):
        shutil.copy2(profile / "settings" / name, settings_dir / name)
    old = rows[0]["Entry"]["Id"]
    for name in ("library.json", "workspace.json", old + ".autoplay"):
        shutil.copy2(profile / "playlist" / name, playlist_dir / name)
    args = [native, native_hash, settings_dir, playlist_dir]
    def plan():
        report = command([exe, "--plan-recovery", *args], 0)
        hashes = re.findall(r"^Восстановление SHA-256: ([0-9a-f]{64})$", report, re.MULTILINE)
        require(len(hashes) == 1 and "PN_PRIVATE_SESSION_SEARCH" not in report,
                "Recovery plan missing or private search leaked")
        return hashes[0], report
    current, report = plan()
    require("session=choice:" + old + ":" + str(native_id) + ":" + rows[0]["FileHash"] + ":5534:7" in report,
            "Wrong saved session ID, content, position or revision")
    require("primary=valid:" in report and "backup=valid:" in report, "Missing lastsession documents")
    require(plan()[0] == current, "Nonrepeatable recovery plan")
    stage = [exe, "--stage-recovery", *args]
    out = work / "Recovery-offer"
    pristine = snapshot(local)
    command([*stage, out, "0" * 64], 3)
    require(not out.exists() and snapshot(local) == pristine, "Wrong confirmation wrote files")
    # A changed current library file cannot be mapped only by GUID.
    song = playlist_dir / (old + ".autoplay")
    original_song = song.read_bytes()
    song.write_bytes((settings_dir / "lastsession.autoplay.bak").read_bytes())
    changed, review = plan()
    require(changed != current and "session=review" in review and "opened=missing" in review,
            "Changed composition was accepted by old ID alone")
    command([*stage, out, current], 3)
    require(not out.exists(), "Stale plan produced output")
    song.write_bytes(original_song)
    require(plan()[0] == current, "Restored source did not restore plan")
    # Both copies are separate. A broken primary must not silently turn
    # the backup into the primary. Stage the explicit recovery offer.
    primary = settings_dir / "lastsession.autoplay"
    primary_bytes = primary.read_bytes()
    primary.write_bytes(b"invalid legacy sheet")
    broken, review = plan()
    require("primary=invalid:" in review and "backup=valid:" in review, "Backup was silently adopted")
    command([*stage, out, current], 3)
    require(not out.exists(), "Corrupt source accepted old plan")
    primary.write_bytes(primary_bytes)
    command([*stage, out, current], 0)
    marker = (out / "recovery.manifest").read_bytes()
    require(digest(marker) == current, "Recovery receipt differs")
    require((out / "lastsession.autoplay").read_bytes() == primary_bytes and
            (out / "lastsession-backup.autoplay").read_bytes() ==
            (settings_dir / "lastsession.autoplay.bak").read_bytes() and
            (out / "opened.autoplay").read_bytes() == original_song, "Recovery document bytes changed")
    require(set(p.name for p in out.iterdir()) ==
            {"lastsession.autoplay", "lastsession-backup.autoplay", "opened.autoplay", "recovery.manifest"},
            "Unexpected session or command file")
    command([*stage, out, current], 3)
    local.rename(work / "Recovery-unavailable")
    verify = [exe, "--check-recovery", out]
    command([*verify, current], 0)
    command([*verify, "0" * 64], 3)
    opened = out / "opened.autoplay"
    damaged = bytearray(opened.read_bytes())
    damaged[-1] ^= 1
    opened.write_bytes(damaged)
    command([*verify, current], 3)
    opened.write_bytes(original_song)
    command([*verify, current], 0)
    command([exe, "--check-native", native, native_hash], 0)
    require(snapshot(profile) == original, "Recovery changed the legacy profile")
    print("M1_RECOVERY_OFFER_PASS actual .NET session, exact primary/backup, changed-ID refusal, detached readback")
    recovered = first_start_root / "Recovered"
    args = [native, native_hash, out, current, recovered]
    apply = [exe, "--apply-recovery"]
    check_applied = [exe, "--check-applied-recovery", *args]
    native_before = snapshot(native)
    archive_before = snapshot(out)
    command([*apply, native, native_hash, out, "0" * 64, recovered], 3)
    require(not recovered.exists(), "Wrong offer hash created a profile")
    command([*apply, native, native_hash, out, current, out / "nested"], 3)
    require(not (out / "nested").exists(), "Recovery wrote inside source archive")
    forged = work / "Forged-offer"
    shutil.copytree(out, forged)
    altered = marker.decode("utf-8").replace(
        "session=choice:" + old + ":" + str(native_id) + ":",
        "session=choice:" + old + ":" + str(native_id + 1) + ":")
    require(altered.encode("utf-8") != marker, "Failed to forge a mismatched ID")
    (forged / "recovery.manifest").write_bytes(altered.encode("utf-8"))
    command([*apply, native, native_hash, forged, digest(altered.encode("utf-8")), recovered], 3)
    require(not recovered.exists(), "Rehashed incorrect identity was accepted")
    command([*apply, *args], 0)
    command(check_applied, 0)
    prepared = recovered / "PianinoStudio/NeonPreview"
    session = prepared / "Music/studio.pns"
    payload = (b"PNSTUD01" + b"\x01" + native_id.to_bytes(8, "little") +
               bytes.fromhex(rows[0]["FileHash"]) + (5534).to_bytes(8, "little"))
    require(session.read_bytes() == payload + bytes.fromhex(digest(payload)),
            "Native session contains wrong identity, position or extra flags")
    versions = list((prepared / "Versions").glob("*.pnversion"))
    require(len(versions) == 2, "Manual primary and backup not kept separately")
    expected_legacy = {primary_bytes, (out / "lastsession-backup.autoplay").read_bytes()}
    actual_legacy = set()
    for version in versions:
        raw = version.read_bytes()
        require(raw.startswith(b"PNRCOV01") and raw[28] == 4, "Version is not manual")
        size = int.from_bytes(raw[24:28], "little")
        title_len = int.from_bytes(raw[61:63], "little")
        header_end = 63 + title_len
        data = raw[header_end + 32:]
        require(len(data) == size and digest(data) == raw[29:61].hex() and
                digest(raw[:header_end]) == raw[header_end:header_end + 32].hex(),
                "Version header or content hash differs")
        matches = [item for item in expected_legacy if item in data]
        require(len(matches) == 1, "Original legacy document not embedded exactly")
        actual_legacy.add(matches[0])
    require(actual_legacy == expected_legacy, "Primary/backup collapsed")
    unchanged = snapshot(recovered)
    command([*apply, *args], 3)
    require(snapshot(recovered) == unchanged, "Repeated apply overwrote a working copy")
    for path in (session, versions[0], recovered / "applied-recovery.manifest"):
        saved = path.read_bytes()
        path.write_bytes(saved[:-1] + bytes([saved[-1] ^ 1]))
        command(check_applied, 3)
        path.write_bytes(saved)
        command(check_applied, 0)
    initial = {p: v[0] for p, v in snapshot(native).items() if p != "native.manifest"}
    actual = {p: v[0] for p, v in snapshot(prepared).items()
              if Path(p).as_posix() != "Music/studio.pns"
              and not Path(p).as_posix().startswith("Versions/")}
    require(initial == actual and snapshot(native) == native_before and
            snapshot(out) == archive_before, "Recovery changed native bytes or source archives")
    print("M1_RECOVERY_APPLY_PASS exact mapped cue, two manual versions, no overwrite, tamper refusal")
    return {"recovery_sha256": current, "recovery_documents": 3, "legacy_session_revision": 7,
            "proposed_frame": 5534, "recovery_source_unchanged": True, "recovery_activated": False,
            "recovery_applied": True, "recovery_manual_versions": 2}


def draft_recovery(exe, work, first_start_root, native, native_hash, recovery_hash):
    source = work / "draft-fixture"
    draft = source / "draft"
    versions = source / "versions"
    original = snapshot(source)
    out = work / "Draft-recovered"
    plan = [exe, "--plan-legacy-draft", draft]

    def receipt(report):
        hashes = re.findall(r"^Черновики SHA-256: ([0-9a-f]{64})$", report, re.MULTILINE)
        require(len(hashes) == 1 and "PN_PRIVATE_DRAFT_SOURCE" not in report
                and "Черновик 🎹" not in report, "Missing receipt or leaked draft text")
        return hashes[0]

    report = command(plan, 0)
    expected = receipt(report)
    require("primary=converted-separate-midi" in report and "backup=converted" in report,
            "Wrong primary/backup conversion")
    stage = [exe, "--stage-legacy-draft", draft]
    command([*stage, "0" * 64, out], 3)
    require(not out.exists(), "Wrong confirmation created an archive")
    command([*stage, expected, out], 0)
    command([exe, "--check-legacy-draft", out, expected], 0)
    for name, origin in (("primary.json", "previous-studio.json"),
                         ("backup.json", "previous-studio.json.bak")):
        require((out / name).read_bytes() == (draft / origin).read_bytes(),
                "Legacy envelope bytes changed")
    primary = json.loads((out / "primary.json").read_bytes())
    snap = json.loads(primary["Snapshot"])
    require(digest(primary["Snapshot"].encode("utf-8")) == primary["Sha256"],
            "Original .NET Snapshot hash mismatch")
    data = (out / "primary.pianino").read_bytes()
    require(data.startswith(b"PNPROJ05") and
            snap["RawNotation"].encode("utf-8") in data and
            (out / "primary-midi.pianino").is_file() and (out / "backup.pianino").is_file(),
            "Missing exact raw text or separate MIDI")
    saved = snapshot(out)
    command([*stage, expected, out], 3)
    require(snapshot(out) == saved, "Repeated recovery changed existing output")
    # Use the exact selected index ID and verify its signature independently.
    index = json.loads((versions / "history.json").read_bytes())
    selected = index[0]
    hist = work / "Version-recovered"
    hplan = [exe, "--plan-legacy-version", versions, selected["Id"], "primary"]
    hstage = [exe, "--stage-legacy-version", versions, selected["Id"], "primary"]
    hsha = receipt(command(hplan, 0))
    command([*hstage, hsha, hist], 0)
    require(digest((hist / "primary.json").read_bytes()) == selected["Signature"].lower()
            and (hist / "history-index.json").read_bytes() == (versions / "history.json").read_bytes(),
            "Selected history version differs")
    command([exe, "--check-legacy-draft", hist, hsha], 0)
    command([exe, "--plan-legacy-version", versions, "../outside", "primary"], 3)
    require(snapshot(source) == original, "Draft recovery wrote source")
    # Damaged primary is retained, never silently replaced by a valid backup.
    damaged = work / "Damaged-draft"
    shutil.copytree(draft, damaged)
    broken = damaged / "previous-studio.json"
    broken.write_bytes(b"{damaged primary")
    altered_report = command([exe, "--plan-legacy-draft", damaged], 0)
    altered_sha = receipt(altered_report)
    require("primary=review-envelope" in altered_report and "backup=converted" in altered_report,
            "Damaged primary was silently adopted or dropped")
    damaged_out = work / "Damaged-recovered"
    command([exe, "--stage-legacy-draft", damaged, expected, damaged_out], 3)
    require(not damaged_out.exists(), "Changed draft accepted stale confirmation")
    command([exe, "--stage-legacy-draft", damaged, altered_sha, damaged_out], 0)
    require((damaged_out / "primary.json").read_bytes() == broken.read_bytes()
            and not (damaged_out / "primary.pianino").exists()
            and (damaged_out / "backup.pianino").is_file(), "Invalid primary was discarded or activated")
    command([exe, "--check-legacy-draft", damaged_out, altered_sha], 0)
    # The backup index is an explicit choice, not an implicit fallback.
    old_index = json.loads((versions / "history.json.bak").read_bytes())
    old_id = old_index[0]["Id"]
    old_plan = [exe, "--plan-legacy-version", versions, old_id, "backup"]
    old_sha = receipt(command(old_plan, 0))
    old_out = work / "Older-recovered"
    command([exe, "--stage-legacy-version", versions, old_id, "backup", old_sha, old_out], 0)
    command([exe, "--check-legacy-draft", old_out, old_sha], 0)
    require(snapshot(source) == original, "Failure cases changed source")
    unavailable = work / "Draft-unavailable"
    source.rename(unavailable)
    command([exe, "--check-legacy-draft", out, expected], 0)
    command([exe, "--check-legacy-draft", hist, hsha], 0)
    target = hist / "primary.pianino"
    raw = target.read_bytes()
    target.write_bytes(raw[:-1] + bytes([raw[-1] ^ 1]))
    command([exe, "--check-legacy-draft", hist, hsha], 3)
    target.write_bytes(raw)
    command([exe, "--check-legacy-draft", hist, hsha], 0)
    # Send only verified synthetic native projects to the existing window
    # suite; the original draft JSON stays in the temporary .NET lab.
    ui = first_start_root / "Drafts"
    ui.mkdir()
    proofs = {}
    for name in ("primary.pianino", "primary-midi.pianino", "backup.pianino"):
        shutil.copyfile(out / name, ui / name)
        proofs[name] = digest((ui / name).read_bytes())
        require(proofs[name] == digest((out / name).read_bytes()), "Window fixture differs")
    print("M1_DRAFT_ARCHIVE_PASS actual .NET writer, raw notation, separate MIDI, primary/backup, indexed history, detached readback")
    history = apply_draft_history(exe, work, first_start_root, native, native_hash,
                                  recovery_hash, out, expected, hist, hsha)
    return {"draft_archive": True, "draft_raw_sha256": digest(snap["RawNotation"].encode("utf-8")),
            "draft_raw_bytes": len(snap["RawNotation"].encode("utf-8")), "draft_ui_sha256": proofs,
            "draft_sha256": expected, "selected_version_sha256": hsha, "draft_source_unchanged": True,
            **history}


def apply_draft_history(exe, work, first_start_root, native, native_hash,
                        recovery_hash, draft, draft_hash, hist, hist_hash):
    offer = work / "Recovery-offer"
    recovered = first_start_root / "Recovered/PianinoStudio/NeonPreview"
    destination = first_start_root / "RecoveredHistory"
    roots = [native, offer, draft, hist]
    before = [snapshot(path) for path in roots]
    old_working = snapshot(recovered)
    common = [native, native_hash, offer, recovery_hash]
    selected = [draft, draft_hash, "primary.pianino,primary-midi.pianino",
                hist, hist_hash, "primary.pianino"]
    wanted = [(draft, draft_hash, "primary.pianino", "Основной черновик"),
              (draft, draft_hash, "primary-midi.pianino", "Основная копия MIDI"),
              (hist, hist_hash, "primary.pianino", "Основной черновик")]

    def planned(common, selection):
        report = command([exe, "--plan-draft-history", *common, *selection], 0)
        matches = re.findall(r"^История SHA-256: ([0-9a-f]{64})$", report, re.MULTILINE)
        require(len(matches) == 1 and "PN_PRIVATE_DRAFT_SOURCE" not in report and
                "Черновик 🎹" not in report and "PN_PRIVATE_SESSION_SEARCH" not in report,
                "Draft history plan missing or leaked private data")
        return matches[0], report

    def version_rows(directory):
        rows = {}
        for file in sorted(directory.glob("*.pnversion")):
            raw = file.read_bytes()
            require(raw.startswith(b"PNRCOV01") and raw[28] == 4, "Nonmanual history entry")
            size = int.from_bytes(raw[24:28], "little")
            title_len = int.from_bytes(raw[61:63], "little")
            end = 63 + title_len
            title = raw[63:end].decode("utf-8")
            payload = raw[end + 32:]
            require(title not in rows and len(payload) == size and
                    digest(raw[:end]) == raw[end:end + 32].hex() and
                    digest(payload) == raw[29:61].hex(),
                    "Manual version header, identity or exact payload differs")
            rows[title] = (file, payload)
        return rows

    def native_files(profile):
        return {Path(p).as_posix(): v[0] for p, v in snapshot(profile).items()
                if not Path(p).as_posix().startswith("Versions/")
                and Path(p).as_posix() != "Music/studio.pns"}

    plan_hash, report = planned(common, selected)
    require(planned(common, selected)[0] == plan_hash, "Nonrepeatable history choice")
    require(not destination.exists() and snapshot(recovered) == old_working,
            "Planning modified the working copy")
    for i, (path, sha, name, _) in enumerate(wanted, 1):
        require(f"selection={i:02};{sha};{name};{digest((path / name).read_bytes())}\n" in report,
                "History plan not bound to exact project")
    require("selection=04;" not in report and ";backup.pianino;" not in report,
            "Unselected project was included")
    apply = [exe, "--apply-draft-history", *common]
    check = [exe, "--check-draft-history", *common]
    command([*apply, destination, "0" * 64, *selected], 3)
    command([*apply, destination, plan_hash, draft, draft_hash, "primary.pianino"], 3)
    command([*apply, destination, plan_hash, draft, draft_hash, "primary.pianino,primary.pianino"], 3)
    command([*apply, destination, plan_hash, draft, draft_hash, "../primary.pianino"], 3)
    command([*apply, destination, plan_hash, draft, draft_hash, "primary-text.pianino"], 3)
    require(not destination.exists(), "Refused selection wrote a profile")
    command([*apply, draft / "Nested", plan_hash, *selected], 3)
    require(not (draft / "Nested").exists(), "History preparation overlaps archive")
    tampered = work / "Tampered-draft-history"
    shutil.copytree(draft, tampered)
    project = tampered / "primary.pianino"
    raw = project.read_bytes()
    project.write_bytes(raw[:-1] + bytes([raw[-1] ^ 1]))
    command([*apply, destination, plan_hash, tampered, draft_hash,
             "primary.pianino,primary-midi.pianino", hist, hist_hash, "primary.pianino"], 3)
    require(not destination.exists(), "Damaged archive was applied")
    # Preserve old immutable source and old recovery copy; write only new root.
    command([*apply, destination, plan_hash, *selected], 0)
    command([*check, destination, plan_hash, *selected], 0)
    marker = (destination / "applied-recovery.manifest").read_bytes()
    require(marker.startswith(b"PIANINO-APPLIED-DRAFT-HISTORY-1\n")
            and digest(marker) == plan_hash, "Wrong combined receipt")
    profile = destination / "PianinoStudio/NeonPreview"
    require(native_files(profile) == native_files(recovered), "Library/queue/assets changed")
    require((profile / "Music/studio.pns").read_bytes() ==
            (recovered / "Music/studio.pns").read_bytes(), "Confirmed session changed")
    rows = version_rows(profile / "Versions")
    old = version_rows(recovered / "Versions")
    require(len(rows) == 5 and len(old) == 2, "Manual versions omitted or duplicated")
    for title, (_, payload) in old.items():
        require(rows[title][1] == payload, "Prior recovery document changed")
    for i, (path, _, name, label) in enumerate(wanted, 1):
        title = f"Перенос {i:02} · {label}"
        require(rows[title][1] == (path / name).read_bytes(), "Wrong selected history project")
    raw_title = "Перенос 01 · Основной черновик"
    raw_file, raw_project = rows[raw_title]
    prepared = snapshot(destination)
    command([*apply, destination, plan_hash, *selected], 3)
    require(snapshot(destination) == prepared, "Existing recovered history overwritten")
    data = raw_file.read_bytes()
    raw_file.write_bytes(data[:-1] + bytes([data[-1] ^ 1]))
    command([*check, destination, plan_hash, *selected], 3)
    raw_file.write_bytes(data)
    command([*check, destination, plan_hash, *selected], 0)
    # History-only profile intentionally has no imported session.
    standalone = work / "History-only"
    standalone_common = [native, native_hash, "-", "-"]
    standalone_choice = [draft, draft_hash, "backup.pianino"]
    standalone_hash, _ = planned(standalone_common, standalone_choice)
    command([exe, "--apply-draft-history", *standalone_common,
             standalone, standalone_hash, *standalone_choice], 0)
    command([exe, "--check-draft-history", *standalone_common,
             standalone, standalone_hash, *standalone_choice], 0)
    solo = standalone / "PianinoStudio/NeonPreview"
    solo_rows = version_rows(solo / "Versions")
    require(not (solo / "Music/studio.pns").exists() and native_files(solo) == native_files(recovered)
            and len(solo_rows) == 1 and solo_rows["Перенос 01 · Резервный черновик"][1]
            == (draft / "backup.pianino").read_bytes(), "History-only copy imported extra data")
    require([snapshot(path) for path in roots] == before and snapshot(recovered) == old_working,
            "History integration changed source or previous working copy")
    print("M1_DRAFT_HISTORY_PASS selected two archives, five exact manual versions, session optional, stale/duplicate/corrupt selection refused")
    return {"draft_history": True, "draft_history_sha256": plan_hash,
            "draft_history_count": len(rows), "draft_history_selected": 3,
            "draft_history_ui_file": raw_file.name, "draft_history_ui_payload_sha256": digest(raw_project),
            "draft_history_only_sha256": standalone_hash}


def preparation_status(exe, work, first_start_root, candidate, native, draft):
    """Inspect exact real preparation outputs without mutating or trusting markers alone."""
    def report(path, kind, expected, status):
        text = command([exe, "--inspect-preparation", path, kind, expected], 0)
        require("PIANINO-PREPARATION-STATUS-1\n" in text and
                f"status={status}\n" in text and "writes=none\n" in text and
                "activation=none\n" in text and "resume=never\n" in text,
                "Wrong read-only preparation status: " + text)
        require("PN_PRIVATE_DRAFT_SOURCE" not in text and "Черновик 🎹" not in text,
                "Preparation report leaked private data")
        return text

    cases = [(candidate, "candidate", "candidate.manifest"),
             (native, "native", "native.manifest"),
             (first_start_root / "Reference", "first-start", "first-start.manifest"),
             (work / "Recovery-offer", "recovery", "recovery.manifest"),
             (work / "Draft-recovered", "draft", "draft.manifest"),
             (first_start_root / "RecoveredHistory", "applied", "applied-recovery.manifest")]
    before = [snapshot(path) for path, _, _ in cases]
    for path, kind, marker in cases:
        sha = digest((path / marker).read_bytes())
        report(path, kind, "-", "unconfirmed")
        report(path, kind, "0" * 64, "receipt-mismatch")
        report(path, kind, sha, "source-verification-required" if kind == "applied"
               else "verified-initial")
    absent = work / "Preparation-absent"
    report(absent, "draft", "-", "missing")
    require(not absent.exists(), "Diagnosis created absent directory")
    incomplete = work / "Preparation-incomplete"
    incomplete.mkdir()
    report(incomplete, "draft", "-", "incomplete")
    pending = incomplete / "draft.manifest.pending"
    pending.write_bytes(b"partial")
    report(incomplete, "draft", "-", "pending")
    marker = incomplete / "draft.manifest"
    marker.write_bytes(b"bad")
    report(incomplete, "draft", digest(b"bad"), "conflict")
    pending.unlink()
    report(incomplete, "draft", digest(b"bad"), "needs-review")
    require(marker.read_bytes() == b"bad", "Diagnosis modified invalid receipt")
    copied = work / "Preparation-edited"
    shutil.copytree(work / "Draft-recovered", copied)
    changed = copied / "primary.pianino"
    data = changed.read_bytes()
    changed.write_bytes(data[:-1] + bytes([data[-1] ^ 1]))
    report(copied, "draft", draft["draft_sha256"], "needs-review")
    require([snapshot(path) for path, _, _ in cases] == before,
            "Read-only preparation status changed original data")
    print("M1_PREPARATION_STATUS_PASS six real outputs, unconfirmed, mismatched, missing, partial, conflict, altered payload; no writes")
    return {"preparation_status": True, "preparation_status_verified": 5,
            "preparation_status_source_required": True}


def storage_maintenance(exe, work, native):
    app = work / "Storage-portable"
    scope = (work / "portable-cache-scope.txt").read_text(encoding="utf-8")
    framed = "pianino-cache-scope-1\n12:APP:USERDATA21:APP:USERDATA/PLAYLIST"
    require(scope == digest(framed.encode("utf-8"))[:32], "Portable scope differs from actual .NET")
    cache = app / "Cache/profiles" / scope
    catalog, covers = cache / "catalog", cache / "covers"
    pages, images = sorted(catalog.glob("*.page.json")), sorted(covers.glob("auto-*.image"))
    require(len(pages) == 2 and len(images) == 1, "Missing actual legacy cache writer output")
    for path in [app / "UserData/playlist/keep.mid",
                 app / "UserData/workspace/song-recognition/checkpoint.json",
                 app / "UserData/diagnostics/game-audio/record.wav",
                 app / "UserData/exports/song.pianino",
                 catalog / "os-9.song.json", catalog / "view.json",
                 catalog / ("f" * 64 + ".page.json"),
                 covers / ("user-" + "a" * 64 + "-" + "b" * 16 + ".image"),
                 covers / ("auto-" + "a" * 64 + "-" + "b" * 16 + ".image"),
                 app / "Cache/profiles/other/catalog" / pages[0].name]:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"protected")
    shutil.copyfile(pages[0], pages[0].with_suffix(".json.bak"))
    initial = snapshot(app)
    expected_bytes = sum(path.stat().st_size for path in pages + images)
    usage = command([exe, "--storage-usage", app, "legacy-app"], 0)
    require("complete=true\n" in usage and f"total.files={len(initial)}\n" in usage and
            f"total.logical-bytes={sum(p.stat().st_size for p in app.rglob('*') if p.is_file())}\n" in usage,
            "Logical size report differs")
    for category in ["music", "recognition-protected", "recordings", "exports",
                     "catalog-cache", "cover-cache", "other-profile-protected"]:
        require(f"category={category};" in usage, "Missing protected storage category")
    native_before = snapshot(native)
    require("category=music;" in command([exe, "--storage-usage", native, "native"], 0),
            "Native inventory absent")

    def plan():
        text = command([exe, "--plan-cache-cleanup", app, "pages,covers"], 0)
        match = re.findall(r"^plan.sha256=([0-9a-f]{64})$", text, re.MULTILINE)
        require(len(match) == 1 and "eligible.files=3\n" in text and
                f"eligible.logical-bytes={expected_bytes}\n" in text and
                "PN_PRIVATE_CACHE_QUERY" not in text, "Wrong cleanup proposal: " + text
                if "PN_PRIVATE_CACHE_QUERY" not in text else "Cleanup proposal leaked private query")
        return match[0]

    sha = plan()
    require(plan() == sha and snapshot(app) == initial, "Plan changed cache")
    apply = [exe, "--apply-cache-cleanup", app, "pages,covers"]
    command([*apply, "0" * 64, "-"], 3)
    require(snapshot(app) == initial, "Wrong receipt removed files")
    ready, release = work / "cache-lease-ready", work / "cache-lease-release"
    with subprocess.Popen([str(work / "bin/LegacyProbe.exe"), "--cache-lease",
                           str(catalog), str(ready), str(release)]) as child:
        try:
            deadline = time.monotonic() + 8
            while not ready.exists() and child.poll() is None and time.monotonic() < deadline:
                time.sleep(.02)
            require(ready.exists() and child.poll() is None, "Legacy lease not acquired")
            command([*apply, sha, "-"], 3)
        finally:
            release.write_text("release", encoding="utf-8")
            require(child.wait(timeout=10) == 0, "Legacy lease fixture failed")
    require(snapshot(app) == initial, "Active lease allowed cleanup")
    stop = work / "cache-cleanup-stop"
    stop.write_text("stop", encoding="utf-8")
    cancelled = command([*apply, sha, stop], 0)
    require("cancelled=true\n" in cancelled and "removed.files=0\n" in cancelled and
            "preflight.complete=false\n" in cancelled and "errors.files=0\n" in cancelled and
            snapshot(app) == initial, "Cancellation altered cache or completed a partial scan")
    result = command([*apply, sha, "-"], 0)
    require("removed.files=3\n" in result and f"removed.logical-bytes={expected_bytes}\n" in result and
            "preflight.complete=true\n" in result and "errors.files=0\n" in result and
            "skipped.changed-or-in-use=0\n" in result, "Cache result differs")
    removed = {str(p.relative_to(app)) for p in pages + images}
    require(snapshot(app) == {name: row for name, row in initial.items() if name not in removed},
            "Cleanup changed protected files, backups, or another scope")
    command([*apply, sha, "-"], 3)
    require(snapshot(native) == native_before, "Storage maintenance changed native revision")
    print("M1_STORAGE_MAINTENANCE_PASS actual .NET cache, portable scope, exact accounting, legacy lease, cancel, protected files and stale plan")
    return {"storage_maintenance": True, "storage_removed_files": 3,
            "storage_removed_logical_bytes": expected_bytes, "storage_legacy_lease_refused": True}


def audio_evidence(exe, work):
    fixture = work / "Audio-evidence-fixture"
    take = fixture / "takes" / "00000000000000000000000000000187"
    queue = fixture / "song-recognition"
    metadata = take / "take.json"
    wav = take / "capture.wav"
    midi = take / "heard.mid"
    original_json, original_audio, original_midi = metadata.read_bytes(), wav.read_bytes(), midi.read_bytes()
    original_queue = (queue / "queue.json").read_bytes()
    initial = snapshot(fixture)

    def safe(text):
        require("PN_PRIVATE" not in text and "youtube.com" not in text and str(take) not in text,
                "Private legacy evidence in redacted report")
        return text

    inspect = [exe, "--inspect-audio-take", take]
    observed = safe(command(inspect, 0))
    for value in ["analysis-recorded=interrupted", "wave=finalized-pcm16-stereo-44100", "frames=8",
                  "leading-zero-frames=2", "trailing-zero-frames=2", "peak-pcm=32768",
                  "clipped-samples=2", "recorded-inserted-silence=4", "audio-binding=verified",
                  "midi=stale-or-unbound", "live-capture=not-observed"]:
        require(value + "\n" in observed, "Missing actual WAV metric: " + value)
    recognition = safe(command([exe, "--inspect-recognition", queue], 0))
    require("copy=primary\nstatus=parsed-summary-only\n" in recognition and
            "copy=backup\nstatus=parsed-summary-only\n" in recognition and
            "ready=2\n" in recognition and "ready-result-unverified=1\n" in recognition and
            "ready-result-missing=1\n" in recognition and "backup-selection=none\n" in recognition and
            "recognizing=1\n" in recognition and "interrupted=1\n" in recognition,
            "Recognition summary differs from .NET DTO")
    (queue / "queue.json").write_bytes(b"{invalid")
    damaged = safe(command([exe, "--inspect-recognition", queue], 0))
    require("copy=primary\nstatus=needs-review\ncopy=backup\nstatus=parsed-summary-only\n" in damaged,
            "Backup silently adopted or hidden")
    (queue / "queue.json").write_bytes(original_queue)

    def plan(selection, result=0):
        text = safe(command([exe, "--plan-audio-evidence", take, queue, selection], result))
        if result:
            return None
        matches = re.findall(r"^plan.sha256=([0-9a-f]{64})$", text, re.MULTILINE)
        require(len(matches) == 1, "No explicit audio plan")
        require(("include=capture.wav;" in text) == ("wav" in selection) and
                ("include=heard.mid;" in text) == ("midi" in selection), "Wrong selected private members")
        return matches[0]

    def export(selection, name, sha):
        output = work / name
        result = safe(command([exe, "--export-audio-evidence", take, queue, selection, sha, output], 0))
        marker = (output / "audio-evidence.manifest").read_bytes()
        receipt = digest(marker)
        require(receipt in result, "Audio export did not report receipt")
        command([exe, "--check-audio-evidence", output, receipt], 0)
        archive = output / "audio-evidence.zip"
        with zipfile.ZipFile(archive) as z:
            require(z.testzip() is None, "Audio export CRC mismatch")
            files = {name: z.read(name) for name in z.namelist()}
        for member in ["report.txt", "capture.txt", "recognition.txt"]:
            safe(files[member].decode("utf-8"))
        require("take.json" not in files and "queue.json" not in files, "Raw metadata exported")
        for member, bytes_ in files.items():
            if member == "report.txt":
                continue
            private = str(member in ("capture.wav", "heard.mid")).lower()
            require(f"file={member};{len(bytes_)};{digest(bytes_)};private={private}\n".encode()
                    in files["report.txt"], "Private designation or member hash differs")
        return output, receipt, files

    summary_sha = plan("summary")
    require(plan("summary") == summary_sha, "Nonrepeatable summary")
    wav_sha = plan("wav")
    plan("midi-unverified", 3)
    plan("all", 3)
    refused = work / "Audio-refused"
    command([exe, "--export-audio-evidence", take, queue, "wav", "0" * 64, refused], 3)
    require(not refused.exists(), "Wrong confirmation wrote files")
    wav.write_bytes(original_audio[:-1])
    require("wave=truncated-or-corrupt\n" in safe(command(inspect, 0)), "Truncated WAV not distinguished")
    plan("wav", 3)
    wav.write_bytes(b"\0" * 44 + original_audio[44:])
    require("wave=unfinalized\n" in safe(command(inspect, 0)), "Unfinalized WAV not distinguished")
    plan("wav", 3)
    wav.write_bytes(original_audio[:-4] + bytes([1, 0, 0, 0]))
    require("audio-binding=not-verified\n" in safe(command(inspect, 0)), "Tampered PCM accepted")
    plan("wav", 3)
    wav.write_bytes(original_audio)
    require(plan("wav") == wav_sha, "Restored exact capture did not restore plan")
    ready, release = work / "audio-lease-ready", work / "audio-lease-release"
    with subprocess.Popen([str(work / "bin/LegacyProbe.exe"), "--audio-lease",
                           str(wav), str(ready), str(release)]) as child:
        try:
            deadline = time.monotonic() + 8
            while not ready.exists() and child.poll() is None and time.monotonic() < deadline:
                time.sleep(.02)
            require(ready.exists() and child.poll() is None, "Legacy capture sharing not held")
            require("wave=busy-or-unavailable\n" in safe(command(inspect, 0)), "Busy WAV claimed ready")
            plan("wav", 3)
        finally:
            release.write_text("release", encoding="utf-8")
            require(child.wait(timeout=10) == 0, "Capture lease fixture failed")
    summary, _, members = export("summary", "Audio-summary", summary_sha)
    require(set(members) == {"report.txt", "capture.txt", "recognition.txt"}, "Summary contains private media")
    audio, receipt, members = export("wav", "Audio-explicit", wav_sha)
    require(members["capture.wav"] == original_audio and "heard.mid" not in members, "WAV export changed or selected MIDI")
    # Only simulate the saved completed state, never claim the old model ran.
    value = json.loads(original_json.decode("utf-8-sig"))
    value["State"] = "completed"
    metadata.write_text(json.dumps(value, ensure_ascii=False), encoding="utf-8")
    require("midi=structurally-valid-unverified-result\n" in safe(command(inspect, 0)),
            "MIDI provenance overstated or unavailable")
    both_sha = plan("wav,midi-unverified")
    both, _, members = export("wav,midi-unverified", "Audio-both-explicit", both_sha)
    require(members["capture.wav"] == original_audio and members["heard.mid"] == original_midi,
            "Explicit private bytes were modified")
    metadata.write_bytes(original_json)
    command([exe, "--export-audio-evidence", take, queue, "wav,midi-unverified", both_sha, refused], 3)
    require(not refused.exists(), "Stale result plan accepted")
    archive = audio / "audio-evidence.zip"
    original_archive = archive.read_bytes()
    archive.write_bytes(original_archive[:-1] + bytes([original_archive[-1] ^ 1]))
    command([exe, "--check-audio-evidence", audio, receipt], 3)
    archive.write_bytes(original_archive)
    fixture.rename(work / "Audio-unavailable")
    try:
        command([exe, "--check-audio-evidence", audio, receipt], 0)
    finally:
        (work / "Audio-unavailable").rename(fixture)
    require({k: v[0] for k, v in snapshot(fixture).items()} ==
            {k: v[0] for k, v in initial.items()}, "Audio report altered fixture contents")
    print("M1_AUDIO_EVIDENCE_PASS actual .NET WAV/take, 8 frames, clipping, lease, queue backup, explicit private ZIP and stale refusal")
    return {"audio_evidence": True, "audio_frames": 8, "audio_clipped_samples": 2,
            "audio_private_explicit": True, "audio_live_capture": False,
            "recognition_summary": True}


def run(exe, work, first_start_root=None, proof_root=None):
    first_start_root = first_start_root or work / "FirstStart"
    profile = work / "profile"
    source = profile / "settings"
    playlist = profile / "playlist"
    target = work / "Rust"
    candidate = work / "Candidate"
    settings_path = source / "settings.json"
    require(not settings_path.exists(), "Unexpected legacy settings file")
    settings_path.write_bytes(settings("3.18.7.0", dict(
        StartHotkey="F2", PauseHotkey="F3", StopHotkey="F4",
        PauseHotkeyMigrationVersion31710="1", GetSongBpmApiKey="PN_SECRET_SENTINEL",
        SingleKeyHoldMs="35", ChordInternalDelayMs="6", LoopEnabled="True",
        KeyboardMode="ReliableInput", TempoChangesExplicitlyAllowed="False",
        MidiOctaveOffset="-2", DraftNotation="PN_PRIVATE_NOTATION",
        LastSongSource="PN_PRIVATE_PATH", MidiOutputDeviceName="PN_PRIVATE_DEVICE",
        PN_UNKNOWN_FIELD="PN_PRIVATE_UNKNOWN")))
    before = snapshot(profile)
    args = [exe, profile / "app", profile / "local", "--profile", profile,
            "--settings", source, "--playlist", playlist, "--logs", profile / "logs",
            "--plan", target]
    plan = command(args, 0)
    sha = fingerprint(plan)
    require("tracks=2; collections=2; covers=1; originals=1" in plan, "Incomplete direct proposal")
    require("PN_SECRET_SENTINEL" not in plan, "Private field exposed")
    require(fingerprint(command(args, 0)) == sha, "Nonrepeatable direct plan")
    require(not target.exists() and not candidate.exists(), "Planning wrote files")
    receipt = revision_receipt(command([*args, "--stage", candidate, sha], 0), candidate)
    audit = [exe, "--check-revision", candidate]
    verified = snapshot(candidate)
    batch = work / "Повтор переноса"
    batch.mkdir()
    once = [*args, "--stage-once", batch, sha]
    destination = batch / ("pianino-" + sha) / "attempt-00"
    initial = revision_receipt(command(once, 0), destination)
    sealed = snapshot(destination)
    require(initial == receipt and revision_receipt(command(once, 0), destination) == initial
            and sealed == snapshot(destination)
            and list(destination.parent.glob("attempt-*")) == [destination],
            "Stage-once duplicated or changed the inactive revision")
    command([*args, "--stage-once", batch, "0" * 64], 3)
    require(snapshot(destination) == sealed, "Unconfirmed plan changed previous revision")
    print("M1_STAGE_ONCE_PASS confirmed source, restart, no duplicate, wrong plan refused")
    command([*audit, receipt], 0)
    command([*audit, "0" * 64], 3)
    require(snapshot(candidate) == verified, "Readback changed candidate")
    # A matching, newly computed hash alone cannot make an invalid schema
    # valid. Test only files inside this disposable synthetic revision.
    marker = candidate / "candidate.manifest"
    original_marker = marker.read_bytes()
    malformed = original_marker.replace(b"file=", b"file=../", 1)
    require(malformed != original_marker, "Missing staged song manifest row")
    marker.write_bytes(malformed)
    command([*audit, digest(malformed)], 3)
    marker.write_bytes(original_marker)
    extra = candidate / "extra-file"
    extra.write_bytes(b"unexpected")
    command([*audit, receipt], 3)
    extra.unlink()
    archive = candidate / "library.pianino.zip"
    original = archive.read_bytes()
    damaged = bytearray(original)
    damaged[-1] ^= 1
    archive.write_bytes(damaged)
    command([*audit, receipt], 3)
    archive.write_bytes(original)
    command([*audit, receipt], 0)
    require(snapshot(profile) == before and not target.exists(), "Migration changed a source or active target")
    archive = candidate / "library.pianino.zip"
    with zipfile.ZipFile(archive) as zip_, zipfile.ZipFile(work / "legacy.zip") as reference:
        disk = json.loads(zip_.read("library.json"))
        legacy = json.loads(reference.read("library.json"))
        index = json.loads((playlist / "library.json").read_text(encoding="utf-8-sig"))
        workspace = json.loads((playlist / "workspace.json").read_text(encoding="utf-8-sig"))
        rows = disk["Songs"]
        require([row["Entry"]["Id"] for row in rows] == [row["Id"] for row in index["Entries"]],
                "Active library IDs/order changed")
        require(disk["Collections"] == [
            {k: row[k] for k in ("Id", "Name", "EntryIds")} for row in workspace["Collections"]
        ], "Collection order or membership changed")
        require(len(disk["Collections"]) == 2 and len(legacy["Collections"]) == 1,
                "The direct path must retain the empty collection lost by the old exporter")
        for a, b in zip(rows, legacy["Songs"]):
            require(a["FileHash"] == b["FileHash"], "Song file hash changed")
            require(a["Entry"]["Title"] == b["Entry"]["Title"], "Title changed")
            require(a["Entry"]["Tags"] == b["Entry"]["Tags"], "Tags changed")
            require(a["Entry"]["IsFavourite"] == b["Entry"]["IsFavourite"], "Favourite changed")
            # .NET serializes absent artwork as null; Rust omits the field.
            # Only null/missing/empty string are equivalent, not invalid types.
            def cover_identity(row):
                value = row.get("CoverHash")
                if value is None or value == "":
                    return None
                require(isinstance(value, str) and len(value) == 64 and
                        all(c in "0123456789abcdef" for c in value), "Invalid cover hash")
                return value
            require(cover_identity(a) == cover_identity(b), "Cover hash changed")
            require(type(a["OriginalIncluded"]) is bool and type(b["OriginalIncluded"]) is bool
                    and a["OriginalIncluded"] == b["OriginalIncluded"], "Original attachment changed")
        require(set(zip_.namelist()) == set(reference.namelist()), "Attachment membership changed")
        require(len(zip_.namelist()) == len(set(zip_.namelist())), "Duplicate ZIP member")
        for name in zip_.namelist():
            if name != "library.json":
                require(zip_.read(name) == reference.read(name), "Attachment bytes changed")
    native = work / "Native"
    staged = snapshot(candidate)
    native_hash = native_receipt(command([exe, "--materialize-library", candidate, receipt, native], 0), native)
    require(snapshot(candidate) == staged and snapshot(profile) == before and not target.exists(),
            "Materialization changed source or active profile")
    require((native / "Music/music.pnlib").read_bytes().startswith(b"PNMUSIC5"), "Not native index")
    command([exe, "--materialize-library", candidate, receipt, native], 3)
    mapping = verify_native_map(native, candidate, receipt)
    preferences, fields = verify_settings_review(native, candidate, "One", True)
    for key, value in {
        "SingleKeyHoldMs": "review:35", "ChordInternalDelayMs": "review:6",
        "LoopEnabled": "review:true", "KeyboardMode": "review:ReliableInput",
        "TempoChangesExplicitlyAllowed": "review:false", "MidiOctaveOffset": "review:-2",
        "GetSongBpmApiKey": "excluded-secret", "DraftNotation": "deferred-private",
        "LastSongSource": "deferred-private", "MidiOutputDeviceName": "deferred-device",
        "unknown": "1",
    }.items():
        require(fields.get(key) == value, "Settings disposition differs: " + key)
    native_snapshot = snapshot(native)
    moved = work / "Native-moved"
    native.rename(moved)
    command([exe, "--check-native", moved, native_hash], 0)
    require(snapshot(moved) == native_snapshot, "Native readback changed files")
    command([exe, "--check-native", moved, "0" * 64], 3)
    require(verify_native_map(moved, candidate, receipt) == mapping, "Mapping changed after move")
    require(verify_settings_review(moved, candidate, "One", True)[0] == preferences,
            "Settings changed after move")
    for path in [moved / "settings-review.v1", moved / "Music/queue.pnq"]:
        saved = path.read_bytes()
        damaged = bytearray(saved)
        damaged[-1] ^= 1
        path.write_bytes(damaged)
        command([exe, "--check-native", moved, native_hash], 3)
        path.write_bytes(saved)
        command([exe, "--check-native", moved, native_hash], 0)
    map_path = moved / "migration-map.v1"
    saved_map = map_path.read_bytes()
    map_path.write_bytes(saved_map.replace(b"members=-", b"members=1", 1))
    require(map_path.read_bytes() != saved_map, "Empty collection not covered by map test")
    command([exe, "--check-native", moved, native_hash], 3)
    map_path.unlink()
    command([exe, "--check-native", moved, native_hash], 3)
    map_path.write_bytes(saved_map)
    command([exe, "--check-native", moved, native_hash], 0)
    attachments = list((moved / "Music").glob("pn-import-*/*.image"))
    require(len(attachments) == 1, "Native cover missing")
    original = attachments[0].read_bytes()
    damaged = bytearray(original)
    damaged[-1] ^= 1
    attachments[0].write_bytes(damaged)
    command([exe, "--check-native", moved, native_hash], 3)
    attachments[0].write_bytes(original)
    command([exe, "--check-native", moved, native_hash], 0)
    switching = switch_lab(exe, work, candidate, receipt, moved, native_hash, first_start_root)
    first_start = first_start_root / "Working/PianinoStudio/NeonPreview"
    first_id = int((first_start / "migration-map.v1").read_text(encoding="utf-8")
                   .splitlines()[7].split(";")[1].split("=")[1])
    favorites = sum(int(row["Entry"]["IsFavourite"]) for row in rows)
    recovery = recovery_offer(exe, work, work / "Switch-lab/revisions/rev-b",
                              switching["first_start_native_sha256"], profile, rows, first_id, first_start_root)
    require(snapshot(candidate) == staged and snapshot(profile) == before and not target.exists(),
            "Switching changed original or active profile")
    drafts = draft_recovery(exe, work, first_start_root, work / "Switch-lab/revisions/rev-b",
                            switching["first_start_native_sha256"], recovery["recovery_sha256"])
    status = preparation_status(exe, work, first_start_root, candidate,
                                work / "Switch-lab/revisions/rev-b", drafts)
    maintenance = storage_maintenance(exe, work, work / "Switch-lab/revisions/rev-b")
    evidence = audio_evidence(exe, work)
    # Keep the old PNPROJ05 migration gate above. The explicit v2 bridge has
    # independent tiny fixtures and retains its bytes outside the deleted lab.
    from draft_bridge_v2 import verify as verify_draft_bridge
    bridge_root = (proof_root if proof_root is not None else work) / "draft-bridge-v2"
    bridge = verify_draft_bridge(exe, bridge_root)
    bridge_summary = dict(passed=bridge["passed"], proof="draft-bridge-v2/proof.json",
                          sha256=digest((bridge_root / "proof.json").read_bytes()),
                          cli_readback=True, synthetic_only=True, native_gui=False,
                          calls=len(bridge["calls"]), retained_files=len(bridge["retained_files"]))
    return {"schema": "pianino.profile-disk-proof.v1", **switching, **mapping, **preferences, **recovery, **drafts, **status, **maintenance, **evidence, "map_tamper_refused": True,
            "draft_bridge_v2": bridge_summary,
            "settings_and_queue_tamper_refused": True, "commit": os.environ.get("GITHUB_SHA"),
            "plan_sha256": sha, "archive_sha256": digest(archive.read_bytes()),
            "revision_sha256": receipt, "readback": True, "tamper_refused": True,
            "native_sha256": native_hash, "native_relocated": True, "native_tamper_refused": True,
            "songs": 2, "collections": 2, "empty_collections": 1, "covers": 1, "originals": 1,
            "initial_favorites": favorites, "first_favorite": rows[0]["Entry"]["IsFavourite"],
            "first_native_id": first_id, "first_notes": rows[0]["Entry"]["Notes"],
            "source_unchanged": True, "active_unchanged": True, "activated": False, "passed": True}


if __name__ == "__main__":
    exe, work, output, *extra = (Path(p).resolve() for p in sys.argv[1:])
    require(len(extra) <= 1, "Unexpected first-start destination")
    proof = run(exe, work, extra[0] if extra else None, output.parent)
    with output.open("x", encoding="utf-8") as file:
        json.dump(proof, file, ensure_ascii=False, indent=2)
        file.write("\n")
    print("M1_PROFILE_SETTINGS_PASS empty queue One/shuffle, redacted ledger, tamper refusal")
    print("M1_PROFILE_DISK_PASS 2 songs, 2 collections, exact attachments, unchanged source")
