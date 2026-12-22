#!/usr/bin/env python3
"""Carries out the tasks of BU Bench V2.1 with Sid and has the benchmark's own judge score them.

The benchmark is not a part of this repository. Its tasks, judge and scoring are used as they are (`evaluation.py` in a
clone of https://github.com/browser-use/benchmark, installed with `uv sync`); this file carries each task out with Sid
(`main.rs` beside it) and writes down for the judge what the run saw and did (`evidence.py`).

    cargo build --release --example benchmark
    npm ci --prefix tests/browser
    uv run --project ../benchmark python examples/benchmark/bu_bench.py --benchmark ../benchmark --out ~/sid-bench/first

Two keys are read from the environment, and both are paid: OPENROUTER_API_KEY for the runs, OPENAI_API_KEY for the judge.
A task that was carried out or scored before is not paid for again: the same command goes on where it stopped. `--check`
says whether everything is in place and pays nothing.

The benchmark keeps its tasks encrypted, out of crawlers and training data. What this writes holds their plain text, so
`--out` may not lie in a repository.

The published scores were made with the benchmark's cloud browsers. Here it is this computer's Chrome, and the runner
solves no CAPTCHA, so a site that turns it away costs points: compare Sid with Sid first.
"""

from __future__ import annotations

import argparse
import asyncio
import collections
import importlib
import json
import os
import statistics
import subprocess
import sys
from pathlib import Path

import evidence

HERE = Path(__file__).resolve().parent
REPOSITORY = HERE.parent.parent
PLAYWRIGHT = REPOSITORY / "tests/browser/node_modules/playwright"
BENCHMARK = "BU_Bench_V2"
# The time the benchmark gives a task. A run is told of it by the runner; one that does not come back is stopped here.
MINUTES = 60
GRACE_SECONDS = 180


