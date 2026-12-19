#!/usr/bin/env python3
from __future__ import annotations

import argparse
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any


@dataclass(frozen=True)
class SceneSpec:
    name: str
    composition: str
    filename: str
    width: int
    height: int
    fps: int
    frames: int


SCENES: tuple[SceneSpec, ...] = (
    SceneSpec("simple", "simple", "simple.tsx", 1920, 1080, 30, 150),
    SceneSpec("kinetic", "kinetic", "kinetic.tsx", 1920, 1080, 30, 150),
    SceneSpec("hold", "hold", "hold.tsx", 1920, 1080, 30, 150),
    SceneSpec("blur16", "blur16", "blur16.tsx", 1920, 1080, 30, 90),
    SceneSpec("4k", "fourk", "4k.tsx", 3840, 2160, 30, 60),
    SceneSpec("webgpu", "webgpu", "webgpu.tsx", 1920, 1080, 30, 150),
    SceneSpec("three3d", "three3d", "three3d.tsx", 1920, 1080, 30, 120),
)

RENDERERS: tuple[str, ...] = ("cpu", "auto", "gpu")
PARITY_PSNR_DB = 40.0
PARITY_SSIM = 0.995
PARITY_SAMPLES = 8

COMPETITORS: tuple[str, ...] = ("remotion", "fframes", "hyperframes", "mos")


def command_output(cmd: list[str], require_zero: bool = True) -> str | None:
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, check=False, timeout=10)
    except (OSError, subprocess.SubprocessError):
        return None
    if require_zero and proc.returncode != 0:
        return None
    text = (proc.stdout or ("" if require_zero else proc.stderr) or "").strip()
    return text if text else None


def resolve_binary(explicit: str | None, repo_root: Path) -> Path:
    candidates: list[Path] = []
    if explicit:
        candidates.append(Path(explicit).expanduser())
    elif os.environ.get("SUPERMOTION_BIN"):
        candidates.append(Path(os.environ["SUPERMOTION_BIN"]).expanduser())
    else:
        candidates.append(repo_root / "target" / "release" / "supermotion")
        which = shutil.which("supermotion")
        if which:
            candidates.append(Path(which))

    for candidate in candidates:
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return candidate.resolve()

    raise FileNotFoundError(
        "could not find executable supermotion binary; build it with "
        "`cargo build --release -p supermotion` or pass `--bin PATH`"
    )


def detect_capabilities(binary: Path) -> dict[str, bool]:
    help_text = command_output([str(binary), "render", "--help"]) or ""
    encoder_match = re.search(r"--encoder\b.*?(?=\n\s+--|\Z)", help_text, re.DOTALL)
    encoder_block = encoder_match.group(0) if encoder_match else help_text
    null_probe = command_output([str(binary), "render", "--encoder", "null"], require_zero=False) or ""
    null_supported = bool(re.search(r"\bnull\b", encoder_block)) or (
        "invalid value 'null'" not in null_probe and "the following required arguments" in null_probe
    )
    return {
        "timings": "--timings" in help_text,
        "null_encoder": null_supported,
        "cache": "--cache" in help_text,
    }


