#!/usr/bin/env python3
"""Measure the energy and CPU use of running processes, side by side.

Reads macOS's own per-process counters (proc_pid_rusage), the same data
Activity Monitor's energy figures come from: energy in nanojoules, CPU time,
and wakeups. No root, no dependencies.

Measure two builds at once so both see the same messages and the same machine
load, for example the iced build from `main` and the GPUI build:

    scripts/measure-energy.py -d 600 iced=12345 gpui=23456

A target is `LABEL=PID`, a PID, or a pattern matched against command lines
(`pgrep -f`). Results are printed as a table; `--csv FILE` also writes every
sample.
"""
import argparse
import csv
import ctypes
import ctypes.util
import subprocess
import sys
import time

RUSAGE_INFO_V6 = 6


class RusageInfoV6(ctypes.Structure):
    _fields_ = [
        ("ri_uuid", ctypes.c_uint8 * 16),
        ("ri_user_time", ctypes.c_uint64),
        ("ri_system_time", ctypes.c_uint64),
        ("ri_pkg_idle_wkups", ctypes.c_uint64),
        ("ri_interrupt_wkups", ctypes.c_uint64),
        ("ri_pageins", ctypes.c_uint64),
        ("ri_wired_size", ctypes.c_uint64),
        ("ri_resident_size", ctypes.c_uint64),
        ("ri_phys_footprint", ctypes.c_uint64),
        ("ri_proc_start_abstime", ctypes.c_uint64),
        ("ri_proc_exit_abstime", ctypes.c_uint64),
        ("ri_child_user_time", ctypes.c_uint64),
        ("ri_child_system_time", ctypes.c_uint64),
        ("ri_child_pkg_idle_wkups", ctypes.c_uint64),
        ("ri_child_interrupt_wkups", ctypes.c_uint64),
        ("ri_child_pageins", ctypes.c_uint64),
        ("ri_child_elapsed_abstime", ctypes.c_uint64),
        ("ri_diskio_bytesread", ctypes.c_uint64),
        ("ri_diskio_byteswritten", ctypes.c_uint64),
        ("ri_cpu_time_qos_default", ctypes.c_uint64),
        ("ri_cpu_time_qos_maintenance", ctypes.c_uint64),
        ("ri_cpu_time_qos_background", ctypes.c_uint64),
        ("ri_cpu_time_qos_utility", ctypes.c_uint64),
        ("ri_cpu_time_qos_legacy", ctypes.c_uint64),
        ("ri_cpu_time_qos_user_initiated", ctypes.c_uint64),
        ("ri_cpu_time_qos_user_interactive", ctypes.c_uint64),
        ("ri_billed_system_time", ctypes.c_uint64),
        ("ri_serviced_system_time", ctypes.c_uint64),
        ("ri_logical_writes", ctypes.c_uint64),
        ("ri_lifetime_max_phys_footprint", ctypes.c_uint64),
        ("ri_instructions", ctypes.c_uint64),
        ("ri_cycles", ctypes.c_uint64),
        ("ri_billed_energy", ctypes.c_uint64),
        ("ri_serviced_energy", ctypes.c_uint64),
        ("ri_interval_max_phys_footprint", ctypes.c_uint64),
        ("ri_runnable_time", ctypes.c_uint64),
        ("ri_flags", ctypes.c_uint64),
        ("ri_user_ptime", ctypes.c_uint64),
        ("ri_system_ptime", ctypes.c_uint64),
        ("ri_pinstructions", ctypes.c_uint64),
        ("ri_pcycles", ctypes.c_uint64),
        ("ri_energy_nj", ctypes.c_uint64),
        ("ri_penergy_nj", ctypes.c_uint64),
        ("ri_secure_time_in_system", ctypes.c_uint64),
        ("ri_secure_ptime_in_system", ctypes.c_uint64),
        ("ri_reserved", ctypes.c_uint64 * 12),
    ]


class Timebase(ctypes.Structure):
    _fields_ = [("numer", ctypes.c_uint32), ("denom", ctypes.c_uint32)]


