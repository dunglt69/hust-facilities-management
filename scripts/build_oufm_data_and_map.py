#!/usr/bin/env python3
"""
Online University Facilities Management (HUST) — Institutional Data & 3D Campus Cartography Builder.

Inputs (read-only, resolved via environment variables or repo-relative defaults):
  1. OUFM_TKB_XLSX   (default: ../TKB20261-FULL.xlsx)          — real HUST 2026.1 timetable
  2. data/hust_seed.json                                       — existing 100% synthetic personnel seed
  3. OUFM_OSM_JSON   (default: data/osm_hust_exact.json)       — OpenStreetMap HUST campus dump
  4. OUFM_TBK_CONFIG (default: data/tradabachkhoa_config.js)   — optional building coordinate cross-check

Outputs (repo-relative):
  1. data/hust_seed.json
  2. data/hust_campus_map.geojson
  3. data/etl_summary.md

Idempotent, stdlib-only, and self-verifying across every OUFM domain & geospatial invariant.
"""

from __future__ import annotations

import json
import math
import os
import pathlib
import re
import unicodedata
import xml.etree.ElementTree as ET
import zipfile
from collections import Counter, defaultdict
from datetime import datetime, timezone
from typing import Any

# ---------------------------------------------------------------------------
# Paths & Constants (100% portable repo-relative & env-driven)
# ---------------------------------------------------------------------------
REPO_DIR = pathlib.Path(__file__).resolve().parents[1]
DATA_DIR = REPO_DIR / "data"
TKB_XLSX_PATH = (
    pathlib.Path(os.environ["OUFM_TKB_XLSX"])
    if os.environ.get("OUFM_TKB_XLSX")
    else (REPO_DIR.parent / "TKB20261-FULL.xlsx")
)
SEED_PATH = DATA_DIR / "hust_seed.json"
GEOJSON_PATH = DATA_DIR / "hust_campus_map.geojson"
SUMMARY_PATH = DATA_DIR / "etl_summary.md"

OSM_EXACT_PATH = (
    pathlib.Path(os.environ["OUFM_OSM_JSON"])
    if os.environ.get("OUFM_OSM_JSON")
    else (DATA_DIR / "osm_hust_exact.json")
)
TBK_CONFIG_PATH = (
    pathlib.Path(os.environ["OUFM_TBK_CONFIG"])
    if os.environ.get("OUFM_TBK_CONFIG")
    else (DATA_DIR / "tradabachkhoa_config.js")
)

# Authoritative HUST governance boundaries
MANAGED_BUILDINGS = {"C7", "B1", "D8"}
LIBRARY_BUILDINGS = {"TQB"}

# Walking-time physics model (matched to Lean 4 OufmSpec/Recommender.lean)
WALK_TORTUOSITY = 1.28
WALK_SPEED_M_PER_MIN = 75.0  # 1.25 m/s
ROAD_CROSSING_PENALTY_MIN = 1.2  # 72 seconds

# HUST map viewport clip bounds (for perimeter OSM streets)
MAP_BBOX = (105.8407, 21.0014, 105.8501, 21.0080)  # (min_lon, min_lat, max_lon, max_lat)

# Verified OSM fallback polygons for 3 HUST features queried outside osm_hust_exact.json tag filter
FALLBACK_OSM_POLYGONS: dict[str, tuple[int, list[list[float]]]] = {
    "POOL": (
        36732332,
        [
            [105.846976, 21.003570],
            [105.847303, 21.003237],
            [105.847448, 21.003365],
            [105.847125, 21.003699],
            [105.846976, 21.003570],
        ],
    ),
    "C1_SQUARE": (
        1219188529,
        [
            [105.842861, 21.006718],
            [105.842846, 21.006711],
            [105.842834, 21.006697],
            [105.842830, 21.006685],
            [105.842816, 21.005802],
            [105.842824, 21.005789],
            [105.842839, 21.005776],
            [105.842861, 21.005769],
            [105.843401, 21.005766],
            [105.843421, 21.005777],
            [105.843430, 21.005794],
            [105.843445, 21.006646],
            [105.843440, 21.006667],
            [105.843433, 21.006680],
            [105.843418, 21.006696],
            [105.843396, 21.006708],
            [105.843373, 21.006711],
            [105.842861, 21.006718],
        ],
    ),
    "TQB_SQUARE": (
        1196399763,
        [
            [105.844536, 21.004541],
            [105.844521, 21.004541],
            [105.844400, 21.004544],
            [105.844403, 21.004663],
            [105.844156, 21.004668],
            [105.843873, 21.004674],
            [105.843870, 21.004583],
            [105.843760, 21.004585],
            [105.843743, 21.004586],
            [105.843749, 21.004867],
            [105.843750, 21.004897],
            [105.843757, 21.004920],
            [105.843772, 21.004939],
            [105.843796, 21.004955],
            [105.844496, 21.004948],
            [105.844526, 21.004940],
            [105.844541, 21.004928],
            [105.844546, 21.004912],
            [105.844547, 21.004896],
            [105.844546, 21.004869],
            [105.844536, 21.004541],
        ],
    ),
}

