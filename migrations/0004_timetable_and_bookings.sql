-- Migration 0004: Official HUST TKB 2026.1 Schedules, Booking Requests (SoD) & GiST Room Allocations

SET lock_timeout = '5s';
SET statement_timeout = '30s';

-- 1. Normalized official HUST timetable sessions (TKB20261-FULL.xlsx — 14,106 active rows)
CREATE TABLE public.tkb_schedules (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    term_code TEXT NOT NULL DEFAULT '20261',
    class_code TEXT NOT NULL,
    parent_class_code TEXT,
    course_code TEXT NOT NULL,
    course_name TEXT NOT NULL,
    class_type TEXT NOT NULL DEFAULT 'LT',
    unit_id UUID REFERENCES public.units(id) ON DELETE SET NULL,
    unit_code TEXT,
    lecturer_id UUID REFERENCES public.lecturers(id) ON DELETE SET NULL,
    lecturer_code TEXT,
    room_id UUID REFERENCES public.rooms(id) ON DELETE SET NULL,
    room_code TEXT NOT NULL,
    building_id UUID REFERENCES public.buildings(id) ON DELETE SET NULL,
    building_code TEXT NOT NULL,
    day_of_week SMALLINT NOT NULL CHECK (day_of_week BETWEEN 2 AND 8), -- HUST: 2=Mon .. 7=Sat, 8=Sun
    shift TEXT NOT NULL DEFAULT 'Sáng' CHECK (shift IN ('Sáng', 'Chiều', 'Tối')),
    start_min SMALLINT NOT NULL CHECK (start_min BETWEEN 0 AND 1439),
    end_min SMALLINT NOT NULL CHECK (end_min BETWEEN 1 AND 1440 AND end_min > start_min),
    time_text TEXT NOT NULL,
    weeks SMALLINT[] NOT NULL DEFAULT '{}'::smallint[],
    weeks_raw TEXT,
    sl_dk INT NOT NULL DEFAULT 0 CHECK (sl_dk >= 0),
    sl_max INT NOT NULL DEFAULT 0 CHECK (sl_max >= 0),
    status TEXT NOT NULL DEFAULT 'active',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_tkb_building_dow ON public.tkb_schedules (building_code, day_of_week);
CREATE INDEX idx_tkb_room_dow ON public.tkb_schedules (room_id, day_of_week);
CREATE INDEX idx_tkb_room_code_dow ON public.tkb_schedules (room_code, day_of_week);
CREATE INDEX idx_tkb_building_id_dow ON public.tkb_schedules (building_id, day_of_week) WHERE building_id IS NOT NULL;
CREATE INDEX idx_tkb_lecturer ON public.tkb_schedules (lecturer_id);
CREATE INDEX idx_tkb_course ON public.tkb_schedules (course_code);
CREATE INDEX idx_tkb_unit ON public.tkb_schedules (unit_id) WHERE unit_id IS NOT NULL;
CREATE INDEX idx_tkb_class_code ON public.tkb_schedules (class_code);
CREATE INDEX idx_tkb_weeks_gin ON public.tkb_schedules USING gin (weeks);

-- 2. HUST Multi-Workflow Booking Requests (TQB Group Study, Club/Doan-Hoi Event, Lecturer Makeup, Lab)
CREATE TABLE public.booking_requests (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    request_code TEXT UNIQUE NOT NULL CHECK (length(btrim(request_code)) >= 4),
    requester_id UUID NOT NULL REFERENCES public.users(id) ON DELETE RESTRICT,
    room_id UUID NOT NULL REFERENCES public.rooms(id) ON DELETE RESTRICT,
    purpose public.booking_purpose NOT NULL,
    title TEXT NOT NULL CHECK (length(btrim(title)) >= 3),
    description TEXT,
    time_range TSTZRANGE NOT NULL,
    attendee_count INT NOT NULL DEFAULT 1 CHECK (attendee_count >= 1),
    member_mssvs TEXT[] NOT NULL DEFAULT '{}'::text[],
    club_id UUID REFERENCES public.student_clubs(id) ON DELETE RESTRICT,
    section_code TEXT,
    unit_id UUID REFERENCES public.units(id) ON DELETE SET NULL,
    has_external_guests BOOLEAN NOT NULL DEFAULT FALSE,
    is_after_hours BOOLEAN NOT NULL DEFAULT FALSE,
    priority_rank SMALLINT NOT NULL DEFAULT 5 CHECK (priority_rank BETWEEN 0 AND 6),
    status public.booking_status NOT NULL DEFAULT 'pending_approval',
    requires_endorsement BOOLEAN NOT NULL DEFAULT FALSE,
    endorsed_by UUID REFERENCES public.users(id) ON DELETE RESTRICT,
    endorsed_at TIMESTAMPTZ,
    endorsement_note TEXT,
    reviewed_by UUID REFERENCES public.users(id) ON DELETE RESTRICT,
    reviewed_at TIMESTAMPTZ,
    decision_reason TEXT,
    checked_in_at TIMESTAMPTZ,
    checkin_qr_token TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Half-open canonical interval [start, end)
    CONSTRAINT br_canonical_half_open CHECK (
        NOT isempty(time_range) AND lower_inc(time_range) AND NOT upper_inc(time_range)
    ),
    -- Separation of Duties: requester cannot endorse or review/approve own booking
    CONSTRAINT br_sod_endorser CHECK (endorsed_by IS DISTINCT FROM requester_id),
    CONSTRAINT br_sod_reviewer CHECK (reviewed_by IS DISTINCT FROM requester_id),
    CONSTRAINT br_endorsed_paired CHECK ((endorsed_by IS NULL) = (endorsed_at IS NULL)),
    CONSTRAINT br_reviewed_paired CHECK ((reviewed_by IS NULL) = (reviewed_at IS NULL)),
    -- Club events must reference an official student club
    CONSTRAINT br_club_requires_club_id CHECK (purpose <> 'club_event' OR club_id IS NOT NULL),
    -- TQB group study rooms require 3..=8 student MSSVs
    CONSTRAINT br_tqb_member_count CHECK (
        purpose <> 'tqb_group_study' OR (cardinality(member_mssvs) BETWEEN 3 AND 8)
    ),
    -- Endorsement invariant: club/endorsed workflows cannot reach approved without an endorser
    CONSTRAINT br_approved_requires_endorsement CHECK (
        NOT (requires_endorsement = TRUE AND status = 'approved' AND endorsed_by IS NULL)
    )
);

CREATE INDEX idx_br_requester ON public.booking_requests (requester_id, created_at DESC);
CREATE INDEX idx_br_room_range ON public.booking_requests USING gist (room_id, time_range);
CREATE INDEX idx_br_status_created ON public.booking_requests (status, created_at DESC);
CREATE INDEX idx_br_club ON public.booking_requests (club_id) WHERE club_id IS NOT NULL;
CREATE INDEX idx_br_unit ON public.booking_requests (unit_id) WHERE unit_id IS NOT NULL;
CREATE INDEX idx_br_endorsed_by ON public.booking_requests (endorsed_by) WHERE endorsed_by IS NOT NULL;
CREATE INDEX idx_br_reviewed_by ON public.booking_requests (reviewed_by) WHERE reviewed_by IS NOT NULL;

-- 3. Committed Room Allocations with Mathematical GiST Non-Overlap Exclusion Constraint
CREATE TABLE public.room_allocations (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    room_id UUID NOT NULL REFERENCES public.rooms(id) ON DELETE RESTRICT,
    booking_request_id UUID UNIQUE REFERENCES public.booking_requests(id) ON DELETE SET NULL,
    owner_id UUID NOT NULL REFERENCES public.users(id) ON DELETE RESTRICT,
    purpose public.booking_purpose NOT NULL,
    title TEXT NOT NULL CHECK (length(btrim(title)) >= 2),
    time_range TSTZRANGE NOT NULL,
    priority_rank SMALLINT NOT NULL DEFAULT 5 CHECK (priority_rank BETWEEN 0 AND 6),
    status public.allocation_status NOT NULL DEFAULT 'active',
    checked_in_at TIMESTAMPTZ,
    relocated_from_room_id UUID REFERENCES public.rooms(id) ON DELETE SET NULL,
    relocation_incident_id UUID, -- FK to public.facility_incidents attached in 0005
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ra_canonical_half_open CHECK (
        NOT isempty(time_range) AND lower_inc(time_range) AND NOT upper_inc(time_range)
    ),
    -- ACID mathematical zero-double-booking guarantee via PostgreSQL btree_gist EXCLUDE
    CONSTRAINT no_overlapping_active_room_allocations EXCLUDE USING gist (
        room_id WITH =,
        time_range WITH &&
    ) WHERE (status IN ('active', 'checked_in'))
);

CREATE INDEX idx_ra_owner ON public.room_allocations (owner_id, created_at DESC);
CREATE INDEX idx_ra_status_range ON public.room_allocations USING gist (time_range)
    WHERE status IN ('active', 'checked_in');
CREATE INDEX idx_ra_relocated_from ON public.room_allocations (relocated_from_room_id)
    WHERE relocated_from_room_id IS NOT NULL;
CREATE INDEX idx_ra_relocation_incident ON public.room_allocations (relocation_incident_id)
    WHERE relocation_incident_id IS NOT NULL;