libc = ctypes.CDLL(ctypes.util.find_library("c"), use_errno=True)
libproc = ctypes.CDLL(ctypes.util.find_library("proc") or "/usr/lib/libproc.dylib", use_errno=True)
libproc.proc_pid_rusage.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.POINTER(RusageInfoV6)]
_timebase = Timebase()
libc.mach_timebase_info(ctypes.byref(_timebase))
NS_PER_TICK = _timebase.numer / _timebase.denom


def sample(pid):
    info = RusageInfoV6()
    if libproc.proc_pid_rusage(pid, RUSAGE_INFO_V6, ctypes.byref(info)) != 0:
        return None
    return {
        "t": time.monotonic(),
        "cpu_s": (info.ri_user_time + info.ri_system_time) * NS_PER_TICK / 1e9,
        "energy_j": info.ri_energy_nj / 1e9,
        "wakeups": info.ri_pkg_idle_wkups + info.ri_interrupt_wkups,
        "footprint_mb": info.ri_phys_footprint / 1e6,
        "instructions": info.ri_instructions,
    }


def resolve(target):
    label, _, spec = target.rpartition("=")
    spec = spec or target
    if spec.isdigit():
        return (label or spec), int(spec)
    pids = [int(p) for p in subprocess.run(["pgrep", "-f", spec], capture_output=True, text=True).stdout.split()]
    pids = [p for p in pids if p != subprocess.os.getpid()]
    if len(pids) != 1:
        sys.exit(f"'{spec}' matches {len(pids)} processes; give a PID instead")
    return (label or spec), pids[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("targets", nargs="+", help="LABEL=PID, PID, or a command-line pattern")
    parser.add_argument("-d", "--duration", type=float, default=300, help="seconds to measure (default 300)")
    parser.add_argument("-i", "--interval", type=float, default=5, help="seconds between progress lines (default 5)")
    parser.add_argument("--csv", help="write every sample to this file")
    args = parser.parse_args()

    targets = [resolve(t) for t in args.targets]
    first = {label: sample(pid) for label, pid in targets}
    for label, pid in targets:
        if first[label] is None:
            sys.exit(f"cannot read process {pid} ({label})")
    rows = []
    last = dict(first)
    end = time.monotonic() + args.duration
    print(f"measuring {', '.join(f'{l} ({p})' for l, p in targets)} for {args.duration:.0f} s; Ctrl-C stops early")
    try:
        while time.monotonic() < end:
            time.sleep(min(args.interval, max(0.0, end - time.monotonic())))
            line = []
            for label, pid in targets:
                now = sample(pid)
                if now is None:
                    sys.exit(f"{label} ({pid}) exited")
                prev = last[label]
                dt = now["t"] - prev["t"] or 1e-9
                rows.append({"label": label, "elapsed_s": round(now["t"] - first[label]["t"], 3), **now})
                line.append(f"{label}: {1000 * (now['energy_j'] - prev['energy_j']) / dt:7.1f} mW "
                            f"{100 * (now['cpu_s'] - prev['cpu_s']) / dt:5.1f}% cpu "
                            f"{(now['wakeups'] - prev['wakeups']) / dt:6.1f} wk/s")
                last[label] = now
            print("  " + " | ".join(line), flush=True)
    except KeyboardInterrupt:
        print()

    print()
    print(f"{'build':<12}{'time s':>8}{'energy J':>10}{'avg mW':>9}{'cpu s':>8}{'avg cpu':>9}{'wakeups/s':>11}{'mem MB':>8}")
    for label, _ in targets:
        a, b = first[label], last[label]
        dt = b["t"] - a["t"] or 1e-9
        energy = b["energy_j"] - a["energy_j"]
        cpu = b["cpu_s"] - a["cpu_s"]
        print(f"{label:<12}{dt:8.0f}{energy:10.2f}{1000 * energy / dt:9.1f}{cpu:8.2f}{100 * cpu / dt:8.2f}%"
              f"{(b['wakeups'] - a['wakeups']) / dt:11.1f}{b['footprint_mb']:8.0f}")
    if args.csv and rows:
        with open(args.csv, "w", newline="") as f:
            writer = csv.DictWriter(f, fieldnames=list(rows[0]))
            writer.writeheader()
            writer.writerows(rows)
        print(f"\nsamples written to {args.csv}")


if __name__ == "__main__":
    main()
