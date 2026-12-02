-- Migration 0005: Encrypted Lab Door Passcode Vault, Access Roster, Exceptions,
-- Facility Incidents (4-Tier Routing + SLA + Auto-Degrade) & Security Door Checks

SET lock_timeout = '5s';
SET statement_timeout = '30s';

-- Shared append-only guard function used by lab_credential_reveal_audit and audit_log
CREATE OR REPLACE FUNCTION public.forbid_append_only_mutation()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    RAISE EXCEPTION 'Table %.% is strictly append-only; % is prohibited', TG_TABLE_SCHEMA, TG_TABLE_NAME, TG_OP
        USING ERRCODE = '42501';
END;
$$;

-- 1. Encrypted lab door passcodes (2-layer AES-256-GCM envelope encryption; ZERO plaintext storage)
CREATE TABLE public.lab_door_credentials (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    lab_id UUID NOT NULL REFERENCES public.labs(id) ON DELETE RESTRICT,
    credential_kind TEXT NOT NULL DEFAULT 'primary'
        CHECK (credential_kind IN ('primary', 'exception', 'breakglass')),
    encrypted_dek BYTEA NOT NULL CHECK (octet_length(encrypted_dek) = 48), -- 32B DEK + 16B GCM tag
    dek_nonce BYTEA NOT NULL CHECK (octet_length(dek_nonce) = 12),
    encrypted_pin BYTEA NOT NULL CHECK (octet_length(encrypted_pin) BETWEEN 20 AND 64), -- PIN + 16B GCM tag
    pin_nonce BYTEA NOT NULL CHECK (octet_length(pin_nonce) = 12),
    kek_id TEXT NOT NULL CHECK (length(btrim(kek_id)) > 0),
    pin_dedup_hmac BYTEA CHECK (pin_dedup_hmac IS NULL OR octet_length(pin_dedup_hmac) = 32),
    valid_from TIMESTAMPTZ NOT NULL DEFAULT now(),
    valid_until TIMESTAMPTZ NOT NULL,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    rotation_reason TEXT,
    smart_lock_provider public.smart_lock_provider NOT NULL DEFAULT 'manual_keypad',
    hardware_sync_status TEXT NOT NULL DEFAULT 'synced'
        CHECK (hardware_sync_status IN ('pending', 'synced', 'manual_pending_entry', 'failed', 'revoked')),
    created_by UUID NOT NULL REFERENCES public.users(id) ON DELETE RESTRICT,
    revoked_by UUID REFERENCES public.users(id) ON DELETE RESTRICT,
    revoked_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ldc_valid_window CHECK (valid_until > valid_from),
    CONSTRAINT ldc_revoked_paired CHECK ((revoked_at IS NULL) = (revoked_by IS NULL))
);

CREATE UNIQUE INDEX uq_ldc_active_primary_per_lab
    ON public.lab_door_credentials (lab_id)
    WHERE is_active = TRUE AND credential_kind = 'primary';
CREATE INDEX idx_ldc_lab_active ON public.lab_door_credentials (lab_id, is_active, valid_until DESC);
CREATE INDEX idx_ldc_created_by ON public.lab_door_credentials (created_by);
CREATE INDEX idx_ldc_revoked_by ON public.lab_door_credentials (revoked_by) WHERE revoked_by IS NOT NULL;

-- 2. Lab Access Roster (enrolled students, research members, staff, approved exceptions)
CREATE TABLE public.lab_access_roster (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    lab_id UUID NOT NULL REFERENCES public.labs(id) ON DELETE RESTRICT,
    user_id UUID NOT NULL REFERENCES public.users(id) ON DELETE CASCADE,
    access_source TEXT NOT NULL DEFAULT 'course_enrollment'
        CHECK (access_source IN ('course_enrollment', 'research_member', 'approved_exception', 'lab_staff')),
    safety_briefed BOOLEAN NOT NULL DEFAULT FALSE,
    safety_briefed_at TIMESTAMPTZ,
    valid_from TIMESTAMPTZ NOT NULL DEFAULT now(),
    valid_until TIMESTAMPTZ,
    granted_by UUID REFERENCES public.users(id) ON DELETE RESTRICT,
    revoked_at TIMESTAMPTZ,
    revoked_by UUID REFERENCES public.users(id) ON DELETE RESTRICT,
    revoke_reason TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT lar_valid_window CHECK (valid_until IS NULL OR valid_until > valid_from)
);