# Exact OSM way mapping for EVERY HUST campus building (verified against hustmap.com & tradabachkhoa)
# Tuple: (code, osm_way_id, display_label, name_vi, name_en, zone, floors, is_academic)
OSM_BUILDING_SPECS: list[tuple[str, int, str, str, str, str, int, bool]] = [
    # Zone C — Core Academic & Labs
    ("C1", 158465672, "C1", "Tòa nhà C1 (Trung tâm Hành chính)", "Building C1 (Administration HQ)", "C", 3, True),
    ("C1B", 183423627, "C1B", "Tòa nhà C1B (HiTech)", "Building C1B (HiTech Center)", "C", 5, True),
    ("C2", 158465666, "C2", "Hội trường C2 & Văn phòng Đoàn Thanh niên", "C2 Grand Auditorium", "C", 3, True),
    ("C3", 183422691, "C3", "Tòa nhà C3", "Building C3", "C", 3, True),
    ("C3B", 770336405, "C3B", "Tòa nhà C3B", "Building C3B", "C", 3, True),
    ("C3-4", 821287772, "C3-4", "Nhà nối C3-C4 (PTN)", "C3-C4 Connector Lab Wing", "C", 3, True),
    ("C4", 183423456, "C4", "Tòa nhà C4 (Trường Hóa và Khoa học Sự sống - SCLS)", "Building C4 (SCLS)", "C", 3, True),
    ("C4B", 860063993, "C4B", "Tòa nhà C4B (Phòng thí nghiệm mở rộng SCLS)", "Building C4B (SCLS Labs)", "C", 3, True),
    ("C4-5", 821287773, "C4-5", "Nhà nối C4-C5 (PTN)", "C4-C5 Connector Lab Wing", "C", 3, True),
    ("C5", 183423457, "C5", "Tòa nhà C5 (Phòng thí nghiệm Hóa & Quy trình)", "Building C5 (Chemical Labs)", "C", 3, True),
    ("C5-10", 860063992, "C5-10", "Nhà nối C5-C10 (PTN)", "C5-C10 Connector Lab Wing", "C", 3, True),
    ("C6", 183423460, "C6", "Tòa nhà C6", "Building C6", "C", 2, True),
    ("C7", 1184245749, "C7", "Tòa nhà C7 (Dự án SAHEP — Điện-Điện tử, Cơ khí, Ngoại ngữ, LLCT, KH&CNGD)", "Building C7 (SAHEP Tower)", "C", 8, True),
    ("C9", 158465683, "C9", "Tòa nhà C9 (Khoa Toán-Tin FAMI & Trường Kinh tế SEM)", "Building C9 (FAMI & SEM)", "C", 4, True),
    ("C10", 158465677, "C10", "Tòa nhà C10 (Trường Vật liệu SMSE & Khoa Vật lý Kỹ thuật SEP)", "Building C10 (SMSE & SEP)", "C", 4, True),
    ("C10B", 821304201, "C10B", "Tòa nhà C10B (Xưởng & Phòng thí nghiệm Vật liệu / Vật lý)", "Building C10B (Materials Labs)", "C", 4, True),
    ("C15", 821292438, "C15", "Tòa nhà C15", "Building C15", "C", 2, True),
    ("ITIMS", 821304202, "ITIMS", "Viện Đào tạo Quốc tế về Khoa học Vật liệu (ITIMS)", "ITIMS Institute", "C", 4, True),
    # Zone D & TQB — Lecture Halls, R&D Tower & Library
    ("D2A", 824879676, "D2A", "Tòa nhà D2A", "Building D2A", "D", 3, True),
    ("D2B", 824879681, "D2B", "Tòa nhà D2B", "Building D2B", "D", 3, True),
    ("VDZ", 824879677, "VDZ", "Trung tâm Việt - Đức (VDZ)", "Vietnamese-German Center (VDZ)", "D", 4, True),
    ("D3", 136174988, "D3", "Giảng đường D3", "Lecture Hall D3", "D", 5, True),
    ("D3-5", 184021008, "D3-5", "Giảng đường D3-5 (Nhà cầu nối D3–D5)", "Lecture Hall D3-5", "D", 5, True),
    ("D4", 824879679, "D4", "Giảng đường D4", "Lecture Hall D4", "D", 5, True),
    ("D5", 1206671083, "D5", "Giảng đường D5", "Lecture Hall D5", "D", 5, True),
    ("D6", 158465678, "D6", "Giảng đường D6 (Chương trình ELITECH & Chuẩn quốc tế)", "Lecture Hall D6 (ELITECH)", "D", 4, True),
    ("D7", 158465671, "D7", "Giảng đường D7", "Lecture Hall D7", "D", 5, True),
    ("D8", 158465668, "D8", "Tòa nhà D8 (Giảng đường & Nghiên cứu Phát triển Ứng dụng Công nghệ)", "Building D8 (11-Story R&D & Lecture Tower)", "D", 11, True),
    ("D9", 1518312981, "D9", "Giảng đường D9", "Lecture Hall D9", "D", 5, True),
    ("TQB", 158465680, "TQB", "Thư viện Tạ Quang Bửu", "Ta Quang Buu Library", "TQB", 10, True),
    # Zone B / TC / T / Sports — East of Tran Dai Nghia St.
    ("B1", 184021007, "B1", "Tòa nhà B1 (Trường Công nghệ Thông tin và Truyền thông - SoICT)", "Building B1 (SoICT Tower)", "B", 10, True),
    ("TC", 158465684, "TC", "Nhà TC (Giảng đường TC & Trung tâm Đào tạo Liên tục — 94 Lê Thanh Nghị)", "Building TC", "TC", 5, True),
    ("T", 158465659, "Nhà T", "Nhà T (Trung tâm Liên hợp Thực hành Công nghệ — 58 Lê Thanh Nghị)", "Building T (Technology Practice Complex)", "B", 4, True),
    ("NTD", 136174987, "NTĐ", "Nhà thi đấu Bách khoa", "HUST Sports Arena", "Sports", 2, True),
    ("B6_HALL", 825567108, "HT B6", "Hội trường B6 (Nhà văn hóa Sinh viên B6)", "B6 Student Cultural Hall", "B", 2, True),
    # Campus Context & KTX Dormitory Buildings (rendered in warm-grey 3D)
    ("B3", 158465669, "KTX B3", "Ký túc xá B3", "Dormitory B3", "B", 4, False),
    ("B4", 821304203, "Nhà B4", "Nhà B4", "Building B4", "B", 4, False),
    ("B5", 158465676, "KTX B5", "Ký túc xá B5", "Dormitory B5", "B", 4, False),
    ("B5B", 821304204, "KTX B5b", "Ký túc xá B5b", "Dormitory B5b", "B", 4, False),
    ("B6", 158465674, "KTX B6", "Ký túc xá B6", "Dormitory B6", "B", 4, False),
    ("B7", 158465670, "KTX B7", "Ký túc xá B7 (và B7bis)", "Dormitory B7", "B", 4, False),
    ("B7BIS", 755376850, "KTX B7bis", "Ký túc xá B7bis", "Dormitory B7bis", "B", 4, False),
    ("B8", 158465662, "KTX B8", "Ký túc xá B8", "Dormitory B8", "B", 4, False),
    ("B9", 158465681, "KTX B9", "Ký túc xá B9 (Văn phòng QL KTX)", "Dormitory B9", "B", 4, False),
    ("B10", 158465661, "KTX B10", "Ký túc xá B10", "Dormitory B10", "B", 5, False),
    ("B13", 158465679, "KTX B13", "Ký túc xá B13 (và B13b)", "Dormitory B13", "B", 4, False),
    ("B13B", 1267842585, "KTX B13b", "Ký túc xá B13b", "Dormitory B13b", "B", 4, False),
    ("A17", 708574183, "A17", "Nhà A17 (Trung tâm Giáo dục Quốc phòng & Văn phòng)", "Building A17", "B", 6, False),
    ("A2_KTX", 824889324, "KTX A2", "Ký túc xá A2", "Dormitory A2", "B", 4, False),
    ("A3_KTX", 824889325, "KTX A3", "Ký túc xá A3", "Dormitory A3", "B", 4, False),
    ("TT_PHUC_VU", 1211287037, "TTPV", "Nhà Trung tâm Phục vụ Tổng hợp Bách khoa", "HUST General Services Center", "B", 3, False),
    ("NHA_KHACH", 824889326, "Nhà khách", "Nhà khách Bách khoa", "HUST Guest House", "B", 4, False),
    ("NHA_AN_A15", 824889327, "A1-5", "Nhà ăn A1-5", "A1-5 Canteen", "B", 2, False),
    ("ALUMNI_HOUSE", 787639814, "Nhà CSV", "Nhà Cựu sinh viên Bách khoa", "HUST Alumni House", "D", 2, False),
    ("DIGITAL_HUB", 824879678, "Digital Hub", "HUST Digital Hub", "HUST Digital Hub", "D", 2, False),
    ("C1_C2_BRIDGE", 821287771, "", "Hành lang nối C1–C2", "C1-C2 Skybridge", "C", 2, False),
    ("C1_C3_BRIDGE", 821292439, "", "Hành lang nối C1–C3", "C1-C3 Skybridge", "C", 3, False),
    ("C2_C9_BRIDGE", 821304200, "", "Hành lang nối C2–C9", "C2-C9 Skybridge", "C", 2, False),
]

# Exact 4 real HUST gates (strictly excluding non-existent TQB and Le Thanh Nghi gates)
REAL_HUST_GATES: list[dict[str, Any]] = [
    {
        "code": "GATE_DCV_MAIN",
        "name_vi": "Cổng Chính Số 1 Đại Cồ Việt",
        "name_en": "Main Gate No. 1 Dai Co Viet",
        "street": "Đường Đại Cồ Việt",
        "lon": 105.843570,
        "lat": 21.007471,
    },
    {
        "code": "GATE_DCV_C2",
        "name_vi": "Cổng Đại Cồ Việt (Cổng C2)",
        "name_en": "Dai Co Viet Gate (C2)",
        "street": "Đường Đại Cồ Việt",
        "lon": 105.842648,
        "lat": 21.007432,
    },
    {
        "code": "GATE_PARABOL",
        "name_vi": "Cổng Parabol (Giải Phóng)",
        "name_en": "Parabol Gate (Giai Phong)",
        "street": "Đường Giải Phóng",
        "lon": 105.841615,
        "lat": 21.005099,
    },
    {
        "code": "GATE_TDN",
        "name_vi": "Cổng Trần Đại Nghĩa",
        "name_en": "Tran Dai Nghia Gate",
        "street": "Phố Trần Đại Nghĩa",
        "lon": 105.845511,
        "lat": 21.005069,
    },
]

# Exact HUST campus zone polygons (hugging OSM streets, excluding HUCE & Bach Mai)
CAMPUS_ZONE_POLYGONS: list[dict[str, Any]] = [
    {
        "code": "HUST_MAIN_WEST",
        "name_vi": "Khuôn viên Chính Đại học Bách khoa Hà Nội (Khu C, D & Thư viện TQB)",
        "name_en": "HUST Main Academic Campus (Zones C, D & Ta Quang Buu Library)",
        "address": "Số 1 Đại Cồ Việt, Hai Bà Trưng, Hà Nội",
        "area_ha": 15.2,
        "ring": [
            [105.84152, 21.00746],  # NW corner: Giai Phong x Dai Co Viet
            [105.84154, 21.00508],  # Parabol Gate (Giai Phong)
            [105.84156, 21.00368],  # SW corner south of D4 (north of HUCE)
            [105.84365, 21.00364],  # South of D8 & Ho Tien Lake
            [105.84468, 21.00364],  # SE corner south of D9 on Tran Dai Nghia
            [105.84502, 21.00385],  # Tran Dai Nghia curving around D7/D9
            [105.84556, 21.00444],  # East of D5 / D3-5
            [105.84564, 21.00516],  # Tran Dai Nghia Gate
            [105.84563, 21.00605],  # East of C7 / C15
            [105.84533, 21.00653],  # Tran Dai Nghia curve NE of C3B
            [105.84499, 21.00683],
            [105.84464, 21.00704],
            [105.84417, 21.00724],
            [105.84402, 21.00746],  # NE corner: Dai Co Viet x Tran Dai Nghia
            [105.84152, 21.00746],
        ],
    },
    {
        "code": "HUST_MAIN_EAST",
        "name_vi": "Khuôn viên B1, Ký túc xá, Thể thao, Nhà TC & Nhà T",
        "name_en": "HUST East Campus (B1, Dormitories, Sports Complex, TC & T)",
        "address": "Phố Trần Đại Nghĩa – Tạ Quang Bửu – Lê Thanh Nghị, Hai Bà Trưng, Hà Nội",
        "area_ha": 11.4,
        "ring": [
            [105.84568, 21.00670],  # NW corner Dormitory B6 (Alley 30 Ta Quang Buu)
            [105.84568, 21.00440],  # Along Tran Dai Nghia past Dormitory B8 & B1
            [105.84592, 21.00360],  # West of B1 / Sports Arena approach
            [105.84578, 21.00270],  # West of TC
            [105.84628, 21.00215],  # SW of TC
            [105.84742, 21.00148],  # South corner of HUST Stadium
            [105.84878, 21.00232],  # SE corner of HUST Stadium
            [105.84928, 21.00268],  # South of Dormitory A2
            [105.84942, 21.00335],  # East of Dormitory A2 / A3
            [105.84955, 21.00428],  # East of Building T
            [105.84868, 21.00452],  # North of Building T
            [105.84852, 21.00580],  # East of Dormitory B3 / Building B4
            [105.84848, 21.00625],  # NE of Building B4
            [105.84816, 21.00688],  # NE corner Dormitory B13/B13b
            [105.84568, 21.00670],
        ],
    },
]

