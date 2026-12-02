#!/usr/bin/env python3
"""Summarise Foxhound v0.8.2 performance logs, before and after a change.

The engine writes one ``game-*.log`` per run under the Leila logs directory.
This tool reads those logs without modifying them and reports the metrics the
engine already records: frame rate, per-second frame-time percentiles,
submission preparation cost, list-thread count, texture-queue lock waits,
VRAM/RAM pressure and GPU busy time.

Only the Python standard library is required.

Examples
--------
    python engine/tools/analyze_foxhound_log.py game-before.log
    python engine/tools/analyze_foxhound_log.py game-before.log game-after.log
    python engine/tools/analyze_foxhound_log.py game-after.log --skip 60 --last 300
    python engine/tools/analyze_foxhound_log.py game-after.log --json > after.json

With more than one log the first is the baseline and the others are shown
with their delta against it. The logs must cover the same save, scene, route,
graphics settings and duration for the comparison to mean anything.
"""

from __future__ import annotations

import argparse
import json
import re
import statistics
import sys
from dataclasses import dataclass, field
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import Iterable

ANSI = re.compile(r"\x1b\[[0-9;]*m")
STAMP = re.compile(r"^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?)Z\s")

FPS = re.compile(
    r"(?P<fps>\d+(?:\.\d+)?) fps, (?P<ms>\d+(?:\.\d+)?) ms/frame "
    r"\((?P<prep>\d+(?:\.\d+)?) preparing: "
    r"copies (?P<copies_ms>\d+(?:\.\d+)?) ms (?P<copies_mb>\d+(?:\.\d+)?) MB, "
    r"textures (?P<tex_ms>\d+(?:\.\d+)?) ms (?P<tex_mb>\d+(?:\.\d+)?) MB; "
    r"(?P<gpu_ms>\d+(?:\.\d+)?) on the GPU; "
    r"(?P<back_ms>\d+(?:\.\d+)?) copying back (?P<back_mb>\d+(?:\.\d+)?) MB\)"
)
FRAME_TIMES = re.compile(
    r"frame times: (?P<frames>\d+) frames, median (?P<median>[\d.]+) ms, "
    r"p95 (?P<p95>[\d.]+), p99 (?P<p99>[\d.]+), longest (?P<longest>[\d.]+); "
    r"(?P<over50>\d+) over 50 ms, (?P<over100>\d+) over 100 ms"
)
THREADS = re.compile(
    r"list calls are written down and translated by threads of ours "
    r"\(VICTORY_THIN=[^)]*\)\s*threads=(\d+)"
)
LIST_WORK = re.compile(
    r"list calls translated by threads of ours per frame \(VICTORY_THIN\): "
    r"(\d+) in ([\d.]+) ms"
)
SUBMIT_PREP = re.compile(r"preparing per frame, the submitting thread: ([\d.]+) ms")
ASYNC_SUBMIT = re.compile(
    r"submissions prepared by a thread of ours, per frame "
    r"\(VICTORY_ASYNC_SUBMIT\): ([\d.]+) in [\d.]+ presents.*?"
    r"that thread worked ([\d.]+) ms"
)
QUEUE_WAIT = re.compile(r"the texture queue's lock in the last 5 seconds:.*?waited for ([\d.]+) ms")
QUEUE_HELD = re.compile(r"held ([\d.]+) ms taking the slots due")
GPU_BUSY = re.compile(r"the card about (\d+)% busy by this count")
GPU_IDLE_BEHIND = re.compile(
    r"([\d.]+) ms of that while the submitting thread was working "
    r"\(the card idle behind us\)"
)
VRAM = re.compile(
    r"the card's own: budget (\d+) MB, in use (\d+) MB.*?"
    r"the PC's shared with the card: budget (\d+) MB, in use (\d+) MB"
)
VRAM_LAST = re.compile(
    r"at the last look (\d+) MB of the card's and (\d+) MB of the PC's shared memory were in use"
)
HOST_PRESSURE = re.compile(r"physical_free_mib=(\d+) available_commit_mib=(\d+)")
DROPPED = re.compile(r"dropped (\d+) without a host pipeline")


@dataclass
class Sample:
    """One numeric observation, kept with its timestamp for filtering."""

    at: datetime
    values: tuple[float, ...]


