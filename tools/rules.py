"""Offline repository checks. Never import or execute the inspected code."""
from __future__ import annotations

import hashlib
from pathlib import Path
import re
import subprocess
import sys
import tomllib

LIMITS = {ext: (400, 600) for ext in
          "rs js cjs mjs jsx ts mts cts tsx py sh bash zsh".split()}
LIMITS.update({ext: (600, 1000) for ext in "html css sql".split()})
PROFILES = {"tor", "admin", "promo"}
REQUIRED = PROFILES | {"core", "contracts"}
SECRET = re.compile(
    r"(?i)(?:\b\d{6,14}:[\w-]{30,}|-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----|"
    r"\b(?:ghp_|github_pat_)[a-zA-Z0-9_]{24,}|"
    r"""\b(?:token|secret|password|api_key)\s*[:=]\s*["'][^"'$\n]{8,}["'])"""
)


def test_source(path):
    return ("tests" in path.parts or path.name in {"tests.rs", "test.rs"}
            or path.stem.endswith("_tests"))


def size(path, text):
    ext = path.suffix.lower().lstrip(".")
    if ext not in LIMITS and text.startswith("#!"):
        ext = "sh" if "sh" in text.splitlines()[0] else "py"
    if ext not in LIMITS:
        return None
    warn, limit = (800, 1000) if ext == "rs" and test_source(path) else LIMITS[ext]
    lines = text.split("\n")
    count = len(lines) - int(lines[-1] == "")
    if count > limit or any(len(line) > 1024 for line in lines):
        return "error"
    if count > warn:
        return "warning"
    return None


def dependencies(doc):
    for group in [doc, *doc.get("target", {}).values()]:
        for section in ("dependencies", "dev-dependencies", "build-dependencies"):
            for name, spec in group.get(section, {}).items():
                yield name, spec if isinstance(spec, dict) else {}


def layout(files):
    rules = tomllib.loads(files["architecture/modules.toml"])["modules"]
    members = tomllib.loads(files["Cargo.toml"])["workspace"]["members"]
    expected = {f"crates/{name}" for name in rules}
    manifests = {str(Path(file).parent) for file in files
                 if file.endswith("/Cargo.toml")}
    if not REQUIRED <= set(rules) or set(members) != expected or manifests != expected:
        yield 2, "Cargo.toml"
    graph = {name: set() for name in rules}
    for owner, allowed in rules.items():
        path = f"crates/{owner}/Cargo.toml"
        if path not in files:
            continue
        data = tomllib.loads(files[path])
        if data["package"]["name"] != f"panda-{owner}":
            yield 2, path
        for alias, spec in dependencies(data):
            name = spec.get("package", alias)
            dep = name.removeprefix("panda-")
            if dep in graph:
                graph[owner].add(dep)
                if dep in PROFILES:
                    yield 4, path
                if dep not in allowed or spec.get("path") != f"../{dep}":
                    yield 2, path
            elif "path" in spec or name.startswith("panda-"):
                yield 2, path
            if owner == "contracts" and dep not in graph:
                yield 5, path
            if name in {"sqlx", "postgres", "tokio-postgres", "diesel", "libpq-sys"}:
                yield 7, path
        sources = [v for k, v in files.items() if k.startswith(f"crates/{owner}/")
                   and k.endswith(".rs")]
        if not any(re.search(r"(?m)^\s*#\[\s*(?:tokio::)?test\s*\]", s)
                   for s in sources):
            yield 20, path

    def cyclic(node, stack):
        if node in stack:
            return True
        return any(cyclic(dep, stack | {node}) for dep in graph[node])

    if any(cyclic(node, set()) for node in graph):
        yield 3, "Cargo.toml"


def registry(text):
    seen = set()
    for line in text.splitlines():
        fields = line.split("\t")
        if len(fields) != 3:
            return set()
        code, package, owner = fields
        if code in seen or not re.fullmatch(r"PANDA-[A-Z]+-\d{2}", package):
            return set()
        if owner not in PROFILES | {"core"}:
            return set()
        seen.add(code)
    return seen


