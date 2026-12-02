-- Migration 0002: HUST Organizational Units, Majors, Campus Buildings, Rooms, Labs, Clubs & Lecturers

SET lock_timeout = '5s';
SET statement_timeout = '30s';

-- 1. HUST organizational units (6 Schools, 7 Faculties, 6 Institutes, 12 Admin Depts, 8 Services, 1 Business)
CREATE TABLE public.units (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code TEXT UNIQUE NOT NULL CHECK (length(btrim(code)) BETWEEN 2 AND 32),
    name_vi TEXT NOT NULL CHECK (length(btrim(name_vi)) > 0),
    name_en TEXT,
    kind public.unit_kind NOT NULL DEFAULT 'school',
    parent_unit_id UUID REFERENCES public.units(id) ON DELETE SET NULL,
    office_building TEXT,
    office_room TEXT,
    email TEXT,
    phone TEXT,
    website TEXT,
    tkb_unit_name TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_units_kind ON public.units (kind);
CREATE INDEX idx_units_parent ON public.units (parent_unit_id) WHERE parent_unit_id IS NOT NULL;
CREATE INDEX idx_units_tkb_name ON public.units (tkb_unit_name) WHERE tkb_unit_name IS NOT NULL;

-- 2. HUST undergraduate & graduate majors (68 active 2026 UG programs)
CREATE TABLE public.majors (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code TEXT UNIQUE NOT NULL CHECK (length(btrim(code)) BETWEEN 2 AND 24),
    name_vi TEXT NOT NULL CHECK (length(btrim(name_vi)) > 0),
    name_en TEXT,
    unit_id UUID NOT NULL REFERENCES public.units(id) ON DELETE RESTRICT,
    degree_level TEXT NOT NULL DEFAULT 'undergraduate',
    program_type TEXT NOT NULL DEFAULT 'standard',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_majors_unit ON public.majors (unit_id);

-- 3. Physical campus buildings with 4-tier governance invariant
CREATE TABLE public.buildings (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code TEXT UNIQUE NOT NULL CHECK (length(btrim(code)) BETWEEN 1 AND 24),
    name_vi TEXT NOT NULL CHECK (length(btrim(name_vi)) > 0),
    name_en TEXT,
    governance_tier public.building_governance_tier NOT NULL DEFAULT 'standard_lecture_hall',
    has_building_manager BOOLEAN NOT NULL DEFAULT FALSE,
    primary_unit_id UUID REFERENCES public.units(id) ON DELETE SET NULL,
    zone TEXT NOT NULL DEFAULT 'D' CHECK (length(btrim(zone)) BETWEEN 1 AND 24),
    lat DOUBLE PRECISION CHECK (lat IS NULL OR (lat BETWEEN 20.9 AND 21.1)),
    lng DOUBLE PRECISION CHECK (lng IS NULL OR (lng BETWEEN 105.7 AND 106.0)),
    floors SMALLINT NOT NULL DEFAULT 4 CHECK (floors BETWEEN 1 AND 30),
    has_elevator BOOLEAN NOT NULL DEFAULT FALSE,
    osm_way_id BIGINT,
    description TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Hard HUST governance invariant: standard lecture halls & TQB library NEVER have a Ban QLTN (building_manager)
    CONSTRAINT buildings_no_bm_on_std_or_library CHECK (
        NOT (has_building_manager = TRUE AND governance_tier IN ('standard_lecture_hall', 'library_complex'))
    )
);

CREATE INDEX idx_buildings_tier ON public.buildings (governance_tier);
CREATE INDEX idx_buildings_zone ON public.buildings (zone);
CREATE INDEX idx_buildings_primary_unit ON public.buildings (primary_unit_id) WHERE primary_unit_id IS NOT NULL;

-- 4. Inter-building walking distances & travel times (OSM pedestrian network)
CREATE TABLE public.building_walk_times (
    from_building_id UUID NOT NULL REFERENCES public.buildings(id) ON DELETE CASCADE,
    to_building_id UUID NOT NULL REFERENCES public.buildings(id) ON DELETE CASCADE,
    distance_meters INT NOT NULL CHECK (distance_meters >= 0),
    walk_minutes DOUBLE PRECISION NOT NULL CHECK (walk_minutes >= 0.0),
    PRIMARY KEY (from_building_id, to_building_id)
);

CREATE INDEX idx_bwt_to_building ON public.building_walk_times (to_building_id);

CREATE VIEW public.v_building_walk_times_symmetric AS
SELECT from_building_id, to_building_id, distance_meters, walk_minutes
FROM public.building_walk_times
UNION
SELECT to_building_id AS from_building_id, from_building_id AS to_building_id, distance_meters, walk_minutes
FROM public.building_walk_times;

-- 5. Physical campus rooms (510+ TKB rooms + TQB Floor-5 study rooms + Auditoriums)
CREATE TABLE public.rooms (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code TEXT UNIQUE NOT NULL CHECK (length(btrim(code)) BETWEEN 1 AND 32),
    name TEXT NOT NULL CHECK (length(btrim(name)) > 0),
    building_id UUID NOT NULL REFERENCES public.buildings(id) ON DELETE RESTRICT,
    unit_id UUID REFERENCES public.units(id) ON DELETE SET NULL,
    floor SMALLINT NOT NULL DEFAULT 1 CHECK (floor BETWEEN -2 AND 30),
    wing TEXT,
    kind public.room_kind NOT NULL DEFAULT 'classroom',
    capacity INT NOT NULL DEFAULT 40 CHECK (capacity >= 1),
    effective_capacity INT NOT NULL DEFAULT 40 CHECK (effective_capacity >= 0),
    min_group_size SMALLINT NOT NULL DEFAULT 1 CHECK (min_group_size >= 1),
    equipment JSONB NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(equipment) = 'object'),
    status public.room_status NOT NULL DEFAULT 'available',
    lock_key BIGSERIAL UNIQUE,
    qr_hmac_token TEXT NOT NULL DEFAULT encode(gen_random_bytes(16), 'hex'),
    is_bookable BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_rooms_building_status ON public.rooms (building_id, status);
CREATE INDEX idx_rooms_kind_status ON public.rooms (kind, status);
CREATE INDEX idx_rooms_unit ON public.rooms (unit_id) WHERE unit_id IS NOT NULL;
CREATE INDEX idx_rooms_capacity ON public.rooms (effective_capacity DESC);

-- 6. Computer & Research Labs (59 verified HUST labs)
CREATE TABLE public.labs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code TEXT UNIQUE NOT NULL CHECK (length(btrim(code)) BETWEEN 2 AND 48),
    name_vi TEXT NOT NULL CHECK (length(btrim(name_vi)) > 0),
    name_en TEXT,
    room_id UUID UNIQUE NOT NULL REFERENCES public.rooms(id) ON DELETE RESTRICT,
    unit_id UUID NOT NULL REFERENCES public.units(id) ON DELETE RESTRICT,
    security_level public.lab_security_level NOT NULL DEFAULT 'standard_pc_lab',
    smart_lock_provider public.smart_lock_provider NOT NULL DEFAULT 'manual_keypad',
    lock_device_ref TEXT,
    requires_safety_briefing BOOLEAN NOT NULL DEFAULT TRUE,
    safety_quiz_version TEXT NOT NULL DEFAULT 'v1',
    pin_reveal_lead_minutes SMALLINT NOT NULL DEFAULT 15 CHECK (pin_reveal_lead_minutes BETWEEN 0 AND 60),
    pin_reveal_trail_minutes SMALLINT NOT NULL DEFAULT 15 CHECK (pin_reveal_trail_minutes BETWEEN 0 AND 60),
    auto_rotate_on_revocation BOOLEAN NOT NULL DEFAULT TRUE,
    workstation_count INT NOT NULL DEFAULT 30 CHECK (workstation_count >= 0),
    working_workstations INT NOT NULL DEFAULT 30 CHECK (working_workstations >= 0),
    equipment_summary TEXT,
    lock_key BIGSERIAL UNIQUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_labs_unit ON public.labs (unit_id);
CREATE INDEX idx_labs_security_level ON public.labs (security_level);

-- 7. Official HUST Student Clubs, Teams & Societies (61 verified HUST clubs)
CREATE TABLE public.student_clubs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code TEXT UNIQUE NOT NULL CHECK (length(btrim(code)) BETWEEN 2 AND 48),
    name_vi TEXT NOT NULL CHECK (length(btrim(name_vi)) > 0),
    name_en TEXT,
    category TEXT NOT NULL DEFAULT 'academic',
    parent_union TEXT NOT NULL DEFAULT 'Đoàn TNCS HCM ĐHBK Hà Nội',
    unit_id UUID REFERENCES public.units(id) ON DELETE SET NULL,
    is_university_level BOOLEAN NOT NULL DEFAULT TRUE,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    standing_score SMALLINT NOT NULL DEFAULT 100 CHECK (standing_score BETWEEN 0 AND 100),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_clubs_unit ON public.student_clubs (unit_id) WHERE unit_id IS NOT NULL;
CREATE INDEX idx_clubs_category ON public.student_clubs (category);

-- 8. HUST Lecturers directory (official public portals + department pools)
CREATE TABLE public.lecturers (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code TEXT UNIQUE NOT NULL CHECK (length(btrim(code)) BETWEEN 2 AND 48),
    full_name TEXT NOT NULL CHECK (length(btrim(full_name)) > 0),
    academic_title TEXT,
    email TEXT,
    unit_id UUID NOT NULL REFERENCES public.units(id) ON DELETE RESTRICT,
    department TEXT,
    research_keywords TEXT[] NOT NULL DEFAULT '{}'::text[],
    source_kind TEXT NOT NULL DEFAULT 'official_portal'
        CHECK (source_kind IN ('official_portal', 'department_pool', 'school_office_csv')),
    source_url TEXT,
    assigned_section_count INT NOT NULL DEFAULT 0 CHECK (assigned_section_count >= 0),
    user_id UUID, -- FK to public.users attached in 0003
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_lecturers_unit ON public.lecturers (unit_id);
CREATE INDEX idx_lecturers_source_kind ON public.lecturers (source_kind);
CREATE INDEX idx_lecturers_user_id ON public.lecturers (user_id) WHERE user_id IS NOT NULL;
