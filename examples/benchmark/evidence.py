"""What a run of Sid saw and did, as the benchmark's judge reads it.

A run's folder holds a record of every step (`record::trace`): what the page reported, what the driving model was shown and
answered, and the picture of the screen before its actions. The judge believes nothing that no step shows, so each step
says what the run was shown, word for word, and only then what it said and did.
"""

from __future__ import annotations

import base64
import json
from pathlib import Path

# The judge reads 700,000 characters of a run's steps and cuts the middle out of a longer record: each step is held to its
# share of a little less.
ALL_STEPS = 650_000
# What an action says beside its kind that tells the judge nothing: where on the screen it was, and the harness's own marks.
UNTOLD = ("id", "x", "y", "scrollTo", "pageHeight", "zone", "holdOnChange")


def trace(task: str, outcome: dict) -> dict:
    """The run as `evaluation.judge_trace` takes it."""
    steps, pictures, places = [], [], []
    folder = Path(outcome["folder"]) if outcome.get("folder") else None
    before: set[str] = set()
    for leg in legs(folder):
        for entry in entries(leg):
            step = json.loads(entry.read_text())
            seen = shown(entry, step)
            steps.append((news(seen, before), did(step)))
            before = set(seen.splitlines())
            for picture in (entry.with_suffix(".jpg"), entry.with_suffix(".png")):
                if picture.exists():
                    pictures.append(picture)
                    places.append(len(steps))
        closing = leg / "closing.jpg"
        if closing.exists():
            steps.append(("", "The screen as the run left it."))
            pictures.append(closing)
            places.append(len(steps))
    share = ALL_STEPS // max(len(steps), 1)
    return {
        "agent_task": task,
        "final_result": answer(outcome, folder),
        "agent_steps": [clipped(seen, max(share - len(told), 1_000)) + told for seen, told in steps],
        "ground_truth": None,
        "screenshots_b64": [base64.b64encode(picture.read_bytes()).decode() for picture in pictures],
        "screenshot_steps": places,
        "screenshot_timing": "before",
        "output_files_text": None,
        "evidence_notes": [],
    }


def legs(folder: Path | None) -> list[Path]:
    """The browser runs of the request, in the order they began."""
    if not folder or not folder.is_dir():
        return []

    def began(leg: Path) -> str:
        session = leg / "session.json"
        return json.loads(session.read_text())["started"] if session.exists() else ""

    return sorted((path for path in folder.iterdir() if path.is_dir()), key=began)


def entries(leg: Path) -> list[Path]:
    """The records of a run's steps, in order (`001.json`; `001.model.json` beside it holds the step's model calls)."""
    return sorted((path for path in leg.glob("*.json") if path.stem.isdigit()), key=lambda path: int(path.stem))


def answer(outcome: dict, folder: Path | None) -> str:
    """What the person was told at the end; for a run that was cut short, that it was and what it had said last."""
    if outcome["done"]:
        return outcome["answer"]
    said = ""
    for leg in legs(folder):
        for entry in entries(leg):
            said = json.loads(entry.read_text()).get("message") or said
    return f"The run ended before it answered ({outcome['cut']}). {outcome['answer']}\nThe last thing it told the person: {said}".strip()


def shown(entry: Path, step: dict) -> str:
    """What the driving model was shown at the step: the page, the results of its last actions, and the pages it had read
    out of sight. A step the harness took by itself has the page alone."""
    calls = entry.with_suffix(".model.json")
    if calls.exists():
        driving = [call for call in json.loads(calls.read_text()) if not call.get("kind") and call.get("messages")]
        if driving:
            return driving[-1]["messages"][-1]["text"]
    page = entry.with_suffix(".page.txt")
    results = "\n".join(json.dumps(result, ensure_ascii=False) for result in step.get("results") or [])
    return f"Page: {step.get('title', '')} ({step.get('url', '')})\n{page.read_text() if page.exists() else ''}\n{results}".strip()


def news(seen: str, before: set[str]) -> str:
    """The lines the step before did not show: a page is shown again at every step, and most of it is as it was."""
    lines, held = [], 0
    for text in seen.splitlines():
        if text.strip() and text in before:
            held += 1
            continue
        if held:
            lines.append(f"[{held} lines as in the step before]")
            held = 0
        lines.append(text)
    if held:
        lines.append(f"[{held} lines as in the step before]")
    return "Shown to the agent:\n" + "\n".join(lines) + "\n"


def did(step: dict) -> str:
    """What the agent said and did at the step. Its own words are marked as such: they are no evidence."""
    told = []
    for name, key in (("The agent observed", "observation"), ("The agent's notes", "memo"), ("The agent said", "message")):
        if step.get(key):
            told.append(f"{name}: {step[key]}")
    for action in step.get("actions") or []:
        said = {key: value for key, value in action.items() if key not in UNTOLD and value not in (None, "", False)}
        told.append(f"Action: {json.dumps(said, ensure_ascii=False)}")
    for name, key in (("The agent answered", "answer"), ("The step failed", "error")):
        if step.get(key):
            told.append(f"{name}: {step[key]}")
    return "\n".join(told)


def clipped(text: str, most: int) -> str:
    """The start and the end of a long text, with what was left out said between them."""
    if len(text) <= most:
        return text
    half = most // 2
    return f"{text[:half]}\n[{len(text) - 2 * half} characters left out]\n{text[-half:]}"
