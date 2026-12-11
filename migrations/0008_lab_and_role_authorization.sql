-- Preserve individual exception windows and enforce the owning scope at the database boundary.
BEGIN;

-- Existing non-exception rows may have been widened by the old approval handler.
-- Preserve individually approved access and require staff to reissue ambiguous standing grants.
UPDATE public.lab_access_roster AS lar
SET access_source = 'approved_exception'
WHERE lar.revoked_at IS NULL
  AND lar.access_source <> 'approved_exception'
  AND EXISTS (
      SELECT 1
      FROM public.lab_exception_requests AS lex
      WHERE lex.lab_id = lar.lab_id
        AND lex.requester_id = lar.user_id
        AND lex.status = 'approved'
        AND COALESCE(lex.reviewed_at, lex.created_at) >= lar.created_at
        AND lex.time_range <@ pg_catalog.tstzrange(lar.valid_from, lar.valid_until, '[)')
  );

-- A later roster grant never revives an earlier exception after revocation.
UPDATE public.lab_exception_requests AS lex
SET status = 'cancelled', updated_at = CURRENT_TIMESTAMP
WHERE lex.status = 'approved'
  AND EXISTS (
      SELECT 1
      FROM public.lab_access_roster AS previous
      WHERE previous.lab_id = lex.lab_id
        AND previous.user_id = lex.requester_id
        AND previous.revoked_at >= COALESCE(lex.reviewed_at, lex.created_at)
  );

CREATE FUNCTION public.lab_access_source(
    p_lab_id uuid,
    p_user_id uuid,
    p_at timestamptz,
    p_reveal_window boolean DEFAULT FALSE
) RETURNS text
LANGUAGE sql STABLE SECURITY INVOKER SET search_path = ''
AS $$
    SELECT CASE
        WHEN lar.access_source <> 'approved_exception'
         AND lar.valid_from <= p_at
         AND (lar.valid_until IS NULL OR p_at < lar.valid_until)
        THEN lar.access_source
        WHEN EXISTS (
            SELECT 1
            FROM public.lab_exception_requests AS lex
            WHERE lex.lab_id = lar.lab_id
              AND lex.requester_id = lar.user_id
              AND lex.status = 'approved'
              AND p_at >= lower(lex.time_range) - pg_catalog.make_interval(
                  mins => CASE WHEN p_reveal_window THEN l.pin_reveal_lead_minutes ELSE 0 END)
              AND p_at < upper(lex.time_range) + pg_catalog.make_interval(
                  mins => CASE WHEN p_reveal_window THEN l.pin_reveal_trail_minutes ELSE 0 END)
        ) THEN 'approved_exception'
    END
    FROM public.lab_access_roster AS lar
    JOIN public.labs AS l ON l.id = lar.lab_id
    WHERE lar.lab_id = p_lab_id
      AND lar.user_id = p_user_id
      AND lar.revoked_at IS NULL
$$;

REVOKE ALL ON FUNCTION public.lab_access_source(uuid, uuid, timestamptz, boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.lab_access_source(uuid, uuid, timestamptz, boolean) TO bkspace_app;

CREATE FUNCTION public.can_manage_lab_role(p_lab_id uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY INVOKER SET search_path = ''
AS $$
    SELECT EXISTS (
        SELECT 1 FROM public.labs AS l
        WHERE l.id = p_lab_id AND l.unit_id IS NOT NULL
          AND public.actor_has_role(ARRAY['school_office']::public.hust_role[], p_school_id => l.unit_id)
    )
$$;

REVOKE ALL ON FUNCTION public.can_manage_lab_role(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.can_manage_lab_role(uuid) TO bkspace_app;

DROP POLICY IF EXISTS ura_select ON public.user_role_assignments;
CREATE POLICY ura_select ON public.user_role_assignments
    FOR SELECT TO bkspace_app
    USING (
        (SELECT public.ctx_is_auth_system())
        OR user_id = (SELECT public.ctx_user_id())
        OR public.actor_has_role(ARRAY['system_admin']::public.hust_role[])
        OR (
            role IN ('lab_manager', 'ta_lab_assistant')
            AND public.can_manage_lab_role(lab_id)
        )
        OR (
            role = 'club_officer'
            AND public.actor_has_role(ARRAY['student_affairs', 'union_officer']::public.hust_role[])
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
            AND public.can_manage_lab_role(lab_id)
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
            AND public.can_manage_lab_role(lab_id)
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
            AND public.can_manage_lab_role(lab_id)
        )
        OR (
            role = 'club_officer'
            AND public.actor_has_role(ARRAY['student_affairs', 'union_officer']::public.hust_role[])
        )
    );

CREATE OR REPLACE VIEW public.v_security_daily_door_roster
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
    WHERE sdc.allocation_id = ra.id AND sdc.room_id = ra.room_id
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
  AND EXISTS (
      SELECT 1 FROM public.lab_access_roster AS lar
      WHERE lar.lab_id = lex.lab_id AND lar.user_id = lex.requester_id AND lar.revoked_at IS NULL
  )
  AND (
      public.ctx_is_worker()
      OR public.actor_has_role(ARRAY['lab_manager']::public.hust_role[], p_lab_id => l.id)
      OR public.actor_has_role(
          ARRAY[
              'security_guard', 'building_manager',
              'facilities_manager', 'system_admin'
          ]::public.hust_role[],
          p_building_id => b.id
      )
  );

COMMIT;