def arguments(given: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--benchmark", type=Path, required=True, help="the clone of the benchmark")
    parser.add_argument("--out", type=Path, required=True, help="where the runs and scores go, outside every repository")
    parser.add_argument("--tasks", type=int, help="this many tasks, spread evenly over the set; all of them without it")
    parser.add_argument("--ids", nargs="+", help="these tasks only")
    parser.add_argument("--parallel", type=int, default=3, help="how many tasks run at once, each with a Chrome of its own")
    parser.add_argument("--driving", default="~deepseek/deepseek-flash-latest", help="the model that drives, as OpenRouter names it")
    parser.add_argument("--runner", type=Path, default=REPOSITORY / "target/release/examples/benchmark")
    parser.add_argument("--no-judge", action="store_true", help="carry the tasks out and leave them unscored")
    parser.add_argument("--check", action="store_true", help="only say whether everything is in place")
    return parser.parse_args(given)


def chosen(tasks: list[dict], ids: list[str] | None, count: int | None) -> list[dict]:
    """The tasks asked for: these ids, else `count` of them spread evenly over the set, else all."""
    if ids:
        by_id = {task["task_id"]: task for task in tasks}
        unknown = [name for name in ids if name not in by_id]
        if unknown:
            raise SystemExit(f"The benchmark has no task {', '.join(unknown)}.")
        return [by_id[name] for name in ids]
    if count is None or count >= len(tasks):
        return tasks
    return [tasks[index * len(tasks) // count] for index in range(count)]


def missing(asked: argparse.Namespace) -> list[str]:
    """What has to be put in place first, in words."""
    needs = []
    if not asked.runner.is_file():
        needs.append(f"The runner is not built ({asked.runner}): cargo build --release --example benchmark")
    if not PLAYWRIGHT.is_dir():
        needs.append("Playwright is not installed: npm ci --prefix tests/browser")
    if not os.environ.get("OPENROUTER_API_KEY"):
        needs.append("OPENROUTER_API_KEY is not set: the runs are paid with it.")
    if not asked.no_judge and not os.environ.get("OPENAI_API_KEY"):
        needs.append("OPENAI_API_KEY is not set: the judge is paid with it (or --no-judge).")
    out = asked.out.expanduser().resolve()
    if any((folder / ".git").exists() for folder in [out, *out.parents]):
        needs.append(f"{out} lies in a repository, and the benchmark asks not to publish its tasks.")
    return needs


def read(path: Path) -> dict | None:
    return json.loads(path.read_text()) if path.exists() else None


def write(path: Path, value: dict) -> None:
    """Written beside and moved over, so that a stop in the middle leaves no half of it."""
    path.parent.mkdir(parents=True, exist_ok=True)
    beside = path.with_suffix(".writing")
    beside.write_text(json.dumps(value, indent=2, ensure_ascii=False))
    beside.replace(path)


async def carry_out(task: dict, folder: Path, asked: argparse.Namespace) -> dict:
    """Has the runner do the task, and gives what it says of it (`run::Outcome`)."""
    runs = folder / "runs"
    runs.mkdir(parents=True, exist_ok=True)
    wanted = {"task": task["confirmed_task"], "runs": str(runs), "driving": asked.driving, "minutes": MINUTES}
    # The judge's key is none of the run's business.
    environment = {name: value for name, value in os.environ.items() if name != "OPENAI_API_KEY"}
    with open(folder / "runner.log", "ab") as log:
        process = await asyncio.create_subprocess_exec(
            str(asked.runner), stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE, stderr=log, env=environment
        )
        try:
            said, _ = await asyncio.wait_for(process.communicate(json.dumps(wanted).encode()), MINUTES * 60 + GRACE_SECONDS)
        except asyncio.TimeoutError:
            process.kill()
            await process.wait()
            raise RuntimeError("the runner did not come back") from None
    if process.returncode:
        raise RuntimeError(f"the runner failed: see {folder / 'runner.log'}")
    outcome = json.loads(said)
    # A run that never came to a page (no credit left, a key refused) says nothing of Sid: it is left to be done again.
    if not outcome["done"] and not evidence.legs(outcome):
        raise RuntimeError(f"the run did not begin: {outcome['answer']}")
    write(folder / "outcome.json", outcome)
    return outcome


async def one(task: dict, asked: argparse.Namespace, evaluation, judge, gate: asyncio.Semaphore) -> dict:
    """Carries one task out and has it scored, each only when it was not before."""
    name = task["task_id"]
    folder = asked.out / name
    result = {"task_id": name}
    try:
        async with gate:
            outcome = read(folder / "outcome.json") or await carry_out(task, folder, asked)
        trace = evidence.trace(task["confirmed_task"], outcome)
        result.update({key: outcome[key] for key in ("done", "cut", "seconds", "cost")}, steps=len(trace["agent_steps"]))
        if judge is not None:
            score = read(folder / "score.json")
            if score is None:
                score = await evaluation.judge_trace(task, trace, judge, BENCHMARK, artifact_dir=folder / "judge")
                write(folder / "score.json", score)
            result["score"] = score["score"]
    except Exception as error:  # One task's failure is told of and leaves the others alone.
        result["error"] = f"{type(error).__name__}: {error}"
    print(line(result), flush=True)
    return result


def line(result: dict) -> str:
    """One task, in one line."""
    if "error" in result:
        return f"{result['task_id']}  {result['error']}"
    score = f"{result['score'] * 100:5.1f}" if "score" in result else "    -"
    return f"{result['task_id']}  {score}  {result['seconds']:6.0f} s  ${result['cost']:.4f}  {result['steps']:3} steps  {result['cut']}".rstrip()


def summary(results: list[dict]) -> dict:
    """The set in numbers. A task with no score is not a zero: it is counted apart."""
    ran = [result for result in results if "cost" in result]
    scores = [result["score"] for result in ran if "score" in result]
    return {
        "tasks": len(results),
        "carried_out": len(ran),
        "scored": len(scores),
        "score": round(100 * statistics.mean(scores), 1) if scores else None,
        "whole": sum(score == 1 for score in scores),
        "cut": dict(collections.Counter(result["cut"] for result in ran if result["cut"])),
        "cost": round(sum(result["cost"] for result in ran), 4),
        "cost_per_task": round(statistics.mean(result["cost"] for result in ran), 4) if ran else None,
        "median_seconds": round(statistics.median(result["seconds"] for result in ran), 1) if ran else None,
    }


def commit(folder: Path) -> str:
    """Which commit a checkout is at, marked when files in it were changed."""
    asked = subprocess.run(["git", "-C", str(folder), "describe", "--always", "--dirty", "--exclude=*"], capture_output=True, text=True)
    return asked.stdout.strip()


async def main(asked: argparse.Namespace) -> int:
    asked.out, asked.benchmark = asked.out.expanduser().resolve(), asked.benchmark.expanduser().resolve()
    sys.path.insert(0, str(asked.benchmark))
    evaluation = importlib.import_module("evaluation")
    tasks = chosen(evaluation.load_tasks(BENCHMARK), asked.ids, asked.tasks)
    needs = missing(asked)
    print(f"{len(tasks)} tasks, driven by {asked.driving}, {asked.parallel} at once")
    if needs or asked.check:
        print("\n".join(needs) or "Everything is in place.")
        return 1 if needs else 0
    judge = None if asked.no_judge else evaluation.create_judge(BENCHMARK)
    gate = asyncio.Semaphore(asked.parallel)
    results = await asyncio.gather(*(one(task, asked, evaluation, judge, gate) for task in tasks))
    told = {"driving": asked.driving, "harness": commit(REPOSITORY), "benchmark": commit(asked.benchmark), **summary(results)}
    write(asked.out / "results.json", {**told, "results": results})
    print(json.dumps(told, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(asyncio.run(main(arguments())))
