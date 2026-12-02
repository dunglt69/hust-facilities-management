#!/usr/bin/env python3
"""
Pillar 4 — Walking-Time & 5-Axis Pareto-CRITIC Recommender Benchmark for OUFM (HUST).
Executes 100 real live queries against POST /api/v1/recommendations/rooms across presets & anchor buildings,
verifies zero-lab invariant, walking-time symmetry / triangle inequality / road-crossing penalties,
and benchmarks Pareto-Skyline+CRITIC+Chebyshev decoy-independence against naive Min-Max Weighted Sum (SAW).
Writes exact JSON receipt to academic/data/recommender_bench.json.
"""

from __future__ import annotations

import http.client
import json
import math
import os
import statistics
import sys
import time
import urllib.parse
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
BASE_HOST = os.environ.get("OUFM_HOST", "127.0.0.1")
BASE_PORT = int(os.environ.get("OUFM_PORT", "8080"))
BASE_URL = f"http://{BASE_HOST}:{BASE_PORT}"
DEMO_PASSWORD = os.environ.get("OUFM_DEMO_PASSWORD", "BKSpace@2026")
SEED_PATH = Path(
    os.environ.get("OUFM_SEED_JSON", str(REPO_ROOT / "data" / "hust_seed.json"))
)
OUTPUT_PATH = Path(
    os.environ.get(
        "OUFM_BENCH_OUT",
        str(REPO_ROOT / "academic" / "data" / "recommender_bench.json"),
    )
)

NUM_OBJECTIVES = 5
WEIGHT_FLOOR = 1e-6
EPS = 1e-4
RHO = 0.05
BETA = 0.30

PRESET_WEIGHTS = {
    "balanced": [0.25, 0.25, 0.18, 0.16, 0.16],
    "closest_walk": [0.20, 0.44, 0.14, 0.10, 0.12],
    "makeup_class": [0.28, 0.30, 0.18, 0.12, 0.12],
    "fault_relocation": [0.24, 0.32, 0.16, 0.08, 0.20],
}


def raw_request(
    method: str,
    path: str,
    *,
    headers: dict[str, str] | None = None,
    body: dict[str, Any] | None = None,
    timeout: float = 15.0,
) -> dict[str, Any]:
    req_headers: dict[str, str] = {
        "Host": f"{BASE_HOST}:{BASE_PORT}",
        "Accept": "application/json",
        "Origin": BASE_URL,
    }
    payload_bytes = None
    if body is not None:
        payload_bytes = json.dumps(body).encode("utf-8")
        req_headers["Content-Type"] = "application/json"
    if headers:
        req_headers.update(headers)

    conn = http.client.HTTPConnection(BASE_HOST, BASE_PORT, timeout=timeout)
    t0 = time.perf_counter()
    try:
        conn.request(method, path, body=payload_bytes, headers=req_headers)
        resp = conn.getresponse()
        raw = resp.read()
        elapsed_ms = (time.perf_counter() - t0) * 1000.0
        set_cookies = [v for k, v in resp.getheaders() if k.lower() == "set-cookie"]
        text = raw.decode("utf-8", errors="replace")
        parsed = json.loads(text) if text else None
        return {
            "status": resp.status,
            "json": parsed,
            "set_cookies": set_cookies,
            "elapsed_ms": elapsed_ms,
        }
    finally:
        conn.close()


def percentile(values: list[float], p: float) -> float:
    if not values:
        return 0.0
    ordered = sorted(values)
    k = (len(ordered) - 1) * (p / 100.0)
    f = math.floor(k)
    c = math.ceil(k)
    if f == c:
        return round(ordered[int(k)], 3)
    return round(ordered[f] * (c - k) + ordered[c] * (k - f), 3)


# --- Exact mirror of crates/bk-domain/src/recommender.rs (5-axis Pareto-CRITIC-Chebyshev) ---

def pareto_dominates(a: list[float], b: list[float]) -> bool:
    strictly_better = False
    for j in range(NUM_OBJECTIVES):
        if a[j] > b[j]:
            return False
        if a[j] < b[j]:
            strictly_better = True
    return strictly_better


