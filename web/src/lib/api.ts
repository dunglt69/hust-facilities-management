import type { HustRoleCode } from './hust';

export class ApiError extends Error {
  status: number;
  code?: string;
  pgSqlstate?: string;
  details?: unknown;

  constructor(status: number, message: string, code?: string, pgSqlstate?: string, details?: unknown) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
    this.code = code;
    this.pgSqlstate = pgSqlstate;
    this.details = details;
  }
}

// In-memory CSRF token populated strictly from active server sessions (never persisted to storage)
let activeCsrfToken: string | null = null;

export function setCsrfToken(token: string | null | undefined) {
  activeCsrfToken = token || null;
}

export function clearCsrfToken() {
  activeCsrfToken = null;
}

export type AdminTabId = 'rbac' | 'club_auth' | 'timetable_import' | 'audit';
export type BookingPurposeId = 'tqb_group_study' | 'club_event' | 'makeup_class';

export interface RoleAssignment {
  id: string;
  user_id?: string;
  user_name?: string;
  user_email?: string;
  role: HustRoleCode;
  role_title_vi?: string;
  role_title_en?: string;
  school_id?: string | null;
  school_code?: string | null;
  building_id?: string | null;
  building_code?: string | null;
  building_tier?: string | null;
  lab_id?: string | null;
  lab_code?: string | null;
  club_id?: string | null;
  club_code?: string | null;
  library_zone?: string | null;
  trade_scope?: string | null;
  grant_source?: string | null;
  valid_from?: string | null;
  valid_until?: string | null;
  revoked_at?: string | null;
}

export interface AuthCapabilities {
  allowed_workspaces: string[];
  allowed_booking_purposes: BookingPurposeId[];
  allowed_admin_tabs: AdminTabId[];
  can_manage_club_auth: boolean;
  can_import_timetable: boolean;
  can_manage_rbac: boolean;
  can_view_audit_log: boolean;
  can_approve_lab_access: boolean;
  can_book_tqb: boolean;
  can_book_club: boolean;
  can_book_makeup: boolean;
  can_endorse: boolean;
  can_approve: boolean;
  can_manage_labs: boolean;
  can_triage_incidents: boolean;
  can_view_door_roster: boolean;
  can_view_audit: boolean;
  can_manage_roles: boolean;
}

export interface AuthUserInfo {
  id: string;
  email: string;
  full_name: string;
  student_or_staff_id?: string | null;
  primary_role: HustRoleCode;
  unit_id?: string | null;
  unit_code?: string | null;
  unit_name_vi?: string | null;
  unit_name_en?: string | null;
  reliability_score?: number;
}

export interface AuthSession {
  authenticated: boolean;
  csrf_token: string;
  user: AuthUserInfo;
  role_assignments: RoleAssignment[];
  capabilities: AuthCapabilities;
}

export interface ActiveTermInfo {
  term_code: string;
  source_filename?: string | null;
  row_count: number;
  updated_at: string;
}

export interface TimetableImportResult {
  ok: boolean;
  term_code: string;
  source_filename: string;
  imported_rows: number;
  skipped_rows: number;
  rooms_matched: number;
  rooms_capacity_upgraded: number;
}

export interface ClubAuthorization {
  id: string;
  user_id: string;
  user_name: string;
  user_email: string;
  student_or_staff_id?: string | null;
  club_id: string;
  club_code: string;
  club_name_vi: string;
  club_name_en?: string | null;
  granted_by_name?: string | null;
  valid_from: string;
  valid_until?: string | null;
  revoked_at?: string | null;
}

export interface BuildingSummary {
  id: string;
  code: string;
  name_vi: string;
  name_en?: string | null;
  governance_tier: string;
  has_building_manager: boolean;
  governance_label_vi?: string;
  zone: string;
  lat: number;
  lng: number;
  floors: number;
  has_elevator?: boolean;
  total_rooms: number;
  free_rooms: number;
  occupied_rooms: number;
  degraded_rooms: number;
  occupancy_pct: number;
  open_incidents: number;
  critical_incidents?: number;
}

