#!/usr/bin/env python3
"""Run a local MLX model on three self-graded Ardia fixtures in a disposable Chrome copy."""

import argparse
import json
import os
import re
import shlex
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

import smoke_test as smoke

TASKS = ("calendar", "shop", "news")
COMMANDS = {"snapshot", "read", "click", "fill", "choose", "check", "press", "back", "scroll"}
PROTOCOL = (
    "You control a local test page. Reply ONLY one CLI command each turn, without prefix or explanation. "
    'Available: snapshot, snapshot -i, read, click @e3, fill @e4 "text", choose @e5 "option", check @e6, '
    "press Enter, back, scroll 600, done. Use @e refs from the latest page. After actions you get changes. "
    "If lost use snapshot. Complete the task using only these commands."
)
GUIDE = (
    ' Also available: form, find "text". Use form to inspect fields and options. Choose on the combobox '
    'ref with its exact option label. Fill one field at a time. Use YYYY-MM-DD dates and HH:MM times. '
    "When the form closes after you save, continue with the next item in the request. "
    "Never create an item twice. For radio buttons use click. If blocked inspect the dialog. "
    "If a command fails, inspect first. Do not repeat failed commands."
)


def command(line, guided):
    """Only page actions. Keep socket selection, local paths, scripts and navigation out of model output."""
    try:
        args = shlex.split(line)
    except ValueError:
        return None
    allowed = COMMANDS | {"find", "form"} if guided else COMMANDS
    if not args or args[0] not in allowed or any(a.startswith("--") or "://" in a for a in args):
        return None
    if args[0] in {"read", "back", "form"} and len(args) != 1:
        return None
    if args[0] in {"fill", "click", "choose", "check"} and (len(args) < 2 or not re.fullmatch("@e[0-9]+", args[1])):
        return None
    return args


def replay_calendar(app):
    """Replay the public calendar request through the CLI, independently of the model."""
    for title, day, start, end in (
        ("Pipeline review", 9, "10:00", "11:00"),
        ("Design partner call", 10, "14:00", "15:00"),
        ("Board prep", 11, "09:00", "10:30"),
        ("Q3 deck review", 12, "16:00", "17:00"),
        ("Investor update", 13, "11:00", "12:00"),
    ):
        commands = (
            f'click #add\nfill #f-title "{title}"\nchoose #f-cal Board\n'
            f'fill #f-date 2026-11-{day:02d}\nfill #f-start {start}\nfill #f-end {end}\nclick #save\n'
        )
        result = subprocess.run([app.cli_path, "batch"], input=commands, text=True, capture_output=True,
                                env=smoke.agent_env(app.socket, "calendar"), timeout=45)
        print("Replay", title, result.returncode, result.stderr[:200])
        if result.returncode:
            break


def plan_calendar(app, task, model, tokenizer, options):
    """Let the model select the form and map each requested item to its live refs."""
    from mlx_lm import generate

    def ask(content):
        prompt = tokenizer.apply_chat_template(
            [{"role": "user", "content": content}], add_generation_prompt=True, tokenize=False,
        )
        answer = generate(model, tokenizer, prompt=prompt, max_tokens=660, verbose=False).strip()
        print(answer)
        return answer

    def form():
        return app.cli("form", session=task["id"])["snapshot"]

    def ref(value, outline):
        if not isinstance(value, str) or not re.fullmatch("@?e[0-9]+", value):
            raise ValueError("Expected a form ref")
        key = value.removeprefix("@")
        if f"[ref={key}]" not in outline:
            raise ValueError(f"Unknown ref {key}")
        return "@" + key

    initial = form()
    first = ask(task["prompt"] + "\n" + initial +
                "\nWhich button opens the form? Reply only click @eN using an existing ref.")
    opener = ref(first.removeprefix("click "), initial)
    app.cli("click", opener, session=task["id"])
    instructions = (
        "Read the form and the request. Return JSON only: an object with keys submit (the @eN ref of "
        "the button that saves this form) and entries (an array of objects, one per requested item). "
        "Each entry maps every editable field's @eN ref to the value to enter. Use the combobox ref with "
        "its option label, ISO dates, HH:MM in 24-hour time and just the event name for the title. "
        "The title must EXCLUDE weekday, date and time. Example: for Lunch Sat Jul 3 1–2 PM the title is Lunch. "
        "Do not include button refs in entries.\n"
    )
    fields = form()
    reply = ask(instructions + fields + "\n" + task["prompt"])
    plan = json.loads(reply[reply.index("{"):reply.rindex("}") + 1])
    submit = ref(plan["submit"], fields)
    commands = []
    for i, entry in enumerate(plan["entries"]):
        if i:
            commands.append(("click", opener))
        for key, value in entry.items():
            target = ref(key, fields)
            if not isinstance(value, str) or value.startswith("-") or "://" in value or "\0" in value:
                raise ValueError("Expected a plain field value")
            row = next(line for line in fields.splitlines() if f"[ref={target[1:]}]" in line)
            commands.append(("choose" if "combobox" in row else "fill", target, value))
        commands.append(("click", submit))
    if len(commands) + 1 > options.steps:
        raise ValueError("Plan exceeds the action budget")
    for args in commands:
        app.cli(*args, session=task["id"])


