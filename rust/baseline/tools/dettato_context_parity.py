"""Source-bound, read-only comparison before Dettato's track/MIDI writer.

The reference observer calls the pinned upstream functions with their original
arguments and returns their original results. It neither reruns a model nor
changes a label. Hash equality is an exact observation, not a numeric tolerance
or permission to replace the full-composition program gate.
"""
from collections import Counter
from contextlib import ExitStack, contextmanager
from hashlib import sha256
import importlib
import inspect
import json
import math
from pathlib import Path
import re
import struct


SCHEMA = "pianino-dettato-context-parity-v1"
INPUT = "source-pcm-f32le-v1"
DECODE = "grouper-pre-writer-v1"
MAX_ROWS = 4096
SHA = re.compile(r"[0-9a-f]{64}")
HASHES = ("notes_sha256", "meta_sha256", "probs_sha256", "embeddings_sha256", "hidden_sha256")
ONSET = .05
# Signature defaults of the pinned upstream decoder; validation only.
DECODE_DEFAULTS = dict(tau=.1, tau2=.4, lam=.5, min_notes=30, refine=2,
                       alpha=.5, ec=True, merge=True, absorb=.3, absorb_frac=.25)


def observer_source_identity():
    return sha256(Path(__file__).read_bytes()).hexdigest()


def require(value, message):
    if not value:
        raise ValueError(message)


def _number(value):
    return type(value) in (int, float) and math.isfinite(value)


def _sha(value):
    return type(value) is str and SHA.fullmatch(value) is not None


def note_identity(notes):
    """The native Row's first four IEEE f32 fields, in row order."""
    try:
        raw = b"".join(struct.pack("<4f", *row) for row in notes)
    except (TypeError, ValueError, OverflowError, struct.error) as exc:
        raise ValueError("Invalid context note encoding") from exc
    return sha256(raw).hexdigest()


@contextmanager
def patched_attribute(owner, name, value):
    """Restore both an existing field and an inherited method on every exit."""
    existed = name in vars(owner)
    original = getattr(owner, name)
    setattr(owner, name, value)
    try:
        yield
    finally:
        if existed:
            setattr(owner, name, original)
        else:
            delattr(owner, name)