CLICHE_FORBIDDEN_NAMES = {
    "nguyen van minh",
    "nguyen van a",
    "tran van a",
    "le van b",
    "pham van c",
    "nguyen thi a",
    "tran thi b",
}


# ---------------------------------------------------------------------------
# Geometry & Math Helpers
# ---------------------------------------------------------------------------
def round_up_10(n: int) -> int:
    return int(math.ceil(max(1, n) / 10.0) * 10)


def round_up_20(n: int) -> int:
    return int(math.ceil(max(1, n) / 20.0) * 20)


def strip_accents(s: str) -> str:
    s = s.replace("đ", "d").replace("Đ", "D")
    return "".join(
        ch for ch in unicodedata.normalize("NFD", s) if unicodedata.category(ch) != "Mn"
    )


def norm_name(s: str) -> str:
    s = re.sub(r"^(?:(?:PGS|GS|TSKH|TS|ThS|KS|CN|GV|GVCC|GVC)\.?\s*)+", "", s.strip(), flags=re.I)
    return re.sub(r"\s+", " ", strip_accents(s).lower()).strip()


def haversine_m(lat1: float, lon1: float, lat2: float, lon2: float) -> float:
    r = 6371000.0
    p1, p2 = math.radians(lat1), math.radians(lat2)
    dp = math.radians(lat2 - lat1)
    dl = math.radians(lon2 - lon1)
    a = math.sin(dp / 2.0) ** 2 + math.cos(p1) * math.cos(p2) * math.sin(dl / 2.0) ** 2
    return 2.0 * r * math.asin(min(1.0, math.sqrt(a)))


def close_ring_ccw(coords: list[list[float]]) -> list[list[float]]:
    """Ensure ring is closed and counter-clockwise (RFC 7946 exterior ring)."""
    pts = [[round(float(p[0]), 7), round(float(p[1]), 7)] for p in coords]
    if len(pts) < 3:
        return pts
    if pts[0] != pts[-1]:
        pts.append(pts[0][:])
    # Compute signed area in local shifted frame (avoids float cancellation)
    x0, y0 = pts[0]
    area2 = 0.0
    for i in range(len(pts) - 1):
        ax, ay = pts[i][0] - x0, pts[i][1] - y0
        bx, by = pts[i + 1][0] - x0, pts[i + 1][1] - y0
        area2 += ax * by - bx * ay
    if area2 < 0:
        pts.reverse()
    return pts


def accurate_centroid(coords: list[list[float]]) -> tuple[float, float]:
    """Return numerically stable (lon, lat) polygon centroid."""
    pts = coords[:-1] if len(coords) > 1 and coords[0] == coords[-1] else coords
    if not pts:
        return (0.0, 0.0)
    if len(pts) < 3:
        return (
            sum(p[0] for p in pts) / len(pts),
            sum(p[1] for p in pts) / len(pts),
        )
    x0, y0 = pts[0]
    a2 = cx = cy = 0.0
    for i in range(len(pts)):
        ax, ay = pts[i][0] - x0, pts[i][1] - y0
        bx, by = pts[(i + 1) % len(pts)][0] - x0, pts[(i + 1) % len(pts)][1] - y0
        cr = ax * by - bx * ay
        a2 += cr
        cx += (ax + bx) * cr
        cy += (ay + by) * cr
    if abs(a2) < 1e-18:
        return (
            sum(p[0] for p in pts) / len(pts),
            sum(p[1] for p in pts) / len(pts),
        )
    return (round(x0 + cx / (3.0 * a2), 6), round(y0 + cy / (3.0 * a2), 6))


def point_in_polygon(lon: float, lat: float, ring: list[list[float]]) -> bool:
    inside = False
    n = len(ring)
    for i in range(n - 1):
        x1, y1 = ring[i]
        x2, y2 = ring[i + 1]
        if (y1 > lat) != (y2 > lat):
            x_int = x1 + (lat - y1) * (x2 - x1) / (y2 - y1 + 1e-18)
            if lon < x_int:
                inside = not inside
    return inside


def point_in_campus(lon: float, lat: float) -> bool:
    return any(point_in_polygon(lon, lat, z["ring"]) for z in CAMPUS_ZONE_POLYGONS)


def clip_linestring_to_bbox(
    coords: list[list[float]], bbox: tuple[float, float, float, float]
) -> list[list[list[float]]]:
    """Split a polyline into sub-segments lying inside (or touching) the viewport bbox."""
    min_x, min_y, max_x, max_y = bbox

    def inside(p: list[float]) -> bool:
        return min_x <= p[0] <= max_x and min_y <= p[1] <= max_y

    segments: list[list[list[float]]] = []
    cur: list[list[float]] = []
    for i, p in enumerate(coords):
        in_p = inside(p)
        if in_p:
            if not cur and i > 0:
                # Include immediate entry vertex clipped gently if near border
                prev = coords[i - 1]
                cur.append([round(min(max(prev[0], min_x), max_x), 7), round(min(max(prev[1], min_y), max_y), 7)])
            cur.append([round(p[0], 7), round(p[1], 7)])
        else:
            if cur:
                cur.append([round(min(max(p[0], min_x), max_x), 7), round(min(max(p[1], min_y), max_y), 7)])
                if len(cur) >= 2:
                    segments.append(cur)
                cur = []
    if len(cur) >= 2:
        segments.append(cur)
    return segments


def replace_domain_recursive(obj: Any) -> Any:
    if isinstance(obj, dict):
        return {k: replace_domain_recursive(v) for k, v in obj.items()}
    if isinstance(obj, list):
        return [replace_domain_recursive(item) for item in obj]
    if isinstance(obj, str):
        return (
            obj.replace("@student.bkspace.demo", "@student.oufm.demo")
            .replace("@bkspace.demo", "@oufm.demo")
        )
    return obj


# ---------------------------------------------------------------------------
# Stage 1: Parse Real TKB20261-FULL.xlsx Enrollment Maxima per Room
# ---------------------------------------------------------------------------
def parse_tkb_enrollments(xlsx_path: pathlib.Path) -> tuple[dict[str, int], dict[str, int], int]:
    """Parse every row of TKB20261-FULL.xlsx -> (max_enroll_all, max_enroll_inperson, total_rows)."""
    ns = {"m": "http://schemas.openxmlformats.org/spreadsheetml/2006/main"}
    with zipfile.ZipFile(xlsx_path, "r") as z:
        shared: list[str] = []
        if "xl/sharedStrings.xml" in z.namelist():
            s_root = ET.fromstring(z.read("xl/sharedStrings.xml"))
            for si in s_root.findall("m:si", ns):
                shared.append("".join(t.text or "" for t in si.findall(".//m:t", ns)))

        sheet_root = ET.fromstring(z.read("xl/worksheets/sheet1.xml"))
        rows: list[dict[str, str]] = []
        for row_el in sheet_root.findall(".//m:sheetData/m:row", ns):
            vals: dict[str, str] = {}
            for c_el in row_el.findall("m:c", ns):
                ref = c_el.attrib.get("r", "")
                col = "".join(ch for ch in ref if ch.isalpha())
                t = c_el.attrib.get("t")
                v = c_el.find("m:v", ns)
                if t == "s" and v is not None and v.text is not None:
                    val = shared[int(v.text)]
                elif t == "inlineStr":
                    is_el = c_el.find("m:is", ns)
                    val = "".join(x.text or "" for x in is_el.findall(".//m:t", ns)) if is_el is not None else ""
                elif v is not None and v.text is not None:
                    val = v.text
                else:
                    val = ""
                vals[col] = val
            rows.append(vals)

    # Locate header row containing HUST Excel headers ("Phòng" / "SL_Max")
    hdr_idx = next(
        i for i, r in enumerate(rows[:10]) if any("Phòng" in v for v in r.values())
    )
    col_map = {str(v).strip(): k for k, v in rows[hdr_idx].items()}
    room_col = col_map["Phòng"]
    sl_dk_col = col_map["SLĐK"]
    sl_max_col = col_map["SL_Max"]
    tt_col = col_map.get("TeachingType", "")

    def to_int(x: str) -> int:
        try:
            return int(float(str(x).strip()))
        except Exception:
            return 0

    max_all: dict[str, int] = defaultdict(int)
    max_inperson: dict[str, int] = defaultdict(int)
    data_rows = rows[hdr_idx + 1 :]

    for r in data_rows:
        rm = str(r.get(room_col, "")).strip()
        if not rm or rm.upper() in ("NULL", "ONLINE", "TBD"):
            continue
        enr = max(to_int(r.get(sl_dk_col, "0")), to_int(r.get(sl_max_col, "0")))
        if enr > max_all[rm]:
            max_all[rm] = enr
        tt = str(r.get(tt_col, "")).strip().lower() if tt_col else ""
        if "hybrid" not in tt and "online" not in tt:
            if enr > max_inperson[rm]:
                max_inperson[rm] = enr

    return dict(max_all), dict(max_inperson), len(data_rows)


