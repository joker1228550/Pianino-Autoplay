#!/usr/bin/env python3
"""Reader negative controls only; these fixtures are never native evidence."""
import copy
from hashlib import sha256
import unittest
from urllib.parse import urlencode

from browser_cache_receipt import CAPTURES, CONTROLS, PROTECTED, STAGES, RESOURCE, validate
from browser_receipt import COOKIE_OS, COOKIE_VP, LOADER_SHA256, SEQUENCE


def geometry_fixture(size):
    """Reader input only: this is never written as native or screenshot evidence."""
    result = dict(pid=11, hwnd=100, dpi=96, client=[0, 0, *size], controls=[],
        window=[4, 20, size[0] + 20, size[1] + 59], work_area=[0, 0, 1024, 728], max_track=[1044, 788])
    widths = {1: 64, 2: 72, 3: 90, 4: 64, 5: 110, 6: 116, 9: 150}
    left = 12
    for control, label in CONTROLS.items():
        if control == 200:
            rect = [12, 48, size[0] - 198, 76]
        elif control in (11, 8):
            start = size[0] - (186 if control == 11 else 96)
            rect = [start, 48, start + 84, 76]
        else:
            rect = [left, 10, left + widths[control], 38]
            left += widths[control] + 6
        result["controls"].append(dict(id=control, hwnd=1000 + control, rect=rect, visible=True,
            enabled=True, text=label or "http://127.0.0.1:10001/318702",
            **{"class": "edit" if control == 200 else "button"}))
    return result


def fixture():
    commit = "1" * 40
    hashes = {key: "2" * 64 for key in ("exe_sha256", "bank_sha256", "midi_sha256")}
    protected = {key: sha256(value).hexdigest() for key, value in PROTECTED.items()}
    data = dict(schema="pianino.browser-cache.native.v2", commit=commit, **hashes,
        loader_sha256=LOADER_SHA256, scope="selected-live-profile-disk-cache", data_kinds=256,
        file_count=None, freed_bytes=None, runtime_version="142.0.0.1", fixture_origin="http://127.0.0.1:10001",
        snapshots=[], dialogs=[], captures=[dict(file=name, geometry=geometry_fixture(size))
                                           for name, size in CAPTURES.items()],
        protected_before=protected, protected_after=protected.copy(), clean_exits=[11, 22], process_ids=[11, 22], passed=True)
    http = dict(schema="pianino.browser.http.v1", origin=data["fixture_origin"], requests=[], forbidden_requests=0)
    def request(path, cookie, held=False, nonce=""):
        body = RESOURCE if path.startswith("/probe-cache") else SEQUENCE if path.startswith("/app/api") else b"observed"
        http["requests"].append(dict(ordinal=len(http["requests"]) + 1, path=path, cookie=cookie,
            status=200, bytes=len(body), sha256=sha256(body).hexdigest(), capture_nonce_sha256=nonce, location="", held=held))
    for index, stage in enumerate(STAGES):
        provider = 2 if index in (2, 11, 13) else 1
        site, cookie = ("os", COOKIE_OS) if provider == 1 else ("vp", COOKIE_VP)
        state = dict(site=site, page="/318701" if provider == 1 else "/music-sheet/fixture/",
            local="0" if index in (0, 2) else "1", dom="0" if index in (0, 2) else "1",
            worker="0" if index in (0, 2) else "1", failed="0", cookie=cookie)
        metrics = [0] * 49
        metrics[0], metrics[14], metrics[38], metrics[15], metrics[7] = 1, provider, 30, 50, 1
        metrics[16:20] = [142, 0, 0, 1]
        metrics[2], metrics[3] = (1, 0) if index in (5, 6) else (0, provider)
        metrics[4], metrics[8] = int(index == 6), int(index >= 10)
        metrics[44] = metrics[45] = int(9 <= index <= 10)
        metrics[47], metrics[48] = (0 if 9 <= index <= 10 else -1), int(index in (3, 8))
        resources = {"os": 1 if index < 10 else 2, "vp": int(index >= 2)}
        if index in (0, 1, 2, 5, 10, 11, 12, 13):
            request(state["page"], "" if index in (0, 2) else cookie)
        if index in (0, 10):
            request("/probe-cache?site=os", COOKIE_OS)
        elif index == 2:
            request("/probe-cache?site=vp", COOKIE_VP)
        elif index == 5:
            request("/app/api/get_proto.php?v=2&id=318712&r=7", COOKIE_OS, held=True, nonce="5" * 64)
        request("/probe-state?" + urlencode({key: value for key, value in state.items() if key != "cookie"}), cookie)
        data["snapshots"].append(dict(stage=stage, pid=11 if index < 12 else 22,
            hwnd=100 if provider == 1 else 200, metrics=metrics, resources=resources, state=state,
            http_count=len(http["requests"])))
    for index, stage in enumerate(("cancel_preview", "clear_preview")):
        data["dialogs"].append(dict(stage=stage, title="Очистка кэша сайта", default_button=2,
            choice=2 if index == 0 else 1, close_guard=index == 0,
            preview="Online Sequencer online-sequencer Cookies localStorage service workers байты " + "scope " * 30))
    return data, http, commit, hashes