def observed_reference(model, samples, rate, geometry):
    """One original transcribe call plus bounded observers; no source patch."""
    import numpy as np

    core = importlib.import_module("dettato.grouper.core")
    decoder = importlib.import_module("dettato.grouper.decode")
    instruments = importlib.import_module("dettato.grouper.instruments")
    grouper = model.grouper
    original_predict, original_group = grouper.predict, grouper.group
    original_decode, original_logits = core.decode, decoder.track_logits
    original_tracklet = decoder.group_tracklet
    params_before = dict(grouper.params)
    state = dict(group=0, predict=0, decode=0, naming=[], components=[], members=[])

    def array_sha(value, dtype):
        array = np.asarray(value, dtype=dtype)
        require(np.isfinite(array).all(), "Non-finite upstream context array")
        return sha256(array.tobytes(order="C")).hexdigest()

    pcm = np.asarray(samples, dtype="<f4")
    require(pcm.ndim == 1 and len(pcm) == geometry["context"][1]-geometry["context"][0]
            and 0 < len(pcm) <= 24*rate, "Wrong upstream context input")
    input_row = dict(instrument_context_input=INPUT, rate=rate,
                     core=geometry["core"], context=geometry["context"],
                     frames=len(pcm), pcm_sha256=array_sha(pcm, "<f4"))

    def predictions(value):
        require(value["h"] is not None, "Missing upstream context hidden rows")
        return dict(probs_sha256=array_sha(value["probs"], "<f4"),
                    embeddings_sha256=array_sha(value["emb"], "<f4"),
                    hidden_sha256=array_sha(value["h"], "<f2"))

    def predict(song):
        state["predict"] += 1
        require(state["predict"] == 1 and 0 < len(song.meta) <= MAX_ROWS,
                "Repeated or unbounded upstream context prediction")
        meta_hash = array_sha(song.meta, "<f4")
        result = original_predict(song)
        require(array_sha(song.meta, "<f4") == meta_hash, "Upstream prediction changed note inputs")
        notes = np.asarray(song.meta[:, :4], np.float64).tolist()
        state["prediction"] = result
        state["snapshot"] = dict(instrument_context_decode=DECODE, rows=len(notes),
            ratio=state["ratio"], notes=notes, notes_sha256=array_sha(song.meta[:, :4], "<f4"),
            meta_sha256=meta_hash, **predictions(result),
            dimensions=[int(result["probs"].shape[1]), int(result["h"].shape[1]),
                        int(result["emb"].shape[1])])
        return result

    def top_two(log):
        require(len(log) == len(instruments.PROGRAM) and np.isfinite(log).all(),
                "Invalid upstream naming posterior")
        order = sorted(range(len(log)), key=lambda i: (-float(log[i]), i))[:2]
        mass = np.exp(log-float(log[order[0]]))
        mass /= mass.sum()
        return [[int(instruments.PROGRAM[i]), float(mass[i])] for i in order]

    def decode(pred, notes, head, **params):
        state["decode"] += 1
        require(state["decode"] == 1 and pred is state.get("prediction"),
                "Upstream decode is not bound to its actual prediction")
        bound = inspect.signature(original_decode).bind(pred, notes, head, **params)
        bound.apply_defaults()
        config = {k: bound.arguments[k] for k in
                  ("tau", "tau2", "lam", "min_notes", "refine", "alpha", "ec", "merge", "absorb", "absorb_frac")}
        require(head is not None and 0 < config["alpha"] <= 1,
                "Context comparison needs the original learned track head")
        expected_notes = np.asarray(state["snapshot"]["notes"], np.float64)[:, :3]
        require(np.array_equal(np.stack(notes, 1), expected_notes),
                "Upstream decode changed Grouper note coordinates")

        def logits(ids, actual_pred, actual_notes, actual_head, alpha):
            require(actual_pred is pred and actual_notes is notes and actual_head is head
                    and alpha == config["alpha"], "Unbound upstream naming invocation")
            result = original_logits(ids, actual_pred, actual_notes, actual_head, alpha)
            # Pure decoder arithmetic, using the already computed predictions.
            # These two extra summaries never run a network or replace result.
            note = original_logits(ids, actual_pred, actual_notes, actual_head, 0.)
            track = original_logits(ids, actual_pred, actual_notes, actual_head, 1.)
            require(np.array_equal(result, alpha*track+(1-alpha)*note),
                    "Observed upstream blended posterior differs")
            raw = int(np.argmax(result))
            mass = np.exp(result-result.max())
            credit = int(np.argmax(instruments.CREDIT @ (mass/mass.sum())))
            chosen = credit if config["ec"] else raw
            state["members"].append([int(i) for i in ids])
            state["naming"].append(dict(notes=len(ids), chosen=int(instruments.PROGRAM[chosen]),
                argmax=int(instruments.PROGRAM[raw]), expected_credit=int(instruments.PROGRAM[credit])))
            state["components"].append(dict(notes=len(ids), note=top_two(note),
                head=top_two(track), blended=top_two(result)))
            return result

        def tracklet(actual_pred, on, tau1, tau2, lam):
            require("tracklet" not in state and actual_pred is pred
                    and np.array_equal(on, notes[0])
                    and (tau1,tau2,lam)==(config["tau"],config["tau2"],config["lam"]),
                    "Unbound upstream tracklet invocation")
            value=original_tracklet(actual_pred,on,tau1,tau2,lam)
            require(value.shape==(state["snapshot"]["rows"],)
                    and np.issubdtype(value.dtype,np.integer) and np.all(value>=-1),
                    "Invalid original tracklet labels")
            state["tracklet"]=value.astype(np.int64).tolist()
            return value

        with ExitStack() as stack:
            stack.enter_context(patched_attribute(decoder,"track_logits",logits))
            stack.enter_context(patched_attribute(decoder,"group_tracklet",tracklet))
            result = original_decode(pred, notes, head, **params)
        require("tracklet" in state,"Missing actual upstream tracklet labels")
        verify_membership(state["snapshot"]["rows"],state["members"],state["tracklet"])
        state["snapshot"]["upstream_tracklet_labels"]=state["tracklet"]
        require(predictions(pred) == {k: state["snapshot"][k] for k in
                                     ("probs_sha256", "embeddings_sha256", "hidden_sha256")},
                "Upstream decoder changed prediction arrays")
        actual = sorted((int(instruments.PROGRAM[k]), tuple(int(i) for i in ids)) for k, ids in result)
        if config["merge"]:
            expected = {}
            for group, ids in zip(state["naming"], state["members"]):
                expected.setdefault(group["chosen"], []).extend(ids)
            expected = sorted((k, tuple(sorted(ids))) for k, ids in expected.items())
        else:
            expected = sorted((g["chosen"], tuple(sorted(ids)))
                              for g, ids in zip(state["naming"], state["members"]))
        require(actual == expected, "Observed names do not reproduce original upstream decode output")
        state["snapshot"]["pre_merge_members"] = state["members"]
        state["params"] = config
        return result

    def group(audio, notes, transcriber, tuning=None, run=None):
        state["group"] += 1
        require(state["group"] == 1 and tuning is not None and run is not None,
                "Context observer requires the original shared transcriber pass")
        state["ratio"] = float(tuning[3])
        result = original_group(audio, notes, transcriber, tuning=tuning, run=run)
        require(result[1]["retune_ratio"] == state["ratio"], "Upstream tuning ratio changed")
        state["group_info"] = result[1]
        return result

    with ExitStack() as stack:
        stack.enter_context(patched_attribute(grouper, "predict", predict))
        stack.enter_context(patched_attribute(grouper, "group", group))
        stack.enter_context(patched_attribute(core, "decode", decode))
        output = model.transcribe(samples, rate=rate)
    require(grouper.params == params_before and array_sha(samples, "<f4") == input_row["pcm_sha256"],
            "Reference observer changed parameters or source PCM")
    require(state["group"] == 1 and state["predict"] == state["decode"]
            == int(state["group_info"]["notes_in"] > 0), "Incomplete upstream context observation")
    snapshot = state.get("snapshot")
    naming = components = None
    if snapshot is not None:
        naming = dict(instrument_naming="pre-merge-v1", rows=snapshot["rows"],
                      merge=state["params"]["merge"], groups=state["naming"])
        components = dict(instrument_components="posterior-top2-v1", rows=snapshot["rows"],
                          alpha=state["params"]["alpha"], groups=state["components"])
        validate_decoder(snapshot, naming, components, upstream=True)
    return output, dict(input=input_row, decoder=snapshot, naming=naming, components=components,
        params=state.get("params"), pinned_params=params_before, group_info=state["group_info"],
        observer_calls={k: state[k] for k in ("group", "predict", "decode")},
        output_groups_verified=True, prediction_arrays_unchanged=True,
        additional_model_inference=False, parameters_changed=False)


