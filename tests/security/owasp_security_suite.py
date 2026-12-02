#!/usr/bin/env python3
"""
Pillar 2 — Automated OWASP Security & RBAC/SoD Verification Suite for OUFM (HUST).
Runs live HTTP security tests against http://127.0.0.1:8080 and writes exact JSON receipts
to academic/data/owasp_security_results.json without fabricating or softening failures.
"""

from __future__ import annotations

import http.client
import json
import os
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
OUTPUT_PATH = Path(
    os.environ.get(
        "OUFM_OWASP_REPORT",
        str(REPO_ROOT / "academic" / "data" / "owasp_security_results.json"),
    )
)


def raw_request(
    method: str,
    path: str,
    *,
    headers: dict[str, str] | None = None,
    body: bytes | str | dict[str, Any] | None = None,
    timeout: float = 15.0,
) -> dict[str, Any]:
    req_headers: dict[str, str] = {
        "Host": f"{BASE_HOST}:{BASE_PORT}",
        "Accept": "application/json",
        "User-Agent": "OUFM-OWASP-Suite/4.0",
    }
    payload_bytes: bytes | None = None
    if isinstance(body, dict):
        payload_bytes = json.dumps(body).encode("utf-8")
        req_headers["Content-Type"] = "application/json"
    elif isinstance(body, str):
        payload_bytes = body.encode("utf-8")
    elif isinstance(body, bytes):
        payload_bytes = body

    if headers:
        req_headers.update(headers)

    conn = http.client.HTTPConnection(BASE_HOST, BASE_PORT, timeout=timeout)
    t0 = time.perf_counter()
    try:
        conn.request(method, path, body=payload_bytes, headers=req_headers)
        resp = conn.getresponse()
        raw_body = resp.read()
        elapsed_ms = round((time.perf_counter() - t0) * 1000.0, 2)
        hdrs_list = resp.getheaders()
        hdrs_lower: dict[str, str] = {}
        set_cookies: list[str] = []
        for k, v in hdrs_list:
            kl = k.lower()
            if kl == "set-cookie":
                set_cookies.append(v)
            if kl in hdrs_lower:
                hdrs_lower[kl] = f"{hdrs_lower[kl]}, {v}"
            else:
                hdrs_lower[kl] = v
        text = raw_body.decode("utf-8", errors="replace")
        parsed = None
        try:
            parsed = json.loads(text) if text else None
        except json.JSONDecodeError:
            parsed = None
        return {
            "status": resp.status,
            "headers": hdrs_lower,
            "set_cookies": set_cookies,
            "text": text,
            "json": parsed,
            "elapsed_ms": elapsed_ms,
        }
    finally:
        conn.close()


def extract_cookie_pair(set_cookies: list[str], name: str = "bkspace_sid") -> str | None:
    for sc in set_cookies:
        first = sc.split(";", 1)[0].strip()
        if first.startswith(f"{name}="):
            return first
    return None


def login(email: str, password: str = DEMO_PASSWORD) -> dict[str, Any]:
    res = raw_request(
        "POST",
        "/api/v1/auth/login",
        body={"email": email, "password": password},
        headers={"Origin": BASE_URL},
    )
    cookie = extract_cookie_pair(res["set_cookies"], "bkspace_sid")
    csrf = (res["json"] or {}).get("csrf_token") if isinstance(res["json"], dict) else None
    return {
        "email": email,
        "status": res["status"],
        "cookie": cookie,
        "csrf": csrf,
        "set_cookies": res["set_cookies"],
        "json": res["json"],
        "headers": res["headers"],
    }


def auth_headers(sess: dict[str, Any], include_csrf: bool = True, extra: dict[str, str] | None = None) -> dict[str, str]:
    h: dict[str, str] = {"Origin": BASE_URL}
    if sess.get("cookie"):
        h["Cookie"] = sess["cookie"]
    if include_csrf and sess.get("csrf"):
        h["X-CSRF-Token"] = sess["csrf"]
    if extra:
        h.update(extra)
    return h


