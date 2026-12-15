import unittest

from mac_visual_summary import summarize


class VisualSummaryTest(unittest.TestCase):
    def test_exact_numbers_do_not_confuse_one_with_ten_or_eleven(self):
        results, ok = summarize("PASS 10\nPASS 11\nVEQSQL_VISUAL_PASS\n", [1, 10, 11], 0)
        self.assertEqual(results, {"1": False, "10": True, "11": True})
        self.assertFalse(ok)

    def test_all_requested_passes_and_process_success_are_required(self):
        output = "PASS 1\nPASS 10\nVEQSQL_VISUAL_PASS\n"
        self.assertTrue(summarize(output, [1, 10], 0)[1])
        self.assertFalse(summarize(output, [1, 10], 1)[1])
        self.assertFalse(summarize(output + "VEQSQL_VISUAL_FAIL error\n", [1, 10], 0)[1])
        self.assertFalse(summarize("PASS 1\nVEQSQL_VISUAL_PASS\n", [1, 10], 0)[1])

    def test_only_complete_event_lines_count(self):
        self.assertFalse(summarize("not PASS 1\nVEQSQL_VISUAL_PASS_extra\n", [1], 0)[1])


if __name__ == "__main__":
    unittest.main()