export interface WalkTimeEdge {
  to_building_code: string;
  to_building_name?: string;
  to_building_name_en?: string | null;
  distance_meters?: number;
  walk_minutes: number;
  crosses_public_road?: boolean;
}

export interface RoomEquipment {
  projector?: boolean;
  hdmi?: boolean;
  ac?: boolean;
  mic?: boolean;
  pc_count?: number;
  smart_lock?: boolean;
  whiteboard?: boolean;
  wifi?: boolean;
  [key: string]: unknown;
}

export interface NextClassInfo {
  course_code: string;
  course_name: string;
  start_min: number;
  end_min: number;
  time_text: string;
}

export interface RoomAvailabilityItem {
  id: string;
  code: string;
  name?: string | null;
  building_id: string;
  building_code: string;
  building_tier: string;
  has_building_manager: boolean;
  floor: number;
  wing?: string | null;
  kind: string;
  capacity: number;
  effective_capacity: number;
  status: string;
  is_bookable: boolean;
  equipment?: RoomEquipment;
  qr_hmac_token?: string | null;
  availability_state: 'free' | 'occupied' | 'maintenance' | string;
  free_until_min?: number | null;
  free_until_text?: string | null;
  next_class?: NextClassInfo | null;
  free_gaps?: Array<{ start_min: number; end_min: number }>;
  open_incident_count: number;
  lab_id?: string | null;
}

export interface RoomAvailabilityResponse {
  query: {
    date: string;
    week: number;
    day_of_week: number;
    start_min: number;
    end_min: number;
  };
  summary: {
    total_matching: number;
    free: number;
    occupied: number;
    maintenance_or_degraded: number;
  };
  rooms: RoomAvailabilityItem[];
}

export interface BuildingDetail {
  building: BuildingSummary;
  rooms: RoomAvailabilityItem[];
  incidents?: FacilityIncident[];
  open_incidents?: FacilityIncident[];
  labs?: LabItem[];
  nearby_walk_times?: WalkTimeEdge[];
  walking_times?: WalkTimeEdge[];
}

export interface RoomScheduleTkbEntry {
  id: string;
  class_code: string;
  course_code: string;
  course_name: string;
  class_type?: string | null;
  unit_code?: string | null;
  lecturer_name?: string | null;
  day_of_week: number;
  shift?: string | null;
  start_min: number;
  end_min: number;
  time_text?: string;
  weeks: number[];
  sl_dk?: number | null;
  sl_max?: number | null;
}

export interface RoomScheduleAllocation {
  id: string;
  purpose: string;
  title: string;
  owner_name?: string | null;
  start_at: string;
  end_at: string;
  status: string;
}

export interface RoomScheduleResponse {
  room: {
    id: string;
    code: string;
    building_code: string;
    building_tier: string;
    has_building_manager: boolean;
    kind?: string;
    is_bookable?: boolean;
    capacity: number;
    effective_capacity: number;
    status: string;
    floor?: number;
    wing?: string | null;
    equipment?: RoomEquipment;
    qr_hmac_token?: string | null;
  };
  week: number;
  day_of_week: number;
  tkb_entries: RoomScheduleTkbEntry[];
  allocations: RoomScheduleAllocation[];
  open_incidents: FacilityIncident[];
}

export interface StudentClub {
  id: string;
  code: string;
  name_vi: string;
  name_en?: string | null;
  category?: string | null;
  parent_union?: string | null;
  unit_code?: string | null;
  is_university_level?: boolean;
  is_active?: boolean;
  standing_score?: number;
}

export interface RankedRoomRecommendation {
  room_id: string;
  room_code: string;
  building_code: string;
  building_tier?: string;
  effective_capacity: number;
  floor: number;
  walk_minutes: number;
  effective_walk_minutes?: number;
  fit_score_pct: number;
  reasons_vi: string[];
}

export interface RecommendationResponse {
  anchor_building_code: string;
  filtered_out_count: number;
  ranked: RankedRoomRecommendation[];
}