def collect_machine_info(binary: Path) -> dict[str, Any]:
    system = platform.system()
    cpu_model = platform.processor() or platform.machine()
    ram_bytes: int | None = None

    if system == "Darwin":
        brand = command_output(["sysctl", "-n", "machdep.cpu.brand_name"])
        if not brand:
            prof = command_output(["system_profiler", "SPHardwareDataType"])
            if prof:
                match = re.search(r"Chip:\s*(.+)", prof)
                if match:
                    brand = match.group(1).strip()
        if not brand:
            brand = command_output(["sysctl", "-n", "hw.model"])
        cpu_model = brand or cpu_model
        mem = command_output(["sysctl", "-n", "hw.memsize"])
        if mem and mem.isdigit():
            ram_bytes = int(mem)
    elif system == "Linux":
        cpuinfo = Path("/proc/cpuinfo")
        if cpuinfo.is_file():
            for line in cpuinfo.read_text(encoding="utf-8", errors="ignore").splitlines():
                if line.lower().startswith("model name"):
                    cpu_model = line.split(":", 1)[1].strip()
                    break
        meminfo = Path("/proc/meminfo")
        if meminfo.is_file():
            for line in meminfo.read_text(encoding="utf-8", errors="ignore").splitlines():
                if line.startswith("MemTotal:"):
                    parts = line.split()
                    if len(parts) >= 2 and parts[1].isdigit():
                        ram_bytes = int(parts[1]) * 1024
                    break

    ffmpeg_ver = command_output(["ffmpeg", "-version"])
    motion_ver = command_output([str(binary), "--version"])
    return {
        "os": system,
        "release": platform.release(),
        "arch": platform.machine(),
        "cpu": cpu_model,
        "cores": os.cpu_count() or 1,
        "ram_gb": round(ram_bytes / (1024**3), 1) if ram_bytes else None,
        "python": platform.python_version(),
        "binary": str(binary),
        "supermotion_version": motion_ver.splitlines()[0] if motion_ver else None,
        "ffmpeg_version": ffmpeg_ver.splitlines()[0] if ffmpeg_ver else None,
    }


def time_wrapper_prefix() -> tuple[str, list[str]] | None:
    time_bin = Path("/usr/bin/time")
    if not (time_bin.is_file() and os.access(time_bin, os.X_OK)):
        return None
    system = platform.system()
    if system == "Darwin":
        return ("darwin", [str(time_bin), "-l"])
    if system == "Linux":
        probe = command_output([str(time_bin), "-v", "true"], require_zero=False)
        if probe and "Maximum resident set size" in probe:
            return ("linux", [str(time_bin), "-v"])
    return None


def parse_time_metrics(kind: str | None, stderr_text: str) -> tuple[float | None, int | None]:
    if kind == "darwin":
        rss_match = re.search(r"(\d+)\s+maximum resident set size", stderr_text)
        cpu_match = re.search(r"([\d.]+)\s+user\s+([\d.]+)\s+sys", stderr_text)
        rss = int(rss_match.group(1)) if rss_match else None
        cpu = (float(cpu_match.group(1)) + float(cpu_match.group(2))) if cpu_match else None
        return cpu, rss
    if kind == "linux":
        rss_match = re.search(r"Maximum resident set size \(kbytes\):\s*(\d+)", stderr_text)
        user_match = re.search(r"User time \(seconds\):\s*([\d.]+)", stderr_text)
        sys_match = re.search(r"System time \(seconds\):\s*([\d.]+)", stderr_text)
        rss = int(rss_match.group(1)) * 1024 if rss_match else None
        cpu = (
            float(user_match.group(1)) + float(sys_match.group(1))
            if (user_match and sys_match)
            else None
        )
        return cpu, rss
    return None, None


def parse_ndjson_result(stdout_text: str) -> dict[str, Any] | None:
    last_result: dict[str, Any] | None = None
    for line in stdout_text.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            obj = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(obj, dict) and obj.get("type") == "result":
            last_result = obj
    return last_result


def measure_command(cmd: list[str], use_time_wrapper: bool = True) -> dict[str, Any]:
    wrapper = time_wrapper_prefix() if use_time_wrapper else None
    full_cmd = (wrapper[1] + cmd) if wrapper else cmd
    started = time.perf_counter()
    proc = subprocess.run(full_cmd, capture_output=True, text=True, check=False)
    wall = time.perf_counter() - started
    if proc.returncode != 0:
        tail = (proc.stderr or proc.stdout or "").strip()[-1500:]
        raise RuntimeError(f"command exited {proc.returncode}: {' '.join(cmd)}\n{tail}")
    cpu_seconds, max_rss_bytes = parse_time_metrics(wrapper[0] if wrapper else None, proc.stderr or "")
    result = parse_ndjson_result(proc.stdout or "")
    return {
        "wall_seconds": wall,
        "cpu_seconds": cpu_seconds,
        "max_rss_bytes": max_rss_bytes,
        "result": result,
    }


