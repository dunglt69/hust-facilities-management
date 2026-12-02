-- Migration 0006: Append-Only HMAC Audit Log, Least-Privilege Role Grants,
-- PostgreSQL FORCE ROW LEVEL SECURITY (bkspace_app NOBYPASSRLS),
-- Security Daily Door Roster View (ZERO passcodes), and LISTEN/NOTIFY Triggers

SET lock_timeout = '5s';
SET statement_timeout = '30s';

-- ---------------------------------------------------------------------------
-- 1. Strictly Append-Only Keyed HMAC-SHA256 Audit Log
-- ---------------------------------------------------------------------------
CREATE TABLE public.audit_log (
    seq BIGSERIAL PRIMARY KEY,
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    actor_id UUID REFERENCES public.users(id) ON DELETE RESTRICT,
    actor_role TEXT NOT NULL CHECK (length(btrim(actor_role)) > 0),
    action TEXT NOT NULL CHECK (length(btrim(action)) > 0),
    resource_type TEXT NOT NULL CHECK (length(btrim(resource_type)) > 0),
    resource_id UUID,
    outcome public.audit_outcome NOT NULL DEFAULT 'success',
    ip_hash BYTEA CHECK (ip_hash IS NULL OR octet_length(ip_hash) = 32),
    payload JSONB NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(payload) = 'object'),
    prev_hash BYTEA NOT NULL CHECK (octet_length(prev_hash) = 32),
    entry_hash BYTEA NOT NULL CHECK (octet_length(entry_hash) = 32),
    key_id TEXT NOT NULL CHECK (length(btrim(key_id)) > 0)
);

CREATE INDEX idx_audit_log_occurred_seq ON public.audit_log (occurred_at DESC, seq DESC);
CREATE INDEX idx_audit_log_actor ON public.audit_log (actor_id, occurred_at DESC) WHERE actor_id IS NOT NULL;
CREATE INDEX idx_audit_log_resource ON public.audit_log (resource_type, resource_id, seq DESC) WHERE resource_id IS NOT NULL;
CREATE INDEX idx_audit_log_action ON public.audit_log (action, outcome, occurred_at DESC);

CREATE TRIGGER trg_audit_log_immutable
    BEFORE UPDATE OR DELETE OR TRUNCATE ON public.audit_log
    FOR EACH STATEMENT
    EXECUTE FUNCTION public.forbid_append_only_mutation();

-- ---------------------------------------------------------------------------
-- 2. InitPlan-Friendly Session Context & Scoped RBAC Helpers
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION public.ctx_user_id()
RETURNS UUID
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT NULLIF(pg_catalog.current_setting('app.user_id', true), '')::uuid;
$$;

CREATE OR REPLACE FUNCTION public.ctx_user_role()
RETURNS TEXT
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT COALESCE(pg_catalog.current_setting('app.user_role', true), '');
$$;

CREATE OR REPLACE FUNCTION public.ctx_is_worker()
RETURNS BOOLEAN
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT pg_catalog.current_setting('app.user_role', true) = 'system_worker';
$$;

CREATE OR REPLACE FUNCTION public.ctx_is_auth_system()
RETURNS BOOLEAN
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT pg_catalog.current_setting('app.user_role', true) IN ('system_worker', 'auth_system');
$$;

