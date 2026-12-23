import unittest
from diagnostic_handle_trace_receipt import analyze

def fixture():
    return b"""PN_TRACE_BASE_EVENTS_BEGIN
Handle 10
 Type Event
PN_TRACE_BASE_EVENTS_END
PN_TRACE_ARMED
PN_TRACE_FINAL_EVENTS_BEGIN
Handle 10
 Type Event
Handle 14
 Type Event
PN_TRACE_FINAL_EVENTS_END
PN_TRACE_DIFF_BEGIN
Handle 0x14 - OPEN:
 0x01234567: KERNELBASE!CreateEventW+0x10
 0x01234568: UIAutomationCore+0x123
Handle 0x18 - CLOSE:
 0x01234569: ntdll!NtClose+0x1
PN_TRACE_DIFF_END
PN_TRACE_DONE
"""

class HandleTraceControls(unittest.TestCase):
    def test_trace_binds_open_event_inventory_not_closed_handles(self):
        row, before, after, traced = analyze(fixture())
        self.assertEqual(before,{16})
        self.assertEqual(after,{16,20})
        self.assertEqual(traced,{20:{"kernelbase","uiautomationcore"}})
        self.assertEqual(row["new_event_slots"],1)
        self.assertEqual(row["module_occurrences"],{"kernelbase":1,"uiautomationcore":1})
        self.assertFalse(row["root_cause_proven"])
        self.assertFalse(row["strict_resource_acceptance"])

    def test_missing_repeated_and_error_sections_refuse(self):
        for raw in (fixture().replace(b"PN_TRACE_DONE",b""),
                    fixture()+b"PN_TRACE_DONE\n",
                    fixture().replace(b"Handle 0x14 - OPEN:",b"Unable to query handle trace"),
                    fixture().replace(b"Type Event",b"Type File")):
            with self.assertRaises(ValueError):
                analyze(raw)

    def test_closed_or_unknown_slot_is_not_attributed_as_open(self):
        row,_,_,traced=analyze(fixture().replace(b"Handle 0x14 - OPEN:",b"Handle 0x24 - OPEN:"))
        self.assertEqual(traced,{})
        self.assertEqual(row["new_event_slots"],1)
        self.assertEqual(row["traced_new_event_slots"],0)

if __name__ == "__main__":
    unittest.main()