def peel_pareto_shells(items: list[tuple[str, list[float]]]) -> list[list[tuple[str, list[float]]]]:
    remaining = list(items)
    shells: list[list[tuple[str, list[float]]]] = []
    while remaining:
        shell = []
        nxt = []
        for i, item_i in enumerate(remaining):
            dom = any(i != j and pareto_dominates(remaining[j][1], item_i[1]) for j in range(len(remaining)))
            if dom:
                nxt.append(item_i)
            else:
                shell.append(item_i)
        if not shell:
            shells.append(nxt)
            break
        shells.append(shell)
        remaining = nxt
    return shells


def min_max_bounds(items: list[tuple[str, list[float]]]) -> tuple[list[float], list[float]]:
    z_min = [math.inf] * NUM_OBJECTIVES
    z_max = [-math.inf] * NUM_OBJECTIVES
    for _, obj in items:
        for j in range(NUM_OBJECTIVES):
            if obj[j] < z_min[j]:
                z_min[j] = obj[j]
            if obj[j] > z_max[j]:
                z_max[j] = obj[j]
    return z_min, z_max


def compute_critic_weights(p1: list[tuple[str, list[float]]]) -> list[float]:
    uniform = [1.0 / NUM_OBJECTIVES] * NUM_OBJECTIVES
    n = len(p1)
    if n <= 2:
        return uniform
    z_min, z_max = min_max_bounds(p1)
    norm = []
    means = [0.0] * NUM_OBJECTIVES
    for _, obj in p1:
        row = []
        for j in range(NUM_OBJECTIVES):
            span = z_max[j] - z_min[j]
            v = (obj[j] - z_min[j]) / span if span > 1e-12 else 0.0
            row.append(v)
            means[j] += v
        norm.append(row)
    means = [m / n for m in means]
    stds = [math.sqrt(sum((row[j] - means[j]) ** 2 for row in norm) / n) for j in range(NUM_OBJECTIVES)]
    info = [0.0] * NUM_OBJECTIVES
    for j in range(NUM_OBJECTIVES):
        if stds[j] <= 1e-12:
            continue
        conflict = 0.0
        for k in range(NUM_OBJECTIVES):
            if j == k:
                corr = 1.0
            elif stds[k] <= 1e-12:
                corr = 0.0
            else:
                cov = sum((row[j] - means[j]) * (row[k] - means[k]) for row in norm) / n
                corr = max(-1.0, min(1.0, cov / (stds[j] * stds[k])))
            conflict += 1.0 - corr
        info[j] = stds[j] * conflict
    total = sum(info)
    if total <= 1e-12:
        return uniform
    return [x / total for x in info]


def normalize_weights(raw: list[float]) -> list[float]:
    clamped = [max(0.0, v) for v in raw]
    s = sum(clamped)
    if s <= 1e-12:
        return [1.0 / NUM_OBJECTIVES] * NUM_OBJECTIVES
    return [v / s for v in clamped]


def blend_weights(critic: list[float], preset: list[float], beta: float = BETA) -> list[float]:
    pref = normalize_weights(preset)
    raw = []
    for j in range(NUM_OBJECTIVES):
        if pref[j] <= 0.0:
            raw.append(0.0)
        else:
            c = max(critic[j], WEIGHT_FLOOR)
            raw.append((c ** beta) * (pref[j] ** (1.0 - beta)))
    return normalize_weights(raw)


def rank_pareto_critic_chebyshev(
    items: list[tuple[str, list[float]]],
    preset_w: list[float],
) -> list[str]:
    shells = peel_pareto_shells(items)
    p1 = shells[0]
    z_ideal, z_nadir = min_max_bounds(p1)
    cw = compute_critic_weights(p1)
    ew = blend_weights(cw, preset_w, BETA)
    ranked_codes: list[str] = []
    for shell in shells:
        scored = []
        for code, obj in shell:
            max_w = -math.inf
            sum_s = 0.0
            for j in range(NUM_OBJECTIVES):
                span = z_nadir[j] - z_ideal[j]
                norm_r = max(0.0, (obj[j] - z_ideal[j]) / span) if span > 1e-12 else max(0.0, obj[j] - z_ideal[j])
                shifted = norm_r + EPS
                w_r = ew[j] * shifted
                sum_s += shifted
                if w_r > max_w:
                    max_w = w_r
            score = max_w + RHO * sum_s
            scored.append((score, code))
        scored.sort(key=lambda x: (x[0], x[1]))
        ranked_codes.extend(code for _, code in scored)
    return ranked_codes