CREATE UNIQUE INDEX uq_lar_active_lab_user
    ON public.lab_access_roster (lab_id, user_id)
    WHERE revoked_at IS NULL;
CREATE INDEX idx_lar_user_active ON public.lab_access_roster (user_id, lab_id)
    WHERE revoked_at IS NULL;
CREATE INDEX idx_lar_granted_by ON public.lab_access_roster (granted_by) WHERE granted_by IS NOT NULL;
CREATE INDEX idx_lar_revoked_by ON public.lab_access_roster (revoked_by) WHERE revoked_by IS NOT NULL;

-- 3. Lab Exception Requests (Danh sách ngoại lệ đăng ký vào phòng lab)
CREATE TABLE public.lab_exception_requests (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    request_code TEXT UNIQUE NOT NULL CHECK (length(btrim(request_code)) >= 4),
    lab_id UUID NOT NULL REFERENCES public.labs(id) ON DELETE RESTRICT,
    requester_id UUID NOT NULL REFERENCES public.users(id) ON DELETE RESTRICT,
    sponsor_lecturer_id UUID REFERENCES public.users(id) ON DELETE RESTRICT,
    justification TEXT NOT NULL CHECK (length(btrim(justification)) >= 8),
    time_range TSTZRANGE NOT NULL,
    is_after_hours BOOLEAN NOT NULL DEFAULT FALSE,
    safety_briefed_ack BOOLEAN NOT NULL DEFAULT FALSE,
    status public.lab_exception_status NOT NULL DEFAULT 'pending_lab_manager',
    reviewed_by UUID REFERENCES public.users(id) ON DELETE RESTRICT,
    reviewed_at TIMESTAMPTZ,
    decision_note TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT lex_canonical_half_open CHECK (
        NOT isempty(time_range) AND lower_inc(time_range) AND NOT upper_inc(time_range)
    ),
    CONSTRAINT lex_sponsor_not_self CHECK (sponsor_lecturer_id IS NULL OR sponsor_lecturer_id <> requester_id),
    CONSTRAINT lex_reviewer_not_self CHECK (reviewed_by IS NULL OR reviewed_by <> requester_id),
    CONSTRAINT lex_reviewed_paired CHECK ((reviewed_by IS NULL) = (reviewed_at IS NULL))
);

CREATE INDEX idx_lex_lab_status ON public.lab_exception_requests (lab_id, status, created_at DESC);
CREATE INDEX idx_lex_requester ON public.lab_exception_requests (requester_id, created_at DESC);
CREATE INDEX idx_lex_sponsor ON public.lab_exception_requests (sponsor_lecturer_id) WHERE sponsor_lecturer_id IS NOT NULL;
CREATE INDEX idx_lex_reviewed_by ON public.lab_exception_requests (reviewed_by) WHERE reviewed_by IS NOT NULL;

-- 4. Strictly Append-Only Lab Credential Reveal Audit Log
CREATE TABLE public.lab_credential_reveal_audit (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    credential_id UUID REFERENCES public.lab_door_credentials(id) ON DELETE RESTRICT,
    lab_id UUID NOT NULL REFERENCES public.labs(id) ON DELETE RESTRICT,
    user_id UUID NOT NULL REFERENCES public.users(id) ON DELETE RESTRICT,
    revealed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    outcome TEXT NOT NULL CHECK (outcome IN (
        'revealed',
        'denied_no_roster',
        'denied_safety_briefing',
        'denied_outside_window',
        'denied_rate_limited',
        'denied_revoked',
        'breakglass_revealed'
    )),
    watermark_nonce TEXT NOT NULL CHECK (length(btrim(watermark_nonce)) >= 8),
    ip_hash BYTEA CHECK (ip_hash IS NULL OR octet_length(ip_hash) = 32),
    reason TEXT
);

CREATE INDEX idx_lcra_lab_revealed ON public.lab_credential_reveal_audit (lab_id, revealed_at DESC);
CREATE INDEX idx_lcra_user_revealed ON public.lab_credential_reveal_audit (user_id, revealed_at DESC);
CREATE INDEX idx_lcra_cred ON public.lab_credential_reveal_audit (credential_id) WHERE credential_id IS NOT NULL;