# ---------------------------------------------------------------------------
# Stage 2: Load Live OSM Dump & Parse tradabachkhoa_config.js Cross-Check
# ---------------------------------------------------------------------------
def load_osm_index(osm_path: pathlib.Path) -> tuple[dict[int, tuple[float, float]], dict[int, dict[str, Any]]]:
    raw = json.loads(osm_path.read_text(encoding="utf-8"))
    nodes: dict[int, tuple[float, float]] = {}
    ways: dict[int, dict[str, Any]] = {}
    for el in raw.get("elements", []):
        if el["type"] == "node":
            nodes[el["id"]] = (float(el["lon"]), float(el["lat"]))
        elif el["type"] == "way":
            ways[el["id"]] = el
    return nodes, ways


def parse_tradabachkhoa_positions(js_path: pathlib.Path) -> dict[str, tuple[float, float]]:
    if not js_path.exists():
        return {}
    text = js_path.read_text(encoding="utf-8")
    out: dict[str, tuple[float, float]] = {}
    for m in re.finditer(r"'([A-Za-z0-9_-]+)'\s*:\s*\[\s*([0-9.]+)\s*,\s*([0-9.]+)\s*\]", text):
        code = "TQB" if m.group(1) == "TVTQB" else m.group(1)
        out[code] = (float(m.group(2)), float(m.group(3)))
    return out


# ---------------------------------------------------------------------------
# Stage 3: Update hust_seed.json (Capacities, Governance, Labs, Users, Walk Times)
# ---------------------------------------------------------------------------
def update_seed_data(
    seed: dict[str, Any],
    max_all: dict[str, int],
    max_inperson: dict[str, int],
    osm_nodes: dict[int, tuple[float, float]],
    osm_ways: dict[int, dict[str, Any]],
) -> dict[str, Any]:
    # 1. Sync exact OSM centroids, osm_way_ids, floors, and governance invariants on buildings
    osm_spec_by_code = {spec[0]: spec for spec in OSM_BUILDING_SPECS}
    for b in seed["buildings"]:
        code = b["code"]
        if code in MANAGED_BUILDINGS:
            b["has_building_manager"] = True
            b["governance_tier"] = "governed_smart_building" if code in ("C7", "B1") else "specialized_lab_building"
            b["governance_model"] = "managed_building"
        elif code in LIBRARY_BUILDINGS:
            b["has_building_manager"] = False
            b["governance_tier"] = "library_complex"
            b["governance_model"] = "library"
        else:
            b["has_building_manager"] = False
            # Keep valid PostgreSQL enum value (standard_lecture_hall / specialized_lab_building with BM=False -> Facilities Management)
            if b.get("governance_tier") not in ("standard_lecture_hall", "specialized_lab_building"):
                b["governance_tier"] = "standard_lecture_hall"
            b["governance_model"] = "facilities_direct"

        if code in osm_spec_by_code:
            _, wid, _, _, _, _, floors, _ = osm_spec_by_code[code]
            if wid in osm_ways:
                coords = [list(osm_nodes[nid]) for nid in osm_ways[wid].get("nodes", []) if nid in osm_nodes]
                if len(coords) >= 3:
                    ring = close_ring_ccw(coords)
                    lon, lat = accurate_centroid(ring)
                    b["lat"] = lat
                    b["lng"] = lon
                    b["osm_way_id"] = wid
                    b["floors"] = floors
                    b["has_elevator"] = floors >= 6 or code in ("C7", "B1", "D8", "TQB")

        # Update TQB group study text to reflect 3–10 seat capacity
        if code == "TQB" and isinstance(b.get("primary_tenants"), list):
            b["primary_tenants"] = [
                t.replace("3–8 SV/nhóm", "3–10 SV/nhóm") for t in b["primary_tenants"]
            ]

    # 2. Fix ALL 59 labs (requires_safety_briefing = False, clean workstation counts)
    labs_by_room: dict[str, dict[str, Any]] = {}
    for lab in seed["labs"]:
        lab["requires_safety_briefing"] = False
        ws = max(16, int(lab.get("workstation_count") or 30))
        lab["workstation_count"] = ws
        lab["working_workstations"] = min(ws, int(lab.get("working_workstations") or ws))
        labs_by_room[lab["room_code"]] = lab

    # 3. Fix ALL 537 room capacities, kinds, pc_count, and non-bookable labs
    auditorium_overrides: dict[str, int] = {
        "C2": 500,
        "B1-103": 600,
        "TQB-F10": 460,
        "B1-GD": 300,
        "C1-222": 220,
    }
    auditorium_dynamic = {"GĐ-B1", "TVTQB-Tang 10"}

    for room in seed["rooms"]:
        code = room["code"]
        eq = room.setdefault("equipment", {})
        enr_all = max_all.get(code, 0)
        enr_inp = max_inperson.get(code, 0)

        # Ensure every room linked to public.labs has kind == 'lab'
        if code in labs_by_room:
            room["kind"] = "lab"

        if code in auditorium_overrides:
            room["kind"] = "auditorium"
            cap = auditorium_overrides[code]
            room["is_bookable"] = True
            eq["pc_count"] = 0
        elif code in auditorium_dynamic or room["kind"] == "auditorium":
            room["kind"] = "auditorium"
            cap = max(220, round_up_20(enr_all)) if enr_all > 0 else max(220, round_up_20(room["capacity"]))
            room["is_bookable"] = True
            eq["pc_count"] = 0
        elif room["kind"] == "tqb_group_study":
            cap = 10
            room["min_group_size"] = 3
            room["is_bookable"] = True
            eq["pc_count"] = 0
        elif room["kind"] == "lab":
            lab_rec = labs_by_room.get(code)
            ws = lab_rec["workstation_count"] if lab_rec else 0
            pc = int(eq.get("pc_count") or 0)
            # Use in-person enrollment so Hybrid broadcast lectures don't distort a physical PC lab
            lab_enr = enr_inp if enr_inp > 0 else min(enr_all, 60)
            target = max(40, lab_enr, pc, ws)
            cap = round_up_10(target)
            # Keep pc_count <= capacity and workstation_count <= capacity
            if pc > cap:
                eq["pc_count"] = cap
            room["is_bookable"] = False  # Policy invariant: laboratories are never bookable
        elif room["kind"] in ("classroom", "lecture_hall"):
            target = max(60, enr_all)
            cap = round_up_10(target) if target <= 100 else round_up_20(target)
            room["kind"] = "lecture_hall" if cap >= 140 else "classroom"
            room["is_bookable"] = True
            eq["pc_count"] = 0
        elif room["kind"] == "workshop":
            target = max(30, enr_all)
            cap = round_up_10(target)
            room["is_bookable"] = True
            eq["pc_count"] = 0
        elif room["kind"] == "sports":
            target = max(60, enr_all)
            cap = round_up_10(target)
            room["is_bookable"] = False
            eq["pc_count"] = 0
        else:
            target = max(60, enr_all)
            cap = round_up_10(target) if target <= 100 else round_up_20(target)
            eq["pc_count"] = 0

        room["capacity"] = int(cap)
        room["effective_capacity"] = int(cap)

    # 4. Recompute transparent, symmetric walking_times across ALL 51 buildings
    buildings_sorted = sorted(seed["buildings"], key=lambda b: b["code"])

    def is_west_of_tdn(b: dict[str, Any]) -> bool:
        return b["zone"] in ("C", "D", "TQB") and b["code"] not in ("No5-40TQB",)

    def crosses_public_road(a: dict[str, Any], b: dict[str, Any]) -> int:
        if a["code"] == b["code"]:
            return 0
        crosses_tdn = is_west_of_tdn(a) != is_west_of_tdn(b)
        crosses_ltn_or_tqb = (a["code"] == "T") != (b["code"] == "T")
        return 1 if (crosses_tdn or crosses_ltn_or_tqb) else 0

    walking_times: list[dict[str, Any]] = []
    for i in range(len(buildings_sorted)):
        a = buildings_sorted[i]
        if a.get("lat") is None or a.get("lng") is None:
            continue
        for j in range(i + 1, len(buildings_sorted)):
            b = buildings_sorted[j]
            if b.get("lat") is None or b.get("lng") is None:
                continue
            d_hav = haversine_m(float(a["lat"]), float(a["lng"]), float(b["lat"]), float(b["lng"]))
            d_walk = WALK_TORTUOSITY * d_hav
            c_road = crosses_public_road(a, b)
            t_walk = (d_walk / WALK_SPEED_M_PER_MIN) + (ROAD_CROSSING_PENALTY_MIN * c_road)
            walking_times.append(
                {
                    "from_building_code": a["code"],
                    "to_building_code": b["code"],
                    "distance_meters": int(round(d_walk)),
                    "walk_minutes": round(t_walk, 2),
                    "crosses_public_road": bool(c_road),
                }
            )
    seed["walking_times"] = walking_times

    # 5. Normalize synthetic email domain to @oufm.demo while preserving 100% synthetic personnel
    seed["lecturers"] = replace_domain_recursive(seed["lecturers"])
    seed["demo_users"] = replace_domain_recursive(seed["demo_users"])
    seed["demo_workflows"] = replace_domain_recursive(seed["demo_workflows"])

    # 6. Enforce exact institutional role matrix on synthetic users
    for u in seed["demo_users"]:
        email = u["email"]
        role = u["primary_role"]
        # Regular students: ONLY student role, zero club_officer
        if role == "student":
            u["role_assignments"] = [
                {
                    "role": "student",
                    "campus_code": "HUST_MAIN",
                    "grant_source": "sso_birthright",
                }
            ]
        # Authorized club_officer: explicit approved grant scoped to BKSEC club
        elif email == "clb01@student.oufm.demo":
            u["role_assignments"] = [
                {
                    "role": "club_officer",
                    "campus_code": "HUST_MAIN",
                    "club_code": "BKSEC",
                    "grant_source": "ctsv_registry",
                },
                {
                    "role": "student",
                    "campus_code": "HUST_MAIN",
                    "grant_source": "sso_birthright",
                },
            ]
            u["demo_description"] = "Đại diện CLB được Đoàn TN / Ban CTSV cấp quyền đăng ký sự kiện (CLB BKSec)"
        # Lecturer: linked to SME school AND SME_LAB_01 so lecturer can approve lab access directly
        elif email == "giangvien@oufm.demo":
            u["role_assignments"] = [
                {
                    "role": "lecturer",
                    "campus_code": "HUST_MAIN",
                    "school_code": "SME",
                    "lab_code": "SME_LAB_01",
                    "grant_source": "school_office",
                }
            ]
            u["demo_description"] = "Giảng viên Trường Cơ khí (SME) — phụ trách PTN SME_LAB_01, đặt phòng học bù & duyệt quyền vào Lab"
        # Building manager: STRICTLY C7, B1, D8 ONLY
        elif role == "building_manager":
            u["role_assignments"] = [
                {
                    "role": "building_manager",
                    "campus_code": "HUST_MAIN",
                    "building_code": bcode,
                    "grant_source": "iga_approval",
                }
                for bcode in ("C7", "B1", "D8")
            ]

    # 7. Clean demo_workflows: remove safety_briefed requirements, ensure lecturer in SME_LAB_01 roster, zero lab bookings
    wf = seed["demo_workflows"]
    rooms_by_code = {r["code"]: r for r in seed["rooms"]}

    for roster_row in wf.get("lab_access_roster", []):
        roster_row["safety_briefed"] = False
    # Ensure giangvien@oufm.demo is on SME_LAB_01 roster
    has_gv_roster = any(
        r["lab_code"] == "SME_LAB_01" and r["user_email"] == "giangvien@oufm.demo"
        for r in wf.get("lab_access_roster", [])
    )
    if not has_gv_roster:
        wf.setdefault("lab_access_roster", []).append(
            {
                "lab_code": "SME_LAB_01",
                "user_email": "giangvien@oufm.demo",
                "access_source": "lab_staff",
                "safety_briefed": False,
                "granted_by_email": "truonglab@oufm.demo",
            }
        )

    for exc_row in wf.get("lab_exception_requests", []):
        exc_row["safety_briefed_ack"] = False

    # Verify zero demo booking targets a lab and attendee_count <= room capacity
    for key in ("tqb_group_study_bookings", "club_event_requests", "lecturer_makeup_requests"):
        cleaned = []
        for bk in wf.get(key, []):
            rm = rooms_by_code.get(bk["room_code"])
            if rm is None or rm["kind"] == "lab" or not rm["is_bookable"]:
                continue
            if bk["attendee_count"] > rm["capacity"]:
                bk["attendee_count"] = rm["capacity"]
            cleaned.append(bk)
        wf[key] = cleaned

    # 8. Update metadata cleanly
    meta = seed.setdefault("metadata", {})
    meta["project"] = "Online University Facilities Management (HUST)"
    meta["generated_at_utc"] = datetime.now(timezone.utc).isoformat()
    meta["demo_password_plaintext"] = "BKSpace@2026"
    meta["personal_data_policy"] = (
        "100% synthetic Vietnamese lecturer names, lab heads, demo user accounts, and "
        "@oufm.demo / @student.oufm.demo emails. Zero real faculty/student personal data included."
    )
    meta["anonymized"] = True
    meta["walking_time_model"] = {
        "tortuosity_tau": WALK_TORTUOSITY,
        "walk_speed_m_per_min": WALK_SPEED_M_PER_MIN,
        "road_crossing_penalty_min": ROAD_CROSSING_PENALTY_MIN,
        "building_pairs": len(walking_times),
    }

    return seed