@dataclass
class Report:
    path: Path
    first: datetime | None = None
    last: datetime | None = None
    threads: int | None = None
    fps: list[Sample] = field(default_factory=list)
    frame_times: list[Sample] = field(default_factory=list)
    list_work: list[Sample] = field(default_factory=list)
    submit_prep: list[Sample] = field(default_factory=list)
    async_submit: list[Sample] = field(default_factory=list)
    queue_wait: list[Sample] = field(default_factory=list)
    queue_held: list[Sample] = field(default_factory=list)
    gpu_busy: list[Sample] = field(default_factory=list)
    gpu_idle_behind: list[Sample] = field(default_factory=list)
    vram: list[Sample] = field(default_factory=list)
    vram_last: list[Sample] = field(default_factory=list)
    host_pressure: list[Sample] = field(default_factory=list)
    dropped: list[Sample] = field(default_factory=list)
    warnings: dict[str, int] = field(default_factory=dict)

    def window(self, start: datetime | None, end: datetime | None) -> "Report":
        def keep(samples: Iterable[Sample]) -> list[Sample]:
            return [
                s
                for s in samples
                if (start is None or s.at >= start) and (end is None or s.at <= end)
            ]

        return Report(
            path=self.path,
            first=start or self.first,
            last=end or self.last,
            threads=self.threads,
            fps=keep(self.fps),
            frame_times=keep(self.frame_times),
            list_work=keep(self.list_work),
            submit_prep=keep(self.submit_prep),
            async_submit=keep(self.async_submit),
            queue_wait=keep(self.queue_wait),
            queue_held=keep(self.queue_held),
            gpu_busy=keep(self.gpu_busy),
            gpu_idle_behind=keep(self.gpu_idle_behind),
            vram=keep(self.vram),
            vram_last=keep(self.vram_last),
            host_pressure=keep(self.host_pressure),
            dropped=keep(self.dropped),
            warnings=dict(self.warnings),
        )


def parse_stamp(line: str) -> datetime | None:
    match = STAMP.match(line)
    if not match:
        return None
    text = match.group(1)
    if "." in text:
        head, frac = text.split(".", 1)
        frac = (frac + "000000")[:6]
        text = f"{head}.{frac}"
    try:
        return datetime.fromisoformat(text).replace(tzinfo=timezone.utc)
    except ValueError:
        return None


def number(value: str) -> float:
    return float(value)


def read_log(path: Path) -> Report:
    report = Report(path=path)
    with path.open("r", encoding="utf-8", errors="replace") as handle:
        for raw in handle:
            line = ANSI.sub("", raw)
            at = parse_stamp(line)
            if at is None:
                continue
            if report.first is None:
                report.first = at
            report.last = at

            if match := FPS.search(line):
                report.fps.append(
                    Sample(
                        at,
                        (
                            number(match["fps"]),
                            number(match["ms"]),
                            number(match["prep"]),
                            number(match["copies_ms"]),
                            number(match["copies_mb"]),
                            number(match["tex_ms"]),
                            number(match["tex_mb"]),
                            number(match["gpu_ms"]),
                            number(match["back_ms"]),
                            number(match["back_mb"]),
                        ),
                    )
                )
            if match := FRAME_TIMES.search(line):
                report.frame_times.append(
                    Sample(
                        at,
                        (
                            number(match["frames"]),
                            number(match["median"]),
                            number(match["p95"]),
                            number(match["p99"]),
                            number(match["longest"]),
                            number(match["over50"]),
                            number(match["over100"]),
                        ),
                    )
                )
            if match := THREADS.search(line):
                report.threads = int(match[1])
            if match := LIST_WORK.search(line):
                report.list_work.append(Sample(at, (number(match[1]), number(match[2]))))
            if match := SUBMIT_PREP.search(line):
                report.submit_prep.append(Sample(at, (number(match[1]),)))
            if match := ASYNC_SUBMIT.search(line):
                report.async_submit.append(Sample(at, (number(match[1]), number(match[2]))))
            if match := QUEUE_WAIT.search(line):
                report.queue_wait.append(Sample(at, (number(match[1]),)))
            if match := QUEUE_HELD.search(line):
                report.queue_held.append(Sample(at, (number(match[1]),)))
            if match := GPU_BUSY.search(line):
                report.gpu_busy.append(Sample(at, (number(match[1]),)))
            if match := GPU_IDLE_BEHIND.search(line):
                report.gpu_idle_behind.append(Sample(at, (number(match[1]),)))
            if match := VRAM.search(line):
                report.vram.append(
                    Sample(at, tuple(number(match[i]) for i in range(1, 5)))
                )
            if match := VRAM_LAST.search(line):
                report.vram_last.append(Sample(at, (number(match[1]), number(match[2]))))
            if match := HOST_PRESSURE.search(line):
                report.host_pressure.append(Sample(at, (number(match[1]), number(match[2]))))
            if match := DROPPED.search(line):
                report.dropped.append(Sample(at, (number(match[1]),)))

            for key, needle in (
                ("out_of_vram", "out of VRAM"),
                ("exceeded_vram_budget", "Exceeded VRAM budget"),
                ("texture_no_room", "textures made in the PC's memory, the card having no room"),
                ("no_room", "no room"),
                ("staging_deferred", "staging deferred"),
            ):
                if needle in line:
                    report.warnings[key] = report.warnings.get(key, 0) + 1
    return report