class ReaderTests(unittest.TestCase):
    def setUp(self):
        self.data, self.http, self.commit, self.hashes = fixture()

    def rejects(self, mutation, http=False):
        data, requests = copy.deepcopy(self.data), copy.deepcopy(self.http)
        mutation(requests if http else data)
        with self.assertRaises((ValueError, TypeError, KeyError)):
            validate(data, requests, self.commit, self.hashes)

    def test_contract_fixture_is_only_a_reader_test(self):
        self.assertEqual(validate(self.data, self.http, self.commit, self.hashes)["actual_api_completions"], 1)

    def test_other_kinds_or_fabricated_accounting(self):
        for mask in (True, 0, 0x4000, 256 | 64, 256 | 0x8000):
            self.rejects(lambda d, mask=mask: d.update(data_kinds=mask))
        self.rejects(lambda d: d.update(freed_bytes=0))
        self.rejects(lambda d: d.update(file_count=1))

    def test_missing_or_foreign_native_completion(self):
        for metric, value in ((44, 0), (45, 0), (46, 1), (47, -1), (43, 1)):
            self.rejects(lambda d, metric=metric, value=value: d["snapshots"][9]["metrics"].__setitem__(metric, value))
        self.rejects(lambda d: d["snapshots"][9].update(hwnd=999))

    def test_cancel_busy_and_close_guard_cannot_disappear(self):
        self.rejects(lambda d: d["snapshots"][6]["metrics"].__setitem__(2, 0))
        self.rejects(lambda d: d["snapshots"][6]["metrics"].__setitem__(44, 1))
        self.rejects(lambda d: d["dialogs"][0].update(choice=1))
        self.rejects(lambda d: d["dialogs"][0].update(default_button=1))
        self.rejects(lambda d: d["dialogs"][0].update(close_guard=False))

    def test_real_http_cache_change_and_other_profile_required(self):
        self.rejects(lambda d: d["snapshots"][10]["resources"].update(os=1))
        self.rejects(lambda d: d["snapshots"][11]["resources"].update(vp=2))
        self.rejects(lambda h: h["requests"].pop(), http=True)
        self.rejects(lambda h: h.update(forbidden_requests=1), http=True)
        self.rejects(lambda d: d["snapshots"][9].update(http_count=1))
        self.rejects(lambda h: next(item for item in h["requests"] if item["path"].startswith("/probe-cache")).update(sha256="0" * 64), http=True)

    def test_cookies_dom_workers_history_and_sources_preserved(self):
        for key in ("local", "dom", "worker"):
            self.rejects(lambda d, key=key: d["snapshots"][12]["state"].update({key: "0"}))
        self.rejects(lambda d: d["snapshots"][12]["state"].update(cookie=""))
        self.rejects(lambda h: next(item for item in h["requests"] if item["path"] == "/318701" and item["cookie"] == COOKIE_OS).update(cookie=""), http=True)
        self.rejects(lambda d: d["snapshots"][10]["metrics"].__setitem__(8, 0))
        self.rejects(lambda d: d["protected_after"].pop("Profile/pn-covers/manual.pncover"))
        self.rejects(lambda d: d["protected_after"].update({"Profile/Models/model.bin": "0" * 64}))

    def test_exact_native_inputs_stages_and_restart(self):
        self.rejects(lambda d: d.update(commit="f" * 40))
        self.rejects(lambda d: d.update(exe_sha256="f" * 64))
        self.rejects(lambda d: d["snapshots"].pop())
        self.rejects(lambda d: d.update(clean_exits=[]))
        self.rejects(lambda d: d.update(process_ids=[11, 11], clean_exits=[11, 11]))

    def test_geometry_requires_actual_owner_client_and_all_visible_controls(self):
        for field, value in (("pid", 22), ("hwnd", 999), ("dpi", 120), ("client", [0, 0, 1080, 720])):
            self.rejects(lambda d, field=field, value=value: d["captures"][0]["geometry"].update({field: value}))
        self.rejects(lambda d: d["captures"][0]["geometry"]["controls"].pop())
        for field, value in (("visible", False), ("enabled", False), ("class", "static"), ("text", ""), ("hwnd", 100)):
            self.rejects(lambda d, field=field, value=value: d["captures"][0]["geometry"]["controls"][8].update({field: value}))

    def test_stale_clipped_overlapping_or_tiny_rectangles_are_rejected(self):
        # Exactly the shape of the observed v1 failure: 1030px layout retained
        # inside the 850px actual client. The old pixel-only reader accepted it.
        self.rejects(lambda d: d["captures"][0].update(geometry=geometry_fixture((1030, 720)) | {"client": [0, 0, 850, 520]}))
        for rect in ([842, 48, 926, 76], [664, 48, 748, 600], [1, 48, 85, 76],
                     [650, 48, 734, 76], [664, 48, 748, 60], [664, 48, 674, 76]):
            self.rejects(lambda d, rect=rect: d["captures"][0]["geometry"]["controls"][8].update(rect=rect))
        self.rejects(lambda d: d["captures"][0]["geometry"]["controls"][8].update(rect=[664, 49, 748, 77]))

    def test_resize_requires_expansion_and_return_to_minimum(self):
        self.rejects(lambda d: d["captures"].pop())
        self.rejects(lambda d: d["captures"][2].update(geometry=copy.deepcopy(d["captures"][1]["geometry"])))
        self.rejects(lambda d: d["captures"][1]["geometry"].update(
            controls=copy.deepcopy(d["captures"][0]["geometry"]["controls"])))
        self.rejects(lambda d: d["captures"][2]["geometry"]["controls"][0].update(rect=[13, 10, 77, 38]))
        self.rejects(lambda d: d.update(schema="pianino.browser-cache.native.v1"))

    def test_capture_must_fit_native_outer_workarea_and_maximum_tracking_size(self):
        for field, value in (("window", [0, 0, 1000, 640]), ("work_area", [0, 0, 800, 600]),
                             ("max_track", [999, 788]), ("work_area", [0, 0, 1024]),
                             ("max_track", [True, 788])):
            self.rejects(lambda d, field=field, value=value: d["captures"][1]["geometry"].update({field: value}))
        self.rejects(lambda d: d["captures"][1]["geometry"].pop("window"))


if __name__ == "__main__":
    unittest.main(verbosity=2)