-- SECURITY DEFINER owned by schema owner (postgres); read-only index lookup
-- avoids recursive RLS evaluation on user_role_assignments.
CREATE OR REPLACE FUNCTION public.actor_has_role(
    p_roles public.hust_role[],
    p_building_id UUID DEFAULT NULL,
    p_school_id UUID DEFAULT NULL,
    p_lab_id UUID DEFAULT NULL,
    p_club_id UUID DEFAULT NULL,
    p_trade public.maintenance_trade DEFAULT NULL
) RETURNS BOOLEAN
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT EXISTS (
        SELECT 1
        FROM public.user_role_assignments ura
        WHERE ura.user_id = public.ctx_user_id()
          AND ura.role = ANY(p_roles)
          AND ura.revoked_at IS NULL
          AND ura.valid_from <= pg_catalog.now()
          AND (ura.valid_until IS NULL OR ura.valid_until > pg_catalog.now())
          AND (p_building_id IS NULL OR ura.building_id IS NULL OR ura.building_id = p_building_id)
          AND (p_school_id   IS NULL OR ura.school_id   IS NULL OR ura.school_id   = p_school_id)
          AND (p_lab_id      IS NULL OR ura.lab_id      IS NULL OR ura.lab_id      = p_lab_id)
          AND (p_club_id     IS NULL OR ura.club_id     IS NULL OR ura.club_id     = p_club_id)
          AND (p_trade       IS NULL OR ura.trade_scope IS NULL OR ura.trade_scope IN (p_trade, 'all_trades'))
    );
$$;

-- ---------------------------------------------------------------------------
-- 3. Security Guard Daily Door Roster View (ZERO passcodes, ZERO secrets)
-- ---------------------------------------------------------------------------
CREATE VIEW public.v_security_daily_door_roster
WITH (security_barrier = true) AS
SELECT
    ra.id AS allocation_id,
    b.id AS building_id,
    b.code AS building_code,
    r.id AS room_id,
    r.code AS room_code,
    ra.title AS activity_title,
    ra.purpose::text AS schedule_kind,
    lower(ra.time_range) AS open_at,
    upper(ra.time_range) AS close_at,
    u.full_name AS pic_name,
    u.email AS pic_email,
    (
        EXTRACT(HOUR FROM lower(ra.time_range) AT TIME ZONE 'Asia/Ho_Chi_Minh') >= 18
        OR EXTRACT(HOUR FROM upper(ra.time_range) AT TIME ZONE 'Asia/Ho_Chi_Minh') > 18
        OR EXTRACT(ISODOW FROM lower(ra.time_range) AT TIME ZONE 'Asia/Ho_Chi_Minh') IN (6, 7)
    ) AS is_after_hours,
    'allocation'::text AS entry_source,
    lc.action AS latest_check_action,
    lc.checked_at AS latest_checked_at
FROM public.room_allocations ra
JOIN public.rooms r ON r.id = ra.room_id
JOIN public.buildings b ON b.id = r.building_id
JOIN public.users u ON u.id = ra.owner_id
LEFT JOIN LATERAL (
    SELECT sdc.action, sdc.checked_at
    FROM public.security_door_checks sdc
    WHERE sdc.allocation_id = ra.id
    ORDER BY sdc.checked_at DESC
    LIMIT 1
) lc ON TRUE
WHERE ra.status IN ('active', 'checked_in')
  AND (
      public.ctx_is_worker()
      OR public.actor_has_role(
          ARRAY[
              'security_guard', 'building_manager', 'academic_affairs',
              'facilities_manager', 'library_manager', 'system_admin'
          ]::public.hust_role[],
          p_building_id => b.id
      )
  )
UNION ALL
SELECT
    NULL::uuid AS allocation_id,
    b.id AS building_id,
    b.code AS building_code,
    r.id AS room_id,
    r.code AS room_code,
    'Ngoại lệ Lab: ' || lex.request_code AS activity_title,
    'lab_exception'::text AS schedule_kind,
    lower(lex.time_range) AS open_at,
    upper(lex.time_range) AS close_at,
    u.full_name AS pic_name,
    u.email AS pic_email,
    lex.is_after_hours,
    'lab_exception'::text AS entry_source,
    lc.action AS latest_check_action,
    lc.checked_at AS latest_checked_at