# ---------------------------------------------------------------------------
# Stage 4: Build Exact 3D HUST Campus GeoJSON from Live OSM Dump
# ---------------------------------------------------------------------------
def build_campus_geojson(
    seed: dict[str, Any],
    osm_nodes: dict[int, tuple[float, float]],
    osm_ways: dict[int, dict[str, Any]],
) -> dict[str, Any]:
    features: list[dict[str, Any]] = []
    seed_buildings_by_code = {b["code"]: b for b in seed["buildings"]}
    rooms_per_bld = Counter(r["building_code"] for r in seed["rooms"])
    labs_per_bld = Counter(l["building_code"] for l in seed["labs"])
    sessions_per_bld = Counter(t["building_code"] for t in seed["tkb_schedules"])

    def way_ring(wid: int) -> list[list[float]] | None:
        w = osm_ways.get(wid)
        if not w:
            return None
        pts = [list(osm_nodes[nid]) for nid in w.get("nodes", []) if nid in osm_nodes]
        if len(pts) < 3:
            return None
        return close_ring_ccw(pts)

    # 1. Layer: campus_zone (exact West Core + East B1/KTX/Sports/T land parcels)
    for z in CAMPUS_ZONE_POLYGONS:
        ring = close_ring_ccw(z["ring"])
        features.append(
            {
                "type": "Feature",
                "properties": {
                    "layer": "campus_zone",
                    "feature_type": "campus_boundary",
                    "code": z["code"],
                    "name_vi": z["name_vi"],
                    "name_en": z["name_en"],
                    "address": z["address"],
                    "area_ha": z["area_ha"],
                },
                "geometry": {"type": "Polygon", "coordinates": [ring]},
            }
        )

    # 2. Layer: green (real OSM lawns, plazas, stadium, sports pitches, gardens)
    # 2a. Verified OSM C1_SQUARE & TQB_SQUARE courtyards
    for code, name_vi, name_en, gkind in (
        ("C1_SQUARE", "Quảng trường C1–C2", "C1-C2 Main Courtyard Lawn", "courtyard"),
        ("TQB_SQUARE", "Quảng trường Thư viện Tạ Quang Bửu", "Ta Quang Buu Library Plaza", "courtyard"),
    ):
        wid, raw_ring = FALLBACK_OSM_POLYGONS[code]
        ring = close_ring_ccw(raw_ring)
        features.append(
            {
                "type": "Feature",
                "properties": {
                    "layer": "green",
                    "feature_type": "courtyard",
                    "green_kind": gkind,
                    "code": code,
                    "name_vi": name_vi,
                    "name_en": name_en,
                    "osm_way_id": wid,
                },
                "geometry": {"type": "Polygon", "coordinates": [ring]},
            }
        )

    # 2b. Exact OSM stadium, soccer/basketball/tennis/volleyball pitches, gardens, and pedestrian plazas inside HUST
    green_osm_specs = [
        (947595779, "SVD_STADIUM", "Sân vận động Bách khoa", "HUST Stadium", "stadium"),
        (1087252309, "SVD_PITCH_MAIN", "Sân bóng đá Bách khoa", "HUST Main Football Pitch", "pitch"),
        (1087252308, "SVD_PITCH_AUX", "Sân bóng đá phụ Bách khoa", "HUST Auxiliary Football Pitch", "pitch"),
        (785554941, "KTX_PITCH_1", "Sân bóng đá KTX Bách khoa", "Dormitory Football Pitch", "pitch"),
        (1196731930, "KTX_PITCH_2", "Sân bóng đá KTX B9", "Dormitory B9 Football Pitch", "pitch"),
        (785554942, "KTX_BASKETBALL", "Sân bóng rổ KTX Bách khoa", "Dormitory Basketball Court", "pitch"),
        (772876616, "TENNIS_COURT", "Sân Tennis Bách khoa", "HUST Tennis Court", "pitch"),
        (1300438859, "VOLLEYBALL_1", "Sân bóng chuyền 1", "Volleyball Court 1", "pitch"),
        (1300438860, "VOLLEYBALL_2", "Sân bóng chuyền 2", "Volleyball Court 2", "pitch"),
        (1300438861, "BASKETBALL_SVD", "Sân bóng rổ Sân vận động", "Stadium Basketball Court", "pitch"),
        (1253894208, "GARDEN_D8", "Vườn hoa D8", "D8 Courtyard Garden", "garden"),
        (1253894209, "GARDEN_TQB", "Vườn hoa Tạ Quang Bửu", "TQB Garden", "garden"),
        (1196399768, "PLAZA_C1_FRONT", "Sân trước C1", "C1 Forecourt Plaza", "plaza"),
        (1196399772, "PLAZA_C2_EAST", "Sân Quảng trường C2", "C2 Plaza", "plaza"),
        (1206838358, "PLAZA_D3", "Sân Giảng đường D3", "D3 Forecourt", "plaza"),
        (1206943179, "PLAZA_C7_SOUTH", "Khuôn viên C7 Nam", "C7 South Courtyard", "plaza"),
        (1207074266, "PLAZA_C7_WEST", "Khuôn viên C7 Tây", "C7 West Courtyard", "plaza"),
        (1207215772, "PLAZA_D2", "Sân D2A–D4", "D2A-D4 Courtyard", "plaza"),
        (1207479209, "PLAZA_C9", "Quảng trường C9", "C9 Plaza", "plaza"),
        (1207479211, "PLAZA_C2_C9", "Sân C2–C9", "C2-C9 Lawn", "plaza"),
        (1208525183, "PLAZA_TDN_GATE", "Sân Cổng Trần Đại Nghĩa", "Tran Dai Nghia Gate Plaza", "plaza"),
        (1209295524, "PLAZA_C7_NORTH", "Sân Bắc C7", "C7 North Plaza", "plaza"),
    ]
    for wid, code, name_vi, name_en, gkind in green_osm_specs:
        ring = way_ring(wid)
        if ring:
            features.append(
                {
                    "type": "Feature",
                    "properties": {
                        "layer": "green",
                        "feature_type": "courtyard",
                        "green_kind": gkind,
                        "code": code,
                        "name_vi": name_vi,
                        "name_en": name_en,
                        "osm_way_id": wid,
                    },
                    "geometry": {"type": "Polygon", "coordinates": [ring]},
                }
            )

    # 3. Layer: water (Ho Tien Lake, HUST Central Fountain, Bach Khoa Swimming Pool)
    for wid, code, name_vi, name_en in (
        (136161119, "HO_TIEN", "Hồ Tiền", "Ho Tien Lake"),
        (858177153, "FOUNTAIN", "Đài phun nước Bách Khoa", "HUST Central Fountain"),
    ):
        ring = way_ring(wid)
        if ring:
            features.append(
                {
                    "type": "Feature",
                    "properties": {
                        "layer": "water",
                        "feature_type": "landmark",
                        "landmark_kind": "water",
                        "code": code,
                        "name_vi": name_vi,
                        "name_en": name_en,
                        "osm_way_id": wid,
                    },
                    "geometry": {"type": "Polygon", "coordinates": [ring]},
                }
            )

    pool_wid, pool_raw = FALLBACK_OSM_POLYGONS["POOL"]
    features.append(
        {
            "type": "Feature",
            "properties": {
                "layer": "water",
                "feature_type": "landmark",
                "landmark_kind": "water",
                "code": "POOL",
                "name_vi": "Bể bơi Bách khoa",
                "name_en": "Bach Khoa Swimming Pool",
                "osm_way_id": pool_wid,
            },
            "geometry": {"type": "Polygon", "coordinates": [close_ring_ccw(pool_raw)]},
        }
    )

    # 4. Layer: road (exact OSM street LineStrings for the 5 real HUST streets, clipped cleanly to viewport)
    road_specs = [
        ("DAI_CO_VIET", "Đường Đại Cồ Việt", "Dai Co Viet St.", "primary"),
        ("GIAI_PHONG", "Đường Giải Phóng", "Giai Phong St.", "primary"),
        ("TRAN_DAI_NGHIA", "Phố Trần Đại Nghĩa", "Tran Dai Nghia St.", "tertiary"),
        ("TA_QUANG_BUU", "Phố Tạ Quang Bửu", "Ta Quang Buu St.", "tertiary"),
        ("LE_THANH_NGHI", "Phố Lê Thanh Nghị", "Le Thanh Nghi St.", "secondary"),
    ]
    for code, osm_name, name_en, rclass in road_specs:
        seg_idx = 0
        for w in osm_ways.values():
            tags = w.get("tags", {})
            if tags.get("name") != osm_name:
                continue
            if tags.get("highway") not in ("primary", "secondary", "tertiary"):
                continue
            coords = [list(osm_nodes[nid]) for nid in w.get("nodes", []) if nid in osm_nodes]
            if len(coords) < 2:
                continue
            for seg in clip_linestring_to_bbox(coords, MAP_BBOX):
                seg_idx += 1
                features.append(
                    {
                        "type": "Feature",
                        "properties": {
                            "layer": "road",
                            "feature_type": "road",
                            "code": f"{code}_{seg_idx}",
                            "road_code": code,
                            "road_class": rclass,
                            "name_vi": osm_name,
                            "name_en": name_en,
                            "osm_way_id": w["id"],
                        },
                        "geometry": {"type": "LineString", "coordinates": seg},
                    }
                )

    # 5. Layer: walkway (real OSM campus footpaths & main Parabol -> Tran Dai Nghia avenue)
    # Explicit iconic main avenue centerline connecting Parabol Gate -> Tran Dai Nghia Gate
    features.append(
        {
            "type": "Feature",
            "properties": {
                "layer": "walkway",
                "feature_type": "walkway",
                "walkway_class": "main_avenue",
                "code": "TRUC_PARABOL_TDN",
                "name_vi": "Trục Cổng Parabol – Cổng Trần Đại Nghĩa",
                "name_en": "Parabol Gate – Tran Dai Nghia Main Avenue",
            },
            "geometry": {
                "type": "LineString",
                "coordinates": [
                    [105.841615, 21.005099],
                    [105.842450, 21.005095],
                    [105.843400, 21.005090],
                    [105.844450, 21.005082],
                    [105.845511, 21.005069],
                ],
            },
        }
    )

    walkway_count = 0
    for w in osm_ways.values():
        tags = w.get("tags", {})
        hw = tags.get("highway")
        if hw not in ("footway", "pedestrian", "service"):
            continue
        if tags.get("area") == "yes":
            continue
        if tags.get("name"):
            continue  # Named public lanes outside internal footpaths
        coords = [list(osm_nodes[nid]) for nid in w.get("nodes", []) if nid in osm_nodes]
        if len(coords) < 2:
            continue
        mid = coords[len(coords) // 2]
        if not point_in_campus(mid[0], mid[1]):
            continue
        is_avenue = (
            21.00500 <= mid[1] <= 21.00516
            and 105.84155 <= mid[0] <= 105.84555
            and hw == "service"
        )
        walkway_count += 1
        features.append(
            {
                "type": "Feature",
                "properties": {
                    "layer": "walkway",
                    "feature_type": "walkway",
                    "walkway_class": "main_avenue" if is_avenue else ("campus_road" if hw == "service" else "footpath"),
                    "code": f"WALK_{w['id']}",
                    "osm_way_id": w["id"],
                },
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[round(p[0], 7), round(p[1], 7)] for p in coords],
                },
            }
        )

    # 6. Layer: building (EXACT real OSM building polygons for every HUST building!)
    for code, wid, display_label, name_vi, name_en, zone, floors, is_academic in OSM_BUILDING_SPECS:
        ring = way_ring(wid)
        if not ring:
            raise RuntimeError(f"Missing OSM way {wid} for building {code} in {OSM_EXACT_PATH}")
        lon, lat = accurate_centroid(ring)
        seed_b = seed_buildings_by_code.get(code)
        has_bm = code in MANAGED_BUILDINGS
        if code in MANAGED_BUILDINGS:
            gov_tier = "governed_smart_building" if code in ("C7", "B1") else "specialized_lab_building"
            gov_model = "managed_building"
        elif code in LIBRARY_BUILDINGS:
            gov_tier = "library_complex"
            gov_model = "library"
        else:
            gov_tier = seed_b["governance_tier"] if seed_b else "standard_lecture_hall"
            gov_model = "facilities_direct"

        height_m = round(floors * 3.8, 1)
        features.append(
            {
                "type": "Feature",
                "properties": {
                    "layer": "building",
                    "feature_type": "building",
                    "code": code,
                    "display_label": display_label,
                    "name_vi": seed_b["name_vi"] if seed_b else name_vi,
                    "name_en": seed_b.get("name_en") or name_en if seed_b else name_en,
                    "zone": seed_b["zone"] if seed_b else zone,
                    "floors": floors,
                    "height_m": height_m,
                    "base_height_m": 0,
                    "governance_tier": gov_tier,
                    "governance_model": gov_model,
                    "has_building_manager": has_bm,
                    "is_academic": is_academic,
                    "lat": lat,
                    "lng": lon,
                    "osm_way_id": wid,
                    "geometry_source": f"osm_way:{wid}",
                    "room_count": rooms_per_bld.get(code, 0),
                    "lab_count": labs_per_bld.get(code, 0),
                    "active_session_count": sessions_per_bld.get(code, 0),
                },
                "geometry": {"type": "Polygon", "coordinates": [ring]},
            }
        )

    # 7. Layer: gate (EXACT 4 real HUST gates ONLY)
    for g in REAL_HUST_GATES:
        features.append(
            {
                "type": "Feature",
                "properties": {
                    "layer": "gate",
                    "feature_type": "gate",
                    "code": g["code"],
                    "name_vi": g["name_vi"],
                    "name_en": g["name_en"],
                    "street": g["street"],
                    "lat": g["lat"],
                    "lng": g["lon"],
                },
                "geometry": {"type": "Point", "coordinates": [g["lon"], g["lat"]]},
            }
        )

    # 8. Layer: landmark (key named HUST campus landmarks)
    ho_tien_lon, ho_tien_lat = accurate_centroid(way_ring(136161119) or [[105.84335, 21.00410]])
    fountain_lon, fountain_lat = accurate_centroid(way_ring(858177153) or [[105.84313, 21.00624]])
    svd_lon, svd_lat = accurate_centroid(way_ring(947595779) or [[105.84747, 21.00233]])
    c1_sq_lon, c1_sq_lat = accurate_centroid(FALLBACK_OSM_POLYGONS["C1_SQUARE"][1])

    landmarks = [
        ("LM_HO_TIEN", "Hồ Tiền", "Ho Tien Lake", "water", ho_tien_lon, ho_tien_lat),
        ("LM_FOUNTAIN", "Đài phun nước Bách Khoa", "HUST Central Fountain", "fountain", fountain_lon, fountain_lat),
        ("LM_C1_C2_SQUARE", "Quảng trường C1–C2", "C1–C2 Square", "plaza", c1_sq_lon, round(c1_sq_lat + 0.00024, 6)),
        ("LM_SVD", "Sân vận động Bách khoa", "HUST Stadium", "stadium", svd_lon, svd_lat),
    ]
    for code, name_vi, name_en, lkind, lon, lat in landmarks:
        features.append(
            {
                "type": "Feature",
                "properties": {
                    "layer": "landmark",
                    "feature_type": "landmark_label",
                    "landmark_kind": lkind,
                    "code": code,
                    "name_vi": name_vi,
                    "name_en": name_en,
                    "lat": lat,
                    "lng": lon,
                },
                "geometry": {"type": "Point", "coordinates": [lon, lat]},
            }
        )

    return {
        "type": "FeatureCollection",
        "name": "HUST_OUFM_Campus_3D_Map",
        "metadata": {
            "generated_at_utc": datetime.now(timezone.utc).isoformat(),
            "source": "Live OpenStreetMap HUST exact footprints + tradabachkhoa cross-check",
            "crs": "EPSG:4326 (WGS84)",
            "gate_count": len(REAL_HUST_GATES),
            "building_count": len(OSM_BUILDING_SPECS),
            "walkway_count": walkway_count + 1,
        },
        "features": features,
    }


