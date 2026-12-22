import tempfile
import unittest
from pathlib import Path

import risk_scan


class RiskScanTests(unittest.TestCase):
    def test_reports_unscanned_build_inputs(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / ".cargo").mkdir()
            (root / ".cargo/config.toml").symlink_to(root / "missing")
            (root / "build.rs").symlink_to(root / "missing")
            (root / "real-directory").mkdir()
            (root / "linked-directory").symlink_to(root / "real-directory", target_is_directory=True)
            execution, _, _, _, skipped = risk_scan.scan(str(root), False)
            self.assertTrue(any("build.rs" in item for item in execution))
            self.assertTrue(any(".cargo/config.toml" in item for item in skipped))
            self.assertTrue(any("build.rs" in item for item in skipped))
            self.assertTrue(any("linked-directory" in item for item in skipped))

    def test_reports_lock_poison_panics(self):
        source = "fn f(m: &Mutex<u8>) { m.lock().unwrap(); }\n"
        hits = risk_scan.scan_rust("src/lib.rs", source, False)
        self.assertTrue(any(hit[0] == "panic-call" for hit in hits))

    def test_excludes_test_module_but_scans_production(self):
        source = '#[cfg(test)]\nmod tests { fn test() { panic!(); } }\nfn prod() { panic!(); }\n'
        hits = risk_scan.scan_rust("src/lib.rs", source, False)
        self.assertEqual([hit[2] for hit in hits if hit[0] == "panic-call"], [3])


if __name__ == "__main__":
    unittest.main()