def verify_membership(count,members,tracklet=None):
    """Native owns all rows; upstream may discard exactly original -1 rows."""
    require(type(members) is list and len(members)<=count
            and all(type(ids) is list and ids and all(type(i) is int and 0<=i<count for i in ids)
                    and ids==sorted(set(ids)) for ids in members),"Invalid group members")
    if tracklet is None:
        expected=list(range(count))
    else:
        require(type(tracklet) is list and len(tracklet)==count
                and all(type(x) is int and -1<=x<=count*MAX_ROWS for x in tracklet),
                "Invalid observed original tracklet labels")
        expected=[i for i,x in enumerate(tracklet) if x>=0]
    require(sorted(i for ids in members for i in ids)==expected,
            "Pre-merge membership differs from original assigned rows")
    return [i for i in range(count) if tracklet is not None and tracklet[i]==-1]


def validate_decoder(row, naming, components, upstream=False):
    fields={"instrument_context_decode","rows","ratio","notes",*HASHES,"dimensions","pre_merge_members"}
    require(type(row) is dict and (set(row)==fields or
            upstream and set(row)==fields|{"upstream_tracklet_labels"})
            and row["instrument_context_decode"] == DECODE,
            "Invalid pre-writer context envelope")
    count = row["rows"]
    require(type(count) is int and 1 <= count <= MAX_ROWS and _number(row["ratio"])
            and 0 < row["ratio"] <= 4 and type(row["notes"]) is list and len(row["notes"]) == count
            and all(_sha(row[k]) for k in HASHES), "Invalid context rows or identities")
    for note in row["notes"]:
        require(type(note) is list and len(note) == 4 and all(_number(x) for x in note)
                and -1 <= note[0] < note[1] <= 1801 and note[2] == int(note[2])
                and 0 <= note[2] <= 127 and note[3] in (0, 1), "Invalid context note")
    require(note_identity(row["notes"]) == row["notes_sha256"], "Context note identity differs")
    dimensions = row["dimensions"]
    require(type(dimensions) is list and len(dimensions) == 3 and dimensions[0] == 73
            and all(type(x) is int and 1 <= x <= 4096 for x in dimensions), "Invalid prediction dimensions")
    members = row["pre_merge_members"]
    verify_membership(count,members,row.get("upstream_tracklet_labels"))
    require(type(naming) is dict and naming.get("instrument_naming") == "pre-merge-v1"
            and type(naming.get("rows")) is int and naming["rows"] == count and type(naming.get("merge")) is bool
            and type(naming.get("groups")) is list and len(naming["groups"]) == len(members)
            and type(components) is dict and components.get("instrument_components") == "posterior-top2-v1"
            and type(components.get("rows")) is int and components["rows"] == count and _number(components.get("alpha"))
            and 0 <= components["alpha"] <= 1 and type(components.get("groups")) is list
            and len(components["groups"]) == len(members), "Missing context naming evidence")
    for ids, label, component in zip(members, naming["groups"], components["groups"]):
        require(type(label) is dict and set(label) == {"notes", "chosen", "argmax", "expected_credit"}
                and type(label["notes"]) is int and label["notes"] == len(ids)
                and all(type(label[k]) is int and 0 <= label[k] <= 127
                        for k in ("chosen", "argmax", "expected_credit"))
                and type(component) is dict and set(component) == {"notes", "note", "head", "blended"}
                and type(component["notes"]) is int and component["notes"] == len(ids), "Context naming group mismatch")
        for key in ("note", "head", "blended"):
            top = component[key]
            require(type(top) is list and len(top) == 2 and all(type(v) is list and len(v) == 2
                and type(v[0]) is int and 0 <= v[0] <= 127 and _number(v[1]) and 0 <= v[1] <= 1 for v in top)
                and top[0][0] != top[1][0] and top[0][1] >= top[1][1]
                and top[0][1]+top[1][1] <= 1+1e-12, "Invalid context posterior summary")
        require(component["blended"][0][0] == label["argmax"], "Context raw label differs from posterior")
    return row


