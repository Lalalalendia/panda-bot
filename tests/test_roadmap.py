"""Keep the public plan and the offline feature registry in sync."""
import collections
from pathlib import Path
import re
import unittest


ROOT = Path(__file__).resolve().parents[1]


class RoadmapTest(unittest.TestCase):
    def test_packages_match_registry(self):
        plan = (ROOT / "docs/roadmap.md").read_text(encoding="utf-8")
        rows = re.findall(
            r"^\| (\d{2}) \| (PANDA-[A-Z]+-\d{2}) \| ([a-z, ]+|—) \| (\d+) \|$",
            plan, re.MULTILINE,
        )
        self.assertEqual([int(row[0]) for row in rows], list(range(1, 22)))
        self.assertEqual(len({row[1] for row in rows}), 21)
        registry = (ROOT / "architecture/features.tsv").read_text(encoding="utf-8")
        actual = collections.defaultdict(list)
        for line in registry.splitlines():
            _, package, profile = line.split("\t")
            actual[package].append(profile)
        self.assertEqual(set(actual), {pkg for _, pkg, _, n in rows if int(n)})
        for _, pkg, owners, n in rows:
            self.assertEqual(len(actual[pkg]), int(n), pkg)
            self.assertEqual(", ".join(sorted(set(actual[pkg]))) or "—", owners, pkg)
        self.assertEqual([pkg for _, pkg, _, n in rows if n == "0"],
                         ["PANDA-ARCH-01", "PANDA-RELEASE-01"])

    def test_base_requirements_are_unique(self):
        text = (ROOT / "docs/features.md").read_text(encoding="utf-8")
        ids = re.findall(r"^\| (F\d+) \|", text, re.MULTILINE)
        self.assertCountEqual(ids, [f"F{i:02}" for i in range(1, 61)])
