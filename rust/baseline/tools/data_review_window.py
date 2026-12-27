#!/usr/bin/env python3
"""U05 exact cache consent in the real window and maintenance companion.

Only this producer's isolated, non-musical cache fixtures are changed. The
producer never deletes a cache entry or rewrites a measured application result.
"""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from data_receipt import fixture_files
from data_review_receipt import (CAPTURES, DATA_METRICS, PROCESS, SCHEMA, digest,
    inventory, linked_surface, manifest_surface, source_binding, surface)
from r2_personal_assist_window import Proof as PersonalProof
from score_fragment_receipt import stale_refusal


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 240
        self.legacy = self.work / "Legacy"
        self.control = self.work / "Control"
        self.control.mkdir()
        self.initial, self.eligible = fixture_files()
        for name, raw in self.initial.items():
            path = self.legacy / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
        self.native_sentinel = self.work / "Local/PianinoStudio/NeonPreview/Music/keep.dat"
        self.native_sentinel.parent.mkdir(parents=True, exist_ok=True)
        self.native_sentinel.write_bytes(b"U05 native working profile remains protected\n")
        self.companion = self.exe.with_name("pianino-profile.exe")
        require(self.companion.is_file(), "U05 requires the adjacent actual maintenance companion")
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit),
            companion_sha256=digest(self.companion.read_bytes()), cache_inventories=[], fixture_mutations=[])
        self.retain(self.music / "music.pnlib", "library-before.pnlib")
        self.retain(self.native_sentinel, "native-before.dat")
        self.snapshot_cache("before")

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "U05 exceeds its 240-second native budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic() + 12 < self.deadline, "U05 action cannot fit native deadline")
        return super().call(label, op, **args)

    def environment(self):
        env = super().environment()
        env.update(PIANINO_DATA_LEGACY_ROOT=str(self.legacy), TEMP=str(self.control), TMP=str(self.control))
        return env

    def launch(self, label):
        require(label == PROCESS and not self.evidence["processes"], "U05 requires one ordinary process")
        super().launch(label)
        self.evidence["launch_attempts"][-1]["legacy_root"] = str(self.legacy)

    def snapshot_cache(self, stage):
        rows = inventory(self.legacy)
        self.evidence["cache_inventories"].append(dict(stage=stage, files=rows))
        for row in rows:
            (self.output / f"cache-{stage}" / row["path"]).parent.mkdir(parents=True, exist_ok=True)
            self.retain(self.legacy / row["path"], f"cache-{stage}/{row['path']}")

    def invoke(self, label, identity):
        if identity.startswith("navigation."):
            return super().invoke(label, identity)
        nodes = self.observe(label + "-before")
        node = nodes.get(identity, {})
        require(node.get("enabled") is True and node.get("offscreen") is False
                and 10000 in node.get("patterns", []), "U05 action is not currently available: " + identity)
        self.call(label, "invoke", id=identity)

    def data(self, key):
        return self.ui.message(self.hwnd, 0x8166, key)

    def observe(self, step, *, check=None, phase=None):
        nodes = super().observe(step, check=check, phase=phase)
        self.evidence["observations"][-1].update(
            data_metrics={str(key): self.data(key) for key in DATA_METRICS},
            cache_files=inventory(self.legacy))
        if self.data(40) == 2:
            self.evidence["observations"][-1]["migration_metrics"] = {str(key): self.metric(key) for key in (318, 319, 321, 323)}
        return nodes

    def state(self, step, stage, check=None):
        self.wait(lambda: self.data(2) == stage and self.data(3) == 0, step, 25)
        def ready(nodes):
            try:
                surface(nodes)
                if check is not None:
                    check(nodes)
                return True
            except ValueError:
                return False
        return self.observe(step, check=ready, phase="Ready")

    def connected(self, step, kind):
        def ready(nodes):
            try:
                linked_surface(nodes, kind)
                return True
            except ValueError:
                return False
        return self.observe(step, check=ready, phase="Ready")

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(CAPTURES[name] == row["step"] and self.size == (880, 520), "U05 capture state/size")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=row["step"], command=row["command"], process=PROCESS, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def run(self):
        self.launch(PROCESS)
        self.load_library()
        self.invoke("open-settings", "navigation.settings")
        self.observe("settings-ready", check=lambda n: "settings.data" in n)
        self.invoke("open-data", "settings.data")
        self.state("data-initial", 0)
        self.invoke("native-scope", "data.native")
        self.invoke("native-calculate", "data.primary")
        self.wait(lambda: self.data(35) == 1 and self.data(3) == 0, "native inventory", 25)
        self.state("native-readonly", 0)
        self.invoke("legacy-scope", "data.legacy")
        self.state("legacy-chosen", 0)
        self.call("select-pages", "toggle", id="data.category.pages")
        self.call("select-covers", "toggle", id="data.category.covers")
        self.invoke("calculate", "data.primary")
        self.state("review-ready", 2)
        self.invoke("show-manifest", "data.contents")
        self.state("manifest-ready", 2, lambda n: manifest_surface(n, self.initial, self.eligible))
        self.shot("data-manifest-880x520.png")
        self.invoke("begin-confirmation", "data.primary")
        self.state("confirmation-first", 3, lambda n: manifest_surface(n, self.initial, self.eligible, confirm=True))
        self.call("keep-confirmation", "keep", id="data.confirm", key="old-data-confirm")
        self.invoke("cancel-confirmation", "data.cancel")
        self.state("confirmation-cancelled", 2)
        self.invoke("begin-again", "data.primary")
        self.state("confirmation-second", 3, lambda n: manifest_surface(n, self.initial, self.eligible, confirm=True))
        stale_refusal(self.call("stale-confirmation", "retained-invoke", key="old-data-confirm", allow_error=True))
        self.state("stale-provider-refused", 3)
        self.snapshot_cache("cancelled")
        # An independent writer changes one already reviewed cache input. The
        # real companion must refuse the old plan without removing anything.
        changed, eligible = fixture_files(stale=True)
        require(eligible == self.eligible, "U05 fixture identities changed")
        name = self.eligible[0]
        require(len(changed[name]) == len(self.initial[name]), "U05 same-size stale fixture")
        (self.legacy / name).write_bytes(changed[name])
        self.evidence["fixture_mutations"].append(dict(path=name,
            before=digest(self.initial[name]), after=digest(changed[name]), command=len(self.evidence["commands"])))
        self.invoke("apply-stale-plan", "data.confirm")
        self.state("changed-input-refused", 6)
        self.shot("data-stale-refused-880x520.png")
        self.snapshot_cache("refused")
        self.invoke("recalculate", "data.primary")
        self.state("fresh-review", 2)
        self.invoke("fresh-confirmation", "data.primary")
        self.state("fresh-confirmation-ready", 3, lambda n: manifest_surface(n, changed, eligible, confirm=True))
        self.invoke("apply-fresh-plan", "data.confirm")
        self.state("cleanup-completed", 5)
        self.shot("data-result-880x520.png")
        self.snapshot_cache("after")
        self.invoke("verify-empty-plan", "data.primary")
        self.state("empty-review", 2)
        self.invoke("open-related", "data.related")
        self.connected("related-actions", "related")
        self.shot("data-related-880x520.png")
        self.invoke("open-backup", "data.backup")
        self.connected("backup-ready", "backup")
        self.invoke("leave-backup", "library.transfer.leave")
        self.connected("backup-returned", "related")
        self.invoke("open-migration", "data.migrate")
        self.connected("migration-ready", "migration")
        self.shot("data-migration-880x520.png")
        self.invoke("leave-migration", "import.back")
        self.connected("migration-returned", "related")
        self.invoke("open-browser", "data.browser")
        self.connected("browser-choices", "browser")
        self.invoke("focus-unopened-online", "data.browser.online-sequencer")
        self.connected("browser-no-window", "browser")
        self.invoke("browser-back", "data.back")
        self.connected("related-again", "related")
        self.invoke("related-back", "data.back")
        self.state("data-returned", 0)
        self.invoke("data-back", "data.back")
        self.observe("settings-returned", check=lambda n: "settings.data" in n and self.data(0) == 0)
        self.invoke("return-studio", "navigation.studio")
        self.observe("studio-returned", phase="Ready", check=lambda n: "studio.play" in n)
        self.close()
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                           (self.corrupt, "corrupt-after.mid"), (self.music / "music.pnlib", "library-after.pnlib"),
                           (self.native_sentinel, "native-after.dat")):
            self.retain(path, name)
        self.client.finish()
        self.evidence["execution_completed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("commit")
    parser.add_argument("inputs", type=Path)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit, args.inputs)
    try:
        proof.run()
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error),
            waiting_for=proof.waiting_for, traceback=traceback.format_exc())
        raise
    finally:
        proof.cleanup()


if __name__ == "__main__":
    main()