def mean(samples: list[Sample], index: int) -> float | None:
    if not samples:
        return None
    return statistics.fmean(s.values[index] for s in samples)


def maximum(samples: list[Sample], index: int) -> float | None:
    return max((s.values[index] for s in samples), default=None)


def minimum(samples: list[Sample], index: int) -> float | None:
    return min((s.values[index] for s in samples), default=None)


def weighted_frame_time(report: Report, index: int) -> float | None:
    buckets = report.frame_times
    frames = sum(s.values[0] for s in buckets)
    if frames <= 0:
        return None
    return sum(s.values[index] * s.values[0] for s in buckets) / frames


def duration_seconds(report: Report) -> float | None:
    if report.first is None or report.last is None:
        return None
    return (report.last - report.first).total_seconds()


def summary(report: Report) -> dict[str, object]:
    frames = sum(s.values[0] for s in report.frame_times)
    return {
        "log": str(report.path),
        "first": report.first.isoformat() if report.first else None,
        "last": report.last.isoformat() if report.last else None,
        "duration_s": duration_seconds(report),
        "list_threads": report.threads,
        "fps_intervals": len(report.fps),
        "fps_mean": mean(report.fps, 0),
        "fps_min": minimum(report.fps, 0),
        "fps_max": maximum(report.fps, 0),
        "frametime_mean_ms": mean(report.fps, 1),
        "preparing_mean_ms": mean(report.fps, 2),
        "copy_cpu_mean_ms": mean(report.fps, 3),
        "copy_cpu_mean_mb": mean(report.fps, 4),
        "texture_mean_ms": mean(report.fps, 5),
        "texture_mean_mb": mean(report.fps, 6),
        "gpu_mean_ms": mean(report.fps, 7),
        "copy_back_mean_ms": mean(report.fps, 8),
        "copy_back_mean_mb": mean(report.fps, 9),
        "frame_time_buckets": len(report.frame_times),
        "frames_counted": frames,
        "median_of_bucket_medians_ms": statistics.median(
            s.values[1] for s in report.frame_times
        )
        if report.frame_times
        else None,
        "p95_weighted_ms": weighted_frame_time(report, 2),
        "p95_worst_bucket_ms": maximum(report.frame_times, 2),
        "p99_weighted_ms": weighted_frame_time(report, 3),
        "p99_worst_bucket_ms": maximum(report.frame_times, 3),
        "longest_ms": maximum(report.frame_times, 4),
        "over_50ms": sum(s.values[5] for s in report.frame_times),
        "over_100ms": sum(s.values[6] for s in report.frame_times),
        "list_calls_per_frame": mean(report.list_work, 0),
        "list_ms_per_frame": mean(report.list_work, 1),
        "submit_prep_mean_ms": mean(report.submit_prep, 0),
        "async_submit_per_frame": mean(report.async_submit, 0),
        "async_submit_worked_mean_ms": mean(report.async_submit, 1),
        "queue_lock_wait_mean_ms": mean(report.queue_wait, 0),
        "queue_lock_wait_max_ms": maximum(report.queue_wait, 0),
        "queue_lock_due_held_mean_ms": mean(report.queue_held, 0),
        "gpu_busy_mean_pct": mean(report.gpu_busy, 0),
        "gpu_busy_max_pct": maximum(report.gpu_busy, 0),
        "gpu_idle_behind_mean_ms": mean(report.gpu_idle_behind, 0),
        "vram_budget_last_mb": report.vram[-1].values[0] if report.vram else None,
        "vram_used_last_mb": report.vram[-1].values[1] if report.vram else None,
        "vram_used_max_mb": maximum(report.vram, 1),
        "shared_used_last_mb": report.vram[-1].values[3] if report.vram else None,
        "shared_used_max_mb": maximum(report.vram, 3),
        "vram_last_used_max_mb": maximum(report.vram_last, 0),
        "shared_last_used_max_mb": maximum(report.vram_last, 1),
        "physical_free_min_mib": minimum(report.host_pressure, 0),
        "available_commit_min_mib": minimum(report.host_pressure, 1),
        "dropped_draws": int(sum(s.values[0] for s in report.dropped)),
        "warnings": report.warnings,
    }