def _pair_rows(a, b):
    """Mutually unique pitch/onset matches; ambiguity never proves a label error."""
    candidates, reverse = [], Counter()
    for x in a["notes"]:
        count, only = 0, None
        for j, y in enumerate(b["notes"]):
            if int(x[2]) == int(y[2]) and abs(x[0]*a["ratio"]-y[0]*b["ratio"]) <= ONSET:
                count, only = count+1, j
                reverse[j] += 1
        candidates.append(only if count == 1 else None)
    return [(i, j) for i, j in enumerate(candidates) if j is not None and reverse[j] == 1]


def paired_partition_summary(native, upstream, native_naming, upstream_naming, pairs):
    """Contingency on mutually unique notes, without requiring a full pairing.

    Count only observed pairs. A missing/ambiguous row is never classified as
    a merge, split or wrong program. Full partition/naming gates stay separate.
    """
    def owner(decoder):
        result = {}
        for group, members in enumerate(decoder["pre_merge_members"]):
            for note in members:
                require(note not in result, "Duplicate partition membership")
                result[note] = group
        require(len(result)==decoder["rows"]-sum(x==-1 for x in decoder.get("upstream_tracklet_labels",[])),
                "Incomplete partition membership")
        return result

    a, b = owner(native), owner(upstream)
    require(len({i for i, _ in pairs}) == len(pairs) == len({j for _, j in pairs}),
            "Paired subset is not one-to-one")
    counts = Counter((a[i], b[j]) for i, j in pairs)
    left, right, confusion = Counter(), Counter(), Counter()
    same_name = 0
    for (i, j), n in sorted(counts.items()):
        left[i] += n
        right[j] += n
        x = native_naming["groups"][i]["chosen"]
        y = upstream_naming["groups"][j]["chosen"]
        confusion[x, y] += n
        if x == y:
            same_name += n

    def combinations(n):
        return n * (n - 1) // 2

    both = sum(combinations(n) for n in counts.values())
    native_same = sum(combinations(n) for n in left.values())
    upstream_same = sum(combinations(n) for n in right.values())
    total = combinations(len(pairs))
    merged = native_same - both
    split = upstream_same - both
    neither = total - both - merged - split
    require(min(both, merged, split, neither) >= 0, "Partition pair accounting differs")
    return dict(
        matched_rows=len(pairs), possible_pairs=total,
        same_group_both=both, native_merged_pairs=merged, native_split_pairs=split,
        different_group_both=neither,
        partition_agreement=(both + neither) / total if total else None,
        native_groups_observed=len(left), upstream_groups_observed=len(right),
        native_unmatched_rows=native["rows"]-len(pairs),
        upstream_unmatched_rows=upstream["rows"]-len(pairs),
        chosen_program_equal_rows=same_name,
        chosen_program_agreement=same_name / len(pairs) if pairs else None,
        program_confusion=[dict(native=x, upstream=y, rows=n)
                           for (x, y), n in sorted(confusion.items())],
        group_intersections=[dict(native_group=i, upstream_group=j, rows=n)
                             for (i, j), n in sorted(counts.items())],
        full_pairing=len(pairs)==native["rows"]==upstream["rows"],
        observed_subset_only=True, annotation_truth_verified=False)