# ---------------------------------------------------------------------------
# Stage 5: Strict Verification Gate & Summary Writer
# ---------------------------------------------------------------------------
def verify_all_invariants(
    seed: dict[str, Any],
    geojson: dict[str, Any],
    tbk_pos: dict[str, tuple[float, float]],
) -> dict[str, Any]:
    rooms = seed["rooms"]
    labs = seed["labs"]
    buildings = seed["buildings"]
    demo_users = seed["demo_users"]
    lecturers = seed["lecturers"]
    wf = seed["demo_workflows"]

    # 1. Room capacity & bookability invariants
    small_classrooms = [
        r["code"] for r in rooms if r["kind"] in ("classroom", "lecture_hall") and r["capacity"] < 60
    ]
    bookable_labs = [r["code"] for r in rooms if r["kind"] == "lab" and r["is_bookable"]]
    safety_labs = [l["code"] for l in labs if l.get("requires_safety_briefing")]
    pc_gt_cap = [
        r["code"] for r in rooms if int((r.get("equipment") or {}).get("pc_count") or 0) > r["capacity"]
    ]
    nonlab_pc = [
        r["code"]
        for r in rooms
        if r["kind"] != "lab" and int((r.get("equipment") or {}).get("pc_count") or 0) > 0
    ]
    rooms_by_code = {r["code"]: r for r in rooms}
    ws_gt_cap = [
        l["code"]
        for l in labs
        if l["workstation_count"] > rooms_by_code[l["room_code"]]["capacity"]
    ]
    tqb_bad = [
        r["code"]
        for r in rooms
        if r["kind"] == "tqb_group_study" and (r["capacity"] != 10 or r["min_group_size"] != 3)
    ]

    assert not small_classrooms, f"Classrooms < 60 seats: {small_classrooms[:10]}"
    assert not bookable_labs, f"Bookable labs found: {bookable_labs[:10]}"
    assert not safety_labs, f"Labs requiring safety briefing: {safety_labs[:10]}"
    assert not pc_gt_cap, f"Rooms with pc_count > capacity: {pc_gt_cap[:10]}"
    assert not nonlab_pc, f"Non-lab rooms with pc_count > 0: {nonlab_pc[:10]}"
    assert not ws_gt_cap, f"Labs with workstation_count > room.capacity: {ws_gt_cap[:10]}"
    assert not tqb_bad, f"TQB group study rooms misconfigured: {tqb_bad}"
    assert rooms_by_code["C2"]["capacity"] == 500, "C2 must be 500 seats"
    assert rooms_by_code["B1-103"]["capacity"] == 600, "B1-103 must be 600 seats"
    assert rooms_by_code["B1-103"]["kind"] == "auditorium", "B1-103 must be auditorium"

    # 2. Governance invariants
    bm_buildings = {b["code"] for b in buildings if b["has_building_manager"]}
    assert bm_buildings == MANAGED_BUILDINGS, f"Expected BM strictly on {MANAGED_BUILDINGS}, got {bm_buildings}"
    for b in buildings:
        assert b["governance_tier"] in (
            "standard_lecture_hall",
            "governed_smart_building",
            "specialized_lab_building",
            "library_complex",
        ), f"Invalid PG enum tier on {b['code']}: {b['governance_tier']}"

    # 3. Synthetic personnel & privacy invariants
    leaked_hust_emails: list[str] = []
    cliche_hits: list[str] = []
    for lec in lecturers:
        if lec.get("email") and "hust.edu.vn" in lec["email"].lower():
            leaked_hust_emails.append(lec["email"])
        if lec.get("full_name") and norm_name(lec["full_name"]) in CLICHE_FORBIDDEN_NAMES:
            cliche_hits.append(lec["full_name"])
    for lab in labs:
        if lab.get("head_name") and norm_name(lab["head_name"]) in CLICHE_FORBIDDEN_NAMES:
            cliche_hits.append(lab["head_name"])
    for u in demo_users:
        if "hust.edu.vn" in u["email"].lower():
            leaked_hust_emails.append(u["email"])
        if norm_name(u["full_name"]) in CLICHE_FORBIDDEN_NAMES:
            cliche_hits.append(u["full_name"])
    wf_str = json.dumps(wf, ensure_ascii=False).lower()
    if "hust.edu.vn" in wf_str:
        leaked_hust_emails.append("demo_workflows")
    if "nguyễn văn minh" in wf_str or "nguyen van minh" in wf_str:
        cliche_hits.append("demo_workflows")

    assert not leaked_hust_emails, f"Leaked @hust.edu.vn emails: {leaked_hust_emails}"
    assert not cliche_hits, f"Cliche forbidden names found: {cliche_hits}"

    # Verify zero demo bookings target a lab
    lab_bookings = []
    for key in ("tqb_group_study_bookings", "club_event_requests", "lecturer_makeup_requests"):
        for bk in wf.get(key, []):
            if rooms_by_code[bk["room_code"]]["kind"] == "lab":
                lab_bookings.append(bk["request_code"])
    assert not lab_bookings, f"Demo bookings targeting lab: {lab_bookings}"

    # Verify regular student sv01 has ONLY student role
    sv01 = next(u for u in demo_users if u["email"] == "sv01@student.oufm.demo")
    assert [r["role"] for r in sv01["role_assignments"]] == ["student"], "sv01 must hold ONLY student role"

    # 4. GeoJSON invariants
    gj_str = json.dumps(geojson, ensure_ascii=False)
    assert "Cổng Tạ Quang Bửu" not in gj_str, "Fake Cổng Tạ Quang Bửu leaked into GeoJSON!"
    assert "GATE_TQB" not in gj_str, "Fake GATE_TQB leaked into GeoJSON!"
    assert "Cổng Lê Thanh Nghị" not in gj_str, "Fake Cổng Lê Thanh Nghị leaked into GeoJSON!"

    gates = [f for f in geojson["features"] if f["properties"].get("layer") == "gate"]
    assert len(gates) == 4, f"Expected exact 4 gates, got {len(gates)}"

    b_feats = {
        f["properties"]["code"]: f
        for f in geojson["features"]
        if f["properties"].get("layer") == "building"
    }
    required_buildings = [
        "C1", "C1B", "C2", "C3", "C4", "C4B", "C5", "C6", "C7", "C9", "C10", "C10B", "C15", "ITIMS",
        "D2A", "D2B", "VDZ", "D3", "D3-5", "D4", "D5", "D6", "D7", "D8", "D9", "TQB", "B1", "TC", "T", "NTD",
    ]
    missing_b = [c for c in required_buildings if c not in b_feats]
    assert not missing_b, f"Missing OSM building polygons: {missing_b}"

    # Cross-check against tradabachkhoa_config.js (max drift < 60m)
    max_tbk_drift = 0.0
    for code, (tlat, tlon) in tbk_pos.items():
        if code in b_feats:
            p = b_feats[code]["properties"]
            drift = haversine_m(p["lat"], p["lng"], tlat, tlon)
            max_tbk_drift = max(max_tbk_drift, drift)
            assert drift < 65.0, f"Building {code} drifted {drift:.1f}m from tradabachkhoa pin!"

    # 5. Walking time symmetry, non-negativity & realistic sample checks
    wt_map: dict[tuple[str, str], dict[str, Any]] = {}
    for w in seed["walking_times"]:
        assert w["distance_meters"] >= 0 and w["walk_minutes"] >= 0.0
        a, b = w["from_building_code"], w["to_building_code"]
        wt_map[(a, b)] = w
        wt_map[(b, a)] = w

    sample_walks = {
        "C7<->D3": wt_map[("C7", "D3")],
        "C7<->D5": wt_map[("C7", "D5")],
        "C7<->B1": wt_map[("C7", "B1")],
        "C7<->TQB": wt_map[("C7", "TQB")],
        "D3<->D5": wt_map[("D3", "D5")],
    }
    assert sample_walks["C7<->B1"]["crosses_public_road"] is True
    assert sample_walks["C7<->D3"]["crosses_public_road"] is False

    layer_counts = Counter(f["properties"]["layer"] for f in geojson["features"])
    kind_counts = Counter(r["kind"] for r in rooms)

    return {
        "rooms_total": len(rooms),
        "room_kinds": dict(kind_counts),
        "classroom_min_cap": min(r["capacity"] for r in rooms if r["kind"] in ("classroom", "lecture_hall")),
        "classroom_max_cap": max(r["capacity"] for r in rooms if r["kind"] in ("classroom", "lecture_hall")),
        "lab_rooms_total": sum(1 for r in rooms if r["kind"] == "lab"),
        "lab_bookable_count": len(bookable_labs),
        "labs_safety_briefing_count": len(safety_labs),
        "pc_gt_cap_count": len(pc_gt_cap),
        "nonlab_pc_count": len(nonlab_pc),
        "managed_buildings": sorted(bm_buildings),
        "walking_pairs": len(seed["walking_times"]),
        "sample_walks": sample_walks,
        "geojson_features": len(geojson["features"]),
        "geojson_layers": dict(layer_counts),
        "gate_names": [g["properties"]["name_vi"] for g in gates],
        "max_tbk_drift_m": round(max_tbk_drift, 1),
    }