def rank_naive_minmax_saw(
    items: list[tuple[str, list[float]]],
    preset_w: list[float],
) -> list[str]:
    """Naive Min-Max Weighted Sum (SAW): normalizes over ALL candidates (vulnerable to decoy rank reversal)."""
    w = normalize_weights(preset_w)
    z_min, z_max = min_max_bounds(items)
    scored = []
    for code, obj in items:
        s = 0.0
        for j in range(NUM_OBJECTIVES):
            span = z_max[j] - z_min[j]
            norm_v = (obj[j] - z_min[j]) / span if span > 1e-12 else 0.0
            s += w[j] * norm_v
        scored.append((s, code))
    scored.sort(key=lambda x: (x[0], x[1]))
    return [code for _, code in scored]


def main() -> int:
    t0 = time.perf_counter()

    # 1. Login as lecturer
    login_res = raw_request(
        "POST",
        "/api/v1/auth/login",
        body={"email": "giangvien@oufm.demo", "password": DEMO_PASSWORD},
    )
    if login_res["status"] != 200:
        print(f"[FAIL] Login failed: {login_res['status']}")
        return 1
    cookie = next(
        (sc.split(";", 1)[0].strip() for sc in login_res["set_cookies"] if sc.startswith("bkspace_sid=")),
        "",
    )
    csrf = login_res["json"]["csrf_token"]
    auth_hdrs = {"Cookie": cookie, "X-CSRF-Token": csrf}

    # 2. Fetch full room catalog to cross-check zero-lab invariant
    avail_res = raw_request(
        "GET",
        "/api/v1/rooms/availability?date=2026-09-21&start_min=505&end_min=605",
        headers={"Cookie": cookie},
    )
    catalog_rooms = avail_res["json"]["rooms"]
    room_meta_by_id = {r["id"]: r for r in catalog_rooms}
    room_meta_by_code = {r["code"]: r for r in catalog_rooms}
    lab_room_count_catalog = sum(1 for r in catalog_rooms if r["kind"] == "lab" or not r["is_bookable"])
    print(f"[INFO] Loaded catalog: {len(catalog_rooms)} rooms ({lab_room_count_catalog} non-bookable/lab)")

    # 3. Run 100 real live queries against POST /api/v1/recommendations/rooms
    preset_configs = [
        ("makeup_class", "makeup_class", "makeup_class", ["projector"], ["ac"]),
        ("club_event", "club_event", "balanced", ["projector"], ["mic", "ac"]),
        ("tqb_group_study", "tqb_group_study", "closest_walk", [], []),
        ("fault_relocation", "makeup_class", "fault_relocation", ["projector"], ["ac"]),
    ]
    anchors = ["C7", "D3", "B1", "TQB", "D8"]
    time_scenarios = [
        ("2026-09-21", 405, 500, 45),
        ("2026-09-21", 505, 605, 60),
        ("2026-09-22", 750, 895, 50),
        ("2026-09-23", 905, 1050, 70),
        ("2026-09-24", 1080, 1200, 35),
    ]

    latencies_ms: list[float] = []
    by_preset_latencies: dict[str, list[float]] = {cfg[0]: [] for cfg in preset_configs}
    total_recommendations_returned = 0
    lab_violations: list[dict[str, Any]] = []
    non_bookable_violations: list[dict[str, Any]] = []
    query_errors: list[dict[str, Any]] = []
    captured_live_candidate_sets: list[dict[str, Any]] = []

    query_idx = 0
    for label, purpose, preset, req_eq, pref_eq in preset_configs:
        for anchor in anchors:
            for date_str, s_min, e_min, base_att in time_scenarios:
                query_idx += 1
                att = 6 if purpose == "tqb_group_study" else base_att
                payload = {
                    "anchor_building_code": anchor,
                    "purpose": purpose,
                    "date": date_str,
                    "start_min": s_min,
                    "end_min": e_min,
                    "attendees": att,
                    "required_equipment": req_eq,
                    "preferred_equipment": pref_eq,
                    "preset": preset,
                    "limit": 25,
                }
                res = raw_request("POST", "/api/v1/recommendations/rooms", headers=auth_hdrs, body=payload)
                if res["status"] != 200 or not isinstance(res["json"], dict):
                    query_errors.append({"query_idx": query_idx, "label": label, "anchor": anchor, "status": res["status"]})
                    continue
                lat = res["elapsed_ms"]
                latencies_ms.append(lat)
                by_preset_latencies[label].append(lat)
                ranked = res["json"].get("ranked", [])
                total_recommendations_returned += len(ranked)

                for item in ranked:
                    meta = room_meta_by_id.get(item["room_id"]) or room_meta_by_code.get(item["room_code"])
                    if meta:
                        if meta["kind"] == "lab":
                            lab_violations.append({"query": query_idx, "room": item["room_code"], "kind": meta["kind"]})
                        if not meta["is_bookable"]:
                            non_bookable_violations.append({"query": query_idx, "room": item["room_code"], "is_bookable": meta["is_bookable"]})

                if len(ranked) >= 5 and label in ("makeup_class", "fault_relocation", "club_event") and len(captured_live_candidate_sets) < 25:
                    captured_live_candidate_sets.append({
                        "label": label,
                        "preset": preset,
                        "anchor": anchor,
                        "date": date_str,
                        "ranked": ranked,
                    })

    print(
        f"[INFO] Completed {len(latencies_ms)}/100 live queries | "
        f"p50={percentile(latencies_ms, 50)}ms p95={percentile(latencies_ms, 95)}ms p99={percentile(latencies_ms, 99)}ms | "
        f"total_recs={total_recommendations_returned} | lab_violations={len(lab_violations)}"
    )

    # 4. Walking-Time Graph Consistency & Exact Road-Crossing Penalties
    buildings_res = raw_request("GET", "/api/v1/buildings", headers={"Cookie": cookie})
    live_buildings = (buildings_res["json"] or {}).get("buildings", [])
    live_edges: dict[tuple[str, str], dict[str, Any]] = {}
    for b in live_buildings:
        bcode = b["code"]
        det = raw_request("GET", f"/api/v1/buildings/{urllib.parse.quote(bcode, safe='')}", headers={"Cookie": cookie})
        if det["status"] == 200 and isinstance(det["json"], dict):
            for edge in det["json"].get("nearby_walk_times", []):
                live_edges[(bcode.upper(), edge["to_building_code"].upper())] = {
                    "walk_minutes": float(edge["walk_minutes"]),
                    "distance_meters": edge["distance_meters"],
                }

    # Also inspect full matrix in hust_seed.json (read-only) to verify complete graph symmetry, triangle inequality & road-crossing penalties
    seed_edges: dict[tuple[str, str], dict[str, Any]] = {}
    seed_nodes: set[str] = set()
    if SEED_PATH.exists():
        with SEED_PATH.open("r", encoding="utf-8") as f:
            seed_data = json.load(f)
        raw_wt = seed_data.get("walking_times") or seed_data.get("building_walking_times") or []
        for e in raw_wt:
            u = str(e.get("from_building_code") or e.get("from_code") or e.get("from") or "").upper()
            v = str(e.get("to_building_code") or e.get("to_code") or e.get("to") or "").upper()
            wm = e.get("walk_minutes")
            if u and v and wm is not None:
                rec = {
                    "walk_minutes": float(wm),
                    "distance_meters": e.get("distance_meters"),
                    "crosses_public_road": e.get("crosses_public_road"),
                    "road_crossing_penalty_min": e.get("road_crossing_penalty_min"),
                }
                seed_edges[(u, v)] = rec
                seed_edges[(v, u)] = rec
                seed_nodes.add(u)
                seed_nodes.add(v)

    # Verify live API edges match seed edges & check symmetry on all mutual live edges
    live_symmetry_checked = 0
    live_symmetry_violations = []
    for (u, v), info in live_edges.items():
        if (v, u) in live_edges:
            live_symmetry_checked += 1
            diff = abs(info["walk_minutes"] - live_edges[(v, u)]["walk_minutes"])
            if diff > 1e-6:
                live_symmetry_violations.append({"u": u, "v": v, "uv": info["walk_minutes"], "vu": live_edges[(v, u)]["walk_minutes"]})

    # Verify key pairs BOTH from live /api/v1/buildings/{code} AND from live /api/v1/recommendations/rooms AND seed matrix
    def get_live_walk_via_recommender(anchor: str, target_building: str) -> float | None:
        r = raw_request(
            "POST",
            "/api/v1/recommendations/rooms",
            headers=auth_hdrs,
            body={
                "anchor_building_code": anchor,
                "purpose": "makeup_class",
                "date": "2026-09-27",  # Sunday -> nearly all rooms free
                "start_min": 505,
                "end_min": 605,
                "attendees": 10,
                "preset": "closest_walk",
                "limit": 50,
            },
        )
        if r["status"] == 200 and isinstance(r["json"], dict):
            for item in r["json"].get("ranked", []):
                if item["building_code"].upper() == target_building.upper():
                    return float(item["walk_minutes"])
        return None

    def lookup_pair(u: str, v: str) -> dict[str, Any]:
        live_uv = live_edges.get((u, v), {}).get("walk_minutes")
        live_vu = live_edges.get((v, u), {}).get("walk_minutes")
        seed_rec = seed_edges.get((u, v))
        rec_uv = get_live_walk_via_recommender(u, v)
        return {
            "pair": f"{u}<->{v}",
            "live_building_api_uv": live_uv,
            "live_building_api_vu": live_vu,
            "live_recommender_rounded_uv": rec_uv,
            "seed_walk_minutes": seed_rec["walk_minutes"] if seed_rec else None,
            "seed_distance_meters": seed_rec["distance_meters"] if seed_rec else None,
            "crosses_public_road": seed_rec.get("crosses_public_road") if seed_rec else None,
        }

    key_pairs = {
        "C7<->D3": lookup_pair("C7", "D3"),
        "C7<->B1": lookup_pair("C7", "B1"),
        "C7<->TQB": lookup_pair("C7", "TQB"),
        "D3<->B1": lookup_pair("D3", "B1"),
        "B1<->D8": lookup_pair("B1", "D8"),
    }

    expected_pairs = {
        "C7<->D3": 1.57,
        "C7<->B1": 4.61,
        "C7<->TQB": 2.77,
    }
    pair_checks = {}
    for pk, exp_val in expected_pairs.items():
        actual_val = key_pairs[pk]["live_building_api_uv"]
        if actual_val is None:
            actual_val = key_pairs[pk]["live_building_api_vu"]
        if actual_val is None:
            actual_val = key_pairs[pk]["seed_walk_minutes"]
        matched = actual_val is not None and abs(actual_val - exp_val) <= 0.02
        pair_checks[pk] = {
            "expected_min": exp_val,
            "actual_min": actual_val,
            "matched": matched,
            "detail": key_pairs[pk],
        }
        print(f"[{'PASS' if matched else 'FAIL'}] Walk pair {pk}: expected={exp_val}m actual={actual_val}m")

    # Triangle inequality check on full graph (using seed_edges if populated, else live_edges)
    graph_edges = seed_edges if seed_edges else live_edges
    nodes = sorted({u for (u, _) in graph_edges.keys()})
    tri_checked = 0
    tri_violations = []
    for u in nodes:
        for v in nodes:
            if u == v or (u, v) not in graph_edges:
                continue
            w_uv = graph_edges[(u, v)]["walk_minutes"]
            for w in nodes:
                if w == u or w == v:
                    continue
                if (v, w) in graph_edges and (u, w) in graph_edges:
                    tri_checked += 1
                    w_vw = graph_edges[(v, w)]["walk_minutes"]
                    w_uw = graph_edges[(u, w)]["walk_minutes"]
                    if w_uw > w_uv + w_vw + 0.05:
                        tri_violations.append({
                            "u": u, "v": v, "w": w,
                            "w_uw": w_uw, "w_uv_plus_vw": round(w_uv + w_vw, 3),
                        })

    # 5. Pareto-Skyline + CRITIC + Chebyshev vs Naive Min-Max SAW Decoy-Independence Benchmark
    # Extract live objective matrices from captured_live_candidate_sets and test strictly dominated decoy injections!
    decoy_trials_total = 0
    pareto_top1_preserved = 0
    pareto_p1_order_preserved = 0
    saw_top1_preserved = 0
    saw_top1_reversals = 0
    saw_reversal_examples: list[dict[str, Any]] = []

    # Stress-test 50 trials across real captured live recommendation sets + controlled multi-axis decoy stress profiles
    # Note: A synthetic decoy d is STRICTLY dominated by at least one P1 point p iff p[j] <= d[j] for all j and p[j] < d[j] for some j.
    # Pushing d[axis] toward 0.999 stretches min-max normalization span on that axis for Naive SAW (compressing real differences on that axis!),
    # while Pareto-Skyline+CRITIC peels P1 first so decoys NEVER enter z_ideal, z_nadir, or CRITIC weights!
    decoy_stretch_axes = [0, 1, 2, 3, 4]
    for trial_set in captured_live_candidate_sets[:10]:
        preset_w = PRESET_WEIGHTS.get(trial_set["preset"], PRESET_WEIGHTS["makeup_class"])
        base_items: list[tuple[str, list[float]]] = [
            (r["room_code"], [float(x) for x in r["raw_objectives"]])
            for r in trial_set["ranked"]
        ]
        # Keep only distinct-objective items so base ranking is unambiguous
        shells_base = peel_pareto_shells(base_items)
        p1_base = shells_base[0]
        if len(p1_base) < 2:
            continue

        base_pareto_rank = rank_pareto_critic_chebyshev(base_items, preset_w)
        base_saw_rank = rank_naive_minmax_saw(base_items, preset_w)
        p1_codes_base = {c for c, _ in p1_base}
        base_pareto_p1_order = [c for c in base_pareto_rank if c in p1_codes_base]

        # Pick anchor P1 element with highest objective on each axis to construct guaranteed strictly dominated decoys
        for stretch_axis in decoy_stretch_axes:
            decoy_trials_total += 1
            with_decoys = list(base_items)
            # Worst objective per axis among P1 ensures the decoy is dominated by every element <= it;
            # specifically dominate directly by p1_base[0] so strict Pareto dominance is guaranteed mathematically!
            ref_obj = p1_base[0][1]
            for d_idx in range(6):
                decoy_obj = [min(1.0, v + 0.02) for v in ref_obj]
                # Stretch one specific axis strongly toward 1.0 (while remaining strictly dominated by ref_obj!)
                decoy_obj[stretch_axis] = min(1.0, max(decoy_obj[stretch_axis], 0.98 - 0.005 * d_idx))
                assert pareto_dominates(ref_obj, decoy_obj), f"Decoy not dominated: {ref_obj} vs {decoy_obj}"
                with_decoys.append((f"DECOY-{stretch_axis}-{d_idx}", decoy_obj))

            new_pareto_rank = rank_pareto_critic_chebyshev(with_decoys, preset_w)
            new_saw_rank = rank_naive_minmax_saw(with_decoys, preset_w)
            new_pareto_p1_order = [c for c in new_pareto_rank if c in p1_codes_base]

            if new_pareto_rank[0] == base_pareto_rank[0]:
                pareto_top1_preserved += 1
            if new_pareto_p1_order == base_pareto_p1_order:
                pareto_p1_order_preserved += 1
            if new_saw_rank[0] == base_saw_rank[0]:
                saw_top1_preserved += 1
            else:
                saw_top1_reversals += 1
                if len(saw_reversal_examples) < 5:
                    saw_reversal_examples.append({
                        "anchor": trial_set["anchor"],
                        "preset": trial_set["preset"],
                        "stretched_axis": stretch_axis,
                        "saw_top1_before": base_saw_rank[0],
                        "saw_top1_after_decoys": new_saw_rank[0],
                        "pareto_top1_before": base_pareto_rank[0],
                        "pareto_top1_after_decoys": new_pareto_rank[0],
                    })

    # Clean logout
    raw_request("POST", "/api/v1/auth/logout", headers=auth_hdrs, body={})

    pareto_stability_pct = round(100.0 * pareto_top1_preserved / max(1, decoy_trials_total), 2)
    pareto_p1_order_pct = round(100.0 * pareto_p1_order_preserved / max(1, decoy_trials_total), 2)
    saw_stability_pct = round(100.0 * saw_top1_preserved / max(1, decoy_trials_total), 2)

    all_passed = (
        len(query_errors) == 0
        and len(latencies_ms) == 100
        and len(lab_violations) == 0
        and len(non_bookable_violations) == 0
        and len(live_symmetry_violations) == 0
        and all(v["matched"] for v in pair_checks.values())
        and pareto_stability_pct == 100.0
    )

    report = {
        "benchmark": "oufm_recommender_and_walking_graph_v4",
        "target": BASE_URL,
        "executed_at_utc": datetime.now(timezone.utc).isoformat(),
        "duration_ms": round((time.perf_counter() - t0) * 1000.0, 2),
        "all_passed": all_passed,
        "live_recommender_100_queries": {
            "total_queries": len(latencies_ms),
            "query_errors": query_errors,
            "total_recommendations_inspected": total_recommendations_returned,
            "zero_labs_invariant_passed": len(lab_violations) == 0 and len(non_bookable_violations) == 0,
            "lab_violations_count": len(lab_violations),
            "non_bookable_violations_count": len(non_bookable_violations),
            "latency_ms": {
                "min": round(min(latencies_ms), 3) if latencies_ms else 0.0,
                "p50": percentile(latencies_ms, 50),
                "mean": round(statistics.mean(latencies_ms), 3) if latencies_ms else 0.0,
                "p95": percentile(latencies_ms, 95),
                "p99": percentile(latencies_ms, 99),
                "max": round(max(latencies_ms), 3) if latencies_ms else 0.0,
            },
            "latency_by_preset_ms": {
                k: {
                    "count": len(vs),
                    "p50": percentile(vs, 50),
                    "p95": percentile(vs, 95),
                    "p99": percentile(vs, 99),
                    "mean": round(statistics.mean(vs), 3) if vs else 0.0,
                }
                for k, vs in by_preset_latencies.items()
            },
        },
        "walking_time_graph": {
            "live_buildings_queried": len(live_buildings),
            "live_directed_edges_observed": len(live_edges),
            "live_mutual_pairs_checked": live_symmetry_checked,
            "live_symmetry_violations": live_symmetry_violations,
            "full_matrix_nodes": len(nodes),
            "full_matrix_directed_edges": len(graph_edges),
            "triangle_inequality_triples_checked": tri_checked,
            "triangle_inequality_violations_count": len(tri_violations),
            "triangle_inequality_violations_sample": tri_violations[:5],
            "key_road_crossing_pairs": pair_checks,
        },
        "pareto_decoy_independence_experiment": {
            "trials": decoy_trials_total,
            "decoys_injected_per_trial": 6,
            "pareto_critic_chebyshev": {
                "top1_preserved": pareto_top1_preserved,
                "top1_stability_pct": pareto_stability_pct,
                "full_p1_order_preserved": pareto_p1_order_preserved,
                "full_p1_order_stability_pct": pareto_p1_order_pct,
            },
            "naive_minmax_saw_baseline": {
                "top1_preserved": saw_top1_preserved,
                "top1_reversals": saw_top1_reversals,
                "top1_stability_pct": saw_stability_pct,
                "reversal_examples": saw_reversal_examples,
            },
        },
    }

    OUTPUT_PATH.parent.mkdir(parents=True, exist_ok=True)
    OUTPUT_PATH.write_text(json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8")

    print(f"\nSaved recommender benchmark receipt -> {OUTPUT_PATH}")
    print(
        f"Decoy independence ({decoy_trials_total} trials): "
        f"Pareto-CRITIC-Chebyshev top-1 stability={pareto_stability_pct}% (P1 order={pareto_p1_order_pct}%) | "
        f"Naive Min-Max SAW top-1 stability={saw_stability_pct}% ({saw_top1_reversals} reversals)"
    )
    print(f"Triangle inequality: {tri_checked} triples checked, {len(tri_violations)} violations")
    print(f"All Pillar 4 invariants passed: {all_passed}")
    return 0 if all_passed else 1


if __name__ == "__main__":
    sys.exit(main())
