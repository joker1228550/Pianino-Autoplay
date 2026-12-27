"""Real source-selection Learning actions, including an explicit local retry.

Mixin for the isolated Learning proof. Reads native state and the actual
selection; it neither edits the fixture nor synthesizes a scored completion.
"""
import re

from accessibility_receipt import require


class SelectionLearning:
    def selection_snapshot(self):
        return tuple(self.metric(key) for key in (30, 31, 60, 62, 83))

    def selected_learning(self, original):
        self.invoke("studio.source", "open notes for selected Learning")
        self.until("source inspector", lambda rows: "source.notes" in rows)
        self.invoke("source.command.4352", "mark a fragment in the source")
        rows = self.until("source selection", lambda rows: "selection.action.learn" in rows)
        self.invoke("selection.action.clear", "empty selection refuses Learning")
        rows = self.until("empty selection", lambda rows: self.metric(60) == 0
                          and not rows["selection.action.learn"]["enabled"])
        checks = sorted((key for key in rows if key.startswith("selection.note.")
                         and key.endswith(".marked") and not rows[key]["offscreen"]),
                        key=lambda key: int(re.search(r"Нота (\d+)", rows[key]["name"]).group(1)))
        require(len(checks) >= 3, "the original fixture needs three visible source notes")
        # Skip the full-duration bass: select the first two short upper notes.
        for key in checks[1:3]:
            self.call("mark exact source note " + key, "toggle", id=key)
        rows = self.until("two selected source notes", lambda rows: self.metric(60) == 2
                          and rows["selection.action.learn"]["enabled"])
        source_view = self.selection_snapshot()
        revision = self.review(19)
        original_bytes = self.midi.read_bytes()
        self.check_visible("selection actions have distinct rectangles", rows,
                           ("selection.action.back", "selection.action.learn",
                            "selection.action.edit"))
        self.capture("selected-source-notes.png")

        for method in ("pointer", "keyboard"):
            rows = self.read("selected Learning " + method)
            if method == "pointer":
                x, y, width, height = rows["selection.action.learn"]["bounds"]
                root = rows["pianino.studio"]["bounds"]
                self.click(round(x - root[0] + width / 2), round(y - root[1] + height / 2))
            else:
                self.call("focus selected Learning", "focus", id="selection.action.learn")
                self.key(13)
            self.until("selected fragment setup " + method, lambda rows:
                       self.metric(12) == 2 and "lesson.command.13" in rows)
            self.quiet("selected fragment navigation " + method)
            first, end = self.metric(14), self.metric(15)
            require(0 <= first < end < original[1],
                    "marked short notes became the whole composition")
            self.evidence["observations"].append(dict(step="selected fragment " + method,
                source_selection=list(source_view), actual_bar_range=[first, end],
                original_duration=original[1], source_revision=revision))
            self.capture("selected-fragment-" + method + ".png")
            if method == "keyboard":
                self.invoke("lesson.command.13", "explicit Start of selected local fragment")
                self.until("selected fragment playing", lambda rows: self.phase() == "Playing"
                           and rows.get("studio.stop", {}).get("enabled") is True)
                self.invoke("studio.stop", "explicit Stop of selected local fragment")
                self.until("selected fragment stopped", lambda rows: self.phase() == "Stopped"
                           and rows.get("lesson.command.66", {}).get("enabled") is True)
                self.invoke("lesson.command.66", "return to selected Learning setup")
                self.until("selected setup restored", lambda rows: self.metric(12) == 2
                           and "review.back" in rows)
            self.invoke("review.back", "return to original note selection " + method)
            self.until("same selected source " + method, lambda rows:
                       "selection.notes" in rows and self.metric(981) == 0)
            require(self.selection_snapshot() == source_view,
                    "Learning changed source cursor, anchor or selected note membership")
            require(self.review(19) == revision and self.review(18) == 0,
                    "Learning edited the source project")
            require(self.midi.read_bytes() == original_bytes, "Learning rewrote the original MIDI")
            self.quiet("selected Learning returned exact player " + method, source=original)
            self.capture("selected-source-return-" + method + ".png")
        self.invoke("selection.action.back", "leave source selection after Learning")
        self.until("source inspector after Learning", lambda rows: "source.notes" in rows)
        self.key(27)
        self.until("ordinary Studio after selected Learning", lambda rows: "studio.learning" in rows)
        self.quiet("source remains idle after selected Learning", source=original)

    def completed_selection_learning(self, detail):
        """A retained real Assist result must not become the Back destination."""
        source = self.source_snapshot()
        engine_frame = self.metric(747)
        score_keys = (1, 2, 3, 5, 7, 8, 20)
        score = tuple(self.metric(key) for key in score_keys)
        require(source[3] == 5 and source[2] > 0 and self.metric(981) == 1
                and self.metric(12) == 0 and self.metric(20) > 0,
                "selected-source regression needs a real completed idle Assist take")
        original_detail = detail.read_bytes()
        original_bytes = self.midi.read_bytes()
        revision = self.review(19)

        def retained(step):
            require(self.source_snapshot() == source and self.metric(747) == engine_frame,
                    "selected Learning replaced the completed source player: " + step)
            require(self.metric(981) == 1
                    and tuple(self.metric(key) for key in score_keys) == score,
                    "selected Learning discarded the completed Assist result: " + step)
            require(self.metric(43) == 0 and self.sound(141) in (-1, 0),
                    "selected Learning started audition or game: " + step)
            require(self.review(19) == revision and self.review(18) == 0
                    and self.midi.read_bytes() == original_bytes,
                    "selected Learning changed the source project: " + step)
            require(detail.read_bytes() == original_detail,
                    "selected Learning rewrote the retained detail: " + step)

        self.invoke("studio.source", "open completed Assist source notes")
        self.until("completed Assist source inspector", lambda rows: "source.notes" in rows)
        self.invoke("source.command.4352", "mark completed Assist source fragment")
        self.until("completed Assist selection", lambda rows: "selection.action.learn" in rows)
        self.invoke("selection.action.clear", "replace previous source marks explicitly")
        rows = self.until("completed Assist empty selection", lambda rows: self.metric(60) == 0)
        checks = sorted((key for key in rows if key.startswith("selection.note.")
                         and key.endswith(".marked") and not rows[key]["offscreen"]),
                        key=lambda key: int(re.search(r"Нота (\d+)", rows[key]["name"]).group(1)))
        require(len(checks) >= 3, "completed Assist lost the original source notes")
        for key in checks[1:3]:
            self.call("mark completed source note " + key, "toggle", id=key)
        self.until("completed Assist selected notes", lambda rows: self.metric(60) == 2
                   and rows["selection.action.learn"]["enabled"])
        source_view = self.selection_snapshot()
        retained("before selected setup")

        for started in (False, True):
            label = "completed-selection-stopped" if started else "completed-selection-cancelled"
            self.invoke("selection.action.learn", label + " prepare")
            self.until(label + " setup", lambda rows: self.metric(12) == 2
                       and "lesson.command.13" in rows)
            retained(label + " preparation")
            if started:
                self.invoke("lesson.command.13", label + " explicit Start")
                self.until(label + " playing", lambda rows: self.phase() == "Playing"
                           and rows.get("studio.stop", {}).get("enabled") is True)
                self.invoke("studio.stop", label + " explicit Stop")
                self.until(label + " stopped", lambda rows: self.phase() == "Stopped"
                           and rows.get("lesson.command.66", {}).get("enabled") is True)
                self.invoke("lesson.command.66", label + " return to selected setup")
                self.until(label + " setup restored", lambda rows: self.metric(12) == 2
                           and "review.back" in rows)
                retained(label + " local return")
            self.invoke("review.back", label + " direct return to source selection")
            self.until(label + " same source", lambda rows: "selection.notes" in rows
                       and self.metric(12) == 0 and self.metric(981) == 1)
            require(self.selection_snapshot() == source_view,
                    "completed Assist return changed the exact source selection")
            retained(label)
            self.evidence["observations"].append(dict(step=label, started=started,
                source=list(source), restored=list(self.source_snapshot()),
                source_selection=list(source_view), score=list(score),
                original_detail_unchanged=True))
            self.capture(label + ".png")

        self.invoke("selection.action.back", "leave completed Assist source selection")
        self.until("completed Assist source restored", lambda rows: "source.notes" in rows)
        self.key(27)
        self.until("completed Assist Studio restored", lambda rows: "studio.learning" in rows)
        rows = self.learning("reopen original completed result after selected Learning")
        require(rows["learning.step.3"]["enabled"], "selected Learning lost the completed candidate")
        self.invoke("learning.step.3", "inspect the retained completed result")
        rows = self.until("retained completed review", lambda rows: self.metric(12) == 1
                          and "review.save" in rows)
        require(not rows["review.save"]["enabled"] and rows["review.saved"]["enabled"],
                "selected Learning forgot the original saved-detail acknowledgement")
        retained("original completed review and saved acknowledgement")
        self.capture("completed-selection-original-review.png")
        self.invoke("review.back", "close retained completed result")
        self.until("completed Studio after selection regression", lambda rows:
                   "studio.mode.automatic" in rows and self.metric(12) == 0)
        retained("completed Studio after selection regression")
