-- Migration 0007: OUFM Upgrades
-- 1. Single active academic term table (public.system_active_term)
-- 2. Enforce non-bookable labs & remove lab safety-briefing gate at DB level
-- 3. Update RLS policies for union_officer club authorizations, lecturer lab approvals,
--    facilities_manager CSVC building approvals, and strict system_admin audit access.

SET lock_timeout = '5s';
SET statement_timeout = '30s';

-- ---------------------------------------------------------------------------
-- 1. Single Active Academic Term Singleton Table
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS public.system_active_term (
    id BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (id),
    term_code TEXT NOT NULL DEFAULT '20261' CHECK (length(btrim(term_code)) BETWEEN 3 AND 16),
    source_filename TEXT,
    row_count INT NOT NULL DEFAULT 0 CHECK (row_count >= 0),
    imported_by UUID REFERENCES public.users(id) ON DELETE SET NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO public.system_active_term (id, term_code, source_filename, row_count)
VALUES (TRUE, '20261', 'TKB20261-FULL.xlsx', 14106)
ON CONFLICT (id) DO NOTHING;

GRANT SELECT, INSERT, UPDATE ON public.system_active_term TO bkspace_app;

DROP TRIGGER IF EXISTS trg_notify_system_active_term ON public.system_active_term;
CREATE TRIGGER trg_notify_system_active_term
    AFTER INSERT OR UPDATE ON public.system_active_term
    FOR EACH ROW EXECUTE FUNCTION public.notify_bkspace_event();

-- ---------------------------------------------------------------------------
-- 2. Enforce Labs Non-Bookable & Zero Safety Briefing Requirement
-- ---------------------------------------------------------------------------
UPDATE public.rooms
SET is_bookable = FALSE, updated_at = now()
WHERE kind = 'lab' AND is_bookable = TRUE;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'rooms_labs_never_bookable'
          AND conrelid = 'public.rooms'::regclass
    ) THEN
        ALTER TABLE public.rooms
            ADD CONSTRAINT rooms_labs_never_bookable
            CHECK (kind <> 'lab' OR is_bookable = FALSE);
    END IF;
END
$$;

UPDATE public.labs
SET requires_safety_briefing = FALSE, updated_at = now()
WHERE requires_safety_briefing = TRUE;

ALTER TABLE public.labs
    ALTER COLUMN requires_safety_briefing SET DEFAULT FALSE;

-- Two-stage SoD invariant: endorser and stage-2 reviewer must be distinct users
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'br_sod_endorser_ne_reviewer'
          AND conrelid = 'public.booking_requests'::regclass
    ) THEN
        ALTER TABLE public.booking_requests
            ADD CONSTRAINT br_sod_endorser_ne_reviewer
            CHECK (endorsed_by IS NULL OR reviewed_by IS NULL OR endorsed_by <> reviewed_by);
    END IF;
END
$$;

-- ---------------------------------------------------------------------------
-- 3. Updated RLS Policies (Consistent with Authoritative HUST Role Matrix)
-- ---------------------------------------------------------------------------

-- 3a. booking_requests: include facilities_manager for CSVC-managed (non-QLTN, non-TQB) buildings
DROP POLICY IF EXISTS br_select ON public.booking_requests;
CREATE POLICY br_select ON public.booking_requests
    FOR SELECT TO bkspace_app
    USING (
        (SELECT public.ctx_is_worker())
        OR requester_id = (SELECT public.ctx_user_id())
        OR public.actor_has_role(
            ARRAY['academic_affairs', 'student_affairs', 'union_officer', 'system_admin']::public.hust_role[]
        )
        OR (
            unit_id IS NOT NULL
            AND public.actor_has_role(ARRAY['school_office']::public.hust_role[], p_school_id => unit_id)
        )
        OR (
            club_id IS NOT NULL
            AND public.actor_has_role(ARRAY['club_officer']::public.hust_role[], p_club_id => club_id)
        )
        OR EXISTS (
            SELECT 1
            FROM public.rooms r
            JOIN public.buildings b ON b.id = r.building_id
            LEFT JOIN public.labs l ON l.room_id = r.id
            WHERE r.id = booking_requests.room_id
              AND (
                  public.actor_has_role(ARRAY['building_manager']::public.hust_role[], p_building_id => b.id)
                  OR (b.governance_tier = 'library_complex' AND public.actor_has_role(ARRAY['library_manager']::public.hust_role[]))
                  OR (
                      b.has_building_manager = FALSE
                      AND b.governance_tier <> 'library_complex'
                      AND public.actor_has_role(ARRAY['facilities_manager']::public.hust_role[])
                  )
                  OR (l.id IS NOT NULL AND public.actor_has_role(ARRAY['lab_manager', 'ta_lab_assistant']::public.hust_role[], p_lab_id => l.id))
              )
        )
    );