FROM public.lab_exception_requests lex
JOIN public.labs l ON l.id = lex.lab_id
JOIN public.rooms r ON r.id = l.room_id
JOIN public.buildings b ON b.id = r.building_id
JOIN public.users u ON u.id = lex.requester_id
LEFT JOIN LATERAL (
    SELECT sdc.action, sdc.checked_at
    FROM public.security_door_checks sdc
    WHERE sdc.room_id = r.id
      AND sdc.checked_at >= lower(lex.time_range) - INTERVAL '2 hours'
    ORDER BY sdc.checked_at DESC
    LIMIT 1
) lc ON TRUE
WHERE lex.status = 'approved'
  AND (
      public.ctx_is_worker()
      OR public.actor_has_role(
          ARRAY[
              'security_guard', 'building_manager', 'lab_manager',
              'facilities_manager', 'system_admin'
          ]::public.hust_role[],
          p_building_id => b.id
      )
  );

-- ---------------------------------------------------------------------------
-- 4. Least-Privilege Role Grants for bkspace_app (NOBYPASSRLS)
-- ---------------------------------------------------------------------------
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'bkspace_app') THEN
        CREATE ROLE bkspace_app LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS PASSWORD 'bkspace_local_dev';
    END IF;
END
$$;

REVOKE ALL ON ALL TABLES IN SCHEMA public FROM PUBLIC;
REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM PUBLIC;
REVOKE ALL ON FUNCTION public.actor_has_role(
    public.hust_role[], UUID, UUID, UUID, UUID, public.maintenance_trade
) FROM PUBLIC;

GRANT USAGE ON SCHEMA public TO bkspace_app;

-- Catalog & directory tables
GRANT SELECT, INSERT, UPDATE ON
    public.units,
    public.majors,
    public.buildings,
    public.rooms,
    public.labs,
    public.student_clubs,
    public.lecturers
TO bkspace_app;

GRANT SELECT, INSERT, UPDATE, DELETE ON
    public.building_walk_times,
    public.tkb_schedules
TO bkspace_app;

GRANT SELECT ON
    public.v_building_walk_times_symmetric,
    public.v_security_daily_door_roster
TO bkspace_app;

-- Identity, RBAC & sessions
GRANT SELECT, INSERT, UPDATE ON
    public.users,
    public.user_role_assignments
TO bkspace_app;

GRANT SELECT, INSERT, UPDATE, DELETE ON
    public.user_sessions
TO bkspace_app;

-- Operational workflows
GRANT SELECT, INSERT, UPDATE ON
    public.booking_requests,
    public.room_allocations,
    public.lab_door_credentials,
    public.lab_access_roster,
    public.lab_exception_requests,
    public.facility_incidents,
    public.security_door_checks
TO bkspace_app;

-- Strictly append-only audit tables: SELECT + INSERT ONLY (no UPDATE/DELETE/TRUNCATE)
GRANT SELECT, INSERT ON
    public.audit_log,
    public.lab_credential_reveal_audit
TO bkspace_app;

REVOKE UPDATE, DELETE, TRUNCATE ON
    public.audit_log,
    public.lab_credential_reveal_audit
FROM bkspace_app, PUBLIC;

-- Sequences & functions
GRANT USAGE, SELECT ON SEQUENCE
    public.audit_log_seq_seq,
    public.rooms_lock_key_seq,
    public.labs_lock_key_seq
TO bkspace_app;

GRANT EXECUTE ON FUNCTION
    public.ctx_user_id(),
    public.ctx_user_role(),
    public.ctx_is_worker(),
    public.ctx_is_auth_system(),
    public.actor_has_role(public.hust_role[], UUID, UUID, UUID, UUID, public.maintenance_trade)
TO bkspace_app;

-- ---------------------------------------------------------------------------
-- 5. PostgreSQL FORCE ROW LEVEL SECURITY across all 7 Sensitive Tables
--    Fail-closed: unset app.user_id / app.user_role yields 0 rows!
-- ---------------------------------------------------------------------------