def logout(sess: dict[str, Any]) -> dict[str, Any]:
    return raw_request(
        "POST",
        "/api/v1/auth/logout",
        headers=auth_headers(sess, include_csrf=True),
        body={},
    )


def err_code(res: dict[str, Any]) -> str | None:
    j = res.get("json")
    if isinstance(j, dict):
        if isinstance(j.get("error"), dict):
            return j["error"].get("code")
        return j.get("code")
    return None


def err_sqlstate(res: dict[str, Any]) -> str | None:
    j = res.get("json")
    if isinstance(j, dict) and isinstance(j.get("error"), dict):
        return j["error"].get("pg_sqlstate")
    return None


def main() -> int:
    checks: list[dict[str, Any]] = []
    t_start = time.perf_counter()

    def record(category: str, name: str, passed: bool, expected: Any, actual: Any, detail: str = "") -> None:
        entry = {
            "category": category,
            "name": name,
            "passed": bool(passed),
            "expected": expected,
            "actual": actual,
            "detail": detail,
        }
        checks.append(entry)
        tag = "PASS" if passed else "FAIL"
        print(f"[{tag}] [{category}] {name} | expected={expected} actual={actual}" + (f" ({detail})" if detail else ""))

    # -------------------------------------------------------------------------
    # 1. Fail-closed 401 on all protected operational endpoints when unauthenticated
    # -------------------------------------------------------------------------
    unauth_endpoints = [
        ("GET", "/api/v1/rooms/availability"),
        ("GET", "/api/v1/map/campus.geojson"),
        ("GET", "/api/v1/bookings"),
        ("GET", "/api/v1/labs"),
        ("GET", "/api/v1/incidents"),
        ("GET", "/api/v1/security/door-roster"),
        ("GET", "/api/v1/admin/roles"),
        ("GET", "/api/v1/admin/club-authorizations"),
        ("GET", "/api/v1/audit/verify"),
        ("GET", "/api/v1/audit"),
        ("GET", "/api/v1/campus/overview"),
        ("GET", "/api/v1/buildings"),
        ("POST", "/api/v1/recommendations/rooms"),
    ]
    for method, ep in unauth_endpoints:
        body = {"anchor_building_code": "C7", "start_min": 505, "end_min": 605, "attendees": 50} if method == "POST" else None
        res = raw_request(method, ep, body=body, headers={"Origin": BASE_URL})
        record(
            "1_fail_closed_401",
            f"Unauthenticated {method} {ep} returns 401",
            res["status"] == 401,
            401,
            res["status"],
            f"code={err_code(res)}",
        )

    me_unauth = raw_request("GET", "/api/v1/auth/me")
    record(
        "1_fail_closed_401",
        "Unauthenticated GET /api/v1/auth/me returns 200 authenticated=false (no auto-login)",
        me_unauth["status"] == 200 and isinstance(me_unauth["json"], dict) and me_unauth["json"].get("authenticated") is False,
        "200 {authenticated: false}",
        f"{me_unauth['status']} {me_unauth['json']}",
    )

    removed_demo_accounts = raw_request("GET", "/api/v1/auth/demo-accounts")
    record(
        "1_fail_closed_401",
        "Removed GET /api/v1/auth/demo-accounts endpoint returns 404",
        removed_demo_accounts["status"] == 404,
        404,
        removed_demo_accounts["status"],
        f"code={err_code(removed_demo_accounts)}",
    )

    removed_demo_switch = raw_request(
        "POST",
        "/api/v1/auth/demo-switch",
        body={"email": "quantri@oufm.demo"},
        headers={"Origin": BASE_URL},
    )
    record(
        "1_fail_closed_401",
        "Removed POST /api/v1/auth/demo-switch endpoint returns 404",
        removed_demo_switch["status"] == 404,
        404,
        removed_demo_switch["status"],
        f"code={err_code(removed_demo_switch)}",
    )

    # -------------------------------------------------------------------------
    # 2. Post-logout cookie replay -> 401
    # -------------------------------------------------------------------------
    replay_sess = login("sv01@student.oufm.demo")
    pre_ok = raw_request("GET", "/api/v1/rooms/availability", headers=auth_headers(replay_sess, include_csrf=False))
    lo_res = logout(replay_sess)
    post_replay = raw_request("GET", "/api/v1/rooms/availability", headers={"Cookie": replay_sess["cookie"] or ""})
    post_me = raw_request("GET", "/api/v1/auth/me", headers={"Cookie": replay_sess["cookie"] or ""})
    record(
        "2_logout_replay",
        "Authenticated login + active session access succeeds before logout",
        replay_sess["status"] == 200 and bool(replay_sess["cookie"]) and pre_ok["status"] == 200,
        "login=200 & pre=200",
        f"login={replay_sess['status']} pre={pre_ok['status']}",
    )
    record(
        "2_logout_replay",
        "POST /api/v1/auth/logout succeeds and invalidates session cookie",
        lo_res["status"] in (200, 204),
        "200/204",
        lo_res["status"],
    )
    record(
        "2_logout_replay",
        "Post-logout cookie replay on /api/v1/rooms/availability returns 401",
        post_replay["status"] == 401,
        401,
        post_replay["status"],
        f"code={err_code(post_replay)}",
    )
    record(
        "2_logout_replay",
        "Post-logout cookie replay on /api/v1/auth/me returns authenticated=false",
        post_me["status"] == 200 and isinstance(post_me["json"], dict) and post_me["json"].get("authenticated") is False,
        "authenticated=false",
        post_me["json"],
    )

    # -------------------------------------------------------------------------
    # Fresh sessions for CSRF, BOLA, SoD, Headers, SQLi/XSS, Audit tests
    # -------------------------------------------------------------------------
    student = login("sv01@student.oufm.demo")
    club_officer = login("clb01@student.oufm.demo")
    lecturer = login("giangvien@oufm.demo")
    guard = login("baove@oufm.demo")
    bldg_mgr = login("qltn.c7b1d8@oufm.demo")
    sys_admin = login("quantri@oufm.demo")

    # Fetch real room IDs (a lab room, a TQB room, and a standard D5/D3 room) + a real lab ID
    rooms_res = raw_request("GET", "/api/v1/rooms/availability?date=2026-09-21&start_min=505&end_min=605", headers=auth_headers(student, include_csrf=False))
    all_rooms = (rooms_res["json"] or {}).get("rooms", []) if isinstance(rooms_res["json"], dict) else []
    lab_room = next((r for r in all_rooms if r.get("kind") == "lab"), None)
    d5_room = next((r for r in all_rooms if r.get("building_code") == "D5" and r.get("kind") in ("classroom", "lecture_hall") and r.get("status") == "available"), None)
    if not d5_room:
        d5_room = next((r for r in all_rooms if r.get("building_code") == "D3" and r.get("kind") in ("classroom", "lecture_hall") and r.get("status") == "available"), None)

    labs_res = raw_request("GET", "/api/v1/labs", headers=auth_headers(lecturer, include_csrf=False))
    all_labs = (labs_res["json"] or {}).get("labs", []) if isinstance(labs_res["json"], dict) else []
    target_lab_id = all_labs[0]["id"] if all_labs else None

    # -------------------------------------------------------------------------
    # 3. CSRF & Origin Boundary Enforcement
    # -------------------------------------------------------------------------
    dummy_booking = {
        "room_code": "TQB-505",
        "purpose": "tqb_group_study",
        "title": "CSRF Boundary Test",
        "start_at": "2026-12-27T02:00:00Z",
        "end_at": "2026-12-27T04:00:00Z",
        "member_mssvs": ["20990001", "20990002", "20990003"],
    }
    csrf_missing = raw_request(
        "POST",
        "/api/v1/bookings",
        headers=auth_headers(student, include_csrf=False),
        body=dummy_booking,
    )
    record(
        "3_csrf_origin",
        "POST /api/v1/bookings without X-CSRF-Token returns 403",
        csrf_missing["status"] == 403,
        403,
        csrf_missing["status"],
        f"code={err_code(csrf_missing)}",
    )

    csrf_tampered = raw_request(
        "POST",
        "/api/v1/bookings",
        headers=auth_headers(student, include_csrf=False, extra={"X-CSRF-Token": "0000tampered-csrf-token-invalid"}),
        body=dummy_booking,
    )
    record(
        "3_csrf_origin",
        "POST /api/v1/bookings with tampered X-CSRF-Token returns 403",
        csrf_tampered["status"] == 403,
        403,
        csrf_tampered["status"],
        f"code={err_code(csrf_tampered)}",
    )

    evil_origin = raw_request(
        "POST",
        "/api/v1/bookings",
        headers=auth_headers(student, include_csrf=True, extra={"Origin": "https://evil.example"}),
        body=dummy_booking,
    )
    record(
        "3_csrf_origin",
        "POST /api/v1/bookings with evil Origin: https://evil.example returns 403",
        evil_origin["status"] == 403,
        403,
        evil_origin["status"],
        f"code={err_code(evil_origin)}",
    )

    evil_sfs = raw_request(
        "POST",
        "/api/v1/bookings",
        headers=auth_headers(student, include_csrf=True, extra={"Sec-Fetch-Site": "cross-site"}),
        body=dummy_booking,
    )
    record(
        "3_csrf_origin",
        "POST /api/v1/bookings with Sec-Fetch-Site: cross-site returns 403",
        evil_sfs["status"] == 403,
        403,
        evil_sfs["status"],
        f"code={err_code(evil_sfs)}",
    )

    # -------------------------------------------------------------------------
    # 4. BOLA / Role Boundary & SoD Enforcement
    # -------------------------------------------------------------------------
    # 4a. student submitting club_event -> 403
    stu_club = raw_request(
        "POST",
        "/api/v1/bookings",
        headers=auth_headers(student),
        body={
            "room_code": d5_room["code"] if d5_room else "D5-201",
            "purpose": "club_event",
            "title": "Unauthorized Student Club Event",
            "start_at": "2026-12-27T02:00:00Z",
            "end_at": "2026-12-27T04:00:00Z",
            "attendee_count": 40,
        },
    )
    record(
        "4_bola_rbac_sod",
        "Student submitting club_event booking returns 403",
        stu_club["status"] == 403,
        403,
        stu_club["status"],
        f"code={err_code(stu_club)}",
    )

    # 4b. Booking a lab room -> 422 (lab_not_bookable)
    lab_book_lec = raw_request(
        "POST",
        "/api/v1/bookings",
        headers=auth_headers(lecturer),
        body={
            "room_id": lab_room["id"] if lab_room else None,
            "room_code": lab_room["code"] if lab_room else "B1-401",
            "purpose": "makeup_class",
            "title": "Illegal Lab Booking Probe",
            "start_at": "2026-12-27T02:00:00Z",
            "end_at": "2026-12-27T04:00:00Z",
            "attendee_count": 30,
        },
    )
    record(
        "4_bola_rbac_sod",
        "Lecturer attempting to book a laboratory room returns 422 lab_not_bookable",
        lab_book_lec["status"] == 422 and err_code(lab_book_lec) == "lab_not_bookable",
        "422 lab_not_bookable",
        f"{lab_book_lec['status']} {err_code(lab_book_lec)}",
        f"room={lab_room['code'] if lab_room else 'B1-401'}",
    )

    lab_book_club = raw_request(
        "POST",
        "/api/v1/bookings",
        headers=auth_headers(club_officer),
        body={
            "room_id": lab_room["id"] if lab_room else None,
            "room_code": lab_room["code"] if lab_room else "B1-401",
            "purpose": "club_event",
            "title": "Illegal Club Lab Booking Probe",
            "start_at": "2026-12-27T02:00:00Z",
            "end_at": "2026-12-27T04:00:00Z",
            "attendee_count": 25,
        },
    )
    record(
        "4_bola_rbac_sod",
        "Club officer attempting to book a laboratory room returns 422 lab_not_bookable",
        lab_book_club["status"] == 422 and err_code(lab_book_club) == "lab_not_bookable",
        "422 lab_not_bookable",
        f"{lab_book_club['status']} {err_code(lab_book_club)}",
    )

    # 4c. security_guard calling GET /api/v1/labs and PIN reveal -> 403
    guard_labs = raw_request("GET", "/api/v1/labs", headers=auth_headers(guard, include_csrf=False))
    record(
        "4_bola_rbac_sod",
        "security_guard calling GET /api/v1/labs returns 403",
        guard_labs["status"] == 403,
        403,
        guard_labs["status"],
        f"code={err_code(guard_labs)}",
    )
    guard_pin = raw_request(
        "POST",
        f"/api/v1/labs/{target_lab_id}/credentials/reveal",
        headers=auth_headers(guard),
        body={},
    )
    record(
        "4_bola_rbac_sod",
        "security_guard calling lab PIN reveal returns 403",
        guard_pin["status"] == 403,
        403,
        guard_pin["status"],
        f"code={err_code(guard_pin)}",
    )

    # 4d. system_admin and building_manager calling lab PIN reveal -> 403 (SoD!)
    admin_pin = raw_request(
        "POST",
        f"/api/v1/labs/{target_lab_id}/credentials/reveal",
        headers=auth_headers(sys_admin),
        body={},
    )
    record(
        "4_bola_rbac_sod",
        "system_admin calling lab PIN reveal returns 403 (SoD)",
        admin_pin["status"] == 403,
        403,
        admin_pin["status"],
        f"code={err_code(admin_pin)}",
    )

    bm_pin = raw_request(
        "POST",
        f"/api/v1/labs/{target_lab_id}/credentials/reveal",
        headers=auth_headers(bldg_mgr),
        body={},
    )
    record(
        "4_bola_rbac_sod",
        "building_manager calling lab PIN reveal returns 403 (SoD)",
        bm_pin["status"] == 403,
        403,
        bm_pin["status"],
        f"code={err_code(bm_pin)}",
    )

    # 4e. building_manager (C7/B1/D8) attempting actions outside assigned building (D5/D3) -> 403/422
    created_d5_booking_id = None
    if d5_room:
        mk_d5 = raw_request(
            "POST",
            "/api/v1/bookings",
            headers=auth_headers(lecturer),
            body={
                "room_id": d5_room["id"],
                "purpose": "makeup_class",
                "title": "OWASP Scope Boundary Probe",
                "start_at": "2026-12-26T02:00:00Z",
                "end_at": "2026-12-26T03:30:00Z",
                "attendee_count": 40,
            },
        )
        if mk_d5["status"] == 201 and isinstance(mk_d5["json"], dict):
            created_d5_booking_id = mk_d5["json"].get("id")

    if created_d5_booking_id:
        bm_list = raw_request("GET", "/api/v1/bookings", headers=auth_headers(bldg_mgr, include_csrf=False))
        bm_visible_ids = [b.get("id") for b in (bm_list["json"] or {}).get("bookings", [])] if isinstance(bm_list["json"], dict) else []
        bm_approve_d5 = raw_request(
            "POST",
            f"/api/v1/bookings/{created_d5_booking_id}/approve",
            headers=auth_headers(bldg_mgr),
            body={"note": "Out-of-scope approval attempt"},
        )
        record(
            "4_bola_rbac_sod",
            f"building_manager (C7/B1/D8) cannot see or approve booking in {d5_room['building_code']} (RLS isolation 404 or 403/422)",
            (created_d5_booking_id not in bm_visible_ids) and bm_approve_d5["status"] in (403, 404, 422),
            "hidden_in_rls & 403/404/422",
            f"hidden={created_d5_booking_id not in bm_visible_ids} status={bm_approve_d5['status']}",
            f"room={d5_room['code']} code={err_code(bm_approve_d5)} (PostgreSQL RLS br_select/br_update anti-enumeration)",
        )
        # Clean up test booking
        raw_request(
            "POST",
            f"/api/v1/bookings/{created_d5_booking_id}/cancel",
            headers=auth_headers(lecturer),
            body={"reason": "OWASP test cleanup"},
        )
    else:
        record(
            "4_bola_rbac_sod",
            "building_manager out-of-scope booking approval setup",
            False,
            "201 setup booking",
            "setup_failed",
        )

    # Also test DB trigger governance_violation: assigning building_manager to D5 -> 422
    bm_d5_assign = raw_request(
        "POST",
        "/api/v1/admin/roles",
        headers=auth_headers(sys_admin),
        body={
            "user_id": bldg_mgr["json"]["user"]["id"],
            "role": "building_manager",
            "building_code": "D5",
        },
    )
    record(
        "4_bola_rbac_sod",
        "Assigning building_manager to standard building D5 returns 422 governance_violation (PG 23514)",
        bm_d5_assign["status"] == 422 and err_code(bm_d5_assign) == "governance_violation" and err_sqlstate(bm_d5_assign) == "23514",
        "422 governance_violation (23514)",
        f"{bm_d5_assign['status']} {err_code(bm_d5_assign)} ({err_sqlstate(bm_d5_assign)})",
    )

    # Also test DB trigger SoD violation: system_admin self-assigning lab_manager -> 422
    sod_assign = raw_request(
        "POST",
        "/api/v1/admin/roles",
        headers=auth_headers(sys_admin),
        body={
            "user_id": sys_admin["json"]["user"]["id"],
            "role": "lab_manager",
            "lab_id": target_lab_id,
        },
    )
    record(
        "4_bola_rbac_sod",
        "Assigning lab_manager to system_admin returns 422 sod_violation (PG 23514)",
        sod_assign["status"] == 422 and err_code(sod_assign) == "sod_violation",
        "422 sod_violation",
        f"{sod_assign['status']} {err_code(sod_assign)} ({err_sqlstate(sod_assign)})",
    )

    # 4f. student calling privileged admin endpoints -> 403
    stu_import = raw_request(
        "POST",
        "/api/v1/admin/timetable/import",
        headers=auth_headers(student, extra={"Content-Type": "multipart/form-data; boundary=----TestBoundary"}),
        body=b"------TestBoundary--\r\n",
    )
    record(
        "4_bola_rbac_sod",
        "Student calling POST /api/v1/admin/timetable/import returns 403",
        stu_import["status"] == 403,
        403,
        stu_import["status"],
        f"code={err_code(stu_import)}",
    )

    for ep in [
        "/api/v1/admin/club-authorizations",
        "/api/v1/audit/verify",
        "/api/v1/admin/roles",
        "/api/v1/security/door-roster",
    ]:
        r = raw_request("GET", ep, headers=auth_headers(student, include_csrf=False))
        record(
            "4_bola_rbac_sod",
            f"Student calling GET {ep} returns 403",
            r["status"] == 403,
            403,
            r["status"],
            f"code={err_code(r)}",
        )

    # -------------------------------------------------------------------------
    # 5. SQLi & XSS Probes
    # -------------------------------------------------------------------------
    sqli_payload = "' OR 1=1 --; DROP TABLE rooms;--"
    sqli_q = urllib.parse.quote(sqli_payload, safe="")
    sqli_rooms = raw_request("GET", f"/api/v1/rooms/availability?q={sqli_q}", headers=auth_headers(student, include_csrf=False))
    sqli_labs = raw_request("GET", f"/api/v1/labs?q={sqli_q}", headers=auth_headers(student, include_csrf=False))
    post_sqli_check = raw_request("GET", "/api/v1/rooms/availability", headers=auth_headers(student, include_csrf=False))
    rooms_count_after = len((post_sqli_check["json"] or {}).get("rooms", [])) if isinstance(post_sqli_check["json"], dict) else 0
    record(
        "5_sqli_xss",
        "SQLi probe in /api/v1/rooms/availability?q=... safely parameterized (no 500, 0 false dump)",
        sqli_rooms["status"] == 200 and len((sqli_rooms["json"] or {}).get("rooms", [])) == 0,
        "200 with 0 matching rooms",
        f"status={sqli_rooms['status']} count={len((sqli_rooms['json'] or {}).get('rooms', [])) if isinstance(sqli_rooms['json'], dict) else 'n/a'}",
    )
    record(
        "5_sqli_xss",
        "SQLi probe in /api/v1/labs?q=... safely parameterized & rooms table intact",
        sqli_labs["status"] == 200 and rooms_count_after >= 500,
        "labs=200 & rooms_intact>=500",
        f"labs={sqli_labs['status']} rooms_after={rooms_count_after}",
    )

    xss_payload = "<script>alert(1)</script>"
    xss_q = urllib.parse.quote(xss_payload, safe="")
    xss_rooms = raw_request("GET", f"/api/v1/rooms/availability?q={xss_q}", headers=auth_headers(student, include_csrf=False))
    xss_ct = xss_rooms["headers"].get("content-type", "")
    record(
        "5_sqli_xss",
        "XSS probe in /api/v1/rooms/availability returns JSON (no HTML reflection, no 500)",
        xss_rooms["status"] == 200 and "application/json" in xss_ct and xss_payload not in xss_rooms["text"],
        "200 application/json without unescaped script",
        f"status={xss_rooms['status']} ct={xss_ct} reflected={xss_payload in xss_rooms['text']}",
    )

    xss_login = raw_request(
        "POST",
        "/api/v1/auth/login",
        headers={"Origin": BASE_URL},
        body={"email": f"{xss_payload}@oufm.demo", "password": "wrong-password"},
    )
    xss_login_ct = xss_login["headers"].get("content-type", "")
    record(
        "5_sqli_xss",
        "XSS probe in POST /api/v1/auth/login returns JSON 401 without reflecting payload",
        xss_login["status"] == 401 and "application/json" in xss_login_ct and xss_payload not in xss_login["text"],
        "401 application/json no reflection",
        f"status={xss_login['status']} ct={xss_login_ct} reflected={xss_payload in xss_login['text']}",
    )

    # -------------------------------------------------------------------------
    # 6. HTTP Security Headers & Cookie Flags
    # -------------------------------------------------------------------------
    spa_res = raw_request("GET", "/", headers={"Accept": "text/html"})
    api_res = raw_request("GET", "/api/v1/rooms/availability", headers=auth_headers(student, include_csrf=False))

    header_checks = [
        ("content-security-policy", lambda v: "default-src 'self'" in v and "frame-ancestors 'none'" in v and "object-src 'none'" in v),
        ("x-content-type-options", lambda v: v.lower() == "nosniff"),
        ("x-frame-options", lambda v: v.upper() == "DENY"),
        ("referrer-policy", lambda v: v.lower() == "no-referrer"),
        ("permissions-policy", lambda v: "camera=()" in v and "microphone=()" in v),
        ("cross-origin-opener-policy", lambda v: v.lower() == "same-origin"),
        ("cross-origin-resource-policy", lambda v: v.lower() == "same-origin"),
    ]
    for hname, predicate in header_checks:
        val_spa = spa_res["headers"].get(hname, "")
        val_api = api_res["headers"].get(hname, "")
        ok = bool(val_spa and predicate(val_spa)) and bool(val_api and predicate(val_api))
        record(
            "6_security_headers",
            f"Header {hname} present and strict on SPA & API",
            ok,
            "strict match on / and /api/*",
            {"spa": val_spa, "api": val_api},
        )

    cc_api = api_res["headers"].get("cache-control", "")
    record(
        "6_security_headers",
        "Cache-Control: no-store, private on /api/*",
        "no-store" in cc_api.lower() and "private" in cc_api.lower(),
        "no-store, private",
        cc_api,
    )

    sid_cookie_hdr = next((sc for sc in student["set_cookies"] if sc.startswith("bkspace_sid=")), "")
    cookie_parts = [p.strip().lower() for p in sid_cookie_hdr.split(";")]
    record(
        "6_security_headers",
        "Set-Cookie bkspace_sid enforces HttpOnly and SameSite=Strict",
        bool(sid_cookie_hdr) and ("httponly" in cookie_parts) and ("samesite=strict" in cookie_parts),
        "bkspace_sid=...; HttpOnly; SameSite=Strict",
        sid_cookie_hdr.split("=", 1)[0] + "=<redacted>; " + "; ".join(sid_cookie_hdr.split(";")[1:]).strip() if sid_cookie_hdr else "MISSING",
    )

    # -------------------------------------------------------------------------
    # 7. GCRA Rate Limiting on fake email gcra-probe-999@oufm.demo
    # -------------------------------------------------------------------------
    probe_email = f"gcra-probe-999@oufm.demo"
    rate_statuses: list[int] = []
    triggered_at: int | None = None
    retry_after_hdr: str | None = None
    for i in range(1, 36):
        r = raw_request(
            "POST",
            "/api/v1/auth/login",
            headers={"Origin": BASE_URL},
            body={"email": probe_email, "password": f"WrongPass!{i}"},
        )
        rate_statuses.append(r["status"])
        if r["status"] == 429:
            triggered_at = i
            retry_after_hdr = r["headers"].get("retry-after")
            break
    record(
        "7_gcra_rate_limit",
        "GCRA rate limiter triggers 429 Too Many Requests on rapid failed logins (gcra-probe-999@oufm.demo)",
        triggered_at is not None,
        "429 within <=35 attempts",
        {"triggered_attempt": triggered_at, "retry_after": retry_after_hdr, "statuses": rate_statuses},
    )

    # -------------------------------------------------------------------------
    # 8. HMAC-SHA256 Audit Chain Integrity
    # -------------------------------------------------------------------------
    audit_verify = raw_request("GET", "/api/v1/audit/verify", headers=auth_headers(sys_admin, include_csrf=False))
    av_json = audit_verify["json"] if isinstance(audit_verify["json"], dict) else {}
    record(
        "8_audit_integrity",
        "HMAC-SHA256 Audit Chain Integrity (GET /api/v1/audit/verify as system_admin)",
        audit_verify["status"] == 200 and av_json.get("valid") is True and (av_json.get("checked_count") or 0) > 0,
        "200 valid=true checked_count>0",
        av_json,
    )

    # Clean up test sessions
    for s in (student, club_officer, lecturer, guard, bldg_mgr, sys_admin):
        if s.get("cookie") and s.get("csrf"):
            logout(s)

    passed_count = sum(1 for c in checks if c["passed"])
    failed_count = sum(1 for c in checks if not c["passed"])
    report = {
        "suite": "oufm_owasp_security_suite_v4",
        "target": BASE_URL,
        "executed_at_utc": datetime.now(timezone.utc).isoformat(),
        "duration_ms": round((time.perf_counter() - t_start) * 1000.0, 2),
        "summary": {
            "total": len(checks),
            "passed": passed_count,
            "failed": failed_count,
            "all_passed": failed_count == 0,
        },
        "audit_verify_snapshot": av_json,
        "gcra_probe": {
            "email": probe_email,
            "triggered_attempt": triggered_at,
            "retry_after": retry_after_hdr,
            "status_sequence": rate_statuses,
        },
        "security_headers_snapshot": {
            "spa": {k: spa_res["headers"].get(k) for k, _ in header_checks},
            "api": {
                **{k: api_res["headers"].get(k) for k, _ in header_checks},
                "cache-control": cc_api,
            },
        },
        "checks": checks,
    }

    OUTPUT_PATH.parent.mkdir(parents=True, exist_ok=True)
    OUTPUT_PATH.write_text(json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8")

    print(f"\nSaved OWASP security receipt -> {OUTPUT_PATH}")
    print(f"Summary: {passed_count}/{len(checks)} passed, {failed_count} failed ({report['duration_ms']} ms)")
    return 0 if failed_count == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
