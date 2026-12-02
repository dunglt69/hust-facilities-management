-- Migration 0003: Users, 15-Role Multi-Scoped RBAC/IGA, Invariant Trigger & Sessions

SET lock_timeout = '5s';
SET statement_timeout = '30s';

-- 1. Campus user accounts
CREATE TABLE public.users (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    email TEXT UNIQUE NOT NULL CHECK (email = lower(email) AND position('@' IN email) > 1),
    full_name TEXT NOT NULL CHECK (length(btrim(full_name)) > 0),
    student_or_staff_id TEXT UNIQUE,
    password_hash TEXT NOT NULL CHECK (length(password_hash) >= 16),
    unit_id UUID REFERENCES public.units(id) ON DELETE SET NULL,
    primary_role public.hust_role NOT NULL DEFAULT 'student',
    is_demo_account BOOLEAN NOT NULL DEFAULT FALSE,
    demo_description TEXT,
    reliability_score DOUBLE PRECISION NOT NULL DEFAULT 1.0
        CHECK (reliability_score >= 0.0 AND reliability_score <= 1.0),
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_users_unit ON public.users (unit_id) WHERE unit_id IS NOT NULL;
CREATE INDEX idx_users_primary_role ON public.users (primary_role);
CREATE INDEX idx_users_demo ON public.users (is_demo_account) WHERE is_demo_account = TRUE;

-- Attach deferred FK from lecturers.user_id -> users(id)
ALTER TABLE public.lecturers
    ADD CONSTRAINT fk_lecturers_user
    FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE SET NULL;

-- 2. Temporal multi-scoped role assignments (single authoritative RBAC/ABAC source)
CREATE TABLE public.user_role_assignments (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL REFERENCES public.users(id) ON DELETE CASCADE,
    role public.hust_role NOT NULL,
    campus_code TEXT NOT NULL DEFAULT 'HUST_MAIN' CHECK (campus_code ~ '^[A-Z0-9_]{3,24}$'),
    building_id UUID REFERENCES public.buildings(id) ON DELETE RESTRICT,
    school_id UUID REFERENCES public.units(id) ON DELETE RESTRICT,
    lab_id UUID REFERENCES public.labs(id) ON DELETE RESTRICT,
    club_id UUID REFERENCES public.student_clubs(id) ON DELETE RESTRICT,
    library_zone public.library_zone,
    trade_scope public.maintenance_trade,
    valid_from TIMESTAMPTZ NOT NULL DEFAULT now(),
    valid_until TIMESTAMPTZ,
    granted_by UUID REFERENCES public.users(id) ON DELETE RESTRICT,
    grant_source TEXT NOT NULL DEFAULT 'iga_approval' CHECK (
        grant_source IN ('sso_birthright', 'school_office', 'iga_approval', 'ctsv_registry', 'bootstrap')
    ),
    revoked_at TIMESTAMPTZ,
    revoked_by UUID REFERENCES public.users(id) ON DELETE RESTRICT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ura_valid_window CHECK (valid_until IS NULL OR valid_until > valid_from),
    CONSTRAINT ura_scope_shape CHECK (
        (role = 'building_manager' AND building_id IS NOT NULL AND lab_id IS NULL AND club_id IS NULL)
        OR (role IN ('lab_manager', 'ta_lab_assistant') AND lab_id IS NOT NULL)
        OR (role = 'school_office' AND school_id IS NOT NULL)
        OR (role = 'club_officer' AND club_id IS NOT NULL)
        OR (role = 'library_manager' AND library_zone IS NOT NULL)
        OR (role = 'facilities_tech' AND trade_scope IS NOT NULL)
        OR (role = 'security_guard' AND (building_id IS NOT NULL OR campus_code = 'HUST_MAIN'))
        OR (role IN (
            'student', 'union_officer', 'lecturer', 'facilities_manager',
            'academic_affairs', 'student_affairs', 'system_admin'
        ))
    )
);

CREATE INDEX idx_ura_user_active ON public.user_role_assignments (user_id, role)
    WHERE revoked_at IS NULL;
CREATE INDEX idx_ura_building_active ON public.user_role_assignments (building_id, role)
    WHERE revoked_at IS NULL AND building_id IS NOT NULL;
CREATE INDEX idx_ura_lab_active ON public.user_role_assignments (lab_id, role)
    WHERE revoked_at IS NULL AND lab_id IS NOT NULL;
CREATE INDEX idx_ura_school_active ON public.user_role_assignments (school_id, role)
    WHERE revoked_at IS NULL AND school_id IS NOT NULL;
CREATE INDEX idx_ura_club_active ON public.user_role_assignments (club_id, role)
    WHERE revoked_at IS NULL AND club_id IS NOT NULL;
CREATE INDEX idx_ura_granted_by ON public.user_role_assignments (granted_by) WHERE granted_by IS NOT NULL;
CREATE INDEX idx_ura_revoked_by ON public.user_role_assignments (revoked_by) WHERE revoked_by IS NOT NULL;

-- Hard IGA & HUST building-tier governance trigger (SQLSTATE 23514 on violation)
CREATE OR REPLACE FUNCTION public.enforce_ura_invariants()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = ''
AS $$
DECLARE
    v_tier public.building_governance_tier;
    v_has_bm BOOLEAN;
    v_code TEXT;
    v_has_conflict BOOLEAN;
BEGIN
    -- 1. EXPLICIT HUST INVARIANT: ZERO building_manager on standard_lecture_hall, library_complex,
    --    or any building with has_building_manager = FALSE (e.g. D3, D3-5, D5, D6, D7, D9, TC, C1, C2, TQB)
    IF NEW.role = 'building_manager' AND NEW.revoked_at IS NULL THEN
        SELECT b.governance_tier, b.has_building_manager, b.code
        INTO v_tier, v_has_bm, v_code
        FROM public.buildings b
        WHERE b.id = NEW.building_id;

        IF NOT FOUND
           OR v_tier IN ('standard_lecture_hall', 'library_complex')
           OR NOT COALESCE(v_has_bm, FALSE)
        THEN
            RAISE EXCEPTION
                'HUST governance violation: building_manager cannot be assigned to building % (tier=%, has_building_manager=%). Standard lecture halls and TQB library are governed directly by Ban Dao tao, Ban CSVC, or TQB Library.',
                COALESCE(v_code, NEW.building_id::text), v_tier, v_has_bm
                USING ERRCODE = '23514';
        END IF;
    END IF;

    -- 2. Library manager, if bound to a building_id, must strictly target a library_complex (TQB)
    IF NEW.role = 'library_manager' AND NEW.building_id IS NOT NULL AND NEW.revoked_at IS NULL THEN
        SELECT b.governance_tier, b.code
        INTO v_tier, v_code
        FROM public.buildings b
        WHERE b.id = NEW.building_id;

        IF NOT FOUND OR v_tier <> 'library_complex' THEN
            RAISE EXCEPTION
                'HUST governance violation: library_manager cannot target non-library building % (tier=%)',
                COALESCE(v_code, NEW.building_id::text), v_tier
                USING ERRCODE = '23514';
        END IF;
    END IF;

    -- 3. Preventive SoD-1: system_admin cannot concurrently hold operational room/lab allocator roles
    IF NEW.revoked_at IS NULL AND (NEW.valid_until IS NULL OR NEW.valid_until > pg_catalog.now()) THEN
        IF NEW.role = 'system_admin' THEN
            SELECT EXISTS (
                SELECT 1
                FROM public.user_role_assignments u
                WHERE u.user_id = NEW.user_id
                  AND u.id <> NEW.id
                  AND u.revoked_at IS NULL
                  AND (u.valid_until IS NULL OR u.valid_until > pg_catalog.now())
                  AND u.role IN ('academic_affairs', 'building_manager', 'library_manager', 'lab_manager')
            ) INTO v_has_conflict;
        ELSIF NEW.role IN ('academic_affairs', 'building_manager', 'library_manager', 'lab_manager') THEN
            SELECT EXISTS (
                SELECT 1
                FROM public.user_role_assignments u
                WHERE u.user_id = NEW.user_id
                  AND u.id <> NEW.id
                  AND u.revoked_at IS NULL
                  AND (u.valid_until IS NULL OR u.valid_until > pg_catalog.now())
                  AND u.role = 'system_admin'
            ) INTO v_has_conflict;
        END IF;

        IF COALESCE(v_has_conflict, FALSE) THEN
            RAISE EXCEPTION
                'SoD violation: system_admin cannot concurrently hold operational room/lab allocator roles (academic_affairs, building_manager, library_manager, lab_manager)'
                USING ERRCODE = '23514';
        END IF;
    END IF;

    RETURN NEW;
END;
$$;

CREATE TRIGGER trg_enforce_ura_invariants
    BEFORE INSERT OR UPDATE ON public.user_role_assignments
    FOR EACH ROW
    EXECUTE FUNCTION public.enforce_ura_invariants();

-- 3. Server-side opaque sessions (SHA-256 hashed bearer/cookie token, zero role snapshots)
CREATE TABLE public.user_sessions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL REFERENCES public.users(id) ON DELETE CASCADE,
    token_sha256 BYTEA UNIQUE NOT NULL CHECK (octet_length(token_sha256) = 32),
    csrf_secret TEXT NOT NULL CHECK (length(csrf_secret) >= 32),
    active_role public.hust_role,
    mfa_verified_at TIMESTAMPTZ,
    ip_hash BYTEA CHECK (ip_hash IS NULL OR octet_length(ip_hash) = 32),
    user_agent_hash BYTEA CHECK (user_agent_hash IS NULL OR octet_length(user_agent_hash) = 32),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_seen_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    CONSTRAINT sessions_valid_expiry CHECK (expires_at > created_at)
);

CREATE INDEX idx_user_sessions_user_active ON public.user_sessions (user_id, expires_at DESC)
    WHERE revoked_at IS NULL;
