"""Offline regression tests for the log analyzer."""
import unittest

from pipeline_report import report, union_ms


class PipelineReportTests(unittest.TestCase):
    def test_union(self):
        self.assertEqual(union_ms([]), 0)
        self.assertEqual(union_ms([(8, 10), (1, 3), (2, 4), (2, 3), (8, 10)]), 5)

    def test_late_report_is_clipped_and_duplicate_keys_count_once(self):
        row = report([
            "2026-12-26T10:28:30Z pipeline ready ms=1 mode=LSFG dxbc_read_us=364 pso_us=1060",
            "2026-12-26T10:31:20.20Z stall on draw/dispatch ms=4000 key=a",
            "2026-12-26T10:31:20.21Z threshold dt_ms=4017 pso_wait_ms=4000.8",
            "2026-12-26T10:31:20.22Z stall on draw/dispatch ms=4000 key=a",
            "2026-12-26T10:31:21Z stall on draw/dispatch ms=5 key=b",
        ], "example")
        self.assertEqual((row["waits"], row["overlapping"], row["keys"]), (3, 2, 1))
        self.assertEqual(row["wait_union_ms"], 4010)
        self.assertEqual(row["dxbc_us"], "364")
        self.assertIsNone(row["slowest_logged_driver_ms"])

    def test_historical_setup_has_no_component_timers(self):
        row = report([
            "2026-12-26T08:53:49Z optical-flow frame generation: shader compiled ms=4364 cached=true",
            "2026-12-26T08:54:00Z slow driver creation driver_ms=101.5",
            "2026-12-26T08:54:01Z slow cache read and validation read_validate_ms=120",
        ], "example")
        self.assertEqual(row["setup_ms"], "4364")
        self.assertIsNone(row["dxbc_us"])
        self.assertIsNone(row["setup_pso_us"])
        self.assertEqual(row["slowest_logged_driver_ms"], 101.5)
        self.assertEqual(row["slowest_logged_read_ms"], 120)


if __name__ == "__main__":
    unittest.main()
