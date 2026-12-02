#!/usr/bin/env python3
"""
Dependency Audit (cargo-audit, optional cargo-deny, osv-scanner) & Nuclei Localhost DAST Scan.
Discovers security binaries portably via OUFM_TOOLS_BIN, repo-local .tools/bin, or system PATH,
and saves unedited JSON reports to OUFM_DEP_AUDIT_OUT and OUFM_NUCLEI_OUT.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
CARGO_LOCK = REPO_ROOT / "Cargo.lock"
PNPM_LOCK = REPO_ROOT / "web" / "pnpm-lock.yaml"
DEP_OUT = Path(
    os.environ.get(
        "OUFM_DEP_AUDIT_OUT",
        str(REPO_ROOT / "academic" / "data" / "dependency_audit.json"),
    )
)
NUCLEI_OUT = Path(
    os.environ.get(
        "OUFM_NUCLEI_OUT",
        str(REPO_ROOT / "academic" / "data" / "nuclei_scan.json"),
    )
)
TARGET_URL = os.environ.get("OUFM_URL", "http://127.0.0.1:8080")


def resolve_tool(name: str) -> str | None:
    """Resolve a security CLI binary via OUFM_TOOLS_BIN, repo .tools/bin, or system PATH."""
    search_dirs: list[Path] = []
    tools_bin = os.environ.get("OUFM_TOOLS_BIN")
    if tools_bin:
        search_dirs.append(Path(tools_bin))
    tools_dir = os.environ.get("OUFM_TOOLS_DIR")
    if tools_dir:
        search_dirs.append(Path(tools_dir) / "bin")
    search_dirs.append(REPO_ROOT / ".tools" / "bin")

    exe_names = [f"{name}.exe", name] if os.name == "nt" else [name]
    for directory in search_dirs:
        for exe_name in exe_names:
            candidate = directory / exe_name
            if candidate.is_file():
                return str(candidate)

    return shutil.which(name)


def run_cmd(args: list[str], cwd: Path | None = None, timeout: int = 60) -> dict[str, Any]:
    t0 = time.perf_counter()
    try:
        proc = subprocess.run(
            args,
            cwd=str(cwd) if cwd else None,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
        )
        return {
            "command": [Path(args[0]).name, *args[1:]],
            "exit_code": proc.returncode,
            "timed_out": False,
            "duration_ms": round((time.perf_counter() - t0) * 1000.0, 2),
            "stdout": proc.stdout,
            "stderr": proc.stderr,
        }
    except subprocess.TimeoutExpired as exc:
        return {
            "command": [Path(args[0]).name, *args[1:]],
            "exit_code": None,
            "timed_out": True,
            "duration_ms": round((time.perf_counter() - t0) * 1000.0, 2),
            "stdout": (
                exc.stdout.decode("utf-8", errors="replace")
                if isinstance(exc.stdout, bytes)
                else (exc.stdout or "")
            ),
            "stderr": (
                exc.stderr.decode("utf-8", errors="replace")
                if isinstance(exc.stderr, bytes)
                else (exc.stderr or "")
            ),
        }
    except Exception as exc:
        return {
            "command": [Path(args[0]).name, *args[1:]],
            "exit_code": -1,
            "timed_out": False,
            "duration_ms": round((time.perf_counter() - t0) * 1000.0, 2),
            "stdout": "",
            "stderr": str(exc),
        }


def try_json(text: str) -> Any:
    try:
        return json.loads(text) if text.strip() else None
    except json.JSONDecodeError:
        return None


def main() -> int:
    cargo_audit_exe = resolve_tool("cargo-audit")
    cargo_deny_exe = resolve_tool("cargo-deny")
    osv_exe = resolve_tool("osv-scanner")
    nuclei_exe = resolve_tool("nuclei")

    missing = [
        name
        for name, path in [
            ("cargo-audit", cargo_audit_exe),
            ("osv-scanner", osv_exe),
            ("nuclei", nuclei_exe),
        ]
        if not path
    ]
    if missing:
        print(
            f"[ERROR] Missing required security tool(s): {', '.join(missing)}. "
            "Install them on PATH, place binaries in .tools/bin, or set OUFM_TOOLS_BIN.",
            file=sys.stderr,
        )
        return 1

    assert cargo_audit_exe and osv_exe and nuclei_exe

    print("[1/3] Running cargo-audit (--no-fetch offline local RustSec DB) on Cargo.lock...")
    ca_raw = run_cmd(
        [cargo_audit_exe, "audit", "--no-fetch", "--json", "--file", str(CARGO_LOCK)],
        cwd=REPO_ROOT,
        timeout=60,
    )
    ca_json = try_json(ca_raw["stdout"])
    ca_vulns = []
    ca_warnings = {}
    if isinstance(ca_json, dict):
        ca_vulns = (ca_json.get("vulnerabilities") or {}).get("list") or []
        ca_warnings = ca_json.get("warnings") or {}

    cargo_deny_summary: dict[str, Any] = {"installed": bool(cargo_deny_exe)}
    if cargo_deny_exe and (REPO_ROOT / "deny.toml").is_file():
        print("      Running cargo-deny check against deny.toml...")
        cd_raw = run_cmd([cargo_deny_exe, "check"], cwd=REPO_ROOT, timeout=60)
        cargo_deny_summary = {
            "installed": True,
            "exit_code": cd_raw["exit_code"],
            "duration_ms": cd_raw["duration_ms"],
            "stderr_excerpt": cd_raw["stderr"][:600],
        }

    print("[2/3] Running osv-scanner on Cargo.lock and web/pnpm-lock.yaml...")
    osv_cargo_raw = run_cmd(
        [osv_exe, "scan", "source", "--format=json", f"--lockfile={CARGO_LOCK}"],
        cwd=REPO_ROOT,
        timeout=60,
    )
    osv_cargo_json = try_json(osv_cargo_raw["stdout"])

    osv_web_raw = run_cmd(
        [osv_exe, "scan", "source", "--format=json", f"--lockfile={PNPM_LOCK}"],
        cwd=REPO_ROOT,
        timeout=60,
    )
    osv_web_json = try_json(osv_web_raw["stdout"])

    def summarize_osv(parsed: Any, stderr_text: str) -> dict[str, Any]:
        m = re.search(r"found\s+(\d+)\s+packages", stderr_text or "")
        stderr_pkgs = int(m.group(1)) if m else None
        if not isinstance(parsed, dict):
            return {
                "parsed": False,
                "vulnerabilities_count": None,
                "packages_scanned": stderr_pkgs,
                "vulnerabilities": [],
            }
        vulns = []
        pkgs = 0
        for res in parsed.get("results") or []:
            for pkg in res.get("packages") or []:
                pkgs += 1
                pinfo = pkg.get("package") or {}
                for v in pkg.get("vulnerabilities") or []:
                    vulns.append(
                        {
                            "package": pinfo.get("name"),
                            "version": pinfo.get("version"),
                            "ecosystem": pinfo.get("ecosystem"),
                            "id": v.get("id"),
                            "aliases": v.get("aliases"),
                            "summary": v.get("summary"),
                        }
                    )
        return {
            "parsed": True,
            "packages_scanned": stderr_pkgs if stderr_pkgs is not None else pkgs,
            "vulnerabilities_count": len(vulns),
            "vulnerabilities": vulns,
        }

    dep_report = {
        "suite": "oufm_dependency_audit_v4",
        "executed_at_utc": datetime.now(timezone.utc).isoformat(),
        "lockfiles": {
            "rust_cargo_lock": "Cargo.lock",
            "web_lockfile": "web/pnpm-lock.yaml",
            "web_lockfile_note": "Frontend uses pnpm (web/pnpm-lock.yaml); web/package-lock.json is not used.",
        },
        "cargo_audit": {
            "exit_code": ca_raw["exit_code"],
            "duration_ms": ca_raw["duration_ms"],
            "timed_out": ca_raw["timed_out"],
            "database_advisory_count": (ca_json or {}).get("database", {}).get("advisory-count")
            if isinstance(ca_json, dict)
            else None,
            "lockfile_package_count": (ca_json or {}).get("lockfile", {}).get("dependency-count")
            if isinstance(ca_json, dict)
            else None,
            "vulnerabilities_found": (ca_json or {}).get("vulnerabilities", {}).get("count")
            if isinstance(ca_json, dict)
            else None,
            "vulnerabilities": [
                {
                    "id": v.get("advisory", {}).get("id"),
                    "package": v.get("package", {}).get("name"),
                    "version": v.get("package", {}).get("version"),
                    "title": v.get("advisory", {}).get("title"),
                    "cvss": v.get("advisory", {}).get("cvss"),
                }
                for v in ca_vulns
            ],
            "warning_counts": {k: len(v) if isinstance(v, list) else v for k, v in ca_warnings.items()},
            "stderr_excerpt": ca_raw["stderr"][:600],
        },
        "cargo_deny": cargo_deny_summary,
        "osv_scanner_rust": {
            "exit_code": osv_cargo_raw["exit_code"],
            "duration_ms": osv_cargo_raw["duration_ms"],
            "summary": summarize_osv(osv_cargo_json, osv_cargo_raw["stderr"]),
            "stderr_excerpt": osv_cargo_raw["stderr"][:600],
        },
        "osv_scanner_web_pnpm": {
            "exit_code": osv_web_raw["exit_code"],
            "duration_ms": osv_web_raw["duration_ms"],
            "summary": summarize_osv(osv_web_json, osv_web_raw["stderr"]),
            "stderr_excerpt": osv_web_raw["stderr"][:600],
        },
    }

    DEP_OUT.parent.mkdir(parents=True, exist_ok=True)
    DEP_OUT.write_text(json.dumps(dep_report, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"Saved dependency audit -> {DEP_OUT}")

    print("[3/3] Running nuclei safe localhost DAST check (misconfig, headers, exposure)...")
    templates_dir = Path(
        os.environ.get("OUFM_NUCLEI_TEMPLATES", str(Path.home() / "nuclei-templates"))
    )
    templates_present = templates_dir.is_dir()
    rel_templates = [
        Path("http") / "misconfiguration" / "http-missing-security-headers.yaml",
        Path("http") / "misconfiguration" / "xss-deprecated-header.yaml",
        Path("http") / "misconfiguration" / "x-backend-server-header-detect.yaml",
        Path("http") / "misconfiguration" / "directory-listing-no-host-header.yaml",
        Path("http") / "exposures" / "files",
        Path("http") / "exposures" / "configs",
    ]
    selected_templates = [templates_dir / rel for rel in rel_templates if (templates_dir / rel).exists()]

    nuc_args = [nuclei_exe, "-u", TARGET_URL]
    if selected_templates:
        for tp in selected_templates:
            nuc_args.extend(["-t", str(tp)])
        nuc_args.extend(["-tags", "misconfig,headers,exposure"])
    else:
        nuc_args.extend(["-tags", "misconfig,headers,exposure"])
    nuc_args.extend(
        [
            "-silent",
            "-duc",
            "-ni",
            "-timeout",
            "5",
            "-rl",
            "200",
            "-c",
            "50",
            "-jsonl",
        ]
    )
    nuc_raw = run_cmd(nuc_args, cwd=REPO_ROOT, timeout=45)

    findings = []
    for line in nuc_raw["stdout"].splitlines():
        line = line.strip()
        if not line:
            continue
        parsed = try_json(line)
        if isinstance(parsed, dict):
            findings.append(
                {
                    "template_id": parsed.get("template-id"),
                    "name": (parsed.get("info") or {}).get("name"),
                    "severity": (parsed.get("info") or {}).get("severity"),
                    "matched_at": parsed.get("matched-at"),
                    "matcher_name": parsed.get("matcher-name"),
                    "type": parsed.get("type"),
                }
            )
        else:
            findings.append({"raw": line})

    severity_counts: dict[str, int] = {}
    for fnd in findings:
        sev = str(fnd.get("severity") or "unknown").lower()
        severity_counts[sev] = severity_counts.get(sev, 0) + 1

    nuclei_report = {
        "suite": "oufm_nuclei_localhost_dast_v4",
        "target": TARGET_URL,
        "executed_at_utc": datetime.now(timezone.utc).isoformat(),
        "templates_present": templates_present,
        "template_targets": [str(tp.relative_to(templates_dir)) for tp in selected_templates],
        "exit_code": nuc_raw["exit_code"],
        "timed_out": nuc_raw["timed_out"],
        "duration_ms": nuc_raw["duration_ms"],
        "findings_count": len(findings),
        "severity_counts": severity_counts,
        "findings": findings,
        "stderr_excerpt": nuc_raw["stderr"][:1000],
    }

    NUCLEI_OUT.parent.mkdir(parents=True, exist_ok=True)
    NUCLEI_OUT.write_text(json.dumps(nuclei_report, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"Saved nuclei scan -> {NUCLEI_OUT}")
    print(
        f"Summary: cargo-audit vulns={dep_report['cargo_audit']['vulnerabilities_found']}, "
        f"osv-rust vulns={dep_report['osv_scanner_rust']['summary']['vulnerabilities_count']}, "
        f"osv-web vulns={dep_report['osv_scanner_web_pnpm']['summary']['vulnerabilities_count']}, "
        f"nuclei findings={len(findings)} (timed_out={nuc_raw['timed_out']}, templates_present={templates_present})"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
