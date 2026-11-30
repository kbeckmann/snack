#!/usr/bin/env python3
"""Turn a macOS `sample` report into a flamegraph (SVG) and a short summary.

    scripts/flamegraph.py report.txt [-o out.svg] [--thread main|all]

`sample` records every thread's stack each interval, running or blocked, so
time spent waiting (for a drawable, a lock, the run loop) shows up too. One
sample is one interval (1 ms with `sample <pid> <secs> 1`).

Frames are colored by where they come from:
  orange  Snack          purple  iced / winit      blue    wgpu / Metal / GPU
  green   Rust std/tokio  yellow  macOS frameworks  gray    idle waiting
Hover a frame for its full name, sample count and share.
"""
import argparse
import html
import re
import subprocess
import sys

ROW = 17
WIDTH = 1600
FONT = 11

IDLE = re.compile(r"mach_msg|__psynch_cvwait|__semwait_signal|__workq_kernreturn|kevent|__select|"
                  r"__ulock_wait|semaphore_wait|semaphore_timedwait|CFRunLoopServiceMachPort|nanosleep|__psynch_mutexwait")


DEMANGLED = {}


def demangle_all(names):
    """Demangle Rust (v0 and legacy) and C++ names in one `c++filt` call."""
    todo = sorted({n for n in names if re.match(r"_?_[RZ]", n) and n not in DEMANGLED})
    if not todo:
        return
    try:
        out = subprocess.run(["c++filt"], input="\n".join(todo), capture_output=True, text=True, check=True).stdout.split("\n")
    except (OSError, subprocess.CalledProcessError):
        return
    for name, plain in zip(todo, out):
        DEMANGLED[name] = re.sub(r"::h[0-9a-f]{16}$", "", plain.strip()) or name


def demangle(name):
    return DEMANGLED.get(name, name)


def simplify(name):
    """Shorter names: no generic arguments, at most the last three path parts."""
    name = demangle(name)
    if name.startswith("<"):  # <Type as Trait>::method -> Type::method
        depth = 0
        for i, ch in enumerate(name):
            depth += (ch == "<") - (ch == ">")
            if depth == 0:
                inner, d = name[1:i], 0
                for j, c in enumerate(inner):
                    d += (c == "<") - (c == ">")
                    if d == 0 and inner.startswith(" as ", j):
                        inner = inner[:j]
                        break
                name = inner.lstrip("&*").replace("mut ", "").replace("dyn ", "") + name[i + 1:]
                break
    depth, out = 0, []
    for ch in name:  # drop <...> generic arguments
        if ch == "<":
            depth += 1
            if depth == 1:
                out.append("<…>")
            continue
        if ch == ">" and depth:
            depth -= 1
            continue
        if depth == 0:
            out.append(ch)
    name = "".join(out).replace("<…><…>", "<…>").replace("{closure#0}", "{closure}")
    if "::" in name and not name.startswith("<"):
        name = "::".join(name.split("::")[-3:])
    return name


def category(name, lib):
    name = demangle(name)
    full = f"{name} {lib}"
    if IDLE.search(name):
        return "idle"
    if re.search(r"\bsnack::|\(in snack\)", full) and not re.search(r"iced|winit|wgpu|naga|cosmic|tokio|std::|core::|alloc::", name):
        return "snack"
    if re.search(r"iced|winit|cosmic_text|cryoglyph|lilt", name):
        return "iced"
    if re.search(r"wgpu|naga|metal|Metal|MTL|CAMetal|QuartzCore|IOGPU|AGX|IOSurface", full):
        return "gpu"
    if re.search(r"std::|core::|alloc::|tokio|futures|parking_lot|crossbeam", name):
        return "rust"
    return "system"


COLORS = {
    "snack": (240, 150, 60), "iced": (160, 120, 220), "gpu": (80, 150, 230),
    "rust": (110, 190, 110), "system": (225, 200, 80), "idle": (175, 175, 175),
}


class Node:
    __slots__ = ("name", "lib", "count", "children")

    def __init__(self, name, lib, count):
        self.name, self.lib, self.count, self.children = name, lib, count, []


LINE = re.compile(r"^(?P<indent>[ +!:|]*?)(?P<count>\d+) (?P<rest>.*)$")


def parse(path):
    """The `Call graph:` section as one tree per thread."""
    threads, stack, in_graph = [], [], False
    for raw in open(path, encoding="utf-8", errors="replace"):
        line = raw.rstrip("\n")
        if line.startswith("Call graph:"):
            in_graph = True
            continue
        if not in_graph:
            continue
        if not line.strip() or line.startswith("Total number in stack"):
            if threads:
                break
            continue
        m = LINE.match(line)
        if not m:
            continue
        depth = (len(m.group("indent")) - 4) // 2
        rest = m.group("rest")
        lib_m = re.search(r"\(in ([^)]+)\)", rest)
        lib = lib_m.group(1) if lib_m else ""
        name = re.split(r"\s{2}\(in |\s+\[0x|\s+\+ \d", rest)[0].strip()
        node = Node(name, lib, int(m.group("count")))
        if depth <= 0:
            label = "main thread" if re.search(r"com\.apple\.main-thread|^Thread_\d+: main$", rest.strip()) else re.sub(r"\s+", " ", rest).strip()
            node.name, node.lib = label, ""
            threads.append(node)
            stack = [node]
            continue
        while len(stack) > depth:
            stack.pop()
        if stack:
            stack[-1].children.append(node)
        stack.append(node)
    return threads