def render_args(
    binary: Path,
    entry: Path,
    out_path: Path,
    scene: SceneSpec,
    scale: float,
    hardware: str,
    renderer: str,
    concurrency: int | None = None,
    encoder: str | None = None,
    frame_hashes: Path | None = None,
    timings_path: Path | None = None,
    json_output: bool = True,
) -> list[str]:
    cmd = [
        str(binary),
        "render",
        str(entry),
        "--composition",
        scene.composition,
        "-o",
        str(out_path),
        "--scale",
        f"{scale:g}",
        "--hardware",
        hardware,
        "--renderer",
        renderer,
    ]
    if concurrency is not None:
        cmd.extend(["--concurrency", str(concurrency)])
    if encoder is not None:
        cmd.extend(["--encoder", encoder])
    if frame_hashes is not None:
        cmd.extend(["--frame-hashes", str(frame_hashes)])
    if timings_path is not None:
        cmd.extend(["--timings", str(timings_path)])
    if json_output:
        cmd.append("--json")
    return cmd


def summarize_samples(samples: list[dict[str, Any]], expected_frames: int) -> dict[str, Any]:
    walls = [s["wall_seconds"] for s in samples]
    wall_med = statistics.median(walls)
    fps_values = [expected_frames / s["wall_seconds"] for s in samples]
    cpus = [s["cpu_seconds"] for s in samples if s["cpu_seconds"] is not None]
    rss_vals = [s["max_rss_bytes"] for s in samples if s["max_rss_bytes"] is not None]
    last_res = next((s["result"] for s in reversed(samples) if s["result"]), None) or {}
    return {
        "runs": len(samples),
        "wall_median_s": wall_med,
        "wall_min_s": min(walls),
        "wall_max_s": max(walls),
        "fps_median": statistics.median(fps_values),
        "cpu_median_s": statistics.median(cpus) if cpus else None,
        "max_rss_mb": round(max(rss_vals) / (1024 * 1024), 1) if rss_vals else None,
        "frames": last_res.get("frames", expected_frames),
        "painted": last_res.get("painted"),
        "held": last_res.get("held"),
        "report_fps": last_res.get("fps"),
    }