-- Table 1: booking_requests
ALTER TABLE public.booking_requests ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.booking_requests FORCE ROW LEVEL SECURITY;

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
                  OR (l.id IS NOT NULL AND public.actor_has_role(ARRAY['lab_manager', 'ta_lab_assistant']::public.hust_role[], p_lab_id => l.id))
              )
        )
    );

CREATE POLICY br_insert ON public.booking_requests
    FOR INSERT TO bkspace_app
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR (
            requester_id = (SELECT public.ctx_user_id())
            AND endorsed_by IS NULL
            AND reviewed_by IS NULL
            AND NOT public.actor_has_role(ARRAY['system_admin', 'security_guard']::public.hust_role[])
            AND public.actor_has_role(ARRAY[
                'student', 'club_officer', 'union_officer', 'lecturer',
                'ta_lab_assistant', 'lab_manager', 'school_office',
                'library_manager', 'building_manager', 'facilities_tech',
                'facilities_manager', 'academic_affairs', 'student_affairs'
            ]::public.hust_role[])
        )
    );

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
                  OR (l.id IS NOT NULL AND public.actor_has_role(ARRAY['lab_manager']::public.hust_role[], p_lab_id => l.id))
              )
        )
    )
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR NOT public.actor_has_role(ARRAY['system_admin', 'security_guard']::public.hust_role[])
    );

-- Table 2: lab_door_credentials (STRICT: ZERO direct student / security_guard / system_admin SELECT!)
ALTER TABLE public.lab_door_credentials ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.lab_door_credentials FORCE ROW LEVEL SECURITY;

CREATE POLICY ldc_select ON public.lab_door_credentials
    FOR SELECT TO bkspace_app
    USING (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(
            ARRAY['lab_manager', 'ta_lab_assistant']::public.hust_role[],
            p_lab_id => lab_id
        )
    );

CREATE POLICY ldc_insert ON public.lab_door_credentials
    FOR INSERT TO bkspace_app
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(ARRAY['lab_manager']::public.hust_role[], p_lab_id => lab_id)
    );

CREATE POLICY ldc_update ON public.lab_door_credentials
    FOR UPDATE TO bkspace_app
    USING (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(ARRAY['lab_manager']::public.hust_role[], p_lab_id => lab_id)
    )
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(ARRAY['lab_manager']::public.hust_role[], p_lab_id => lab_id)
    );

-- Table 3: lab_access_roster
ALTER TABLE public.lab_access_roster ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.lab_access_roster FORCE ROW LEVEL SECURITY;

CREATE POLICY lar_select ON public.lab_access_roster
    FOR SELECT TO bkspace_app
    USING (
        (SELECT public.ctx_is_worker())
        OR user_id = (SELECT public.ctx_user_id())
        OR public.actor_has_role(
            ARRAY['lab_manager', 'ta_lab_assistant']::public.hust_role[],
            p_lab_id => lab_id
        )
        OR public.actor_has_role(ARRAY['lecturer', 'school_office', 'academic_affairs', 'system_admin']::public.hust_role[])
    );

CREATE POLICY lar_insert ON public.lab_access_roster
    FOR INSERT TO bkspace_app
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(
            ARRAY['lab_manager', 'ta_lab_assistant']::public.hust_role[],
            p_lab_id => lab_id
        )
        OR public.actor_has_role(ARRAY['school_office']::public.hust_role[])
    );

CREATE POLICY lar_update ON public.lab_access_roster
    FOR UPDATE TO bkspace_app
    USING (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(
            ARRAY['lab_manager', 'ta_lab_assistant']::public.hust_role[],
            p_lab_id => lab_id
        )
        OR public.actor_has_role(ARRAY['school_office']::public.hust_role[])
    )
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(
            ARRAY['lab_manager', 'ta_lab_assistant']::public.hust_role[],
            p_lab_id => lab_id
        )
        OR public.actor_has_role(ARRAY['school_office']::public.hust_role[])
    );

