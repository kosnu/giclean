import tempfile
from pathlib import Path
import unittest

from check_performance import Repository, compare_case, regressed


class PerformanceTests(unittest.TestCase):
    def test_only_meaningful_slowdowns_fail(self):
        self.assertFalse(regressed(0.100, 0.129))
        self.assertTrue(regressed(0.100, 0.131))
        self.assertFalse(regressed(0.010, 0.035))  # Big percentage, small absolute change.
        self.assertTrue(regressed(0.010, 0.041))
        self.assertFalse(regressed(1.000, 1.200))  # Big absolute change, small percentage.
        self.assertTrue(regressed(1.000, 1.301))
        self.assertFalse(regressed(1.000, 0.900))

    def test_regression_confirmation_keeps_original_samples_and_threshold(self):
        class TimedRepository:
            def __init__(self, second):
                self.times = {
                    "baseline": iter([0.1] * 10),
                    "candidate": iter([0.1] * 2 + [0.16] * 4 + [second] * 4),
                }

            def configure(self, _):
                pass

            def measure(self, binary, *_):
                return next(self.times[binary])

        for second, expected in [(0.16, True), (0.09, False)]:
            result = compare_case(TimedRepository(second), ("test", None), "baseline",
                                  "candidate", {"baseline": [], "candidate": []}, 4)
            self.assertTrue(result["initial_regressed"])
            self.assertEqual(result["regressed"], expected)
            self.assertEqual(result["samples"]["candidate"], [0.16] * 4 + [second] * 4)

    def test_success_exit_without_deleting_is_rejected(self):
        with tempfile.TemporaryDirectory(prefix="giclean-performance-test-") as directory:
            root = Path(directory)
            # Use the actual fixture and Git; a successful no-op must not pass as fast.
            repo = Repository(root)
            case = next(case for case in repo.cases() if case[0] == "merged20")
            repo.configure(case[1])
            binary = root / "noop"
            binary.write_text("#!/bin/sh\nexit 0\n")
            binary.chmod(0o700)
            with self.assertRaisesRegex(RuntimeError, "unexpected deletion output"):
                repo.measure(binary, case)


if __name__ == "__main__":
    unittest.main()
