"""Negative reader controls only; these synthetic rows are never native evidence."""
import copy
from hashlib import sha256
import unittest

from attempt_review_receipt import adaptive_binding, adaptive_plan
from fragment_feedback_receipt import GAIN, FASTER, grades, target_frame, validate_rows

OWNER = (1234, 5678)


def keys(hits, speed=70, run_id=1):
    return [dict(step="unit-only", index=i, speed=speed, run_id=run_id,
        pid=OWNER[0], hwnd=OWNER[1], key=0x51, scan=16,
        target_frame=target_frame(i, speed), before_frame=target_frame(i, speed),
        accepted_frame=target_frame(i, speed), after_frame=target_frame(i, speed),
        physical=False, keydown_lparam=1 | (16 << 16),
        keyup_lparam=1 | (16 << 16) | (1 << 30) | (1 << 31), message="WM_KEYDOWN/WM_KEYUP")
        for i in range(hits)]


def attempt(hits, speed=70, message=""):
    return dict(speed=speed, hits=hits, counts=[hits,0,0], message=message)


def row(index, value, complete=True):
    hits, speed = value["hits"], value["speed"]
    binding = adaptive_binding()
    binding.update(start=0, end=211680, speed=speed, ceiling=2, level=2,
                   assigned=[False]+[True]*8)
    accuracy = 100 * hits / (8 if complete else hits)
    rank = next((label for minimum,label in ((95,"S"),(90,"A"),(80,"B"),(65,"C"))
                 if accuracy >= minimum),"D") if complete else ""
    return dict(id=index*1_000_000, fields=[str(index),"Synthetic reader control","Отрезок",
        "Завершено" if complete else "Прервано",str(speed),"Средний","Средний",
        sha256(adaptive_plan(binding)).hexdigest(),"0","211680","0","1","8",
        str(hits),"0","0",str(8-hits if complete else 0),"0",str(100*hits),str(hits),
        f"{accuracy:.2f}",rank,value["message"]])


class FragmentFeedbackReaderTests(unittest.TestCase):
    def test_actual_frames_derive_grades_without_trusting_a_reported_grade(self):
        self.assertEqual(grades(keys(6),70,6,1,OWNER),[6,0,0])
        rows=keys(3)
        for item, frames in zip(rows, (0, 2205, 4410)):
            item["accepted_frame"] += frames
            item["after_frame"] += frames
        self.assertEqual(grades(rows,70,3,1,OWNER),[1,1,1])

    def test_different_run_owner_route_or_out_of_window_input_is_refused(self):
        for field,value in (("pid",999),("hwnd",999),("run_id",2),("speed",85),
                            ("key",0x54),("scan",20),("physical",True),
                            ("message","injected grade"),("index",7),("target_frame",0)):
            with self.subTest(field=field):
                rows=keys(6); rows[0][field]=value
                with self.assertRaises(ValueError): grades(rows,70,6,1,OWNER)
        rows=keys(6); rows[0]["accepted_frame"]+=6000; rows[0]["after_frame"]+=6000
        with self.assertRaises(ValueError): grades(rows,70,6,1,OWNER)

    def test_comparable_gain_and_faster_completed_rows_are_accepted(self):
        expected=[attempt(6),attempt(7,message=GAIN)]
        validate_rows([row(i+1,a) for i,a in enumerate(expected)],expected)
        expected=[attempt(8),attempt(8),attempt(8,85,FASTER),attempt(8,85)]
        validate_rows([row(i+1,a) for i,a in enumerate(expected)],expected)

    def test_counts_cannot_hide_a_different_assignment_calibration_or_speed(self):
        expected=[attempt(6),attempt(7,message=GAIN)]
        original=[row(i+1,a) for i,a in enumerate(expected)]
        for field,value in ((4,"85"),(7,"0"*64),(8,"1"),(10,"1"),(11,"0"),(12,"7")):
            with self.subTest(field=field):
                changed=copy.deepcopy(original); changed[1]["fields"][field]=value
                with self.assertRaises(ValueError): validate_rows(changed,expected)

    def test_missing_success_fake_score_and_duplicate_completion_are_refused(self):
        expected=[attempt(6),attempt(7,message=GAIN)]
        original=[row(i+1,a) for i,a in enumerate(expected)]
        for field,value in ((13,"8"),(16,"0"),(18,"9999"),(20,"100.00"),(22,"")):
            with self.subTest(field=field):
                changed=copy.deepcopy(original); changed[1]["fields"][field]=value
                with self.assertRaises(ValueError): validate_rows(changed,expected)
        changed=copy.deepcopy(original); changed[1]["id"]=changed[0]["id"]
        with self.assertRaises(ValueError): validate_rows(changed,expected)

    def test_stop_cannot_inherit_a_completed_success_or_fabricate_misses(self):
        expected=[attempt(6),attempt(7,message=GAIN),attempt(1)]
        rows=[row(i+1,a,complete=i!=2) for i,a in enumerate(expected)]
        validate_rows(rows,expected,stopped=True)
        for field,value in ((3,"Завершено"),(16,"7"),(21,"S"),(22,GAIN)):
            with self.subTest(field=field):
                changed=copy.deepcopy(rows); changed[2]["fields"][field]=value
                with self.assertRaises(ValueError): validate_rows(changed,expected,stopped=True)


if __name__ == "__main__":
    unittest.main()