def compare_decoders(native, upstream, native_naming, upstream_naming, native_components, upstream_components):
    validate_decoder(native, native_naming, native_components)
    validate_decoder(upstream, upstream_naming, upstream_components, upstream=True)
    require(native_naming["merge"] == upstream_naming["merge"]
            and native_components["alpha"] == upstream_components["alpha"],
            "Context naming parameters differ")
    input_pairs = _pair_rows(native, upstream)
    unassigned=set(verify_membership(upstream["rows"],upstream["pre_merge_members"],
                                     upstream.get("upstream_tracklet_labels")))
    pairs=[(i,j) for i,j in input_pairs if j not in unassigned]
    complete = len(pairs) == native["rows"] == upstream["rows"]
    mapping = dict(pairs)
    groups = []
    partition_equal = naming_equal = None
    if complete:
        indexed = {tuple(ids): (label, component) for ids, label, component in zip(
            upstream["pre_merge_members"], upstream_naming["groups"], upstream_components["groups"])}
        partition_equal = set(indexed) == {tuple(sorted(mapping[i] for i in ids))
                                          for ids in native["pre_merge_members"]}
        if partition_equal:
            for ids, label, component in zip(native["pre_merge_members"], native_naming["groups"], native_components["groups"]):
                mapped = tuple(sorted(mapping[i] for i in ids))
                other_label, other_component = indexed[mapped]
                groups.append(dict(native_members=ids, upstream_members=list(mapped),
                    native_naming=label, upstream_naming=other_label,
                    native_components=component, upstream_components=other_component,
                    chosen_program_equal=label["chosen"] == other_label["chosen"],
                    component_top1_equal={k: component[k][0][0] == other_component[k][0][0]
                                          for k in ("note", "head", "blended")}))
            naming_equal = all(g["chosen_program_equal"] for g in groups)
    hashes = {k.removesuffix("_sha256"): native[k] == upstream[k] for k in HASHES}
    first = ("tuning_ratio" if native["ratio"] != upstream["ratio"] else
             "grouper_input_notes" if not hashes["notes"] else
             "grouper_input_features" if not hashes["meta"] else
             "grouper_predictions" if not all(hashes[k] for k in ("probs", "embeddings", "hidden")) else
             "pre_merge_partition" if partition_equal is False else
             "pre_merge_naming" if naming_equal is False else "none_observed")
    return dict(native_rows=native["rows"], upstream_rows=upstream["rows"],
        mutually_unique_rows=len(input_pairs),
        input_note_pairing_complete=len(input_pairs)==native["rows"]==upstream["rows"],
        assigned_note_pairing_complete=complete,
        upstream_unassigned_rows=sorted(unassigned),
        mutually_unique_but_upstream_unassigned=[dict(native=i,upstream=j) for i,j in input_pairs if j in unassigned],
        input_note_bits_equal=hashes["notes"], array_bits_equal=hashes,
        tuning_ratio_equal=native["ratio"] == upstream["ratio"],
        native_tuning_ratio=native["ratio"], upstream_tuning_ratio=upstream["ratio"],
        maximum_matched_onset_difference_ms=max((1000*abs(native["notes"][i][0]*native["ratio"]
            -upstream["notes"][j][0]*upstream["ratio"]) for i, j in pairs), default=None),
        maximum_matched_offset_difference_ms=max((1000*abs(native["notes"][i][1]*native["ratio"]
            -upstream["notes"][j][1]*upstream["ratio"]) for i, j in pairs), default=None),
        matched_slot_differences=sum(native["notes"][i][3] != upstream["notes"][j][3] for i, j in pairs),
        pre_merge_partition_equal=partition_equal, pre_merge_programs_equal=naming_equal,
        paired_subset=paired_partition_summary(native, upstream, native_naming, upstream_naming, pairs),
        first_observed_bit_difference=first, groups=groups,
        unmatched_or_ambiguous_native=[i for i in range(native["rows"]) if i not in dict(input_pairs)],
        unmatched_or_ambiguous_upstream=[j for j in range(upstream["rows"]) if j not in {j for _,j in input_pairs}],
        numeric_cause_proved=False, automatic_program_relabeling=False)


