"""Compare v2.4.1 and this checkout using identical fixtures and release flags."""
import os
from pathlib import Path
import shutil
import statistics
import subprocess as sp
import tempfile

ROOT = Path(__file__).resolve().parents[2]
COLUMNS = "days,status_ns,unchanged_ns,correction_ns,preview_ns,load_ns,aggregate_ns,append_ns"


def measure(root, env, key):
    run = sp.run(
        ["cargo", "test", "--locked", "--release", "--lib", "performance::history",
         "--", "--ignored", "--nocapture"],
        cwd=root, env=env, text=True, stdout=sp.PIPE, check=True
    )
    assert f"bench_build,{key}" in run.stdout.splitlines(), run.stdout
    rows = [list(map(int, line.split(",")[1:])) for line in run.stdout.splitlines()
            if line.startswith("bench_ns,")]
    assert [r[0] for r in rows] == [90, 365, 730, 1825], run.stdout
    return rows


with tempfile.TemporaryDirectory(prefix="easy-glucose-perf-") as tmp:
    base = Path(tmp) / "baseline"
    base.mkdir()
    archive = Path(tmp) / "baseline.tar"
    sp.run(["git", "archive", "--output", archive, "v2.4.1"], cwd=ROOT, check=True)
    sp.run(["tar", "-xf", archive, "-C", base], check=True)
    (base / "src/performance").mkdir()
    shutil.copyfile(ROOT / "src/performance.rs", base / "src/performance.rs")
    shutil.copyfile(ROOT / "scripts/perf/baseline.rs", base / "src/performance/adapter.rs")
    with (base / "src/lib.rs").open("a") as lib:
        lib.write("\n#[cfg(test)]\nmod performance;\n")
    env = dict(os.environ, TZ="UTC")
    # Separate Cargo fingerprints even if both revisions have the same crate version.
    targets = {key: str(Path(tmp) / key) for key in ("before", "after")}
    results = {"before": [], "after": []}
    for pair in range(3):
        keys = ["before", "after"] if pair % 2 == 0 else ["after", "before"]
        for key in keys:
            rows = measure(base if key == "before" else ROOT, dict(env, CARGO_TARGET_DIR=targets[key]), key)
            results[key].append(rows)
            for row in rows:
                print(pair + 1, key, *row, sep=",", flush=True)
    print("median," + COLUMNS)
    for key, runs in results.items():
        for samples in zip(*runs):
            print(key, *(statistics.median(values) for values in zip(*samples)), sep=",")