def benchmark_scene(
    binary: Path,
    scenes_dir: Path,
    scene: SceneSpec,
    caps: dict[str, bool],
    args: argparse.Namespace,
    work_dir: Path,
    renderer: str,
) -> dict[str, Any]:
    entry = scenes_dir / scene.filename
    if not entry.is_file():
        raise FileNotFoundError(f"scene file not found: {entry}")

    scene_work = work_dir / scene.name / renderer
    scene_work.mkdir(parents=True, exist_ok=True)
    use_wrapper = not args.no_time_wrapper
    timings_data: dict[str, Any] | None = None

    for w in range(args.warmup):
        out_w = scene_work / f"warmup-{w}.mp4"
        cmd = render_args(binary, entry, out_w, scene, args.scale, args.hardware, renderer)
        measure_command(cmd, use_time_wrapper=False)
        out_w.unlink(missing_ok=True)

    default_samples: list[dict[str, Any]] = []
    for r in range(args.runs):
        out_r = scene_work / f"default-{r}.mp4"
        timings_file = (scene_work / f"timings-{r}.json") if (caps["timings"] and r == 0) else None
        cmd = render_args(
            binary,
            entry,
            out_r,
            scene,
            args.scale,
            args.hardware,
            renderer,
            timings_path=timings_file,
        )
        sample = measure_command(cmd, use_time_wrapper=use_wrapper)
        default_samples.append(sample)
        if timings_file and timings_file.is_file():
            try:
                timings_data = json.loads(timings_file.read_text(encoding="utf-8"))
            except json.JSONDecodeError:
                timings_data = None
        out_r.unlink(missing_ok=True)

    c1_samples: list[dict[str, Any]] = []
    for r in range(args.c1_runs):
        out_c1 = scene_work / f"c1-{r}.mp4"
        cmd = render_args(
            binary,
            entry,
            out_c1,
            scene,
            args.scale,
            args.hardware,
            renderer,
            concurrency=1,
        )
        c1_samples.append(measure_command(cmd, use_time_wrapper=use_wrapper))
        out_c1.unlink(missing_ok=True)

    null_summary: dict[str, Any] | None = None
    if caps["null_encoder"] and not args.skip_null:
        null_samples: list[dict[str, Any]] = []
        for r in range(args.runs):
            out_null = scene_work / f"null-{r}.mp4"
            cmd = render_args(
                binary,
                entry,
                out_null,
                scene,
                args.scale,
                args.hardware,
                renderer,
                encoder="null",
            )
            null_samples.append(measure_command(cmd, use_time_wrapper=use_wrapper))
            out_null.unlink(missing_ok=True)
        null_summary = summarize_samples(null_samples, scene.frames)

    determinism: dict[str, Any]
    if args.skip_determinism:
        determinism = {"checked": False, "passed": None, "reason": "skipped"}
    else:
        hashes: dict[str, list[str]] = {}
        for label, concurrency in (("c1", 1), ("c4", 4), ("default", None)):
            hash_file = scene_work / f"hashes-{label}.txt"
            mp4 = scene_work / f"det-{label}.mp4"
            measure_command(
                render_args(
                    binary,
                    entry,
                    mp4,
                    scene,
                    args.scale,
                    args.hardware,
                    renderer,
                    concurrency=concurrency,
                    frame_hashes=hash_file,
                ),
                use_time_wrapper=False,
            )
            hashes[label] = hash_file.read_text(encoding="utf-8").splitlines()
            mp4.unlink(missing_ok=True)
        passed = hashes["c1"] == hashes["c4"] == hashes["default"] and len(hashes["c1"]) == scene.frames
        determinism = {
            "checked": True,
            "passed": passed,
            "frames_c1": len(hashes["c1"]),
            "frames_c4": len(hashes["c4"]),
            "frames_default": len(hashes["default"]),
            "expected_frames": scene.frames,
        }

    default_summary = summarize_samples(default_samples, scene.frames)
    c1_summary = summarize_samples(c1_samples, scene.frames)
    speedup = round(c1_summary["wall_median_s"] / default_summary["wall_median_s"], 2)

    return {
        "scene": scene.name,
        "renderer": renderer,
        "composition": scene.composition,
        "file": scene.filename,
        "width": round(scene.width * args.scale),
        "height": round(scene.height * args.scale),
        "fps": scene.fps,
        "frames": scene.frames,
        "default": default_summary,
        "concurrency_1": c1_summary,
        "speedup_vs_1t": speedup,
        "null_encoder": null_summary,
        "timings": timings_data,
        "determinism": determinism,
    }


