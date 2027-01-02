"""Mutation tests for the repository gate. All fixture data is synthetic."""
import hashlib
from pathlib import Path
import unittest

from tools.rules import inspect, size

ROOT = Path(__file__).resolve().parents[1]
BASE = {str(f.relative_to(ROOT)): f.read_text() for base in ["architecture", "crates"]
        for f in (ROOT / base).rglob("*") if f.is_file()}
BASE["Cargo.toml"] = (ROOT / "Cargo.toml").read_text()


class Rules(unittest.TestCase):
    def assert_rejected(self, number, path, text, baseline=None):
        files = {**BASE, path: text}
        self.assertIn(number, {code for code, _ in inspect(files, baseline)})

    def test_valid(self):
        self.assertEqual(list(inspect(BASE)), [])

    def test_01_file_limits(self):
        for file, low, high in [
            ("src/lib.rs", 400, 600), ("tests/foo.rs", 800, 1000),
            ("a.py", 400, 600), ("worker.mjs", 400, 600), ("a.ts", 400, 600),
            ("ops.sh", 400, 600), ("a.css", 600, 1000), ("a.sql", 600, 1000),
            ("a.html", 600, 1000),
        ]:
            with self.subTest(file=file):
                path = Path(file)
                self.assertIsNone(size(path, "\n" * low))
                for n in (low + 1, high):
                    self.assertEqual(size(path, "\n" * n), "warning")
                self.assert_rejected(1, file, "\n" * high + "x")
                self.assert_rejected(1, file, "x" * 1025)
        self.assert_rejected(1, "tools/script", "#!/bin/sh\n" * 601)

    def test_02_unregistered(self):
        self.assert_rejected(2, "crates/extra/Cargo.toml", "")

    def test_03_cycle(self):
        path = "crates/contracts/Cargo.toml"
        self.assert_rejected(3, path, BASE[path] + '\n[dependencies]\npanda-core={path="../core"}')

    def test_04_cross_profile_even_via_alias(self):
        path = "crates/tor/Cargo.toml"
        self.assert_rejected(4, path, BASE[path] + '\n[dev-dependencies]\nx={package="panda-admin",path="../admin"}')

    def test_05_domain(self):
        self.assert_rejected(5, "crates/core/src/domain/item.rs", "use reqwest::Client;")

    def test_06_handler(self):
        self.assert_rejected(6, "crates/core/src/http/item.rs", 'sqlx::query("SELECT 1")')

    def test_07_storage(self):
        self.assert_rejected(7, "crates/core/src/pg.rs", 'env::var("DATABASE_URL")')

    def test_08_gateway_bypass(self):
        self.assert_rejected(8, "crates/promo/src/direct.rs", '"https://api.telegram.org"')

    def test_09_open_url(self):
        self.assert_rejected(9, "workers/gateway/index.mjs", "fetch(request.url)")

    def test_10_secret(self):
        self.assert_rejected(10, "example.toml", 'token = "' + "x" * 20 + '"')
        self.assert_rejected(10, "crates/core/src/log.rs", 'debug!("{token}");')

    def test_11_unknown(self):
        self.assert_rejected(11, "crates/tor/src/x.rs", 'Feature::new("F99")')
        path = "architecture/features.tsv"
        self.assert_rejected(11, path, BASE[path] + BASE[path].splitlines()[0])

    def test_12_commands(self):
        self.assert_rejected(12, "crates/tor/src/menu.rs", 'register_command("/start");')

    def test_13_mutation(self):
        self.assert_rejected(13, "crates/admin/src/handler.rs", "tor.execute_action(input)")

    def test_14_send(self):
        self.assert_rejected(14, "crates/admin/src/handler.rs", "bot.send_message(input)")

    def test_15_queue(self):
        self.assert_rejected(15, "crates/core/src/queue.rs", "mpsc::unbounded_channel()")

    def test_16_blocking(self):
        self.assert_rejected(16, "crates/core/src/io.rs", "async fn f(){thread::sleep(d);}")

    def test_17_panics(self):
        self.assert_rejected(17, "crates/promo/src/file.rs", "file.unwrap()")

    def test_18_history(self):
        path = "migrations/01_init.sql"
        previous = {path: hashlib.sha256(b"original").hexdigest()}
        self.assert_rejected(18, path, "edit", previous)
        self.assert_rejected(18, "other.sql", "", previous)
        dupes = {path: "", "migrations/1_next.sql": ""}
        self.assertIn(18, {code for code, _ in inspect({**BASE, **dupes})})

    def test_19_live_fixture(self):
        self.assert_rejected(19, "crates/core/tests/live.rs", 'env::var("PROD_' + 'TOKEN")')

    def test_20_missing_tests(self):
        # The contract is per crate, not per binary entry point. Remove test
        # attributes across every TOR source; new test modules must not
        # accidentally turn this negative control into a valid repository.
        import re
        files = {
            path: re.sub(r"(?m)^\s*#\[\s*(?:tokio::)?test\s*\]", "", text)
            if path.startswith("crates/tor/") and path.endswith(".rs")
            else text
            for path, text in BASE.items()
        }
        self.assertIn((20, "crates/tor/Cargo.toml"), set(inspect(files)))
