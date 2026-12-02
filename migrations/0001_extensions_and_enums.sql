-- Migration 0001: Extensions & Core HUST Domain Enums (PostgreSQL 18.7)

SET lock_timeout = '5s';
SET statement_timeout = '30s';

CREATE EXTENSION IF NOT EXISTS btree_gist;
CREATE EXTENSION IF NOT EXISTS pgcrypto;

-- 15 official HUST RBAC roles (multi-scoped via user_role_assignments)
CREATE TYPE public.hust_role AS ENUM (
    'student',
    'club_officer',
    'union_officer',
    'lecturer',
    'ta_lab_assistant',
    'lab_manager',
    'school_office',
    'library_manager',
    'building_manager',
    'facilities_tech',
    'facilities_manager',
    'academic_affairs',
    'student_affairs',
    'security_guard',
    'system_admin'
);

-- 4-tier HUST physical building governance taxonomy
CREATE TYPE public.building_governance_tier AS ENUM (
    'standard_lecture_hall',
    'governed_smart_building',
    'specialized_lab_building',
    'library_complex'
);

-- Room functional classification
CREATE TYPE public.room_kind AS ENUM (
    'classroom',
    'lecture_hall',
    'lab',
    'workshop',
    'tqb_group_study',
    'auditorium',
    'sports',
    'meeting'
);

-- Room live operational availability state
CREATE TYPE public.room_status AS ENUM (
    'available',
    'degraded',
    'maintenance',
    'closed'
);

-- Booking purpose categories across HUST campus workflows
CREATE TYPE public.booking_purpose AS ENUM (
    'tqb_group_study',
    'club_event',
    'makeup_class',
    'lab_session',
    'seminar',
    'exam',
    'maintenance_block'
);

-- Booking request finite state machine
CREATE TYPE public.booking_status AS ENUM (
    'pending_endorsement',
    'pending_approval',
    'approved',
    'rejected',
    'cancelled',
    'checked_in',
    'no_show_released'
);

-- 10 HUST physical facility asset / incident categories
CREATE TYPE public.incident_category AS ENUM (
    'projector',
    'ac',
    'lighting',
    'desk_chair',
    'audio_mic',
    'whiteboard_chalk',
    'lab_pc_rig',
    'smart_lock',
    'wifi_network',
    'electrical'
);

-- Facility incident severity levels
CREATE TYPE public.incident_severity AS ENUM (
    'low',
    'medium',
    'high',
    'critical'
);

-- Facility incident triage lifecycle
CREATE TYPE public.incident_status AS ENUM (
    'open',
    'triaged',
    'in_progress',
    'escalated_csvc',
    'resolved',
    'closed'
);

-- Computer / research lab exception request workflow
CREATE TYPE public.lab_exception_status AS ENUM (
    'pending_sponsor',
    'pending_lab_manager',
    'approved',
    'rejected',
    'cancelled',
    'expired'
);

-- Ta Quang Buu Library governance zones
CREATE TYPE public.library_zone AS ENUM (
    'tqb_group_study',
    'tqb_multimedia',
    'tqb_auditorium_f10',
    'tqb_all'
);

-- Ban CSVC maintenance technician trade specialties
CREATE TYPE public.maintenance_trade AS ENUM (
    'electrical',
    'hvac_ac',
    'av_projector',
    'furniture_civil',
    'network_wifi',
    'smart_lock_security',
    'all_trades'
);

-- Supporting domain enums
CREATE TYPE public.unit_kind AS ENUM (
    'school',
    'faculty',
    'research_institute',
    'admin_department',
    'service_unit',
    'business_unit',
    'student_union'
);

CREATE TYPE public.allocation_status AS ENUM (
    'active',
    'checked_in',
    'no_show_released',
    'cancelled',
    'completed'
);

CREATE TYPE public.incident_handler_tier AS ENUM (
    'building_manager',
    'lab_manager',
    'facilities_manager',
    'library_manager'
);

CREATE TYPE public.smart_lock_provider AS ENUM (
    'ttlock_gateway',
    'zkteco_push',
    'hid_osdp',
    'manual_keypad'
);

CREATE TYPE public.lab_security_level AS ENUM (
    'standard_pc_lab',
    'restricted_research_lab',
    'hazmat_electrical_lab'
);

CREATE TYPE public.audit_outcome AS ENUM (
    'success',
    'denied',
    'conflict',
    'error'
);