def parity_frames(
    binary: Path,
    entry: Path,
    scene: SceneSpec,
    args: argparse.Namespace,
    renderer: str,
    out_dir: Path,
) -> dict[str, Path]:
    every = max(1, scene.frames // PARITY_SAMPLES)
    cmd = [
        str(binary),
        "frames",
        str(entry),
        "--composition",
        scene.composition,
        "-o",
        str(out_dir),
        "--scale",
        f"{args.scale:g}",
        "--renderer",
        renderer,
        "--every",
        str(every),
        "--quiet",
    ]
    measure_command(cmd, use_time_wrapper=False)
    return {path.name: path for path in sorted(out_dir.glob("*.png"))}


def compare_images(a: Path, b: Path) -> tuple[float, float]:
    graph = "[0:v]split[a0][a1];[1:v]split[b0][b1];[a0][b0]psnr;[a1][b1]ssim"
    cmd = ["ffmpeg", "-hide_banner", "-nostats", "-i", str(a), "-i", str(b), "-lavfi", graph, "-f", "null", "-"]
    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    psnr_match = re.search(r"average:(inf|[\d.]+)", proc.stderr)
    ssim_match = re.search(r"All:([\d.]+)", proc.stderr)
    if proc.returncode != 0 or not psnr_match or not ssim_match:
        raise RuntimeError(f"ffmpeg could not compare {a.name}: {(proc.stderr or '').strip()[-400:]}")
    return float(psnr_match.group(1)), float(ssim_match.group(1))


def parity_check(
    binary: Path,
    scenes_dir: Path,
    scene: SceneSpec,
    args: argparse.Namespace,
    work_dir: Path,
) -> dict[str, Any]:
    entry = scenes_dir / scene.filename
    base = work_dir / scene.name / "parity"
    cpu = parity_frames(binary, entry, scene, args, "cpu", base / "cpu")
    gpu = parity_frames(binary, entry, scene, args, "gpu", base / "gpu")
    names = sorted(set(cpu) & set(gpu))
    if not names or len(names) != len(cpu) or len(names) != len(gpu):
        raise RuntimeError(f"{scene.name}: the CPU and GPU passes wrote different frames")
    scores = [compare_images(cpu[name], gpu[name]) for name in names]
    psnr_min = min(score[0] for score in scores)
    ssim_min = min(score[1] for score in scores)
    shutil.rmtree(base, ignore_errors=True)
    return {
        "scene": scene.name,
        "frames": len(names),
        "psnr_min_db": None if psnr_min == float("inf") else round(psnr_min, 2),
        "ssim_min": round(ssim_min, 6),
        "passed": psnr_min >= PARITY_PSNR_DB and ssim_min >= PARITY_SSIM,
    }


def detect_competitors(compare_dir: Path | None, selected_scenes: list[SceneSpec], runs: int) -> list[dict[str, Any]]:
    rows: list[dict[str, Any]] = []
    for tool in COMPETITORS:
        exe = shutil.which(tool)
        if not exe:
            rows.append({"tool": tool, "installed": False, "status": "not_installed", "scenes": []})
            continue
        version = command_output([exe, "--version"])
        tool_dir = (compare_dir / tool) if compare_dir else None
        if not tool_dir or not tool_dir.is_dir():
            rows.append(
                {
                    "tool": tool,
                    "installed": True,
                    "path": exe,
                    "version": version.splitlines()[0] if version else None,
                    "status": "no_fixture",
                    "scenes": [],
                }
            )
            continue
        scene_results: list[dict[str, Any]] = []
        with tempfile.TemporaryDirectory(prefix=f"supermotion-cmp-{tool}-") as tmp:
            tmp_path = Path(tmp)
            for scene in selected_scenes:
                cmd = build_competitor_command(tool, exe, tool_dir, scene, tmp_path / f"{scene.name}.mp4")
                if cmd is None:
                    scene_results.append({"scene": scene.name, "status": "no_scene_fixture"})
                    continue
                samples: list[float] = []
                failed_reason: str | None = None
                for i in range(runs + 1):
                    started = time.perf_counter()
                    proc = subprocess.run(cmd, cwd=tool_dir, capture_output=True, text=True, check=False)
                    elapsed = time.perf_counter() - started
                    if proc.returncode != 0:
                        failed_reason = (proc.stderr or proc.stdout or "").strip()[-400:]
                        break
                    if i > 0:
                        samples.append(elapsed)
                if failed_reason is not None:
                    scene_results.append({"scene": scene.name, "status": "failed", "error": failed_reason})
                else:
                    med = statistics.median(samples)
                    scene_results.append(
                        {
                            "scene": scene.name,
                            "status": "ok",
                            "wall_median_s": med,
                            "fps_median": scene.frames / med,
                        }
                    )
        rows.append(
            {
                "tool": tool,
                "installed": True,
                "path": exe,
                "version": version.splitlines()[0] if version else None,
                "status": "ok",
                "scenes": scene_results,
            }
        )
    return rows


def build_competitor_command(
    tool: str,
    exe: str,
    tool_dir: Path,
    scene: SceneSpec,
    out_file: Path,
) -> list[str] | None:
    if tool == "remotion":
        entry = tool_dir / "src" / "index.ts"
        if not entry.is_file():
            entry = tool_dir / "src" / "index.tsx"
        if not entry.is_file():
            return None
        return [exe, "render", str(entry), scene.name, str(out_file), "--codec", "h264"]
    if tool == "fframes":
        manifest = tool_dir / f"{scene.name}.json"
        if not manifest.is_file():
            return None
        return [exe, "render", str(manifest), "-o", str(out_file)]
    if tool == "hyperframes":
        html = tool_dir / f"{scene.name}.html"
        if not html.is_file():
            return None
        return [exe, "render", str(html), "-o", str(out_file)]
    if tool == "mos":
        mos_file = tool_dir / f"{scene.name}.tsx"
        if not mos_file.is_file():
            return None
        return [exe, "render", str(mos_file), "-o", str(out_file)]
    return None


def format_markdown(report: dict[str, Any]) -> str:
    m = report["machine"]
    caps = report["capabilities"]
    lines: list[str] = [
        "# supermotion benchmark report",
        "",
        f"- Machine: `{m['os']} {m['arch']}`, `{m['cpu']}`, `{m['cores']}` cores"
        + (f", `{m['ram_gb']} GB` RAM" if m["ram_gb"] is not None else ""),
        f"- Binary: `{m['supermotion_version'] or m['binary']}`",
        f"- FFmpeg: `{m['ffmpeg_version'] or 'not found'}`",
        f"- Capabilities: timings=`{caps['timings']}`, null_encoder=`{caps['null_encoder']}`, cache=`{caps['cache']}`",
        f"- Config: warmup=`{report['config']['warmup']}`, runs=`{report['config']['runs']}`, "
        f"c1_runs=`{report['config']['c1_runs']}`, hardware=`{report['config']['hardware']}`, scale=`{report['config']['scale']}`, "
        f"renderers=`{','.join(report['config']['renderers'])}`",
        "",
        "| Scene | Renderer | Size | Frames | Default (s) | Default FPS | Painted / Held | 1T (s) | Speedup | Max RSS (MB) | Null (s) | 1T = 4T = default |",
        "|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|",
    ]
    for row in report["scenes"]:
        d = row["default"]
        c1 = row["concurrency_1"]
        painted = d["painted"] if d["painted"] is not None else "-"
        held = d["held"] if d["held"] is not None else "-"
        rss = f"{d['max_rss_mb']:.1f}" if d["max_rss_mb"] is not None else "-"
        null_s = f"{row['null_encoder']['wall_median_s']:.2f}" if row["null_encoder"] else "-"
        det = row["determinism"]
        det_str = "SKIP" if not det["checked"] else ("PASS" if det["passed"] else "FAIL")
        lines.append(
            f"| `{row['scene']}` | {row['renderer']} | {row['width']}x{row['height']} | {row['frames']} | "
            f"{d['wall_median_s']:.2f} | {d['fps_median']:.1f} | {painted}/{held} | "
            f"{c1['wall_median_s']:.2f} | {row['speedup_vs_1t']:.2f}x | {rss} | {null_s} | {det_str} |"
        )

    renderers = report["config"]["renderers"]
    if len(renderers) > 1:
        by_scene: dict[str, dict[str, dict[str, Any]]] = {}
        for row in report["scenes"]:
            by_scene.setdefault(row["scene"], {})[row["renderer"]] = row
        header = " | ".join(f"{name.upper()} (s) | {name.upper()} FPS" for name in renderers)
        compare = "cpu" in renderers and "gpu" in renderers
        lines.extend(["", "## Renderers side by side", ""])
        lines.append(f"| Scene | {header} |" + (" GPU vs CPU |" if compare else ""))
        lines.append("|---|" + "---:|---:|" * len(renderers) + ("---:|" if compare else ""))
        for scene_name, rows in by_scene.items():
            cells = []
            for name in renderers:
                default = rows[name]["default"]
                cells.append(f"{default['wall_median_s']:.2f} | {default['fps_median']:.1f}")
            line = f"| `{scene_name}` | " + " | ".join(cells) + " |"
            if compare:
                ratio = rows["cpu"]["default"]["wall_median_s"] / rows["gpu"]["default"]["wall_median_s"]
                line += f" {ratio:.2f}x |"
            lines.append(line)

    parity = report.get("parity") or []
    if parity:
        lines.extend(["", "## GPU vs CPU parity", ""])
        lines.append(f"Thresholds: PSNR >= {PARITY_PSNR_DB:g} dB and SSIM >= {PARITY_SSIM:g} on every compared frame.")
        lines.append("")
        lines.append("| Scene | Frames | Min PSNR (dB) | Min SSIM | Result |")
        lines.append("|---|---:|---:|---:|---|")
        for row in parity:
            psnr = "inf" if row["psnr_min_db"] is None else f"{row['psnr_min_db']:.2f}"
            lines.append(
                f"| `{row['scene']}` | {row['frames']} | {psnr} | {row['ssim_min']:.5f} | "
                f"{'PASS' if row['passed'] else 'FAIL'} |"
            )

    timings_rows = [row for row in report["scenes"] if row.get("timings")]
    if timings_rows:
        lines.extend(["", "## Stage timings", ""])
        for row in timings_rows:
            lines.append(f"- `{row['scene']}` ({row['renderer']}): `{json.dumps(row['timings'], sort_keys=True)}`")

    competitors = report.get("competitors") or []
    if competitors:
        lines.extend(["", "## Competitors", ""])
        lines.append("| Tool | Installed | Version | Status | Results |")
        lines.append("|---|---|---|---|---|")
        for comp in competitors:
            summary = "-"
            if comp["scenes"]:
                parts = []
                for sc in comp["scenes"]:
                    if sc["status"] == "ok":
                        parts.append(f"{sc['scene']}: {sc['wall_median_s']:.2f}s ({sc['fps_median']:.1f} fps)")
                    else:
                        parts.append(f"{sc['scene']}: {sc['status']}")
                summary = ", ".join(parts)
            lines.append(
                f"| `{comp['tool']}` | {'yes' if comp['installed'] else 'no'} | "
                f"{comp.get('version') or '-'} | {comp['status']} | {summary} |"
            )

    return "\n".join(lines) + "\n"


def renderer_list(text: str) -> list[str]:
    names = [name.strip() for name in text.split(",") if name.strip()]
    unknown = [name for name in names if name not in RENDERERS]
    if not names or unknown:
        raise argparse.ArgumentTypeError(f"expected auto, cpu, gpu or a comma-separated list of them, got {text!r}")
    return list(dict.fromkeys(names))


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Run reproducible supermotion benchmarks.")
    parser.add_argument("--bin", help="Path to supermotion release binary.")
    parser.add_argument(
        "--scenes",
        help=f"Comma-separated scenes to run (available: {', '.join(s.name for s in SCENES)}).",
    )
    parser.add_argument("--warmup", type=int, default=1, help="Warmup runs per scene (default: 1).")
    parser.add_argument("--runs", type=int, default=3, help="Measured runs per scene at default concurrency (default: 3).")
    parser.add_argument("--c1-runs", type=int, default=None, help="Measured runs per scene at --concurrency 1 (default: same as --runs).")
    parser.add_argument("--quick", action="store_true", help="Run 0 warmup and 1 measured run per configuration.")
    parser.add_argument("--hardware", default="auto", choices=["auto", "software", "videotoolbox"], help="Hardware encoder flag.")
    parser.add_argument("--scale", type=float, default=1.0, help="Render scale multiplier (default: 1.0).")
    parser.add_argument(
        "--renderer",
        type=renderer_list,
        default=["auto"],
        help="Painter: auto, cpu or gpu, or a comma-separated list such as cpu,auto,gpu to run each side by side (default: auto).",
    )
    parser.add_argument("--skip-parity", action="store_true", help="Skip the GPU vs CPU PSNR/SSIM check when both renderers run.")
    parser.add_argument("--skip-null", action="store_true", help="Skip --encoder null pass even when supported.")
    parser.add_argument("--skip-determinism", action="store_true", help="Skip the 1T vs 4T vs default frame-hashes verification.")
    parser.add_argument("--skip-competitors", action="store_true", help="Skip scanning PATH for competitor CLIs.")
    parser.add_argument("--competitor-dir", type=Path, help="Optional directory containing competitor fixtures per tool.")
    parser.add_argument("--no-time-wrapper", action="store_true", help="Do not wrap runs with /usr/bin/time for RSS/CPU.")
    parser.add_argument("--out-json", type=Path, help="Write full JSON benchmark report to PATH.")
    parser.add_argument("--out-md", type=Path, help="Write Markdown table report to PATH.")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.quick:
        args.warmup = 0
        args.runs = 1
        args.c1_runs = 1
    if args.runs < 1:
        print("bench/run.py: --runs must be at least 1", file=sys.stderr)
        return 2
    if args.warmup < 0:
        print("bench/run.py: --warmup must be 0 or more", file=sys.stderr)
        return 2
    if args.c1_runs is None:
        args.c1_runs = args.runs
    if args.c1_runs < 1:
        print("bench/run.py: --c1-runs must be at least 1", file=sys.stderr)
        return 2

    bench_dir = Path(__file__).resolve().parent
    repo_root = bench_dir.parent
    scenes_dir = bench_dir / "scenes"

    if args.scenes:
        requested = [name.strip() for name in args.scenes.split(",") if name.strip()]
        by_name = {s.name: s for s in SCENES}
        unknown = [name for name in requested if name not in by_name]
        if unknown:
            print(f"bench/run.py: unknown scene(s): {', '.join(unknown)}", file=sys.stderr)
            return 2
        selected_scenes = [by_name[name] for name in requested]
    else:
        selected_scenes = list(SCENES)

    try:
        binary = resolve_binary(args.bin, repo_root)
    except FileNotFoundError as error:
        print(f"bench/run.py: {error}", file=sys.stderr)
        return 1

    caps = detect_capabilities(binary)
    machine = collect_machine_info(binary)
    compare_dir = args.competitor_dir or (bench_dir / "compare")

    scene_reports: list[dict[str, Any]] = []
    parity_reports: list[dict[str, Any]] = []
    checks_ok = True
    run_parity = not args.skip_parity and "cpu" in args.renderer and "gpu" in args.renderer
    try:
        with tempfile.TemporaryDirectory(prefix="supermotion-bench-") as tmp:
            tmp_path = Path(tmp)
            for scene in selected_scenes:
                for renderer in args.renderer:
                    print(
                        f"running {scene.name} ({scene.width}x{scene.height}, {scene.frames} frames, {renderer})...",
                        file=sys.stderr,
                        flush=True,
                    )
                    row = benchmark_scene(binary, scenes_dir, scene, caps, args, tmp_path, renderer)
                    scene_reports.append(row)
                    if row["determinism"]["checked"] and not row["determinism"]["passed"]:
                        checks_ok = False
                if run_parity:
                    print(f"comparing {scene.name} on the GPU and the CPU...", file=sys.stderr, flush=True)
                    parity = parity_check(binary, scenes_dir, scene, args, tmp_path)
                    parity_reports.append(parity)
                    checks_ok = checks_ok and parity["passed"]
    except Exception as error:
        print(f"bench/run.py: {error}", file=sys.stderr)
        return 1

    competitors = (
        []
        if args.skip_competitors
        else detect_competitors(compare_dir if compare_dir.is_dir() else None, selected_scenes, args.runs)
    )

    report = {
        "schema": 2,
        "machine": machine,
        "capabilities": caps,
        "config": {
            "warmup": args.warmup,
            "runs": args.runs,
            "c1_runs": args.c1_runs,
            "hardware": args.hardware,
            "scale": args.scale,
            "renderers": args.renderer,
        },
        "scenes": scene_reports,
        "parity": parity_reports,
        "competitors": competitors,
    }

    markdown = format_markdown(report)
    print(markdown, end="")

    if args.out_md:
        args.out_md.parent.mkdir(parents=True, exist_ok=True)
        args.out_md.write_text(markdown, encoding="utf-8")
    if args.out_json:
        args.out_json.parent.mkdir(parents=True, exist_ok=True)
        args.out_json.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    return 0 if checks_ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