-- Table 4: lab_exception_requests
ALTER TABLE public.lab_exception_requests ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.lab_exception_requests FORCE ROW LEVEL SECURITY;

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
        OR public.actor_has_role(ARRAY['school_office', 'academic_affairs', 'system_admin']::public.hust_role[])
        OR EXISTS (
            SELECT 1
            FROM public.labs l
            JOIN public.rooms r ON r.id = l.room_id
            WHERE l.id = lab_exception_requests.lab_id
              AND public.actor_has_role(ARRAY['building_manager']::public.hust_role[], p_building_id => r.building_id)
        )
    );

CREATE POLICY lex_insert ON public.lab_exception_requests
    FOR INSERT TO bkspace_app
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR (
            requester_id = (SELECT public.ctx_user_id())
            AND reviewed_by IS NULL
            AND NOT public.actor_has_role(ARRAY['security_guard']::public.hust_role[])
        )
    );

CREATE POLICY lex_update ON public.lab_exception_requests
    FOR UPDATE TO bkspace_app
    USING (
        (SELECT public.ctx_is_worker())
        OR requester_id = (SELECT public.ctx_user_id())
        OR sponsor_lecturer_id = (SELECT public.ctx_user_id())
        OR public.actor_has_role(ARRAY['lab_manager']::public.hust_role[], p_lab_id => lab_id)
    )
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR requester_id = (SELECT public.ctx_user_id())
        OR sponsor_lecturer_id = (SELECT public.ctx_user_id())
        OR public.actor_has_role(ARRAY['lab_manager']::public.hust_role[], p_lab_id => lab_id)
    );

-- Table 5: facility_incidents
ALTER TABLE public.facility_incidents ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.facility_incidents FORCE ROW LEVEL SECURITY;

CREATE POLICY fi_select ON public.facility_incidents
    FOR SELECT TO bkspace_app
    USING (
        (SELECT public.ctx_is_worker())
        OR reporter_id = (SELECT public.ctx_user_id())
        OR assigned_to = (SELECT public.ctx_user_id())
        OR public.actor_has_role(
            ARRAY[
                'facilities_manager', 'facilities_tech', 'academic_affairs',
                'school_office', 'system_admin'
            ]::public.hust_role[]
        )
        OR public.actor_has_role(
            ARRAY['building_manager', 'security_guard']::public.hust_role[],
            p_building_id => building_id
        )
        OR (
            lab_id IS NOT NULL
            AND public.actor_has_role(
                ARRAY['lab_manager', 'ta_lab_assistant']::public.hust_role[],
                p_lab_id => lab_id
            )
        )
        OR (
            assigned_tier = 'library_manager'
            AND public.actor_has_role(ARRAY['library_manager']::public.hust_role[])
        )
    );

CREATE POLICY fi_insert ON public.facility_incidents
    FOR INSERT TO bkspace_app
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR (
            reporter_id = (SELECT public.ctx_user_id())
            AND (SELECT public.ctx_user_id()) IS NOT NULL
        )
    );

CREATE POLICY fi_update ON public.facility_incidents
    FOR UPDATE TO bkspace_app
    USING (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(ARRAY['facilities_manager', 'academic_affairs']::public.hust_role[])
        OR public.actor_has_role(ARRAY['facilities_tech']::public.hust_role[], p_trade => assigned_trade)
        OR public.actor_has_role(ARRAY['building_manager']::public.hust_role[], p_building_id => building_id)
        OR (
            lab_id IS NOT NULL
            AND public.actor_has_role(
                ARRAY['lab_manager', 'ta_lab_assistant']::public.hust_role[],
                p_lab_id => lab_id
            )
        )
        OR (
            assigned_tier = 'library_manager'
            AND public.actor_has_role(ARRAY['library_manager']::public.hust_role[])
        )
    )
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR NOT public.actor_has_role(ARRAY['student', 'security_guard']::public.hust_role[])
    );