def fmt(value: object, digits: int = 2) -> str:
    if value is None:
        return "-"
    if isinstance(value, float):
        return f"{value:.{digits}f}"
    if isinstance(value, int):
        return str(value)
    return str(value)


def print_summary(report: Report) -> None:
    data = summary(report)
    print(f"\n== {report.path} ==")
    print(
        f"window {fmt(data['first'])} .. {fmt(data['last'])} "
        f"({fmt(data['duration_s'], 1)} s), list threads {fmt(data['list_threads'])}"
    )
    print(
        f"FPS mean {fmt(data['fps_mean'])} "
        f"(min {fmt(data['fps_min'])}, max {fmt(data['fps_max'])}), "
        f"frametime mean {fmt(data['frametime_mean_ms'])} ms"
    )
    print(
        f"frametime p95 {fmt(data['p95_weighted_ms'])} ms weighted "
        f"(worst bucket {fmt(data['p95_worst_bucket_ms'])}), "
        f"p99 {fmt(data['p99_weighted_ms'])} ms weighted "
        f"(worst bucket {fmt(data['p99_worst_bucket_ms'])}), "
        f"longest {fmt(data['longest_ms'])} ms"
    )
    print(
        f"frames {fmt(data['frames_counted'], 0)} in {fmt(data['frame_time_buckets'], 0)} "
        f"one-second buckets, over 50 ms {fmt(data['over_50ms'], 0)}, "
        f"over 100 ms {fmt(data['over_100ms'], 0)}"
    )
    print(
        f"preparing {fmt(data['preparing_mean_ms'])} ms/frame, "
        f"submit thread {fmt(data['submit_prep_mean_ms'])} ms, "
        f"async worker {fmt(data['async_submit_worked_mean_ms'])} ms "
        f"for {fmt(data['async_submit_per_frame'])} submissions"
    )
    print(
        f"list work {fmt(data['list_ms_per_frame'])} ms/frame for "
        f"{fmt(data['list_calls_per_frame'], 0)} calls"
    )
    print(
        f"queue lock waited {fmt(data['queue_lock_wait_mean_ms'])} ms mean / "
        f"{fmt(data['queue_lock_wait_max_ms'])} ms max, "
        f"held {fmt(data['queue_lock_due_held_mean_ms'])} ms for due slots"
    )
    print(
        f"GPU busy {fmt(data['gpu_busy_mean_pct'], 0)}% mean / "
        f"{fmt(data['gpu_busy_max_pct'], 0)}% max, "
        f"card idle behind CPU {fmt(data['gpu_idle_behind_mean_ms'])} ms/frame"
    )
    print(
        f"VRAM {fmt(data['vram_used_last_mb'], 0)} / "
        f"{fmt(data['vram_budget_last_mb'], 0)} MB, max {fmt(data['vram_used_max_mb'], 0)} MB; "
        f"shared {fmt(data['shared_used_last_mb'], 0)} MB, max {fmt(data['shared_used_max_mb'], 0)} MB"
    )
    print(
        f"host pressure: physical free min {fmt(data['physical_free_min_mib'], 0)} MiB, "
        f"commit min {fmt(data['available_commit_min_mib'], 0)} MiB; "
        f"dropped draws {fmt(data['dropped_draws'], 0)}"
    )
    warnings = data["warnings"] or {}
    if warnings:
        print("warnings: " + ", ".join(f"{k}={v}" for k, v in sorted(warnings.items())))
    else:
        print("warnings: none matched")