export interface BookingRecord {
  id: string;
  request_code?: string;
  requester_id: string;
  requester_name: string;
  requester_email?: string;
  room_id: string;
  room_code: string;
  building_code: string;
  building_tier?: string;
  has_building_manager?: boolean;
  purpose: string;
  title: string;
  description?: string | null;
  start_at: string;
  end_at: string;
  attendee_count?: number;
  member_mssvs?: string[];
  club_id?: string | null;
  club_name_vi?: string | null;
  club_name_en?: string | null;
  section_code?: string | null;
  requires_endorsement?: boolean;
  status: string;
  endorsed_by_name?: string | null;
  endorsed_at?: string | null;
  reviewed_by_name?: string | null;
  reviewed_at?: string | null;
  decision_reason?: string | null;
  checked_in_at?: string | null;
  checkin_qr_token?: string | null;
  approver_authority_vi?: string | null;
  can_endorse?: boolean;
  can_approve?: boolean;
  can_cancel?: boolean;
  can_checkin?: boolean;
  created_at: string;
}

export interface LabItem {
  id: string;
  code: string;
  name_vi: string;
  name_en?: string | null;
  room_id: string;
  room_code: string;
  building_code: string;
  unit_code?: string | null;
  security_level?: string | null;
  smart_lock_provider?: string | null;
  workstation_count?: number;
  working_workstations?: number;
  equipment_summary?: string | null;
  has_active_credential?: boolean;
  active_credential_valid_until?: string | null;
  my_access_status?: string;
  can_reveal_pin?: boolean;
  can_manage_lab?: boolean;
  roster_count?: number;
  pending_exceptions_count?: number;
}

export interface LabRosterEntry {
  id: string;
  user_id: string;
  full_name: string;
  email: string;
  student_or_staff_id?: string | null;
  access_source?: string;
  valid_from?: string | null;
  valid_until?: string | null;
  revoked_at?: string | null;
}

export interface LabPinRevealResponse {
  lab_id: string;
  lab_code: string;
  credential_id: string;
  pin: string;
  display_ttl_secs: number;
  valid_until?: string | null;
  watermark_nonce: string;
  watermark_label: string;
  audit_id: string;
}

export interface LabRevealAuditEntry {
  id: string;
  lab_id?: string;
  user_name?: string;
  actor_name?: string;
  actor_email?: string;
  actor_role?: string;
  role?: string;
  outcome?: string;
  denial_reason?: string | null;
  revealed_at?: string;
  occurred_at?: string;
}

export interface LabExceptionRequest {
  id: string;
  request_code?: string;
  lab_id: string;
  lab_code?: string;
  lab_name_vi?: string;
  lab_name_en?: string | null;
  room_code?: string;
  requester_id: string;
  requester_name: string;
  requester_email?: string;
  student_or_staff_id?: string | null;
  sponsor_lecturer_name?: string | null;
  justification: string;
  start_at: string;
  end_at: string;
  status: string;
  decision_note?: string | null;
  created_at: string;
}

export interface FacilityIncident {
  id: string;
  ticket_code?: string;
  room_id: string;
  room_code: string;
  building_id?: string;
  building_code: string;
  building_tier?: string;
  has_building_manager?: boolean;
  lab_id?: string | null;
  reporter_name?: string;
  category: string;
  severity: 'low' | 'medium' | 'high' | 'critical' | string;
  status: string;
  title: string;
  description?: string | null;
  assigned_tier: string;
  assigned_tier_label_vi?: string;
  assigned_trade?: string;
  duplicate_count: number;
  sla_due_at?: string | null;
  auto_degraded_room: boolean;
  blocks_room?: boolean;
  reported_via_qr?: boolean;
  resolution_note?: string | null;
  created_at: string;
}

export interface RelocationPreview {
  incident_id: string;
  source_room_code: string;
  source_building_code: string;
  impacted_allocations: Array<{
    allocation_id: string;
    title: string;
    start_at: string;
    end_at: string;
    attendees: number;
  }>;
  suggested_rooms: RankedRoomRecommendation[];
}