def drive_model(app, task, model, tokenizer, options):
    from mlx_lm import generate

    name = task["id"]

    def cli(args):
        result = subprocess.run([str(app.cli_path), *args], env=smoke.agent_env(app.socket, name),
                                capture_output=True, text=True, timeout=32)
        return (result.stdout + result.stderr).strip()[:3400]

    messages = [
        {"role": "system", "content": PROTOCOL + (GUIDE if options.guided else "")},
        {"role": "user", "content": task["prompt"] + "\n" + cli(["snapshot"])},
    ]
    actions = []
    for step in range(options.steps):
        if len(messages) > 14:
            messages = messages[:2] + messages[-12:]
        prompt = tokenizer.apply_chat_template(messages, add_generation_prompt=True, tokenize=False)
        result = generate(model, tokenizer, prompt=prompt, max_tokens=60, verbose=False)
        line = result.strip().strip("`").split("\n")[0].removeprefix("openarc ")
        print(name, step, line, flush=True)
        if line == "done":
            break
        args = command(line, options.guided)
        observation = cli(args) if args else "Unknown command"
        print(observation[:170])
        if options.guided and args and args[0] in {"click", "fill", "choose", "press", "check"}:
            actions.append(line)
        messages.extend([{"role": "assistant", "content": line}, {"role": "user", "content": observation}])
        if options.guided and actions:
            messages[0]["content"] = PROTOCOL + GUIDE + "\nActions attempted in order: " + " | ".join(actions)


def evaluate(app, bench, task, model, tokenizer, options):
    name = task["id"]
    port = task["server"]["ports"][0] + options.offset
    base = f"http://127.0.0.1:{port}"
    server = subprocess.Popen(
        [sys.executable, "-I", f"tasks/{name}/server.py"], cwd=bench, stdout=subprocess.DEVNULL,
        env={"PATH": os.environ["PATH"], "BENCH_PORT_OFFSET": str(options.offset)},
    )

    try:
        for _ in range(50):
            time.sleep(0.1)
            if server.poll() is not None:
                raise RuntimeError(f"{name} server exited before reset")
            try:
                with urllib.request.urlopen(base + "/api/reset", data=b"", timeout=3):
                    break
            except OSError:
                continue
        else:
            raise RuntimeError(f"{name} fixture did not start")
        app.cli("open", base + "/", session=name)
        if options.calendar_replay:
            replay_calendar(app)
        elif options.calendar_plan:
            try:
                plan_calendar(app, task, model, tokenizer, options)
            except (ValueError, KeyError, AttributeError, TypeError, RuntimeError) as error:
                print("Plan stopped:", error)
        else:
            drive_model(app, task, model, tokenizer, options)
        with urllib.request.urlopen(base + "/api/check", timeout=5) as response:
            grade = json.load(response)
        print("GRADE", name, {k: grade.get(k) for k in ("pass", "matched", "total", "extra") if k in grade})
        (app.out_dir / (name + ".json")).write_text(json.dumps(grade, indent=2))
        app.cli("close", session=name)
        return grade["pass"]
    finally:
        server.terminate()
        server.wait(5)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("bench", type=Path, help="plugins/cli/bench from ardia-browser/plugins")
    parser.add_argument("model", nargs="?", type=Path, help="local MLX model directory")
    parser.add_argument("--calendar-replay", action="store_true", help="deterministic CLI run without a model")
    parser.add_argument("--steps", type=int, default=48)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--calendar-plan", action="store_true", help="plan all items against form refs in one reply")
    modes.add_argument("--guided", action="store_true", help="expose form and find with brief instructions")
    parser.add_argument("--offset", type=int, default=11000)
    options = parser.parse_args()
    if not (options.app / "Contents/Frameworks/OpenArc Framework.framework").is_dir():
        parser.error("The app needs the Chrome engine.")
    # Resolve calendar-dependent deadlines with the benchmark's own date rules.
    registry = subprocess.check_output(
        [sys.executable, "-I", "-c",
         "import json, runpy; r = runpy.run_path('harness/registry.py'); "
         "print(json.dumps({t['id']: dict(t, prompt=r['dated_prompt'](t)) for t in r['load']()}))"],
        cwd=options.bench, env={"PATH": os.environ["PATH"]}, text=True,
    )
    tasks = json.loads(registry)
    if options.calendar_replay:
        if options.model or options.guided or options.calendar_plan:
            parser.error("Use --calendar-replay without a model or another mode.")
        model = tokenizer = None
        names = ("calendar",)
    else:
        if not options.model:
            parser.error("Pass a local model path or use --calendar-replay.")
        from mlx_lm import load
        model, tokenizer = load(str(options.model.resolve(strict=True)))
        names = ("calendar",) if options.calendar_plan else TASKS
    output = Path(tempfile.mkdtemp(prefix="openarc-eval-")).resolve()
    print("Results", output)
    smoke.COPY_DIR = output / "copy"
    smoke.COPY_BUNDLE_ID += ".eval" + smoke.random_token()
    app = smoke.Instance(options.app.resolve(), output, None, smoke.FIXTURES / "extension", "chrome")
    watch = smoke.FocusWatch(lambda: app.pid)
    watch.start()
    try:
        app.prepare({})
        app.launch()
        app.wait_ready()
        original = next(t["id"] for t in app.cli("tabs") if t.get("selected"))
        passed = []
        for name in names:
            passed.append(evaluate(app, options.bench, tasks[name], model, tokenizer, options))
            if not any(t["id"] == original and t.get("selected") for t in app.cli("tabs")):
                raise RuntimeError(f"{name} displaced the selected tab")
    finally:
        watch.stop()
        print("Focus", len(watch.hits), watch.samples)
        app.stop()
        app.clean()
    return 0 if all(passed) and not watch.hits else 1


if __name__ == "__main__":
    sys.exit(main())