def check_source(path, text, ids):
    """High-signal tripwires, complemented by Rust and Worker behaviour tests."""
    ext = path.suffix.lower()
    if SECRET.search(text) or path.name in {".env", ".dev.vars"}:
        yield 10
    if ext not in {".rs", ".js", ".mjs", ".ts", ".py", ".sh", ".yml", ".yaml"}:
        return
    if test_source(path):
        if re.search(r"\b(?:PROD(?:UCTION)?_(?:TOKEN|CHAT|URL|DB)|LIVE_BOT_TOKEN)\b", text):
            yield 19
        return
    if ext not in {".rs", ".js", ".mjs", ".ts"}:
        return
    parts = path.parts
    if ("domain" in parts or "contracts" in parts) and re.search(
            r"\b(?:reqwest|http|sqlx|axum|teloxide|ureq|hyper)\b", text):
        yield 5
    if {"http", "handlers", "api"} & set(parts) and re.search(
            r"(?i)\b(?:sqlx|SELECT\s+.+?\s+FROM|INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET)\b", text):
        yield 6
    if re.search(r"(?i)postgres(?:ql)?://|\b(?:DATABASE_URL|PgPool|PgConnection)\b", text):
        yield 7
    gateway = parts[:2] == ("workers", "gateway")
    if not gateway and re.search(r"api\.telegram\.org|\bteloxide\b", text):
        yield 8
    if re.search(r"\b(?:fetch|Url::parse)\s*\(\s*(?:req(?:uest)?\.|input\.|url\b|target\b)", text):
        yield 9
    if re.search(r"\b(?:println|eprintln|info|debug|warn|error|trace)!\s*\([^;]*\b(?:token|password|secret|authorization)\b", text, re.I):
        yield 10
    for code in re.findall(r'\bFeature(?:Id)?::(?:new|parse)\s*\(\s*"([^"]+)"', text):
        if code not in ids:
            yield 11
    if path.name != "dispatcher.rs" and re.search(r'\b(?:register_command|dispatch_command)\s*\(|"/(?:start|help|menu)"', text):
        yield 12
    if path.name != "dispatcher.rs" and re.search(r'\.(?:mutate|execute_action)\s*\(', text):
        yield 13
    if not gateway and path.name != "delivery.rs" and re.search(
            r'\.(?:send_message|ban_chat_member|send_photo|restrict_chat_member|submit_telegram)\s*\(', text):
        yield 14
    if re.search(r"\b(?:unbounded(?:_channel)?|mpsc::channel|read_to_end|read_to_string|fetch_all)\s*\(", text):
        yield 15
    if "async " in text and re.search(r"\b(?:thread::sleep|std::fs::|reqwest::blocking|block_on)\b", text):
        yield 16
    if ext == ".rs" and re.search(r"\.(?:unwrap|expect)\s*\(|\b(?:panic|todo|unimplemented)!\s*\(", text):
        yield 17


def migrations(files, baseline):
    versions = set()
    for name in sorted(files):
        if "/migrations/" not in "/" + name or not name.endswith(".sql"):
            continue
        version = Path(name).name.partition("_")[0]
        if not version.isdigit() or int(version) in versions:
            yield 18, name
        else:
            versions.add(int(version))
    for name, digest in baseline.items():
        if name not in files or hashlib.sha256(files[name].encode()).hexdigest() != digest:
            yield 18, name


def inspect(files, baseline=None):
    yield from layout(files)
    yield from migrations(files, baseline or {})
    ids = registry(files["architecture/features.tsv"])
    if len(ids) != 105 or not {f"F{i:02}" for i in range(1, 61)} <= ids:
        yield 11, "architecture/features.tsv"
    for name, text in files.items():
        path = Path(name)
        if path.suffix == ".rs" and (len(path.parts) < 4 or
                f"crates/{path.parts[1]}/Cargo.toml" not in files or path.parts[0] != "crates"):
            yield 2, name
        if size(path, text) == "error":
            yield 1, name
        for code in check_source(path, text, ids):
            yield code, name


def git(*args):
    return subprocess.check_output(["git", *args])


def main():
    names = git("ls-files", "-z", "--cached", "--others", "--exclude-standard").decode().split("\0")
    files = {}
    for name in filter(None, names):
        path = Path(name)
        if path.is_symlink():
            sys.exit(f"ARCH-002 symlink: {path}")
        if not path.is_file():
            continue
        files[name] = path.read_bytes().decode("utf-8")
        if size(path, files[name]) == "warning":
            print(f"warning ARCH-001 {name}")
    baseline = {}
    if len(sys.argv) > 1:
        ref = sys.argv[1]
        if not re.fullmatch("[a-f0-9]{40}", ref):
            sys.exit("expected a full base commit SHA")
        for path in git("ls-tree", "-r", "--name-only", ref).decode().splitlines():
            if "/migrations/" in "/" + path and path.endswith(".sql"):
                baseline[path] = hashlib.sha256(git("show", f"{ref}:{path}")).hexdigest()
    issues = sorted(set(inspect(files, baseline)))
    for code, path in issues:
        print(f"ARCH-{code:03} {path}")
    if issues:
        sys.exit(1)
    print(f"Repository rules OK ({len(files)} files)")


if __name__ == "__main__":
    main()