-- Table 6: user_role_assignments
ALTER TABLE public.user_role_assignments ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.user_role_assignments FORCE ROW LEVEL SECURITY;

CREATE POLICY ura_select ON public.user_role_assignments
    FOR SELECT TO bkspace_app
    USING (
        (SELECT public.ctx_is_auth_system())
        OR user_id = (SELECT public.ctx_user_id())
        OR public.actor_has_role(
            ARRAY['system_admin', 'academic_affairs', 'facilities_manager', 'student_affairs', 'school_office']::public.hust_role[]
        )
    );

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
            AND public.actor_has_role(ARRAY['student_affairs']::public.hust_role[])
        )
    );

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
            AND public.actor_has_role(ARRAY['student_affairs']::public.hust_role[])
        )
    )
    WITH CHECK (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(ARRAY['system_admin', 'school_office', 'student_affairs']::public.hust_role[])
    );

-- Table 7: audit_log (strictly read by governance roles & inserted by system_worker)
ALTER TABLE public.audit_log ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.audit_log FORCE ROW LEVEL SECURITY;

CREATE POLICY audit_select ON public.audit_log
    FOR SELECT TO bkspace_app
    USING (
        (SELECT public.ctx_is_worker())
        OR public.actor_has_role(
            ARRAY['system_admin', 'academic_affairs', 'facilities_manager']::public.hust_role[]
        )
    );

CREATE POLICY audit_insert ON public.audit_log
    FOR INSERT TO bkspace_app
    WITH CHECK (
        (SELECT public.ctx_is_worker())
    );

-- ---------------------------------------------------------------------------
-- 6. Real-Time LISTEN / NOTIFY Triggers (`bkspace_events` channel for SSE)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION public.notify_bkspace_event()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = ''
AS $$
DECLARE
    v_row JSONB;
    v_payload JSONB;
BEGIN
    v_row := pg_catalog.to_jsonb(NEW);
    v_payload := pg_catalog.jsonb_build_object(
        'table', TG_TABLE_NAME,
        'op', TG_OP,
        'id', v_row ->> 'id',
        'status', v_row ->> 'status',
        'room_id', v_row ->> 'room_id',
        'building_id', v_row ->> 'building_id',
        'lab_id', v_row ->> 'lab_id',
        'ts', pg_catalog.to_char(pg_catalog.now() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')
    );
    PERFORM pg_catalog.pg_notify('bkspace_events', v_payload::text);
    RETURN NEW;
END;
$$;

CREATE TRIGGER trg_notify_booking_requests
    AFTER INSERT OR UPDATE ON public.booking_requests
    FOR EACH ROW EXECUTE FUNCTION public.notify_bkspace_event();

CREATE TRIGGER trg_notify_room_allocations
    AFTER INSERT OR UPDATE ON public.room_allocations
    FOR EACH ROW EXECUTE FUNCTION public.notify_bkspace_event();

CREATE TRIGGER trg_notify_facility_incidents
    AFTER INSERT OR UPDATE ON public.facility_incidents
    FOR EACH ROW EXECUTE FUNCTION public.notify_bkspace_event();

CREATE TRIGGER trg_notify_lab_door_credentials
    AFTER INSERT OR UPDATE ON public.lab_door_credentials
    FOR EACH ROW EXECUTE FUNCTION public.notify_bkspace_event();

CREATE TRIGGER trg_notify_lab_exception_requests
    AFTER INSERT OR UPDATE ON public.lab_exception_requests
    FOR EACH ROW EXECUTE FUNCTION public.notify_bkspace_event();

CREATE TRIGGER trg_notify_security_door_checks
    AFTER INSERT ON public.security_door_checks
    FOR EACH ROW EXECUTE FUNCTION public.notify_bkspace_event();

CREATE TRIGGER trg_notify_user_role_assignments
    AFTER INSERT OR UPDATE ON public.user_role_assignments
    FOR EACH ROW EXECUTE FUNCTION public.notify_bkspace_event();