def compare_context_reference(lines, diagnostic, study, reference, source_sha, frames, rate,
                              upstream_commit, host_sha, expected_params):
    require(reference.get("source_commit") == upstream_commit and reference.get("input_sha256") == source_sha
            and reference.get("frames") == frames and reference.get("rate") == rate
            and reference.get("grouper_observer") == SCHEMA
            and reference.get("grouper_observer_sha256") == observer_source_identity()
            and _sha(source_sha) and _sha(host_sha),
            "Wrong source-bound context reference")
    require(type(rate) is int and 8000 <= rate <= 192000 and type(frames) is int
            and 16*rate < frames <= 128*rate, "Invalid context comparison clock")
    geometry = [dict(segment_info=i+1, core=[start, min(start+16*rate, frames)],
                     context=[max(0, start-4*rate), min(start+20*rate, frames)])
                for i, start in enumerate(range(0, frames, 16*rate))]
    require(type(reference.get("contexts")) is list and len(reference["contexts"]) == len(geometry)
            == len(diagnostic["segment_receipts"]), "Invalid context comparison geometry")
    require(type(study) is dict and all(type(study.get(k)) is list for k in
            ("pre_merge_naming", "posterior_components", "partition_stage_counts"))
            and len(study["pre_merge_naming"]) == len(study["posterior_components"])
            == len(study["partition_stage_counts"]), "Incomplete native naming context batches")
    native = []
    for line in lines:
        if not line.startswith("{"):
            continue
        row = json.loads(line)
        if "instrument_context_input" in row:
            native.append(dict(input=row, decoder=None))
        elif "instrument_context_decode" in row:
            require(native and native[-1]["decoder"] is None, "Duplicate or unowned native decoder trace")
            native[-1]["decoder"] = row
    require(len(native) == len(geometry), "Incomplete native source context trace")
    rows, nonempty = [], 0
    for actual, wanted, ref, info in zip(native, geometry, reference["contexts"], diagnostic["segment_receipts"]):
        require(type(ref) is dict and type(info) is dict
                and type(ref.get("segment_info")) is int and type(info.get("segment_info")) is int
                and all(type(row.get(k)) is list and len(row[k]) == 2
                        and all(type(x) is int for x in row[k])
                        for row in (ref, info) for k in ("core", "context"))
                and type(info.get("repaired")) is int and 0 <= info["repaired"] <= MAX_ROWS
                and all(ref.get(k) == v and info.get(k) == v for k, v in wanted.items()),
                "Native/upstream context ownership differs")
        observed = ref.get("grouper")
        require(type(observed) is dict and observed.get("output_groups_verified") is True
                and observed.get("prediction_arrays_unchanged") is True
                and observed.get("additional_model_inference") is False
                and observed.get("parameters_changed") is False, "Missing read-only upstream observer")
        require(json.dumps(observed.get("pinned_params"), sort_keys=True, allow_nan=False)
                == json.dumps(expected_params, sort_keys=True, allow_nan=False),
                "Upstream context parameters differ from verified pinned config")
        reference_decoder = observed.get("decoder")
        calls, group_info = observed.get("observer_calls"), observed.get("group_info")
        require(type(calls) is dict and all(type(x) is int for x in calls.values())
                and calls == dict(group=1, predict=int(reference_decoder is not None),
                decode=int(reference_decoder is not None)), "Repeated or incomplete reference model observation")
        require(type(group_info) is dict and type(group_info.get("notes_in")) is int
                and group_info["notes_in"] == (0 if reference_decoder is None else reference_decoder.get("rows")),
                "Upstream decoder observation differs from actual group input count")
        if reference_decoder is not None:
            validate_decoder(reference_decoder, observed.get("naming"), observed.get("components"), upstream=True)
            require(json.dumps(observed.get("params"), sort_keys=True, allow_nan=False)
                    == json.dumps(dict(DECODE_DEFAULTS, **expected_params), sort_keys=True, allow_nan=False),
                    "Effective context decoder parameters differ from pinned source/config")
            require(_number(group_info.get("retune_ratio"))
                    and group_info["retune_ratio"] == reference_decoder["ratio"],
                    "Observed context tuning ratio differs from upstream group result")
        for value in (actual["input"], observed.get("input")):
            require(type(value) is dict and set(value) == {"instrument_context_input", "rate", "core", "context", "frames", "pcm_sha256"}
                    and value["instrument_context_input"] == INPUT and type(value["rate"]) is int
                    and all(type(value[k]) is list and len(value[k]) == 2
                            and all(type(x) is int for x in value[k]) for k in ("core", "context"))
                    and value["rate"] == rate and value["core"] == wanted["core"]
                    and value["context"] == wanted["context"] and type(value["frames"]) is int
                    and value["frames"] == wanted["context"][1]-wanted["context"][0]
                    and _sha(value["pcm_sha256"]), "Invalid actual context PCM binding")
        require(actual["input"] == observed["input"], "Native/upstream source PCM bytes differ")
        row = dict(**wanted, source_pcm_sha256=actual["input"]["pcm_sha256"], source_pcm_exact=True)
        if info["repaired"] == 0:
            require(actual["decoder"] is None, "Unexpected native empty-context decoder")
            row.update(native_rows=0, upstream_rows=0 if observed["decoder"] is None else observed["decoder"]["rows"],
                       pre_merge_programs_equal=observed["decoder"] is None, groups=[])
        else:
            require(actual["decoder"] is not None and actual["decoder"]["rows"] == info["repaired"],
                    "Missing native pre-writer rows")
            require(nonempty < len(study["pre_merge_naming"]), "Missing native naming context batch")
            naming, components = study["pre_merge_naming"][nonempty], study["posterior_components"][nonempty]
            validate_decoder(actual["decoder"], naming, components)
            if reference_decoder is not None:
                params, partition = observed.get("params"), study["partition_stage_counts"][nonempty]
                require(type(params) is dict and type(params.get("min_notes")) is int
                        and params["min_notes"] == partition["min_notes"]
                        and partition["probe"] is False and partition["global_probe"] is False,
                        "Context comparison changed ordinary partition parameters")
            nonempty += 1
            if observed["decoder"] is None:
                row.update(native_rows=actual["decoder"]["rows"], upstream_rows=0,
                           pre_merge_programs_equal=False, groups=[], input_note_pairing_complete=False)
            else:
                row.update(compare_decoders(actual["decoder"], observed["decoder"], naming,
                    observed["naming"], components, observed["components"]))
        rows.append(row)
    require(nonempty == len(study["pre_merge_naming"]) == len(study["posterior_components"]),
            "Unbound native naming context")
    return dict(schema=SCHEMA, source_sha256=source_sha, native_sha256=host_sha,
        original_source_commit=upstream_commit, source_frames=frames, source_rate=rate,
        contexts=rows, same_source_pcm_every_context=True,
        native_contexts=len(rows), contexts_with_equal_pre_merge_programs=sum(
            r["pre_merge_programs_equal"] is True for r in rows),
        contexts_with_different_pre_merge_programs=sum(r["pre_merge_programs_equal"] is False for r in rows),
        contexts_with_unresolved_pre_merge_programs=sum(r["pre_merge_programs_equal"] is None for r in rows),
        full_composition_gate_unchanged=True, model_quality_accepted=False,
        automatic_program_relabeling=False, release_accepted=False)