DROP POLICY IF EXISTS br_update ON public.booking_requests;
CREATE POLICY br_update ON public.booking_requests
    FOR UPDATE TO bkspace_app
    USING (
        (SELECT public.ctx_is_worker())
        OR requester_id = (SELECT public.ctx_user_id())
        OR public.actor_has_role(
            ARRAY['academic_affairs', 'student_affairs', 'union_officer']::public.hust_role[]
        )
        OR (
            unit_id IS NOT NULL
            AND public.actor_has_role(ARRAY['school_office']::public.hust_role[], p_school_id => unit_id)
        )
        OR EXISTS (
            SELECT 1
            FROM public.rooms r
            JOIN public.buildings b ON b.id = r.building_id
            LEFT JOIN public.labs l ON l.room_id = r.id
            WHERE r.id = booking_requests.room_id
              AND (
                  public.actor_has_role(ARRAY['building_manager']::public.hust_role[], p_building_id => b.id)
                  OR (b.governance_tier = 'library_complex' AND public.actor_has_role(ARRAY['library_manager']::public.hust_role[]))
                  OR (
                      b.has_building_manager = FALSE
                      AND b.governance_tier <> 'library_complex'
                      AND public.actor_has_role(ARRAY['facilities_manager']::public.hust_role[])
                  )
                  OR (l.id IS NOT NULL AND public.actor_has_role(ARRAY['lab_manager']::public.hust_role[], p_lab_id => l.id))
              )
        )
    )
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR NOT public.actor_has_role(ARRAY['system_admin', 'security_guard']::public.hust_role[])
    );

-- 3b. lab_access_roster: allow assigned lecturer (by lab or unit) + lab_manager + ta_lab_assistant + school_office
DROP POLICY IF EXISTS lar_insert ON public.lab_access_roster;
CREATE POLICY lar_insert ON public.lab_access_roster
    FOR INSERT TO bkspace_app
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(
            ARRAY['lab_manager', 'ta_lab_assistant']::public.hust_role[],
            p_lab_id => lab_id
        )
        OR EXISTS (
            SELECT 1
            FROM public.labs l
            WHERE l.id = lab_access_roster.lab_id
              AND (
                  public.actor_has_role(ARRAY['lecturer']::public.hust_role[], p_school_id => l.unit_id, p_lab_id => l.id)
                  OR public.actor_has_role(ARRAY['school_office']::public.hust_role[], p_school_id => l.unit_id)
              )
        )
    );

DROP POLICY IF EXISTS lar_update ON public.lab_access_roster;
CREATE POLICY lar_update ON public.lab_access_roster
    FOR UPDATE TO bkspace_app
    USING (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(
            ARRAY['lab_manager', 'ta_lab_assistant']::public.hust_role[],
            p_lab_id => lab_id
        )
        OR EXISTS (
            SELECT 1
            FROM public.labs l
            WHERE l.id = lab_access_roster.lab_id
              AND (
                  public.actor_has_role(ARRAY['lecturer']::public.hust_role[], p_school_id => l.unit_id, p_lab_id => l.id)
                  OR public.actor_has_role(ARRAY['school_office']::public.hust_role[], p_school_id => l.unit_id)
              )
        )
    )
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(
            ARRAY['lab_manager', 'ta_lab_assistant']::public.hust_role[],
            p_lab_id => lab_id
        )
        OR EXISTS (
            SELECT 1
            FROM public.labs l
            WHERE l.id = lab_access_roster.lab_id
              AND (
                  public.actor_has_role(ARRAY['lecturer']::public.hust_role[], p_school_id => l.unit_id, p_lab_id => l.id)
                  OR public.actor_has_role(ARRAY['school_office']::public.hust_role[], p_school_id => l.unit_id)
              )
        )
    );

-- 3c. lab_exception_requests: allow assigned lecturer + lab_manager + school_office to view and decide
DROP POLICY IF EXISTS lex_select ON public.lab_exception_requests;
CREATE POLICY lex_select ON public.lab_exception_requests
    FOR SELECT TO bkspace_app
    USING (
        (SELECT public.ctx_is_worker())
        OR requester_id = (SELECT public.ctx_user_id())
        OR sponsor_lecturer_id = (SELECT public.ctx_user_id())
        OR public.actor_has_role(
            ARRAY['lab_manager', 'ta_lab_assistant']::public.hust_role[],
            p_lab_id => lab_id
        )
        OR EXISTS (
            SELECT 1
            FROM public.labs l
            JOIN public.rooms r ON r.id = l.room_id
            WHERE l.id = lab_exception_requests.lab_id
              AND (
                  public.actor_has_role(ARRAY['lecturer']::public.hust_role[], p_school_id => l.unit_id, p_lab_id => l.id)
                  OR public.actor_has_role(ARRAY['school_office']::public.hust_role[], p_school_id => l.unit_id)
                  OR public.actor_has_role(ARRAY['building_manager']::public.hust_role[], p_building_id => r.building_id)
              )
        )
        OR public.actor_has_role(ARRAY['academic_affairs', 'system_admin']::public.hust_role[])
    );