DELTA_KEYS = (
    ("fps_mean", "mean FPS", False),
    ("frametime_mean_ms", "mean frametime ms", True),
    ("p95_weighted_ms", "p95 ms", True),
    ("p99_weighted_ms", "p99 ms", True),
    ("over_100ms", "frames >100 ms", True),
    ("preparing_mean_ms", "preparing ms", True),
    ("submit_prep_mean_ms", "submit thread ms", True),
    ("async_submit_worked_mean_ms", "async worker ms", True),
    ("list_ms_per_frame", "list ms/frame", True),
    ("queue_lock_wait_mean_ms", "queue wait ms", True),
    ("gpu_busy_mean_pct", "GPU busy %", False),
    ("vram_used_max_mb", "VRAM max MB", True),
    ("physical_free_min_mib", "physical free min MiB", False),
)


def print_deltas(reports: list[Report]) -> None:
    if len(reports) < 2:
        return
    base = summary(reports[0])
    print("\n== delta against the first log ==")
    header = f"{'metric':<24}"
    for report in reports:
        header += f"{report.path.name:>22}"
    print(header)
    for key, label, lower_is_better in DELTA_KEYS:
        row = f"{label:<24}"
        first = base.get(key)
        for index, report in enumerate(reports):
            value = summary(report).get(key)
            if index == 0 or value is None or first is None or first == 0:
                row += f"{fmt(value):>22}"
            else:
                delta = value - first
                pct = 100.0 * delta / first
                sign = "+" if delta >= 0 else ""
                row += f"{sign}{delta:.2f} ({sign}{pct:.1f}%)".rjust(22)
        print(row)
    print(
        "Note: p95/p99 are frame-count-weighted means of the engine's "
        "per-second buckets, not exact whole-run percentiles."
    )


def parse_clock(text: str | None, reference: datetime | None) -> datetime | None:
    if not text:
        return None
    text = text.strip()
    try:
        if "T" in text:
            parsed = datetime.fromisoformat(text.replace("Z", "+00:00"))
            if parsed.tzinfo is None:
                parsed = parsed.replace(tzinfo=timezone.utc)
            return parsed.astimezone(timezone.utc)
        clock = datetime.strptime(text, "%H:%M:%S")
        if reference is None:
            return None
        return reference.replace(
            hour=clock.hour,
            minute=clock.minute,
            second=clock.second,
            microsecond=0,
        )
    except ValueError:
        raise SystemExit(f"cannot parse time {text!r}; use HH:MM:SS or an ISO timestamp")


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description="Summarise Foxhound v0.8.2 game logs and compare runs."
    )
    parser.add_argument("logs", nargs="+", type=Path, help="game-*.log files")
    parser.add_argument("--start", help="keep samples at or after HH:MM:SS or ISO time")
    parser.add_argument("--end", help="keep samples at or before HH:MM:SS or ISO time")
    parser.add_argument(
        "--skip",
        type=float,
        default=0.0,
        help="drop this many seconds from the start (after shader preloading)",
    )
    parser.add_argument(
        "--last",
        type=float,
        default=None,
        help="keep only this many seconds at the end of the log",
    )
    parser.add_argument("--json", action="store_true", help="print machine-readable JSON")
    args = parser.parse_args(argv)

    reports = [read_log(path) for path in args.logs]
    filtered: list[Report] = []
    for report in reports:
        start = parse_clock(args.start, report.first)
        end = parse_clock(args.end, report.first)
        if args.skip and report.first is not None:
            skipped = report.first + timedelta(seconds=args.skip)
            start = max(start, skipped) if start else skipped
        if args.last is not None and report.last is not None:
            tail = report.last - timedelta(seconds=args.last)
            end = min(end, tail) if end else tail
        window = report.window(start, end)
        if not window.fps and not window.frame_times:
            print(f"warning: no frame samples in {report.path}", file=sys.stderr)
        filtered.append(window)

    if args.json:
        payload = [summary(report) for report in filtered]
        print(json.dumps(payload if len(payload) > 1 else payload[0], indent=2))
        return 0

    for report in filtered:
        print_summary(report)
    print_deltas(filtered)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