export interface SecurityDoorRosterEntry {
  allocation_id?: string | null;
  building_id: string;
  building_code: string;
  room_id: string;
  room_code: string;
  activity_title: string;
  schedule_kind: string;
  open_at: string;
  close_at: string;
  pic_name?: string | null;
  pic_email?: string | null;
  is_after_hours: boolean;
  entry_source: string;
  latest_check_action?: string | null;
  latest_checked_at?: string | null;
}

export interface AuditLogEntry {
  seq: number;
  occurred_at: string;
  actor_id?: string | null;
  actor_name?: string | null;
  actor_role?: string | null;
  action: string;
  resource_type: string;
  resource_id?: string | null;
  outcome: string;
  payload?: Record<string, unknown>;
  entry_hash_hex: string;
}

export interface AuditVerifyResult {
  valid: boolean;
  checked_count: number;
  head_seq: number;
  head_hash_hex?: string | null;
  tampered_seq?: number | null;
  reason?: string | null;
}

export interface CampusGeoJsonFeature {
  type: 'Feature';
  id?: string | number;
  properties: Record<string, unknown>;
  geometry: {
    type: string;
    coordinates: unknown;
  };
}

export interface CampusGeoJson {
  type: 'FeatureCollection';
  features: CampusGeoJsonFeature[];
}

async function apiFetch<T>(path: string, init?: RequestInit): Promise<T> {
  const method = (init?.method ?? 'GET').toUpperCase();
  const headers = new Headers(init?.headers);
  const isFormData = typeof FormData !== 'undefined' && init?.body instanceof FormData;

  if (init?.body && !isFormData && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }
  headers.set('Accept', 'application/json');

  const needsCsrf =
    method !== 'GET' &&
    method !== 'HEAD' &&
    !path.startsWith('/api/v1/auth/login');
  if (needsCsrf && activeCsrfToken && !headers.has('X-CSRF-Token')) {
    headers.set('X-CSRF-Token', activeCsrfToken);
  }

  const res = await fetch(path, {
    credentials: 'include',
    ...init,
    headers,
  });

  if (res.status === 204) {
    return undefined as T;
  }

  const text = await res.text();
  let parsed: unknown = null;
  if (text) {
    try {
      parsed = JSON.parse(text);
    } catch {
      parsed = text;
    }
  }

  if (!res.ok) {
    const root = (parsed && typeof parsed === 'object' ? parsed : {}) as Record<string, unknown>;
    const inner = (root.error && typeof root.error === 'object' ? root.error : root) as Record<string, unknown>;
    const msg =
      (typeof inner.message === 'string' && inner.message) ||
      (typeof root.message === 'string' && root.message) ||
      (typeof root.error === 'string' && root.error) ||
      `HTTP ${res.status}`;
    const code = typeof inner.code === 'string' ? inner.code : undefined;
    const pgSqlstate = typeof inner.pg_sqlstate === 'string' ? inner.pg_sqlstate : undefined;
    throw new ApiError(res.status, msg, code, pgSqlstate, inner.details ?? root);
  }

  return parsed as T;
}

function buildQuery(params: Record<string, string | number | boolean | undefined | null>): string {
  const sp = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) {
    if (v !== undefined && v !== null && v !== '') {
      sp.set(k, String(v));
    }
  }
  const str = sp.toString();
  return str ? `?${str}` : '';
}