CREATE TRIGGER trg_lab_reveal_audit_immutable
    BEFORE UPDATE OR DELETE OR TRUNCATE ON public.lab_credential_reveal_audit
    FOR EACH STATEMENT
    EXECUTE FUNCTION public.forbid_append_only_mutation();

-- 5. Closed-Loop Facility Incidents (QR Reporting, 4-Tier Auto-Routing, Deduplication, SLA & Auto-Degrade)
CREATE TABLE public.facility_incidents (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    ticket_code TEXT UNIQUE NOT NULL CHECK (length(btrim(ticket_code)) >= 4),
    room_id UUID NOT NULL REFERENCES public.rooms(id) ON DELETE RESTRICT,
    building_id UUID NOT NULL REFERENCES public.buildings(id) ON DELETE RESTRICT,
    lab_id UUID REFERENCES public.labs(id) ON DELETE SET NULL,
    reporter_id UUID NOT NULL REFERENCES public.users(id) ON DELETE RESTRICT,
    category public.incident_category NOT NULL,
    severity public.incident_severity NOT NULL DEFAULT 'medium',
    status public.incident_status NOT NULL DEFAULT 'open',
    title TEXT NOT NULL CHECK (length(btrim(title)) >= 3),
    description TEXT NOT NULL DEFAULT '',
    assigned_tier public.incident_handler_tier NOT NULL,
    assigned_trade public.maintenance_trade NOT NULL DEFAULT 'all_trades',
    assigned_to UUID REFERENCES public.users(id) ON DELETE SET NULL,
    duplicate_count INT NOT NULL DEFAULT 1 CHECK (duplicate_count >= 1),
    sla_due_at TIMESTAMPTZ NOT NULL,
    auto_degraded_room BOOLEAN NOT NULL DEFAULT FALSE,
    blocks_room BOOLEAN NOT NULL DEFAULT FALSE,
    reported_via_qr BOOLEAN NOT NULL DEFAULT FALSE,
    resolution_note TEXT,
    resolved_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_fi_room_status ON public.facility_incidents (room_id, status, created_at DESC);
CREATE INDEX idx_fi_building_status ON public.facility_incidents (building_id, status, created_at DESC);
CREATE INDEX idx_fi_lab_status ON public.facility_incidents (lab_id, status) WHERE lab_id IS NOT NULL;
CREATE INDEX idx_fi_tier_status ON public.facility_incidents (assigned_tier, status, sla_due_at);
CREATE INDEX idx_fi_reporter ON public.facility_incidents (reporter_id, created_at DESC);
CREATE INDEX idx_fi_assigned_to ON public.facility_incidents (assigned_to) WHERE assigned_to IS NOT NULL;
CREATE INDEX idx_fi_dedup_active ON public.facility_incidents (room_id, category, created_at DESC)
    WHERE status IN ('open', 'triaged', 'in_progress', 'escalated_csvc');

-- Attach deferred FK from room_allocations.relocation_incident_id -> facility_incidents(id)
ALTER TABLE public.room_allocations
    ADD CONSTRAINT fk_ra_relocation_incident
    FOREIGN KEY (relocation_incident_id) REFERENCES public.facility_incidents(id) ON DELETE SET NULL;

-- 6. Campus Security Guard Door Check Log (unlock / lock / patrol receipts)
CREATE TABLE public.security_door_checks (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    room_id UUID NOT NULL REFERENCES public.rooms(id) ON DELETE RESTRICT,
    building_id UUID NOT NULL REFERENCES public.buildings(id) ON DELETE RESTRICT,
    allocation_id UUID REFERENCES public.room_allocations(id) ON DELETE SET NULL,
    guard_id UUID NOT NULL REFERENCES public.users(id) ON DELETE RESTRICT,
    action TEXT NOT NULL CHECK (action IN ('unlocked', 'locked', 'patrol_ok', 'issue_flagged')),
    note TEXT,
    checked_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_sdc_room_checked ON public.security_door_checks (room_id, checked_at DESC);
CREATE INDEX idx_sdc_building_checked ON public.security_door_checks (building_id, checked_at DESC);
CREATE INDEX idx_sdc_allocation ON public.security_door_checks (allocation_id) WHERE allocation_id IS NOT NULL;
CREATE INDEX idx_sdc_guard ON public.security_door_checks (guard_id, checked_at DESC);