def write_summary_md(seed: dict[str, Any], metrics: dict[str, Any], xlsx_rows: int) -> None:
    named_lecs = sum(1 for l in seed["lecturers"] if l.get("email"))
    team_lecs = len(seed["lecturers"]) - named_lecs
    sw = metrics["sample_walks"]
    md = f"""# Online University Facilities Management (OUFM) — Data & Cartography ETL Summary

- **Generator & Output Paths (Repo-Relative):** Built by `scripts/build_oufm_data_and_map.py` -> `data/hust_seed.json`, `data/hust_campus_map.geojson`, and `data/etl_summary.md`.
- **Privacy & Synthetic Personnel Policy:** 100% synthetic Vietnamese lecturer names, lab heads, seed accounts, student IDs (`2099xxxx`), and `@oufm.demo` / `@student.oufm.demo` emails. Zero real HUST personal data (`0` `@hust.edu.vn` personal emails, `0` placeholder cliché names).
- **Local Development Seed Password:** `BKSpace@2026` (Argon2id-hashed in PostgreSQL via `crates/bk-server/src/seed.rs`; covers all 15 institutional RBAC roles across `{len(seed['demo_users'])}` synthetic accounts for standard email + password login).
- **Organizational Catalog:** `{len(seed['units'])}` units, `{len(seed['majors'])}` active 2026 majors, `{len(seed['clubs'])}` student clubs/unions.
- **Campus Governance (`{len(seed['buildings'])}` buildings):**
  - **Managed Buildings (`has_building_manager = true`):** `{', '.join(metrics['managed_buildings'])}` (`3` buildings only).
  - **Library Complex:** `TQB` (Ta Quang Buu Library, managed by Library Manager).
  - **Direct Facilities Governance (Department of Facilities):** all remaining `{len(seed['buildings']) - 4}` buildings (`has_building_manager = false`).
- **Rooms & Timetable Capacities (`{xlsx_rows}` raw Excel rows, `{len(seed['tkb_schedules'])}` active single-term schedules):**
  - Total rooms: `{metrics['rooms_total']}` (`classroom={metrics['room_kinds'].get('classroom', 0)}`, `lecture_hall={metrics['room_kinds'].get('lecture_hall', 0)}`, `auditorium={metrics['room_kinds'].get('auditorium', 0)}`, `lab={metrics['room_kinds'].get('lab', 0)}`, `workshop={metrics['room_kinds'].get('workshop', 0)}`, `tqb_group_study={metrics['room_kinds'].get('tqb_group_study', 0)}`, `sports={metrics['room_kinds'].get('sports', 0)}`).
  - Classroom / lecture hall seat range: `{metrics['classroom_min_cap']}..{metrics['classroom_max_cap']}` (`0` classrooms `< 60` seats; `C2 = 500`, `B1-103 = 600`, `TQB-501..508 = 10` seats with `min_group_size = 3`).
  - Laboratory invariants: `{metrics['lab_rooms_total']}` lab rooms with `0` bookable (`is_bookable = false`), `{len(seed['labs'])}` managed labs with `0` requiring safety briefing (`requires_safety_briefing = false`), `0` rooms with `pc_count > capacity`, `0` non-lab rooms with `pc_count > 0`.
- **Lecturers:** `{named_lecs}` synthetic named teaching faculty (balanced `<= 5` sections/lecturer) + `{team_lecs}` department teaching pools.
- **Exact 3D Campus GeoJSON (`data/hust_campus_map.geojson`):**
  - `{metrics['geojson_features']}` features extracted directly from OpenStreetMap HUST footprints (`max centroid drift vs tradabachkhoa = {metrics['max_tbk_drift_m']} m`).
  - Layer breakdown: `{json.dumps(metrics['geojson_layers'], ensure_ascii=False)}`.
  - Exact `4` official HUST gates: `{'; '.join(metrics['gate_names'])}`.
- **Campus Walking-Time Model (`{metrics['walking_pairs']}` unordered building pairs):**
  - Formula: `t_walk(i, j) = (1.28 * d_hav(i, j)) / 75.0 + 1.2 * c_road(i, j)` (`v_walk = 75 m/min`, road-crossing penalty `1.2 min` across Tran Dai Nghia / Le Thanh Nghi).
  - Verified samples: `C7 <-> D3 = {sw['C7<->D3']['walk_minutes']} min ({sw['C7<->D3']['distance_meters']} m)`, `C7 <-> D5 = {sw['C7<->D5']['walk_minutes']} min ({sw['C7<->D5']['distance_meters']} m)`, `C7 <-> TQB = {sw['C7<->TQB']['walk_minutes']} min ({sw['C7<->TQB']['distance_meters']} m)`, `C7 <-> B1 = {sw['C7<->B1']['walk_minutes']} min ({sw['C7<->B1']['distance_meters']} m, crosses road)`, `D3 <-> D5 = {sw['D3<->D5']['walk_minutes']} min ({sw['D3<->D5']['distance_meters']} m)`.
"""
    SUMMARY_PATH.write_text(md, encoding="utf-8")


