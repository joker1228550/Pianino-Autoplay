#!/usr/bin/env python3
"""Read an exact M0 artifact using existing production receipt readers.

Never launches retained executables, rebuilds an application, opens the original
stock corpus, or claims physical/complete visual acceptance. Outputs stay outside
the immutable artifact extraction. Source and artifact pins are explicit inputs.
"""
import argparse
from collections import Counter
from hashlib import sha256
import io
import json
from pathlib import Path
import re
import subprocess
import sys
import zipfile

sys.dont_write_bytecode = True


def require(value, message):
    if not value:
        raise ValueError(message)


def digest(raw):
    return sha256(raw).hexdigest()


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, indent=2, allow_nan=False) + "\n").encode()


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(json_bytes(value))


def stage(name, **values):
    print(json.dumps(dict(stage=name, **values), ensure_ascii=False), flush=True)


def ruler(value):
    result = dict(value)
    gaps = [b["ink"][0] - a["ink"][1] for a, b in zip(value["labels"], value["labels"][1:])]
    result["observed_minimum_gap"] = min(gaps)
    result["label_count"] = len(value["labels"])
    return result


def git_source_pins(source, commit, names):
    names = sorted(set(names))
    request = "".join(commit + ":" + name + "\n" for name in names).encode()
    output = subprocess.check_output(["git", "-C", str(source), "cat-file", "--batch"], input=request)
    stream = io.BytesIO(output)
    pins = []
    for name in names:
        header = stream.readline().split()
        require(len(header) == 3 and header[1] == b"blob", "Source is not a committed blob: " + name)
        size = int(header[2])
        raw = stream.read(size)
        require(len(raw) == size and stream.read(1) == b"\n", "Truncated Git source readback")
        path = source / name
        require(path.is_file() and not path.is_symlink() and path.read_bytes() == raw,
                "Reader source differs from exact Git commit: " + name)
        pins.append(dict(path=name, bytes=size, sha256=digest(raw)))
    require(not stream.read(), "Unexpected Git source bytes")
    return pins


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("source", "archive", "metadata", "snapshot", "evidence", "run", "jobs", "job-log", "prior-review"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--run-id", type=int, required=True)
    args = parser.parse_args()
    source = args.source.resolve(strict=True)
    evidence = args.evidence.absolute()
    snapshot = args.snapshot.absolute()
    require(not evidence.is_relative_to(snapshot), "Readback outputs must stay outside the artifact")
    require(re.fullmatch(r"[0-9a-f]{40}", args.commit), "Full source commit required")
    actual_head = subprocess.check_output(["git", "-C", str(source), "rev-parse", "HEAD"], text=True).strip()
    require(actual_head == args.commit, "Reader checkout is not the requested source")
    require(subprocess.run(["git", "-C", str(source), "diff", "--quiet", args.commit, "--"]).returncode == 0,
            "Tracked reader checkout is modified")
    tree = subprocess.check_output(["git", "-C", str(source), "rev-parse", args.commit + "^{tree}"], text=True).strip()
    sys.path.insert(0, str(source / "rust/baseline/tools"))
    extractor_dir = source / "rust/progress/studio-3187-20261220-n/readback"
    sys.path.insert(0, str(extractor_dir))
    import extract_action_artifact as extractor
    from prepare_n_artifact_snapshot import file_hash, files, fingerprint
    import browser_package_pair_readback as pair
    import browser_receipt as browser
    import portable_zip_receipt as portable
    import text_scale_receipt as text_scale
    import visual_menu_inventory as visual
    from PIL import Image, __version__ as pillow_version

    metadata = json.loads(args.metadata.read_bytes())
    run = json.loads(args.run.read_bytes())
    jobs = json.loads(args.jobs.read_bytes())["jobs"]
    require(run["id"] == args.run_id and run["status"] == "completed" and run["conclusion"] == "success",
            "M0 workflow has not completed successfully")
    require(metadata["workflow_run"]["id"] == args.run_id
            and metadata["workflow_run"]["head_sha"] == args.commit and metadata["expired"] is False
            and metadata["name"].startswith(f"windows-piano-proof-{args.run_id}-"), "Wrong M0 artifact")
    producers = [job for job in jobs if job["name"] == "verify"]
    require(len(producers) == 1, "Expected one M0 producer job")
    producer = producers[0]
    require(producer["run_id"] == args.run_id and producer["status"] == "completed"
            and producer["conclusion"] == "success", "M0 producer did not succeed")
    require(all(job["run_id"] == args.run_id and job["status"] == "completed"
                and job["conclusion"] in ("success", "skipped") for job in jobs), "Unfinished or failed M0 job")
    require(all(step["status"] == "completed" and step["conclusion"] in ("success", "skipped")
                for step in producer["steps"]), "Unfinished or failed M0 producer step")
    log = args.job_log.read_bytes()
    require(args.commit in log.decode("utf-8"), "Producer log lacks the exact source commit")
    returned = args.job_log.with_name(args.job_log.stem + ".tool-text.json")
    require(returned.is_file() and log == json.loads(returned.read_bytes()).encode("utf-8"),
            "Producer log differs from exact connector-returned text")
    archive_hash = file_hash(args.archive)
    require(metadata["size_in_bytes"] == args.archive.stat().st_size
            and metadata["digest"] == "sha256:" + archive_hash, "M0 archive differs from official API pin")
    with zipfile.ZipFile(args.archive) as bundle:
        require(bundle.testzip() is None, "M0 archive CRC failed")
    evidence.mkdir(parents=True, exist_ok=True)
    extraction_path = evidence / "extraction.json"
    if snapshot.exists():
        require(extraction_path.is_file(), "Existing extraction lacks its receipt")
        extraction = json.loads(extraction_path.read_bytes())
        require(extraction["source_commit"] == args.commit and extraction["artifact_id"] == metadata["id"]
                and extraction["archive"]["sha256"] == archive_hash, "Existing extraction belongs to another artifact")
    else:
        extraction = extractor.extract(args.archive, args.metadata, snapshot, extraction_path, args.commit)
    before = files(snapshot)
    require(fingerprint(before) == extraction["files_sha256"] and len(before) == extraction["file_count"],
            "Retained artifact files differ from original extraction")
    stage("extraction", artifact=metadata["id"], crc_pass=True, files=len(before))

    archive = snapshot / visual.PORTABLE
    value = portable.portable_input(archive, args.commit)
    pin = dict(commit=args.commit, sha=value.sha256, bytes=len(value.raw),
               inventory=value.inventory_sha256, exe=digest(value.files["Pianino_Studio.exe"]))
    portable_path = snapshot / "portable-zip/check.json"
    extracted = portable.verify(portable_path, archive, args.commit)
    negative = portable.negative_controls(portable_path, archive, args.commit)
    require(len(negative) == 9 and all(row["rejected"] is True for row in negative),
            "Portable negative controls incomplete")
    portable_ruler = ruler(extracted["glyph_measurements"]["studio_125"]["ruler"])
    portable_result = {key: val for key, val in extracted.items()
                       if key not in ("actual_image_paths", "glyph_measurements", "font_assets")}
    portable_result.update(negative_controls=negative, font_asset_count=len(extracted["font_assets"]),
                          exact_native_process_paths_verified=True, ruler=portable_ruler,
                          measured_action_counts={key: len(val["actions"]) for key, val in extracted["glyph_measurements"].items()})
    write(evidence / "portable-readback.json", portable_result)
    stage("portable", files=extracted["extracted_files"], negative_controls=len(negative),
          ruler_labels=portable_ruler["label_count"], ruler_interval=portable_ruler["interval_seconds"])

    main_path = pair.unique(snapshot, "window-check.json")
    browser_path = pair.unique(snapshot, "browser-check.json")
    require(main_path.parent == browser_path.parent, "Native browser and main proofs have different owners")
    main_proof = browser.strict_json(main_path.read_bytes())
    browser_proof = browser.strict_json(browser_path.read_bytes())
    fixture = source / "rust/fixtures/neon-etude.mid"
    pair.binding(main_proof, browser_proof, value, pin, digest(fixture.read_bytes()))
    browser_result = browser.verify_native_receipt(main_proof, main_path.parent)
    stock_path = pair.unique(snapshot, "portable-stock.json")
    profile_path = pair.unique(snapshot, "profile-corpus.json")
    stock = browser.strict_json(stock_path.read_bytes())
    profile = browser.strict_json(profile_path.read_bytes())
    pair.stock_check(stock, pin)
    require(profile["schema"] == "pianino.profile-corpus-proof.v1" and profile["commit"] == args.commit
            and profile["passed"] is True and profile["songs"] == profile["repeated"] == 128
            and profile["source_archive_sha256"] == stock["source_sha256"]
            and profile["source_bytes"] == stock["imported_bytes"]
            and profile["source_unchanged"] is True and profile["readback_without_source"] is True
            and profile["synthetic_profile"] is True, "Stock migration receipt binding differs")
    kit_path = snapshot / "Pianino_Studio_3.18.7_Stock_Import.zip"
    require(file_hash(kit_path) == stock["kit_sha256"], "Stock importer kit hash differs")
    with zipfile.ZipFile(kit_path) as kit:
        require(kit.namelist() == ["Import-PianinoStock.ps1", "README_RU.txt"] and kit.testzip() is None,
                "Stock kit inventory differs")
    stock_result = {key: stock[key] for key in ("source_sha256", "portable_sha256", "kit_sha256", "formats",
                    "checked_zip", "checked_folder", "checked_rust_folder", "overwrite_refused", "tamper_refused",
                    "music_redistributed", "physical_playback_verified", "release_accepted")}
    binding_result = dict(pin=pin, browser=browser_result, stock=stock_result, stock_receipt_only=True,
                          source_bytes=profile["source_bytes"], source_unchanged=True,
                          readback_without_source=True, profile_is_synthetic=True,
                          receipt_sha256={"main": file_hash(main_path), "browser": file_hash(browser_path),
                                          "stock": file_hash(stock_path), "profile": file_hash(profile_path)},
                          new_native_execution=False, production_acceptance=False)
    write(evidence / "binding-readback.json", binding_result)
    stage("browser_stock", native_snapshots=browser_result["native_snapshots"], stock_receipt_count=128)

    exe = snapshot / "bin/pianino-neon.exe"
    require(file_hash(exe) == pin["exe"], "Retained native EXE differs from tested Portable")
    inputs = evidence / "readback-inputs"
    inputs.mkdir(exist_ok=True)
    bank = inputs / "bank.bin"
    if bank.exists():
        require(bank.read_bytes() == value.files["bank.bin"], "Existing readback bank differs")
    else:
        bank.write_bytes(value.files["bank.bin"])
    scale_result = text_scale.verify(snapshot / "window/text-scale", exe, bank, args.commit, require_main_window=True)
    scales = {key: ruler(val["ruler"]) for key, val in scale_result["glyph_measurements"].items() if "ruler" in val}
    require(set(scales) == {"studio_100", "studio_110", "studio_125"}, "Main-window ruler scale coverage differs")
    scale_compact = {key: val for key, val in scale_result.items() if key != "glyph_measurements"}
    scale_compact.update(rulers=scales, bank_input_origin="Exact bank.bin member of the same verified Portable; materialized outside artifact snapshot",
                         measured_action_counts={key: len(val["actions"]) for key, val in scale_result["glyph_measurements"].items()})
    write(evidence / "text-scale-readback.json", scale_compact)
    stage("text_scale", main_window_bound=True, frames=scale_result["frames"],
          rulers={key: dict(labels=val["label_count"], interval=val["interval_seconds"], min_gap=val["observed_minimum_gap"]) for key, val in scales.items()})

    producer_visual = browser.strict_json((snapshot / "neon-menu-inventory.json").read_bytes())
    visual_result = visual.inventory(snapshot, args.commit)
    visual_result["source_inventory"] = visual.source_inventory(source)
    require(visual_result == producer_visual, "Independent visual/source inventory differs from producer")
    require(visual_result["captured_frames"] == 570 and visual_result["required_frames"] == 104
            and len(visual_result["groups"]) == 19, "Final M0 frame coverage differs")
    raster_rows, modes, raw_pixels = [], Counter(), 0
    for name, pin_row in sorted(visual_result["frames"].items()):
        with Image.open(snapshot / name) as image:
            image.load()
            require(image.format == "PNG" and image.size == (pin_row["width"], pin_row["height"])
                    and image.mode in ("RGB", "RGBA"), "Unexpected decoded raster: " + name)
            pixels = image.tobytes()
            channels = 3 if image.mode == "RGB" else 4
            require(len(pixels) == image.width * image.height * channels, "Incomplete raster decode")
            raster_rows.append(dict(path=name, width=image.width, height=image.height,
                                    mode=image.mode, pixel_sha256=digest(pixels)))
            modes[image.mode] += 1
            raw_pixels += image.width * image.height
    raster_raw = json.dumps(raster_rows, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()
    frames_result = dict(captured_frames=len(raster_rows), required_frames=visual_result["required_frames"],
                         groups=len(visual_result["groups"]), all_png_rasters_decoded=True,
                         decoder="Pillow " + pillow_version, png_modes=dict(modes), raw_pixels=raw_pixels,
                         raster_inventory_sha256=digest(raster_raw),
                         raster_manifest_format="UTF-8 compact sorted-key JSON of sorted path/width/height/mode/pixel_sha256 rows",
                         producer_inventory_equal=True, source_inventory_equal=True,
                         product=visual_result["product"], manual_visual_acceptance=False, physical_dpi=False)
    write(evidence / "raster-manifest.json", raster_rows)
    write(evidence / "frames-readback.json", frames_result)
    stage("rasters", decoded=len(raster_rows), required=104, groups=19)

    prior_raw = args.prior_review.read_bytes()
    prior = json.loads(prior_raw)
    require(prior["schema"] == "pianino.manual-selected-frames-review.v1" and 1 <= len(prior["frames"]) <= 64,
            "Unexpected prior selected-frame review")
    selected = []
    for row in prior["frames"]:
        require(row["path"] in visual_result["frames"], "Prior selected frame is absent from current artifact")
        current_hash = visual_result["frames"][row["path"]]["sha256"]
        selected.append(dict(path=row["path"], prior_sha256=row["sha256"], current_sha256=current_hash,
                             byte_identical=current_hash == row["sha256"],
                             prior_observation_applicable=current_hash == row["sha256"]))
    prior_result = dict(prior_commit=prior["source_commit"], prior_artifact_id=prior["artifact_id"],
                        prior_review_sha256=digest(prior_raw), prior_review_frames=len(prior["frames"]), frames=selected,
                        byte_identical_frames=sum(row["byte_identical"] for row in selected),
                        scope="Only exact byte-identical PNGs inherit the narrow prior visual observation. No new manual visual review or general UI acceptance is claimed.",
                        new_manual_review=False, full_visual_acceptance=False)
    (evidence / "prior-selected-review-input.json").write_bytes(prior_raw)
    write(evidence / "selected-frame-identity.json", prior_result)

    names = set(portable.sources()) | set(text_scale.sources()) | {"rust/fixtures/neon-etude.mid", ".github/workflows/pianino-rust3187-reference.yml"}
    names.update(row["path"] for row in visual_result["source_inventory"]["sources"])
    for module in list(sys.modules.values()):
        raw_path = getattr(module, "__file__", None)
        if raw_path:
            path = Path(raw_path).resolve()
            if path.is_relative_to(source):
                names.add(path.relative_to(source).as_posix())
    source_pins = git_source_pins(source, args.commit, names)
    source_fingerprint = digest(json.dumps(source_pins, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode())
    write(evidence / "source-closure.json", dict(commit=args.commit, tree=tree, files=source_pins,
                                               sorted_manifest_sha256=source_fingerprint))
    after = files(snapshot)
    require(after == before and file_hash(args.archive) == archive_hash, "Readback modified retained artifact bytes")
    require(file_hash(bank) == digest(value.files["bank.bin"]), "Readback bank changed")
    source_after = git_source_pins(source, args.commit, names)
    require(source_after == source_pins, "Exact reader sources changed during readback")
    result = dict(schema="pianino.exact-m0-independent-readback.v1", passed=True, commit=args.commit, tree=tree,
        workflow={key: run[key] for key in ("id", "name", "status", "conclusion", "run_number")},
        producer_job=dict(id=producer["id"], name=producer["name"], status=producer["status"],
                          conclusion=producer["conclusion"], steps=producer["steps"],
                          log_bytes=len(log), log_sha256=digest(log), log_exact_returned_text=True),
        workflow_jobs=[{key: job[key] for key in ("id", "name", "status", "conclusion")} for job in jobs],
        artifact=dict(id=metadata["id"], name=metadata["name"], bytes=args.archive.stat().st_size,
                      sha256=archive_hash, workflow_head_sha=args.commit, zip_crc_pass=True,
                      extracted_files=len(before), extracted_bytes=sum(row["bytes"] for row in before.values())),
        immutable_snapshot=dict(before_files_sha256=fingerprint(before), after_files_sha256=fingerprint(after),
                                original_archive_unchanged=True, extracted_file_bytes_unchanged=True,
                                missing_snapshot_data_reconstructed=False),
        source_closure=dict(exact_checkout=True, files=len(source_pins), sorted_manifest_sha256=source_fingerprint,
                            all_reader_source_bytes_match_git=True, source_bytes_unchanged=True,
                            source_manifest_file="source-closure.json", source_manifest_sha256=file_hash(evidence / "source-closure.json")),
        portable=portable_result, binding=binding_result, text_scale=scale_compact,
        frames=frames_result, prior_selected_frame_identity=prior_result,
        reader=dict(file=Path(__file__).name, sha256=file_hash(Path(__file__))),
        evidence_files=[dict(file=name, sha256=file_hash(evidence / name)) for name in
                        ("extraction.json", "portable-readback.json", "binding-readback.json", "text-scale-readback.json",
                         "frames-readback.json", "raster-manifest.json", "selected-frame-identity.json", "prior-selected-review-input.json", "source-closure.json")],
        scope=dict(new_native_execution=False, private_corpus_repeated=False, original_stock_archive_opened=False,
                   stock_receipt_only=True, new_manual_visual_acceptance=False, live_provider_accepted=False,
                   physical_input_accepted=False, physical_audio_accepted=False, physical_dpi_accepted=False,
                   full_specification_accepted=False, release_accepted=False, production_edits=False,
                   publication_scope="Local sanitized readback evidence only; no release publication"))
    write(evidence / "aggregate.json", result)
    stage("complete", aggregate_sha256=file_hash(evidence / "aggregate.json"),
          aggregate_bytes=(evidence / "aggregate.json").stat().st_size,
          selected_frame_byte_identity=prior_result["byte_identical_frames"])


if __name__ == "__main__":
    main()