def self_counts(node, path, out):
    """Folded stacks: (path, self samples)."""
    here = path + [(simplify(node.name), node.lib)]
    child = sum(c.count for c in node.children)
    if node.count - child > 0:
        out.append((here, node.count - child))
    for c in node.children:
        self_counts(c, here, out)


def render(roots, title, out_path):
    total = sum(r.count for r in roots)
    root = Node(title, "", total)
    root.children = roots
    rects, max_depth = [], 0

    def walk(node, x, depth):
        nonlocal max_depth
        w = node.count / total * WIDTH
        if w < 0.3:
            return
        max_depth = max(max_depth, depth)
        rects.append((x, depth, w, node))
        cx = x
        for c in sorted(node.children, key=lambda c: -c.count):
            walk(c, cx, depth + 1)
            cx += c.count / total * WIDTH

    walk(root, 0, 0)
    height = (max_depth + 1) * ROW + 40
    svg = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height}" font-family="Menlo,monospace" font-size="{FONT}">',
           f'<rect width="100%" height="100%" fill="#fbfbfb"/>',
           f'<text x="8" y="16" font-size="13" font-weight="bold">{html.escape(title)} — {total} samples</text>']
    for x, depth, w, node in rects:
        y = 28 + depth * ROW  # top-down (icicle): callers above callees
        short = simplify(node.name)
        r, g, b = COLORS[category(node.name, node.lib)] if depth else (200, 200, 200)
        tip = f"{demangle(node.name)}{'  (' + node.lib + ')' if node.lib else ''}\n{node.count} samples ({node.count / total * 100:.1f}%)"
        svg.append(f'<g><title>{html.escape(tip)}</title><rect x="{x:.1f}" y="{y}" width="{max(w - 0.5, 0.5):.1f}" height="{ROW - 1}" fill="rgb({r},{g},{b})" rx="2"/>')
        chars = int((w - 6) / (FONT * 0.62))
        if chars >= 3:
            label = short if len(short) <= chars else short[:chars - 1] + "…"
            svg.append(f'<text x="{x + 3:.1f}" y="{y + 12}">{html.escape(label)}</text>')
        svg.append("</g>")
    svg.append("</svg>")
    open(out_path, "w").write("\n".join(svg))


def summary(roots, limit=15):
    """Where the time went: heaviest non-idle self frames with their caller."""
    folded = []
    for r in roots:
        self_counts(r, [], folded)
    total = sum(r.count for r in roots)
    idle = sum(n for path, n in folded if IDLE.search(path[-1][0]))
    by_frame = {}
    for path, n in folded:
        if IDLE.search(path[-1][0]):
            continue
        key = " ← ".join(p[0] for p in reversed(path[-3:]))
        by_frame[key] = by_frame.get(key, 0) + n
    print(f"{total} samples; idle/waiting {idle} ({idle / max(total, 1) * 100:.0f}%), busy {total - idle}")
    print("busiest:")
    for key, n in sorted(by_frame.items(), key=lambda kv: -kv[1])[:limit]:
        print(f"{n:7d}  {n / max(total, 1) * 100:5.1f}%  {key}")
    # Blocking waits outside the run loop: what the thread waited in, by caller.
    waits = {}
    for path, n in folded:
        if not IDLE.search(path[-1][0]) or any("CFRunLoopRun" in p[0] or "workq" in p[0] for p in path[-8:]):
            continue
        callers = [p[0] for p in path[:-1] if not re.match(r"_?_?(dispatch|semaphore|pthread|usleep|nanosleep|mach_msg)", p[0])]
        key = " ← ".join(reversed(callers[-3:]))
        waits[key] = waits.get(key, 0) + n
    if waits:
        print("blocked in (not the idle run loop):")
        for key, n in sorted(waits.items(), key=lambda kv: -kv[1])[:8]:
            print(f"{n:7d}  {n / max(total, 1) * 100:5.1f}%  {key}")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("report")
    ap.add_argument("-o", "--out", help="SVG path (default: next to the report)")
    ap.add_argument("--thread", default="main", choices=["main", "all"])
    args = ap.parse_args()
    threads = parse(args.report)
    if not threads:
        sys.exit("no call graph found in the report")
    names, todo = [], list(threads)
    while todo:
        node = todo.pop()
        names.append(node.name)
        todo.extend(node.children)
    demangle_all(names)
    roots = [t for t in threads if t.name == "main thread"] if args.thread == "main" else threads
    if not roots:
        sys.exit("no main thread in the report")
    out = args.out or re.sub(r"\.txt$", "", args.report) + f"-{args.thread}.svg"
    render(roots, f"Snack {args.thread} thread{'s' if args.thread == 'all' else ''}", out)
    summary(roots)
    print(f"flamegraph: {out}")


if __name__ == "__main__":
    main()