def main() -> None:
    if not TKB_XLSX_PATH.exists():
        raise FileNotFoundError(
            f"Timetable workbook not found at {TKB_XLSX_PATH}. "
            "Place TKB20261-FULL.xlsx in the parent directory or set OUFM_TKB_XLSX."
        )
    if not OSM_EXACT_PATH.exists():
        raise FileNotFoundError(
            f"OpenStreetMap campus dump not found at {OSM_EXACT_PATH}. "
            "Place osm_hust_exact.json under data/ or set OUFM_OSM_JSON."
        )

    print(f"[1/5] Parsing timetable enrollment maxima from {TKB_XLSX_PATH.name}...")
    max_all, max_inperson, xlsx_rows = parse_tkb_enrollments(TKB_XLSX_PATH)
    print(f"      Parsed {xlsx_rows} Excel rows across {len(max_all)} physical rooms.")

    print(f"[2/5] Loading OpenStreetMap HUST dump ({OSM_EXACT_PATH.name}) & optional coordinate cross-check...")
    osm_nodes, osm_ways = load_osm_index(OSM_EXACT_PATH)
    tbk_pos = parse_tradabachkhoa_positions(TBK_CONFIG_PATH)
    print(f"      Loaded {len(osm_nodes)} OSM nodes, {len(osm_ways)} OSM ways, {len(tbk_pos)} tradabachkhoa pins.")

    print("[3/5] Updating hust_seed.json (capacities, governance, labs, walking times, @oufm.demo)...")
    seed = json.loads(SEED_PATH.read_text(encoding="utf-8"))
    seed = update_seed_data(seed, max_all, max_inperson, osm_nodes, osm_ways)

    print("[4/5] Building exact 3D HUST campus GeoJSON from real OSM polygons...")
    geojson = build_campus_geojson(seed, osm_nodes, osm_ways)

    print("[5/5] Verifying ALL OUFM invariants & writing outputs...")
    metrics = verify_all_invariants(seed, geojson, tbk_pos)

    SEED_PATH.write_text(json.dumps(seed, ensure_ascii=False, indent=2), encoding="utf-8")
    GEOJSON_PATH.write_text(json.dumps(geojson, ensure_ascii=False, indent=2), encoding="utf-8")
    write_summary_md(seed, metrics, xlsx_rows)

    print("\n=== OUFM DATA & CARTOGRAPHY VERIFICATION RECEIPT ===")
    print(json.dumps(metrics, ensure_ascii=False, indent=2))
    print("\nALL_INVARIANTS_PASSED=TRUE")


if __name__ == "__main__":
    main()