DROP POLICY IF EXISTS lex_update ON public.lab_exception_requests;
CREATE POLICY lex_update ON public.lab_exception_requests
    FOR UPDATE TO bkspace_app
    USING (
        (SELECT public.ctx_is_worker())
        OR requester_id = (SELECT public.ctx_user_id())
        OR sponsor_lecturer_id = (SELECT public.ctx_user_id())
        OR public.actor_has_role(ARRAY['lab_manager']::public.hust_role[], p_lab_id => lab_id)
        OR EXISTS (
            SELECT 1
            FROM public.labs l
            WHERE l.id = lab_exception_requests.lab_id
              AND (
                  public.actor_has_role(ARRAY['lecturer']::public.hust_role[], p_school_id => l.unit_id, p_lab_id => l.id)
                  OR public.actor_has_role(ARRAY['school_office']::public.hust_role[], p_school_id => l.unit_id)
              )
        )
    )
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR requester_id = (SELECT public.ctx_user_id())
        OR sponsor_lecturer_id = (SELECT public.ctx_user_id())
        OR public.actor_has_role(ARRAY['lab_manager']::public.hust_role[], p_lab_id => lab_id)
        OR EXISTS (
            SELECT 1
            FROM public.labs l
            WHERE l.id = lab_exception_requests.lab_id
              AND (
                  public.actor_has_role(ARRAY['lecturer']::public.hust_role[], p_school_id => l.unit_id, p_lab_id => l.id)
                  OR public.actor_has_role(ARRAY['school_office']::public.hust_role[], p_school_id => l.unit_id)
              )
        )
    );

-- 3d. user_role_assignments: allow union_officer + student_affairs + system_admin to manage club_officer grants
DROP POLICY IF EXISTS ura_select ON public.user_role_assignments;
CREATE POLICY ura_select ON public.user_role_assignments
    FOR SELECT TO bkspace_app
    USING (
        (SELECT public.ctx_is_auth_system())
        OR user_id = (SELECT public.ctx_user_id())
        OR public.actor_has_role(
            ARRAY['system_admin', 'student_affairs', 'school_office']::public.hust_role[]
        )
        OR (
            role = 'club_officer'
            AND public.actor_has_role(ARRAY['union_officer']::public.hust_role[])
        )
    );

DROP POLICY IF EXISTS ura_insert ON public.user_role_assignments;
CREATE POLICY ura_insert ON public.user_role_assignments
    FOR INSERT TO bkspace_app
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(ARRAY['system_admin']::public.hust_role[])
        OR (
            role IN ('lab_manager', 'ta_lab_assistant')
            AND public.actor_has_role(ARRAY['school_office']::public.hust_role[])
        )
        OR (
            role = 'club_officer'
            AND public.actor_has_role(ARRAY['student_affairs', 'union_officer']::public.hust_role[])
        )
    );

DROP POLICY IF EXISTS ura_update ON public.user_role_assignments;
CREATE POLICY ura_update ON public.user_role_assignments
    FOR UPDATE TO bkspace_app
    USING (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(ARRAY['system_admin']::public.hust_role[])
        OR (
            role IN ('lab_manager', 'ta_lab_assistant')
            AND public.actor_has_role(ARRAY['school_office']::public.hust_role[])
        )
        OR (
            role = 'club_officer'
            AND public.actor_has_role(ARRAY['student_affairs', 'union_officer']::public.hust_role[])
        )
    )
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(ARRAY['system_admin']::public.hust_role[])
        OR (
            role IN ('lab_manager', 'ta_lab_assistant')
            AND public.actor_has_role(ARRAY['school_office']::public.hust_role[])
        )
        OR (
            role = 'club_officer'
            AND public.actor_has_role(ARRAY['student_affairs', 'union_officer']::public.hust_role[])
        )
    );

-- 3e. audit_log: strictly system_admin (and system_worker)
DROP POLICY IF EXISTS audit_select ON public.audit_log;
CREATE POLICY audit_select ON public.audit_log
    FOR SELECT TO bkspace_app
    USING (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(ARRAY['system_admin']::public.hust_role[])
    );