export const api = {
  // 1. Auth & System Active Term
  getMe: async (): Promise<AuthSession | null> => {
    const session = await apiFetch<Partial<AuthSession>>('/api/v1/auth/me');
    if (!session?.authenticated || !session.user || !session.capabilities) {
      clearCsrfToken();
      return null;
    }
    setCsrfToken(session.csrf_token);
    return session as AuthSession;
  },
  getActiveTerm: () => apiFetch<ActiveTermInfo>('/api/v1/system/active-term'),
  login: async (payload: { email: string; password: string }) => {
    const session = await apiFetch<AuthSession>('/api/v1/auth/login', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
    setCsrfToken(session.csrf_token);
    return session;
  },
  logout: async () => {
    try {
      await apiFetch<void>('/api/v1/auth/logout', { method: 'POST' });
    } finally {
      clearCsrfToken();
    }
  },

  // 2. Campus Map & Buildings
  getCampusGeoJson: (params?: { date?: string; week?: number; start_min?: number; end_min?: number }) =>
    apiFetch<CampusGeoJson>(`/api/v1/map/campus.geojson${buildQuery(params ?? {})}`),
  getBuildings: (params?: { zone?: string; governance_tier?: string; date?: string; week?: number; start_min?: number; end_min?: number }) =>
    apiFetch<{ buildings: BuildingSummary[] }>(`/api/v1/buildings${buildQuery(params ?? {})}`),
  getBuildingDetail: (code: string, params?: { date?: string; week?: number; start_min?: number; end_min?: number }) =>
    apiFetch<BuildingDetail>(`/api/v1/buildings/${encodeURIComponent(code)}${buildQuery(params ?? {})}`),
  getClubs: (params?: { category?: string; q?: string }) =>
    apiFetch<{ clubs: StudentClub[] }>(`/api/v1/clubs${buildQuery(params ?? {})}`),

  // 3. Binary Room Availability & Room Schedule
  getRoomAvailability: (params: {
    date?: string;
    week?: number;
    day_of_week?: number;
    start_min?: number;
    end_min?: number;
    building?: string;
    kind?: string;
    min_cap?: number;
    q?: string;
    only_free?: boolean;
    availability?: string;
  }) => apiFetch<RoomAvailabilityResponse>(`/api/v1/rooms/availability${buildQuery(params)}`),

  getRoomSchedule: (code: string, params?: { date?: string; week?: number; day_of_week?: number }) =>
    apiFetch<RoomScheduleResponse>(
      `/api/v1/rooms/${encodeURIComponent(code)}/schedule${buildQuery(params ?? {})}`
    ),

  // 4. Smart Recommender & Bookings
  recommendRooms: (payload: {
    anchor_building_code: string;
    purpose: string;
    date: string;
    week?: number;
    start_min: number;
    end_min: number;
    attendees: number;
    required_equipment?: string[];
    preferred_equipment?: string[];
    preset?: string;
    limit?: number;
  }) =>
    apiFetch<RecommendationResponse>('/api/v1/recommendations/rooms', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  getBookings: (params?: { status?: string; purpose?: string; room_code?: string; mine_only?: boolean }) =>
    apiFetch<{ bookings: BookingRecord[] }>(`/api/v1/bookings${buildQuery(params ?? {})}`),

  createBooking: (payload: {
    room_id: string;
    purpose: string;
    title: string;
    description?: string;
    start_at: string;
    end_at: string;
    attendee_count: number;
    member_mssvs?: string[];
    club_id?: string | null;
    section_code?: string | null;
    has_external_guests?: boolean;
  }) =>
    apiFetch<BookingRecord>('/api/v1/bookings', { method: 'POST', body: JSON.stringify(payload) }),

  endorseBooking: (id: string, note: string) =>
    apiFetch<BookingRecord>(`/api/v1/bookings/${encodeURIComponent(id)}/endorse`, {
      method: 'POST',
      body: JSON.stringify({ note }),
    }),

  approveBooking: (id: string, note: string) =>
    apiFetch<BookingRecord>(`/api/v1/bookings/${encodeURIComponent(id)}/approve`, {
      method: 'POST',
      body: JSON.stringify({ note }),
    }),

  rejectBooking: (id: string, reason: string) =>
    apiFetch<BookingRecord>(`/api/v1/bookings/${encodeURIComponent(id)}/reject`, {
      method: 'POST',
      body: JSON.stringify({ reason }),
    }),

  cancelBooking: (id: string, reason?: string) =>
    apiFetch<BookingRecord>(`/api/v1/bookings/${encodeURIComponent(id)}/cancel`, {
      method: 'POST',
      body: JSON.stringify({ reason: reason ?? 'Người dùng hủy lịch' }),
    }),

  checkinBooking: (id: string, qrToken?: string | null) =>
    apiFetch<BookingRecord | Pick<BookingRecord, 'id' | 'room_code' | 'status' | 'checked_in_at'>>(`/api/v1/bookings/${encodeURIComponent(id)}/checkin`, {
      method: 'POST',
      body: JSON.stringify({ qr_token: qrToken ?? undefined }),
    }),

  // 5. Laboratories & Door PINs
  getLabs: (params?: { building?: string; unit?: string; security_level?: string; q?: string }) =>
    apiFetch<{ labs: LabItem[] }>(`/api/v1/labs${buildQuery(params ?? {})}`),

  getLabRoster: (labId: string) =>
    apiFetch<{ lab_id: string; entries: LabRosterEntry[] }>(
      `/api/v1/labs/${encodeURIComponent(labId)}/roster`
    ),

  addLabRoster: (
    labId: string,
    payload: { email?: string; student_or_staff_id?: string; access_source?: string; valid_until?: string }
  ) =>
    apiFetch<LabRosterEntry>(`/api/v1/labs/${encodeURIComponent(labId)}/roster`, {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  removeLabRoster: (labId: string, entryId: string) =>
    apiFetch<{
      revoked_entry_id: string;
      pin_auto_rotated: boolean;
      new_credential_id?: string | null;
      message_vi?: string;
    }>(`/api/v1/labs/${encodeURIComponent(labId)}/roster/${encodeURIComponent(entryId)}`, {
      method: 'DELETE',
    }),

  rotateLabPin: (labId: string, payload?: { rotation_reason?: string; valid_days?: number }) =>
    apiFetch<{
      credential_id: string;
      lab_id: string;
      valid_until?: string;
    }>(`/api/v1/labs/${encodeURIComponent(labId)}/credentials/rotate`, {
      method: 'POST',
      body: JSON.stringify(payload ?? { rotation_reason: 'manual_security_rotation', valid_days: 14 }),
    }),

  revealLabPin: (labId: string) =>
    apiFetch<LabPinRevealResponse>(`/api/v1/labs/${encodeURIComponent(labId)}/credentials/reveal`, {
      method: 'POST',
      body: JSON.stringify({}),
    }),

  getLabRevealAudit: (labId: string) =>
    apiFetch<{ entries: LabRevealAuditEntry[] } | LabRevealAuditEntry[]>(
      `/api/v1/labs/${encodeURIComponent(labId)}/reveal-audit`
    ),

  getLabExceptions: (params?: { lab_id?: string; status?: string }) =>
    apiFetch<{ exceptions: LabExceptionRequest[] } | { entries: LabExceptionRequest[] }>(
      `/api/v1/lab-exceptions${buildQuery(params ?? {})}`
    ),

  createLabException: (payload: {
    lab_id: string;
    justification: string;
    start_at: string;
    end_at: string;
    sponsor_lecturer_id?: string | null;
  }) =>
    apiFetch<LabExceptionRequest>('/api/v1/lab-exceptions', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  decideLabException: (id: string, payload: { decision: 'approve' | 'reject'; note?: string }) =>
    apiFetch<LabExceptionRequest>(`/api/v1/lab-exceptions/${encodeURIComponent(id)}/decide`, {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  // 6. Facility Incidents & Relocation
  getIncidents: (params?: {
    status?: string;
    severity?: string;
    category?: string;
    building?: string;
    assigned_tier?: string;
    room_code?: string;
  }) => apiFetch<{ incidents: FacilityIncident[] }>(`/api/v1/incidents${buildQuery(params ?? {})}`),

  createIncident: (payload: {
    room_code: string;
    qr_token?: string;
    category: string;
    severity: string;
    title: string;
    description: string;
  }) =>
    apiFetch<{
      merged_duplicate: boolean;
      incident: FacilityIncident | null;
    }>('/api/v1/incidents', { method: 'POST', body: JSON.stringify(payload) }),

  updateIncidentStatus: (id: string, payload: { status: string; resolution_note?: string }) =>
    apiFetch<FacilityIncident>(`/api/v1/incidents/${encodeURIComponent(id)}/status`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    }),

  relocatePreview: (incidentId: string) =>
    apiFetch<RelocationPreview>(`/api/v1/incidents/${encodeURIComponent(incidentId)}/relocate-preview`, {
      method: 'POST',
      body: JSON.stringify({}),
    }),

  relocateCommit: (
    incidentId: string,
    payload: {
      allocation_id?: string | null;
      target_room_id: string;
      title: string;
      start_at: string;
      end_at: string;
    }
  ) =>
    apiFetch<{
      relocated_allocation_id: string;
      from_room_code: string;
      to_room_code: string;
      incident_id: string;
    }>(`/api/v1/incidents/${encodeURIComponent(incidentId)}/relocate-commit`, {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  // 7. Security Schedule & Administration
  getSecurityRoster: (params?: { building_code?: string; date?: string }) =>
    apiFetch<{ entries: SecurityDoorRosterEntry[] }>(
      `/api/v1/security/door-roster${buildQuery(params ?? {})}`
    ),

  recordSecurityCheck: (payload: {
    room_id: string;
    allocation_id?: string | null;
    action: 'unlocked' | 'locked' | 'patrol';
    note?: string;
  }) =>
    apiFetch<{ id: string; room_id: string; action: string; checked_at: string }>(
      '/api/v1/security/door-checks',
      { method: 'POST', body: JSON.stringify(payload) }
    ),

  getAdminRoles: () => apiFetch<{ assignments: RoleAssignment[] }>('/api/v1/admin/roles'),

  assignAdminRole: (payload: {
    user_id?: string;
    user_email?: string;
    role: HustRoleCode;
    building_code?: string | null;
    school_code?: string | null;
    lab_id?: string | null;
    club_id?: string | null;
    library_zone?: string | null;
    trade_scope?: string | null;
  }) =>
    apiFetch<RoleAssignment>('/api/v1/admin/roles', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  revokeAdminRole: (id: string) =>
    apiFetch<{ revoked: boolean }>(`/api/v1/admin/roles/${encodeURIComponent(id)}`, {
      method: 'DELETE',
    }),

  getClubAuthorizations: () =>
    apiFetch<{ authorizations: ClubAuthorization[] }>('/api/v1/admin/club-authorizations'),

  grantClubAuthorization: (payload: {
    user_email?: string;
    student_or_staff_id?: string;
    club_id: string;
    valid_until?: string | null;
  }) =>
    apiFetch<ClubAuthorization>('/api/v1/admin/club-authorizations', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  revokeClubAuthorization: (id: string) =>
    apiFetch<{ revoked: boolean; id: string }>(
      `/api/v1/admin/club-authorizations/${encodeURIComponent(id)}`,
      { method: 'DELETE' }
    ),

  importTimetable: (file: File) => {
    const formData = new FormData();
    formData.append('file', file);
    return apiFetch<TimetableImportResult>('/api/v1/admin/timetable/import', {
      method: 'POST',
      body: formData,
    });
  },

  getAuditLog: (params?: { page?: number; page_size?: number; action?: string; resource_type?: string }) =>
    apiFetch<{ page: number; page_size: number; total: number; entries: AuditLogEntry[] }>(
      `/api/v1/audit${buildQuery(params ?? {})}`
    ),

  verifyAuditChain: () => apiFetch<AuditVerifyResult>('/api/v1/audit/verify'),
};

export function unwrapList<T>(data: unknown, ...keys: string[]): T[] {
  if (Array.isArray(data)) return data as T[];
  if (data && typeof data === 'object') {
    const obj = data as Record<string, unknown>;
    for (const k of [...keys, 'entries', 'items']) {
      if (Array.isArray(obj[k])) return obj[k] as T[];
    }
  }
  return [];
}
