import type { Locale, WorkspaceId } from './i18n';
import { ApiError, type RoomEquipment } from './api';

export type HustRoleCode =
  | 'student'
  | 'club_officer'
  | 'union_officer'
  | 'student_affairs'
  | 'lecturer'
  | 'ta_lab_assistant'
  | 'lab_manager'
  | 'school_office'
  | 'library_manager'
  | 'building_manager'
  | 'security_guard'
  | 'facilities_tech'
  | 'facilities_manager'
  | 'academic_affairs'
  | 'system_admin';

export interface RoleMeta {
  code: HustRoleCode;
  groupVi: string;
  groupEn: string;
  labelVi: string;
  labelEn: string;
  shortLabelVi: string;
  shortLabelEn: string;
  scopeHintVi: string;
  scopeHintEn: string;
  defaultTab: WorkspaceId;
  visibleTabs: WorkspaceId[];
}

export const HUST_ROLES: RoleMeta[] = [
  {
    code: 'student',
    groupVi: 'Sinh viên & Câu lạc bộ',
    groupEn: 'Students & Clubs',
    labelVi: 'Sinh viên',
    labelEn: 'Student',
    shortLabelVi: 'Sinh viên',
    shortLabelEn: 'Student',
    scopeHintVi: 'Tra cứu phòng học, đặt phòng nhóm Thư viện TQB và phòng thí nghiệm',
    scopeHintEn: 'Classroom search, Ta Quang Buu Library group study rooms, and assigned labs',
    defaultTab: 'rooms',
    visibleTabs: ['rooms', 'map', 'bookings', 'labs', 'incidents'],
  },
  {
    code: 'club_officer',
    groupVi: 'Sinh viên & Câu lạc bộ',
    groupEn: 'Students & Clubs',
    labelVi: 'Đại diện CLB (đã duyệt)',
    labelEn: 'Approved Club Officer',
    shortLabelVi: 'Đại diện CLB',
    shortLabelEn: 'Club Officer',
    scopeHintVi: 'Đăng ký mượn giảng đường và hội trường cho hoạt động CLB',
    scopeHintEn: 'Book lecture halls and auditoriums for approved club events',
    defaultTab: 'rooms',
    visibleTabs: ['rooms', 'map', 'bookings', 'incidents'],
  },
  {
    code: 'union_officer',
    groupVi: 'Sinh viên & Câu lạc bộ',
    groupEn: 'Students & Clubs',
    labelVi: 'Cán bộ Đoàn TN / Hội SV',
    labelEn: 'HUST Youth Union Officer',
    shortLabelVi: 'Đoàn TN / Hội SV',
    shortLabelEn: 'HUST Youth Union',
    scopeHintVi: 'Duyệt đại diện CLB và xác nhận đơn mượn phòng CLB',
    scopeHintEn: 'Authorize club officers and endorse student club room bookings',
    defaultTab: 'bookings',
    visibleTabs: ['bookings', 'rooms', 'map', 'incidents', 'admin'],
  },
  {
    code: 'student_affairs',
    groupVi: 'Sinh viên & Câu lạc bộ',
    groupEn: 'Students & Clubs',
    labelVi: 'Ban Công tác Sinh viên',
    labelEn: 'Department of Student Affairs',
    shortLabelVi: 'Ban CTSV',
    shortLabelEn: 'Student Affairs',
    scopeHintVi: 'C1-101 · Duyệt đại diện CLB và xác nhận sự kiện sinh viên',
    scopeHintEn: 'C1-101 · Authorize club officers and endorse student events',
    defaultTab: 'bookings',
    visibleTabs: ['bookings', 'rooms', 'map', 'incidents', 'admin'],
  },
  {
    code: 'lecturer',
    groupVi: 'Giảng dạy & Phòng thí nghiệm',
    groupEn: 'Faculty & Laboratories',
    labelVi: 'Giảng viên',
    labelEn: 'Lecturer',
    shortLabelVi: 'Giảng viên',
    shortLabelEn: 'Lecturer',
    scopeHintVi: 'Tra cứu phòng, đăng ký học bù và duyệt sinh viên vào phòng thí nghiệm',
    scopeHintEn: 'Classroom search, make-up class bookings, and laboratory access approval',
    defaultTab: 'rooms',
    visibleTabs: ['rooms', 'map', 'bookings', 'labs', 'incidents'],
  },
  {
    code: 'ta_lab_assistant',
    groupVi: 'Giảng dạy & Phòng thí nghiệm',
    groupEn: 'Faculty & Laboratories',
    labelVi: 'Trợ giảng / KTV Phòng thí nghiệm',
    labelEn: 'TA / Lab Assistant',
    shortLabelVi: 'Trợ giảng / KTV',
    shortLabelEn: 'TA / Lab Assistant',
    scopeHintVi: 'Hỗ trợ thiết bị và ca thực hành phòng thí nghiệm',
    scopeHintEn: 'Support laboratory equipment and practical sessions',
    defaultTab: 'labs',
    visibleTabs: ['labs', 'incidents', 'rooms', 'map'],
  },
  {
    code: 'lab_manager',
    groupVi: 'Giảng dạy & Phòng thí nghiệm',
    groupEn: 'Faculty & Laboratories',
    labelVi: 'Trưởng phòng thí nghiệm',
    labelEn: 'Lab Manager',
    shortLabelVi: 'Trưởng phòng TN',
    shortLabelEn: 'Lab Manager',
    scopeHintVi: 'Quản lý mã PIN cửa, thành viên và đơn xin vào phòng thí nghiệm',
    scopeHintEn: 'Manage door PINs, laboratory roster, and access requests',
    defaultTab: 'labs',
    visibleTabs: ['labs', 'incidents', 'rooms', 'map'],
  },
  {
    code: 'school_office',
    groupVi: 'Giảng dạy & Phòng thí nghiệm',
    groupEn: 'Faculty & Laboratories',
    labelVi: 'Văn phòng Trường / Khoa',
    labelEn: 'School / Faculty Office',
    shortLabelVi: 'VP Trường / Khoa',
    shortLabelEn: 'School Office',
    scopeHintVi: 'Hỗ trợ mượn phòng học bù và phòng thí nghiệm theo đơn vị',
    scopeHintEn: 'Coordinate make-up classrooms and unit laboratories',
    defaultTab: 'rooms',
    visibleTabs: ['rooms', 'map', 'bookings', 'labs', 'incidents'],
  },
  {
    code: 'library_manager',
    groupVi: 'Vận hành & Cơ sở vật chất',
    groupEn: 'Operations & Facilities',
    labelVi: 'Quản lý Thư viện TQB',
    labelEn: 'Ta Quang Buu Library Manager',
    shortLabelVi: 'Thư viện TQB',
    shortLabelEn: 'Ta Quang Buu Library',
    scopeHintVi: 'Quản lý phòng học nhóm P.501–508 và tầng 10 Thư viện TQB',
    scopeHintEn: 'Manage group study rooms P.501–508 and Ta Quang Buu Library floor 10',
    defaultTab: 'bookings',
    visibleTabs: ['bookings', 'rooms', 'map', 'incidents'],
  },
  {
    code: 'building_manager',
    groupVi: 'Vận hành & Cơ sở vật chất',
    groupEn: 'Operations & Facilities',
    labelVi: 'Ban Quản lý Tòa nhà',
    labelEn: 'Building Management Board (C7/B1/D8)',
    shortLabelVi: 'Ban QLTN',
    shortLabelEn: 'Building Board',
    scopeHintVi: 'Quản lý vận hành tòa nhà C7, B1 hoặc D8',
    scopeHintEn: 'Building operations for C7, B1, or D8',
    defaultTab: 'map',
    visibleTabs: ['map', 'rooms', 'bookings', 'incidents', 'security'],
  },
  {
    code: 'security_guard',
    groupVi: 'Vận hành & Cơ sở vật chất',
    groupEn: 'Operations & Facilities',
    labelVi: 'Tổ Bảo vệ',
    labelEn: 'Campus Security Guard',
    shortLabelVi: 'Tổ Bảo vệ',
    shortLabelEn: 'Campus Security',
    scopeHintVi: 'Theo dõi lịch mở và khóa cửa phòng học theo ngày',
    scopeHintEn: 'Daily classroom unlock and lock schedule',
    defaultTab: 'security',
    visibleTabs: ['security', 'map', 'incidents'],
  },
  {
    code: 'facilities_tech',
    groupVi: 'Vận hành & Cơ sở vật chất',
    groupEn: 'Operations & Facilities',
    labelVi: 'Kỹ thuật viên Ban CSVC',
    labelEn: 'Department of Facilities Technician',
    shortLabelVi: 'Kỹ thuật CSVC',
    shortLabelEn: 'Facilities Tech',
    scopeHintVi: 'Tiếp nhận và sửa chữa thiết bị phòng học bị hỏng',
    scopeHintEn: 'Repair reported classroom and campus equipment issues',
    defaultTab: 'incidents',
    visibleTabs: ['incidents', 'map', 'rooms', 'security'],
  },
  {
    code: 'facilities_manager',
    groupVi: 'Vận hành & Cơ sở vật chất',
    groupEn: 'Operations & Facilities',
    labelVi: 'Ban Cơ sở vật chất',
    labelEn: 'Department of Facilities Manager',
    shortLabelVi: 'Ban CSVC',
    shortLabelEn: 'Department of Facilities',
    scopeHintVi: 'C1-120 · Điều phối bảo trì, duyệt phòng và đổi phòng thay thế',
    scopeHintEn: 'C1-120 · Coordinate maintenance, room approvals, and relocations',
    defaultTab: 'incidents',
    visibleTabs: ['incidents', 'bookings', 'map', 'rooms', 'security'],
  },
  {
    code: 'academic_affairs',
    groupVi: 'Ban Đào tạo & Quản trị',
    groupEn: 'Academic Affairs & Admin',
    labelVi: 'Ban Đào tạo',
    labelEn: 'Department of Academic Affairs',
    shortLabelVi: 'Ban Đào tạo',
    shortLabelEn: 'Academic Affairs',
    scopeHintVi: 'C1-202 · Đồng bộ thời khóa biểu Excel (.xlsx) và duyệt phòng học bù',
    scopeHintEn: 'C1-202 · Excel (.xlsx) timetable sync and make-up class approvals',
    defaultTab: 'admin',
    visibleTabs: ['admin', 'bookings', 'rooms', 'map', 'incidents'],
  },
  {
    code: 'system_admin',
    groupVi: 'Ban Đào tạo & Quản trị',
    groupEn: 'Academic Affairs & Admin',
    labelVi: 'Quản trị hệ thống',
    labelEn: 'System Administrator',
    shortLabelVi: 'Quản trị viên',
    shortLabelEn: 'System Admin',
    scopeHintVi: 'Quản lý RBAC, đồng bộ TKB và nhật ký hoạt động',
    scopeHintEn: 'Role management (RBAC), timetable sync, and activity log',
    defaultTab: 'admin',
    visibleTabs: ['admin', 'rooms', 'map', 'incidents', 'security'],
  },
];

export const ROLE_MAP: Record<HustRoleCode, RoleMeta> = HUST_ROLES.reduce(
  (acc, item) => {
    acc[item.code] = item;
    return acc;
  },
  {} as Record<HustRoleCode, RoleMeta>
);

export const HUST_UNIT_EN_NAMES: Record<string, string> = {
  SCLS: 'School of Chemistry and Life Sciences',
  SEM: 'School of Economics and Management',
  SEEE: 'School of Electrical and Electronic Engineering',
  SOICT: 'School of Information and Communication Technology',
  SMSE: 'School of Materials Science and Engineering',
  SME: 'School of Mechanical Engineering',
  FAMI: 'Faculty of Mathematics and Informatics',
  FED: 'Faculty of Education',
  FEP: 'Faculty of Engineering Physics',
  FOFL: 'Faculty of Foreign Languages',
  SOFL: 'Faculty of Foreign Languages',
  FPT: 'Faculty of Political Theory',
  PE: 'Faculty of Physical Education',
  GDTC: 'Faculty of Physical Education',
  NDSE: 'Faculty of National Defense and Security Education',
  GDQP: 'Faculty of National Defense and Security Education',
  TQB: 'Ta Quang Buu Library',
  CSVC: 'Department of Facilities',
  DT: 'Department of Academic Affairs',
  CTSV: 'Department of Student Affairs',
};

export function formatUnitLabel(
  code: string | null | undefined,
  nameVi?: string | null,
  nameEn?: string | null,
  locale: Locale = 'vi'
): string {
  if (locale === 'en') {
    if (nameEn && !hasVietnameseDiacritics(nameEn)) return nameEn;
    if (code) {
      const mapped = HUST_UNIT_EN_NAMES[code.trim().toUpperCase()];
      if (mapped) return mapped;
      return code;
    }
    return '';
  }
  return nameVi || code || '';
}

export const HUST_EQUIPMENT_CATEGORIES = [
  { code: 'projector', labelVi: 'Máy chiếu', labelEn: 'Projector' },
  { code: 'ac', labelVi: 'Điều hòa', labelEn: 'Air conditioning' },
  { code: 'audio_mic', labelVi: 'Âm thanh', labelEn: 'Audio / Microphone' },
  { code: 'electrical', labelVi: 'Điện / Chiếu sáng', labelEn: 'Electrical / Lighting' },
  { code: 'desk_chair', labelVi: 'Bàn ghế / Cửa', labelEn: 'Furniture / Doors' },
  { code: 'wifi_network', labelVi: 'Mạng / Wi-Fi', labelEn: 'Network / Wi-Fi' },
  { code: 'lab_pc_rig', labelVi: 'Thiết bị thí nghiệm', labelEn: 'Laboratory equipment' },
  { code: 'smart_lock', labelVi: 'Khóa điện tử', labelEn: 'Smart lock' },
  { code: 'whiteboard_chalk', labelVi: 'Khác', labelEn: 'Other' },
] as const;

export const HUST_ZONES = [
  { id: 'all', labelVi: 'Toàn trường', labelEn: 'All campus', center: [105.8435, 21.0046] as [number, number], zoom: 16.0 },
  { id: 'C', labelVi: 'Khu C', labelEn: 'Zone C', center: [105.8435, 21.0060] as [number, number], zoom: 17.2 },
  { id: 'D', labelVi: 'Khu D', labelEn: 'Zone D', center: [105.8432, 21.0042] as [number, number], zoom: 17.2 },
  { id: 'TQB', labelVi: 'Thư viện TQB', labelEn: 'Ta Quang Buu Library', center: [105.8440, 21.0043] as [number, number], zoom: 17.7 },
  { id: 'B', labelVi: 'Khu B', labelEn: 'Zone B', center: [105.8468, 21.0048] as [number, number], zoom: 16.9 },
  { id: 'TC', labelVi: 'Khu TC', labelEn: 'Zone TC', center: [105.8467, 21.0028] as [number, number], zoom: 17.1 },
] as const;

export const HUST_SIDEBAR_BUILDINGS = [
  { id: 'ALL', labelVi: 'Tất cả tòa nhà', labelEn: 'All buildings' },
  { id: 'C7', labelVi: 'Tòa C7', labelEn: 'Building C7' },
  { id: 'B1', labelVi: 'Tòa B1', labelEn: 'Building B1' },
  { id: 'D3', labelVi: 'Nhà D3', labelEn: 'Building D3' },
  { id: 'D3-5', labelVi: 'Nhà D3-5', labelEn: 'Building D3-5' },
  { id: 'D5', labelVi: 'Nhà D5', labelEn: 'Building D5' },
  { id: 'D6', labelVi: 'Nhà D6', labelEn: 'Building D6' },
  { id: 'D7', labelVi: 'Nhà D7', labelEn: 'Building D7' },
  { id: 'D8', labelVi: 'Tòa D8', labelEn: 'Building D8' },
  { id: 'D9', labelVi: 'Nhà D9', labelEn: 'Building D9' },
  { id: 'TQB', labelVi: 'Thư viện TQB', labelEn: 'Ta Quang Buu Library' },
  { id: 'TC', labelVi: 'Nhà TC', labelEn: 'Building TC' },
  { id: 'KHU_C', labelVi: 'Khu C (C1–C5, C9, C10)', labelEn: 'Zone C (C1–C5, C9, C10)' },
  { id: 'T', labelVi: 'Nhà T', labelEn: 'Building T' },
] as const;

export const KHU_C_BUILDINGS = new Set(['C1', 'C2', 'C3', 'C4', 'C5', 'C9', 'C10']);

export const HUST_SHIFTS = [
  { id: 'morning', labelVi: 'Sáng (06:45–11:45)', labelEn: 'Morning (06:45–11:45)', start: 405, end: 705 },
  { id: 'afternoon', labelVi: 'Chiều (12:30–17:30)', labelEn: 'Afternoon (12:30–17:30)', start: 750, end: 1050 },
  { id: 'evening', labelVi: 'Tối (17:30–21:30)', labelEn: 'Evening (17:30–21:30)', start: 1050, end: 1290 },
  { id: 'fullday', labelVi: 'Cả ngày (06:45–21:30)', labelEn: 'Full day (06:45–21:30)', start: 405, end: 1290 },
] as const;

export const HUST_TIME_OPTIONS: number[] = [
  405, 450, 505, 540, 560, 605, 615, 660, 705, 750, 795, 850, 895, 905, 960, 1005, 1050, 1080, 1110, 1170, 1200, 1230, 1290,
];

export const GOVERNED_BUILDINGS = new Set(['C7', 'B1', 'D8']);

export function hasVietnameseDiacritics(text: string): boolean {
  return /[àáảãạăằắẳẵặâầấẩẫậđèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵ]/i.test(text);
}

export function minutesToHHMM(min: number): string {
  const clamped = Math.max(0, Math.min(23 * 60 + 59, Math.round(min)));
  const h = Math.floor(clamped / 60);
  const m = clamped % 60;
  return `${String(h).padStart(2, '0')}:${String(m).padStart(2, '0')}`;
}

export function hhmmToMinutes(hhmm: string): number {
  const parts = hhmm.split(':');
  const h = Number(parts[0] ?? 0);
  const m = Number(parts[1] ?? 0);
  return h * 60 + m;
}

export function formatDay(dayOfWeek: number, locale: Locale = 'vi'): string {
  if (locale === 'en') {
    const enMap: Record<number, string> = {
      2: 'Mon',
      3: 'Tue',
      4: 'Wed',
      5: 'Thu',
      6: 'Fri',
      7: 'Sat',
      8: 'Sun',
    };
    return enMap[dayOfWeek] ?? `Day ${dayOfWeek}`;
  }
  const viMap: Record<number, string> = {
    2: 'Thứ 2',
    3: 'Thứ 3',
    4: 'Thứ 4',
    5: 'Thứ 5',
    6: 'Thứ 6',
    7: 'Thứ 7',
    8: 'Chủ nhật',
  };
  return viMap[dayOfWeek] ?? `T${dayOfWeek}`;
}

export function getDefaultHustDate(): string {
  return '2026-09-21';
}

export function formatDateVi(isoDate: string): string {
  if (!isoDate) return '';
  const match = /^(\d{4})-(\d{2})-(\d{2})/.exec(isoDate.trim());
  if (!match) return isoDate;
  return `${match[3]}/${match[2]}/${match[1]}`;
}

export function formatDateWithWeekdayVi(isoDate: string, locale: Locale = 'vi'): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})/.exec(isoDate.trim());
  if (!match) return isoDate;
  const dt = new Date(Date.UTC(Number(match[1]), Number(match[2]) - 1, Number(match[3])));
  const jsDay = dt.getUTCDay();
  const formatted = `${match[3]}/${match[2]}/${match[1]}`;
  if (locale === 'en') {
    const enDays = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
    return `${enDays[jsDay]}, ${formatted}`;
  }
  const viDays = ['Chủ nhật', 'Thứ 2', 'Thứ 3', 'Thứ 4', 'Thứ 5', 'Thứ 6', 'Thứ 7'];
  return `${viDays[jsDay]}, ${formatted}`;
}

export function shiftIsoDate(isoDate: string, deltaDays: number): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})/.exec(isoDate.trim());
  if (!match) return getDefaultHustDate();
  const dt = new Date(Date.UTC(Number(match[1]), Number(match[2]) - 1, Number(match[3]) + deltaDays));
  const y = dt.getUTCFullYear();
  const m = String(dt.getUTCMonth() + 1).padStart(2, '0');
  const d = String(dt.getUTCDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

/**
 * Official HUST building governance labels:
 * - C7, B1, D8 -> Ban QLTN <code/> / Building Management Board (<code/>)
 * - TQB -> Thư viện TQB / Ta Quang Buu Library
 * - All others -> Ban Cơ sở vật chất / Department of Facilities
 */
export function formatGovernanceLabel(
  buildingCode: string,
  hasBuildingManager?: boolean,
  locale: Locale = 'vi'
): string {
  const code = buildingCode.trim().toUpperCase();
  if (code === 'TQB') return locale === 'vi' ? 'Thư viện TQB' : 'Ta Quang Buu Library';
  const governed = hasBuildingManager ?? GOVERNED_BUILDINGS.has(code);
  if (governed && GOVERNED_BUILDINGS.has(code)) {
    return locale === 'vi' ? `Ban QLTN ${code}` : `Building Management Board (${code})`;
  }
  return locale === 'vi' ? 'Ban Cơ sở vật chất' : 'Department of Facilities';
}

export function formatGateLabel(
  code: string | null | undefined,
  nameVi?: string | null,
  nameEn?: string | null,
  locale: Locale = 'vi'
): string {
  const key = (code ?? '').trim().toUpperCase();
  const map: Record<string, { vi: string; en: string }> = {
    GATE_DCV_MAIN: {
      vi: 'Cổng Chính Số 1 Đại Cồ Việt',
      en: 'Main Gate - No. 1 Dai Co Viet',
    },
    GATE_DCV_C2: {
      vi: 'Cổng Đại Cồ Việt (Cổng C2)',
      en: 'Dai Co Viet Gate (C2)',
    },
    GATE_PARABOL: {
      vi: 'Cổng Parabol (Giải Phóng)',
      en: 'Parabol Gate (Giai Phong)',
    },
    GATE_TDN: {
      vi: 'Cổng Trần Đại Nghĩa',
      en: 'Tran Dai Nghia Gate',
    },
  };
  if (map[key]) return map[key]![locale];
  if (locale === 'en') {
    return nameEn && !hasVietnameseDiacritics(nameEn) ? nameEn : 'Campus Gate';
  }
  return nameVi || 'Cổng trường';
}

export function formatRoomEquipment(eq?: RoomEquipment, locale: Locale = 'vi'): string {
  if (!eq) return locale === 'vi' ? 'Tiêu chuẩn' : 'Standard';
  const items: string[] = [];
  if (eq.projector) items.push(locale === 'vi' ? 'Máy chiếu' : 'Projector');
  if (eq.ac) items.push(locale === 'vi' ? 'Điều hòa' : 'AC');
  if (eq.mic) items.push(locale === 'vi' ? 'Âm thanh' : 'Audio');
  if (eq.smart_lock) items.push(locale === 'vi' ? 'Khóa điện tử' : 'Smart lock');
  if (eq.pc_count && eq.pc_count > 0) {
    items.push(locale === 'vi' ? `${eq.pc_count} máy tính` : `${eq.pc_count} PCs`);
  }
  return items.length > 0 ? items.join(', ') : locale === 'vi' ? 'Tiêu chuẩn' : 'Standard';
}

export function formatRoomKind(kind: string, locale: Locale = 'vi'): string {
  const map: Record<string, { vi: string; en: string }> = {
    classroom: { vi: 'Phòng học', en: 'Classroom' },
    lecture_hall: { vi: 'Giảng đường', en: 'Lecture Hall' },
    lab: { vi: 'Phòng thí nghiệm', en: 'Laboratory' },
    tqb_group_study: { vi: 'Phòng nhóm TQB', en: 'Library Group Study Room' },
    auditorium: { vi: 'Hội trường', en: 'Auditorium' },
    workshop: { vi: 'Xưởng thực hành', en: 'Workshop' },
    sports: { vi: 'Thể chất', en: 'Sports Facility' },
    meeting: { vi: 'Phòng họp', en: 'Meeting Room' },
  };
  return map[kind]?.[locale] ?? humanizeCode(kind);
}

export function formatRoleLabel(role: string | null | undefined, locale: Locale = 'vi'): string {
  if (!role) return locale === 'vi' ? 'Hệ thống' : 'System';
  const found = ROLE_MAP[role as HustRoleCode];
  if (found) return locale === 'vi' ? found.labelVi : found.labelEn;
  if (role === 'system') return locale === 'vi' ? 'Hệ thống' : 'System';
  return humanizeCode(role);
}

export function formatSmartLockProvider(provider: string | null | undefined, locale: Locale = 'vi'): string {
  const key = (provider ?? '').toLowerCase();
  if (key.includes('salto') || key.includes('rfid') || key.includes('hikvision')) {
    return locale === 'vi' ? 'Khóa thẻ từ' : 'Keycard lock';
  }
  if (key.includes('yale') || key.includes('keypad')) {
    return locale === 'vi' ? 'Khóa mã PIN' : 'Keypad PIN lock';
  }
  return locale === 'vi' ? 'Khóa điện tử' : 'Smart lock';
}

export function formatBuildingMarkerLabel(code: string, locale: Locale = 'vi'): string {
  const upper = code.trim().toUpperCase();
  const map: Record<string, { vi: string; en: string }> = {
    B6_HALL: { vi: 'HT B6', en: 'B6 Hall' },
    NTD: { vi: 'NTĐ', en: 'Sports Hall' },
    T: { vi: 'Nhà T', en: 'Bldg T' },
    B3: { vi: 'KTX B3', en: 'Dorm B3' },
    B4: { vi: 'Nhà B4', en: 'Bldg B4' },
    B5: { vi: 'KTX B5', en: 'Dorm B5' },
    B5B: { vi: 'KTX B5b', en: 'Dorm B5b' },
    B6: { vi: 'KTX B6', en: 'Dorm B6' },
    B7: { vi: 'KTX B7', en: 'Dorm B7' },
    B7BIS: { vi: 'KTX B7bis', en: 'Dorm B7bis' },
    B8: { vi: 'KTX B8', en: 'Dorm B8' },
    B9: { vi: 'KTX B9', en: 'Dorm B9' },
    B10: { vi: 'KTX B10', en: 'Dorm B10' },
    B13: { vi: 'KTX B13', en: 'Dorm B13' },
    B13B: { vi: 'KTX B13b', en: 'Dorm B13b' },
    A2_KTX: { vi: 'KTX A2', en: 'Dorm A2' },
    A3_KTX: { vi: 'KTX A3', en: 'Dorm A3' },
    'NHA A': { vi: 'Nhà A', en: 'Bldg A' },
    'NHA B': { vi: 'Nhà B', en: 'Bldg B' },
    'NHÀ A': { vi: 'Nhà A', en: 'Bldg A' },
    'NHÀ B': { vi: 'Nhà B', en: 'Bldg B' },
    NHA_A: { vi: 'Nhà A', en: 'Bldg A' },
    NHA_B: { vi: 'Nhà B', en: 'Bldg B' },
    SANB7: { vi: 'Sân B7', en: 'B7 Yard' },
    SAN_B7: { vi: 'Sân B7', en: 'B7 Yard' },
    'SÂN B7': { vi: 'Sân B7', en: 'B7 Yard' },
    SANB13: { vi: 'Sân B13', en: 'B13 Yard' },
    SAN_B13: { vi: 'Sân B13', en: 'B13 Yard' },
    'SÂN B13': { vi: 'Sân B13', en: 'B13 Yard' },
    'SAN KTX': { vi: 'Sân KTX', en: 'Dorm Yard' },
    SAN_KTX: { vi: 'Sân KTX', en: 'Dorm Yard' },
    'SÂN KTX': { vi: 'Sân KTX', en: 'Dorm Yard' },
    'SÂN PICKLEBALL': { vi: 'Sân Pickleball', en: 'Pickleball Court' },
    'SAN PICKLEBALL': { vi: 'Sân Pickleball', en: 'Pickleball Court' },
    SAN_PICKLEBALL: { vi: 'Sân Pickleball', en: 'Pickleball Court' },
    PICKLEBALL: { vi: 'Sân Pickleball', en: 'Pickleball Court' },
    TT_PHUC_VU: { vi: 'TTPV', en: 'Service Center' },
    NHA_KHACH: { vi: 'Nhà khách', en: 'Guest House' },
    NHA_AN_A15: { vi: 'A1-5', en: 'A1-5' },
    ALUMNI_HOUSE: { vi: 'Nhà CSV', en: 'Alumni House' },
    DIGITAL_HUB: { vi: 'Digital Hub', en: 'Digital Hub' },
  };
  if (map[upper]) return map[upper]![locale];
  if (locale === 'en' && upper.includes('PICKLEBALL')) return 'Pickleball Court';
  if (locale === 'en' && hasVietnameseDiacritics(code)) {
    const stripped = code
      .normalize('NFD')
      .replace(/[\u0300-\u036f]/g, '')
      .replace(/đ/g, 'd')
      .replace(/Đ/g, 'D')
      .replace(/_/g, ' ')
      .trim();
    return stripped
      .replace(/^SAN\s+/i, 'Court ')
      .replace(/^NHA\s+/i, 'Bldg ')
      .replace(/^HOI TRUONG\s+/i, 'Hall ');
  }
  return upper.includes('_') ? upper.replace(/_/g, ' ') : code;
}

export function formatLabDisplayName(
  lab: { name_vi: string; name_en?: string | null; room_code: string; unit_code?: string | null },
  locale: Locale = 'vi'
): string {
  if (locale === 'en') {
    if (lab.name_en && !hasVietnameseDiacritics(lab.name_en)) return lab.name_en;
    const unit = lab.unit_code ? ` (${lab.unit_code})` : '';
    return `Laboratory ${lab.room_code}${unit}`;
  }
  return lab.name_vi;
}

export function formatClubDisplayName(
  club: { code?: string; name_vi: string; name_en?: string | null },
  locale: Locale = 'vi'
): string {
  if (locale === 'en') {
    if (club.name_en && !hasVietnameseDiacritics(club.name_en)) return club.name_en;
    return club.code ? `${club.code} Student Club` : 'Student Club';
  }
  return club.name_vi;
}

export function sanitizeLabEquipment(
  summary: string | null | undefined,
  provider: string | null | undefined,
  workstationCount: number | undefined,
  workingWorkstations: number | undefined,
  locale: Locale = 'vi'
): string {
  const lockLabel = formatSmartLockProvider(provider, locale);
  if (locale === 'en') {
    const parts: string[] = [lockLabel];
    if (workstationCount && workstationCount > 0) {
      const ok = workingWorkstations ?? workstationCount;
      parts.push(
        ok === workstationCount
          ? `${workstationCount} workstations`
          : `${ok}/${workstationCount} workstations`
      );
    }
    parts.push('HUST Wi-Fi');
    return parts.join(', ');
  }
  if (!summary) {
    const parts: string[] = [lockLabel];
    if (workstationCount && workstationCount > 0) {
      const ok = workingWorkstations ?? workstationCount;
      parts.push(`${ok}/${workstationCount} máy trạm`);
    }
    return parts.join(', ');
  }
  let cleaned = summary
    .replace(/Smart\s+lock\s*(?:\([^)]*\))?/gi, lockLabel)
    .replace(/Khóa\s+TTLock\s*(?:Wi-Fi)?/gi, lockLabel)
    .replace(/\([a-z0-9]+_[a-z0-9_]+\)/gi, '')
    .replace(/\b[a-z]+_[a-z0-9_]+\b/gi, lockLabel)
    .replace(/\btrạm\s+máy\b/gi, 'máy trạm');
  if (provider && cleaned.toLowerCase().includes(provider.toLowerCase())) {
    cleaned = cleaned.replace(
      new RegExp(provider.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'gi'),
      lockLabel
    );
  }
  cleaned = cleaned
    .replace(/\s+,/g, ',')
    .replace(/,\s*,+/g, ', ')
    .replace(/\s{2,}/g, ' ')
    .replace(/^,\s*|,\s*$/g, '')
    .trim();
  return cleaned || lockLabel;
}

export function formatIncidentTier(tier: string | null | undefined, locale: Locale = 'vi'): string {
  const map: Record<string, { vi: string; en: string }> = {
    building_manager: { vi: 'Ban QLTN', en: 'Building Management Board' },
    lab_manager: { vi: 'Trưởng phòng thí nghiệm', en: 'Lab Manager' },
    library_manager: { vi: 'Thư viện TQB', en: 'Ta Quang Buu Library' },
    facilities_manager: { vi: 'Ban Cơ sở vật chất', en: 'Department of Facilities' },
  };
  if (!tier) return locale === 'vi' ? 'Ban Cơ sở vật chất' : 'Department of Facilities';
  return map[tier]?.[locale] ?? humanizeCode(tier);
}

export function formatIncidentSeverity(
  severity: string,
  locale: Locale = 'vi'
): { label: string; tone: 'err' | 'warn' | 'neutral' } {
  switch (severity) {
    case 'critical':
      return { label: locale === 'vi' ? 'Khẩn cấp' : 'Urgent', tone: 'err' };
    case 'high':
      return { label: locale === 'vi' ? 'Cao' : 'High', tone: 'warn' };
    case 'medium':
      return { label: locale === 'vi' ? 'Trung bình' : 'Medium', tone: 'neutral' };
    case 'low':
      return { label: locale === 'vi' ? 'Thấp' : 'Low', tone: 'neutral' };
    default:
      return { label: humanizeCode(severity), tone: 'neutral' };
  }
}

export function formatIncidentStatus(
  status: string,
  locale: Locale = 'vi'
): { label: string; tone: 'err' | 'warn' | 'busy' | 'free' | 'neutral' } {
  switch (status) {
    case 'open':
      return { label: locale === 'vi' ? 'Mới tiếp nhận' : 'Open', tone: 'err' };
    case 'triaged':
      return { label: locale === 'vi' ? 'Đã phân loại' : 'Triaged', tone: 'warn' };
    case 'in_progress':
      return { label: locale === 'vi' ? 'Đang sửa chữa' : 'In progress', tone: 'busy' };
    case 'escalated_csvc':
      return {
        label: locale === 'vi' ? 'Chuyển Ban CSVC' : 'Escalated to Department of Facilities',
        tone: 'warn',
      };
    case 'resolved':
      return { label: locale === 'vi' ? 'Đã khắc phục' : 'Resolved', tone: 'free' };
    case 'closed':
      return { label: locale === 'vi' ? 'Đã đóng' : 'Closed', tone: 'neutral' };
    default:
      return { label: humanizeCode(status), tone: 'neutral' };
  }
}

export function formatBookingStatus(
  status: string,
  locale: Locale = 'vi'
): { label: string; tone: 'free' | 'warn' | 'busy' | 'err' | 'neutral' } {
  switch (status) {
    case 'pending_endorsement':
      return {
        label: locale === 'vi' ? 'Chờ Đoàn TN / CTSV xác nhận' : 'Pending endorsement',
        tone: 'warn',
      };
    case 'pending_approval':
      return {
        label: locale === 'vi' ? 'Chờ duyệt' : 'Pending approval',
        tone: 'busy',
      };
    case 'approved':
      return {
        label: locale === 'vi' ? 'Đã duyệt' : 'Approved',
        tone: 'free',
      };
    case 'checked_in':
      return {
        label: locale === 'vi' ? 'Đã nhận phòng' : 'Checked in',
        tone: 'free',
      };
    case 'rejected':
      return {
        label: locale === 'vi' ? 'Từ chối' : 'Rejected',
        tone: 'err',
      };
    case 'cancelled':
      return {
        label: locale === 'vi' ? 'Đã hủy' : 'Cancelled',
        tone: 'neutral',
      };
    case 'no_show_released':
      return {
        label: locale === 'vi' ? 'Hủy do quá giờ nhận' : 'Released (no-show)',
        tone: 'err',
      };
    default:
      return { label: humanizeCode(status), tone: 'neutral' };
  }
}

export function formatLabExceptionStatus(
  status: string,
  locale: Locale = 'vi'
): { label: string; tone: 'free' | 'warn' | 'err' | 'neutral' } {
  switch (status) {
    case 'pending_sponsor':
      return {
        label: locale === 'vi' ? 'Chờ giảng viên duyệt' : 'Pending lecturer',
        tone: 'warn',
      };
    case 'pending_lab_manager':
      return {
        label: locale === 'vi' ? 'Chờ duyệt' : 'Pending approval',
        tone: 'warn',
      };
    case 'approved':
      return { label: locale === 'vi' ? 'Đã duyệt' : 'Approved', tone: 'free' };
    case 'rejected':
      return { label: locale === 'vi' ? 'Từ chối' : 'Rejected', tone: 'err' };
    case 'cancelled':
      return { label: locale === 'vi' ? 'Đã hủy' : 'Cancelled', tone: 'neutral' };
    case 'expired':
      return { label: locale === 'vi' ? 'Đã hết hạn' : 'Expired', tone: 'neutral' };
    default:
      return { label: humanizeCode(status), tone: 'neutral' };
  }
}

export function formatLabAccessSource(source: string | null | undefined, locale: Locale = 'vi'): string {
  const map: Record<string, { vi: string; en: string }> = {
    course_enrollment: { vi: 'Theo học phần', en: 'Course enrollment' },
    research_member: { vi: 'Thành viên nghiên cứu', en: 'Research member' },
    approved_exception: { vi: 'Đơn đã duyệt', en: 'Approved request' },
    lab_staff: { vi: 'Cán bộ phòng TN', en: 'Lab staff' },
  };
  if (!source) return locale === 'vi' ? 'Thành viên' : 'Member';
  return map[source]?.[locale] ?? humanizeCode(source);
}

export function formatRevealOutcome(
  outcome: string | null | undefined,
  locale: Locale = 'vi'
): { label: string; tone: 'free' | 'err' | 'warn' } {
  const v = (outcome ?? 'revealed').toLowerCase();
  if (v.includes('rate_limited')) {
    return { label: locale === 'vi' ? 'Vượt giới hạn' : 'Rate limited', tone: 'warn' };
  }
  if (v.includes('denied') || v === 'forbidden') {
    return { label: locale === 'vi' ? 'Từ chối' : 'Denied', tone: 'err' };
  }
  return { label: locale === 'vi' ? 'Thành công' : 'Allowed', tone: 'free' };
}

export function formatDenialReason(reason: string | null | undefined, locale: Locale = 'vi'): string {
  if (!reason) return '';
  const map: Record<string, { vi: string; en: string }> = {
    outside_pin_window: { vi: 'Ngoài khung giờ được phép xem mã PIN', en: 'Outside permitted access window' },
    not_on_roster: { vi: 'Không có trong danh sách thành viên', en: 'Not on authorized member list' },
    role_not_allowed: { vi: 'Vai trò không được phép xem mã PIN', en: 'Role not permitted to view door PIN' },
    rate_limited: { vi: 'Quá 3 lần xem trong 15 phút', en: 'Exceeded 3 views per 15 minutes' },
    forbidden: { vi: 'Không có quyền truy cập', en: 'Access denied' },
  };
  if (map[reason]) return map[reason]![locale];
  if (locale === 'en' && hasVietnameseDiacritics(reason)) return 'Access denied';
  return humanizeCode(reason);
}

export function formatScheduleKind(kind: string | null | undefined, locale: Locale = 'vi'): string {
  const key = (kind ?? '').toLowerCase();
  const map: Record<string, { vi: string; en: string }> = {
    booking_approved: { vi: 'Mượn phòng đã duyệt', en: 'Approved booking' },
    booking: { vi: 'Mượn phòng đã duyệt', en: 'Approved booking' },
    tkb: { vi: 'Lịch học chính khóa', en: 'Scheduled class' },
    tkb_session: { vi: 'Lịch học chính khóa', en: 'Scheduled class' },
    class: { vi: 'Lịch học chính khóa', en: 'Scheduled class' },
    makeup_class: { vi: 'Lớp học bù', en: 'Make-up class' },
    club_event: { vi: 'Sự kiện CLB', en: 'Club event' },
    tqb_group_study: { vi: 'Học nhóm TQB', en: 'Library group study' },
    lab_exception: { vi: 'Ngoài giờ phòng thí nghiệm', en: 'After-hours lab access' },
    lab_session: { vi: 'Ca thực hành phòng thí nghiệm', en: 'Laboratory session' },
    seminar: { vi: 'Hội thảo', en: 'Seminar' },
    exam: { vi: 'Lịch thi', en: 'Examination' },
  };
  return map[key]?.[locale] ?? humanizeCode(kind ?? '');
}

export function formatAuditAction(action: string, locale: Locale = 'vi'): string {
  const map: Record<string, { vi: string; en: string }> = {
    'admin.role_assign_blocked': { vi: 'Từ chối cấp quyền (sai phạm vi)', en: 'Role assignment blocked' },
    'admin.role_assigned': { vi: 'Cấp quyền tài khoản', en: 'Role assigned' },
    'admin.role_revoked': { vi: 'Thu hồi quyền tài khoản', en: 'Role revoked' },
    'club_auth.granted': { vi: 'Duyệt đại diện CLB', en: 'Club officer authorized' },
    'club_auth.revoked': { vi: 'Thu hồi quyền đại diện CLB', en: 'Club officer revoked' },
    'timetable.imported': { vi: 'Đồng bộ thời khóa biểu (Excel)', en: 'Timetable synced (Excel)' },
    'auth.login': { vi: 'Đăng nhập hệ thống', en: 'Signed in' },
    'auth.logout': { vi: 'Đăng xuất hệ thống', en: 'Signed out' },
    'lab.pin_revealed': { vi: 'Xem mã PIN phòng thí nghiệm', en: 'Lab door PIN viewed' },
    'lab.pin_reveal_denied': { vi: 'Từ chối xem mã PIN', en: 'Lab door PIN denied' },
    'lab.pin_rotated': { vi: 'Đổi mã PIN phòng thí nghiệm', en: 'Lab door PIN reset' },
    'lab.pin_auto_rotated': { vi: 'Tự động đổi mã PIN phòng TN', en: 'Lab door PIN auto-rotated' },
    'lab.roster_added': { vi: 'Thêm thành viên phòng thí nghiệm', en: 'Lab member added' },
    'lab.roster_removed': { vi: 'Gỡ thành viên phòng thí nghiệm', en: 'Lab member removed' },
    'lab.roster_revoked': { vi: 'Thu hồi quyền phòng thí nghiệm', en: 'Lab member revoked' },
    'lab.exception_created': { vi: 'Gửi đơn xin vào phòng thí nghiệm', en: 'Lab access request submitted' },
    'lab.exception_requested': { vi: 'Gửi đơn xin vào phòng thí nghiệm', en: 'Lab access request submitted' },
    'lab.exception_decided': { vi: 'Xử lý đơn xin vào phòng thí nghiệm', en: 'Lab access request reviewed' },
    'booking.created': { vi: 'Tạo đơn mượn phòng', en: 'Room booking created' },
    'booking.endorsed': { vi: 'Xác nhận đơn mượn phòng CLB', en: 'Club booking endorsed' },
    'booking.approved': { vi: 'Duyệt đơn mượn phòng', en: 'Room booking approved' },
    'booking.rejected': { vi: 'Từ chối đơn mượn phòng', en: 'Room booking rejected' },
    'booking.cancelled': { vi: 'Hủy đơn mượn phòng', en: 'Room booking cancelled' },
    'booking.checked_in': { vi: 'Xác nhận nhận phòng (QR)', en: 'Room QR check-in' },
    'incident.created': { vi: 'Tiếp nhận phiếu báo hỏng', en: 'Maintenance ticket created' },
    'incident.updated': { vi: 'Cập nhật phiếu báo hỏng', en: 'Maintenance ticket updated' },
    'incident.relocated': { vi: 'Đổi phòng thay thế do sự cố', en: 'Class relocated due to issue' },
    'security.door_check': { vi: 'Xác nhận mở / khóa cửa', en: 'Security door check' },
  };
  return map[action]?.[locale] ?? humanizeCode(action);
}

export function formatAuditResource(resourceType: string, locale: Locale = 'vi'): string {
  const map: Record<string, { vi: string; en: string }> = {
    user_role_assignment: { vi: 'Phân quyền', en: 'Role assignment' },
    user_session: { vi: 'Phiên đăng nhập', en: 'Session' },
    timetable: { vi: 'Thời khóa biểu', en: 'Timetable' },
    lab: { vi: 'Phòng thí nghiệm', en: 'Laboratory' },
    lab_credential: { vi: 'Mã PIN cửa', en: 'Door PIN' },
    lab_access_roster: { vi: 'Thành viên phòng thí nghiệm', en: 'Lab roster' },
    lab_exception: { vi: 'Đơn xin vào phòng thí nghiệm', en: 'Lab access request' },
    lab_exception_request: { vi: 'Đơn xin vào phòng thí nghiệm', en: 'Lab access request' },
    booking_request: { vi: 'Đơn mượn phòng', en: 'Room booking' },
    room_allocation: { vi: 'Lịch phòng', en: 'Room schedule' },
    facility_incident: { vi: 'Phiếu báo hỏng', en: 'Maintenance ticket' },
    room: { vi: 'Phòng học', en: 'Room' },
    security_door_check: { vi: 'Trực cửa', en: 'Door check' },
  };
  return map[resourceType]?.[locale] ?? humanizeCode(resourceType);
}

export function formatAuditOutcome(
  outcome: string,
  locale: Locale = 'vi'
): { label: string; tone: 'free' | 'err' | 'warn' } {
  const key = outcome.toLowerCase();
  if (key === 'success' || key === 'ok' || key === 'allowed') {
    return { label: locale === 'vi' ? 'Thành công' : 'Success', tone: 'free' };
  }
  if (key === 'denied' || key === 'blocked' || key === 'forbidden') {
    return { label: locale === 'vi' ? 'Từ chối' : 'Denied', tone: 'err' };
  }
  return { label: locale === 'vi' ? 'Thất bại' : 'Failed', tone: 'err' };
}

export function formatScopeLabel(
  scope: {
    building_code?: string | null;
    school_code?: string | null;
    lab_code?: string | null;
    club_code?: string | null;
    library_zone?: string | null;
  },
  locale: Locale = 'vi'
): string {
  if (scope.building_code) {
    const code = scope.building_code.toUpperCase();
    if (code === 'TQB') return locale === 'vi' ? 'Thư viện TQB' : 'Ta Quang Buu Library';
    return locale === 'vi'
      ? `${GOVERNED_BUILDINGS.has(code) ? 'Tòa' : 'Nhà'} ${code}`
      : `Building ${code}`;
  }
  if (scope.school_code) return scope.school_code;
  if (scope.lab_code) return scope.lab_code;
  if (scope.club_code) return scope.club_code;
  if (scope.library_zone) return locale === 'vi' ? 'Thư viện TQB' : 'Ta Quang Buu Library';
  return locale === 'vi' ? 'Toàn trường' : 'All campus';
}

/**
 * Guarantees pure English error messaging in EN mode (translating any Vietnamese server error).
 */
export function localizeApiError(err: unknown, locale: Locale, fallbackEn = 'Request failed. Please try again.'): string {
  const apiErr = err instanceof ApiError ? err : null;
  if (locale === 'vi') {
    return apiErr?.message || (err instanceof Error ? err.message : 'Đã xảy ra lỗi. Vui lòng thử lại.');
  }

  const code = apiErr?.code ?? '';
  const enByCode: Record<string, string> = {
    invalid_credentials: 'Incorrect email or password.',
    rate_limited: 'Too many requests. Please wait and try again.',
    unauthorized: 'Please sign in to continue.',
    forbidden: 'You do not have permission to perform this action.',
    not_found: 'The requested record could not be found.',
    validation_failed: 'Please check the entered fields and try again.',
    invalid_time_range: 'Invalid time range. End time must be after start time.',
    room_conflict: 'This room is already occupied or unavailable for the selected time slot.',
    lab_not_bookable: 'Laboratories cannot be booked as general rooms.',
    invalid_group_size: 'Ta Quang Buu Library group study rooms require 3 to 8 distinct student IDs.',
    quota_exceeded: 'Weekly Ta Quang Buu Library booking limit (3 bookings/week) reached.',
    governance_violation: 'Building Management Board roles apply only to Buildings C7, B1, and D8.',
    sod_violation: 'This action violates Separation of Duties policy.',
    duplicate_assignment: 'This authorization or role assignment already exists.',
    outside_pin_window: 'Outside the permitted time window to view the laboratory door PIN.',
    invalid_xlsx: 'The uploaded file is not a valid Excel (.xlsx) workbook.',
    invalid_xlsx_schema: 'The Excel workbook does not match the required timetable format.',
    empty_upload: 'The uploaded file is empty.',
    missing_file: 'Please select an Excel (.xlsx) file to upload.',
    invalid_state_transition: 'This request has already been processed.',
  };

  if (code && enByCode[code]) {
    return enByCode[code]!;
  }
  if (apiErr) {
    if (apiErr.status === 429) return enByCode.rate_limited!;
    if (apiErr.status === 401) return enByCode.unauthorized!;
    if (apiErr.status === 403) return enByCode.forbidden!;
    if (apiErr.status === 404) return enByCode.not_found!;
    if (apiErr.status === 409) return enByCode.room_conflict!;
    if (apiErr.message && !hasVietnameseDiacritics(apiErr.message)) {
      return apiErr.message;
    }
  }
  if (err instanceof Error && err.message && !hasVietnameseDiacritics(err.message)) {
    return err.message;
  }
  return fallbackEn;
}

const SEEDED_BOOKING_EN: Record<string, string> = {
  'TQB-2026-001': 'Software Engineering Project Review (SoICT 4-Student Group)',
  'TQB-2026-002': 'Calculus III & Probability Study Group (MI2020)',
  'TQB-2026-003': 'PCB Design & LTspice Simulation (SEEE Group)',
  'TQB-2026-004': 'Machine Elements Project Discussion (SME Group)',
  'TQB-2026-005': 'Business Data Analytics Presentation Rehearsal (SEM)',
  'TQB-2026-006': 'HUST ICPC Algorithm Practice (Evening Session)',
  'CLB-2026-001': 'BKSec Cybersecurity CTF Bootcamp 2026',
  'CLB-2026-002': 'K71 Welcome Acoustic Night — Glee BK',
  'CLB-2026-003': 'Tech Startup Seminar & SINNO Demo Day 2026',
  'CLB-2026-004': 'University Media & Photography Talk — HUST Media Club',
  'CLB-2026-005': 'ROS2 Autonomous Robotics Workshop — ADC Club',
  'HBU-2026-001': 'Make-up Class HE2000 — Thermal Engineering',
  'HBU-2026-002': 'Make-up Class IT1108 — Introduction to Programming',
  'HBU-2026-003': 'Make-up Class AC2010 — Programming Techniques',
  'HBU-2026-004': 'Make-up Class MI1016 — Calculus I',
};

const SEEDED_INCIDENT_EN: Record<string, { title: string; desc: string }> = {
  'INC-2026-001': {
    title: 'Central AC not cooling in Wing E, Room C7-205',
    desc: 'Room temperature rises during full classes; AC inspection needed.',
  },
  'INC-2026-002': {
    title: 'Smart door lock low battery & jammed latch in Lab C7-E709',
    desc: 'Door fails to unlock with valid PIN; smart lock inspection needed.',
  },
  'INC-2026-003': {
    title: '4 workstations in Row B, Lab B1-405 lost LAN connection',
    desc: 'PC-12 to PC-15 do not receive network addresses during practice.',
  },
  'INC-2026-004': {
    title: 'Wireless microphone #2 interference in B1 Auditorium',
    desc: 'Audio cuts out intermittently; receiver check needed before workshop.',
  },
  'INC-2026-005': {
    title: 'Circuit breaker tripped on lab bench power line in D8-1001',
    desc: 'Power outage along the east practice bench row.',
  },
  'INC-2026-006': {
    title: 'Projector no signal in Lecture Hall D5-201',
    desc: 'Loose HDMI port; projector does not receive input signal.',
  },
  'INC-2026-007': {
    title: '3 LED light fixtures malfunctioning near board in D3-201',
    desc: 'Three overhead lights above the whiteboard flicker and turn off.',
  },
  'INC-2026-008': {
    title: 'Loose desk hinges on 2 back-row desks in D9-201',
    desc: 'Fasteners need tightening on the back-row desks.',
  },
  'INC-2026-009': {
    title: 'Weak HUST-Edu Wi-Fi signal in Study Room TQB-502',
    desc: 'Frequent disconnections during group study sessions.',
  },
  'INC-2026-010': {
    title: 'Dim secondary left projector lamp in TQB-F10 Auditorium',
    desc: 'Dim projection image; lamp replacement needed.',
  },
};

const SEEDED_LAB_EXC_EN: Record<string, string> = {
  'LEX-2026-001': 'After-hours network intrusion detection experiment for graduation thesis.',
  'LEX-2026-002': 'Joint 5G-IoT latency measurement for SoICT-SEEE student research project.',
  'LEX-2026-003': 'Smart Factory robotic arm calibration for student innovation competition.',
  'LEX-2026-004': 'GPU workstation Docker configuration for Machine Learning course project.',
};

const EXACT_RECORD_VI_TO_EN: Record<string, string> = {
  // Seeded bookings
  'Ôn tập Đồ án Nhập môn CNPM (Nhóm 4 SV SoICT)': SEEDED_BOOKING_EN['TQB-2026-001']!,
  'Nhóm học thuật Giải tích III & Xác suất Thống kê': SEEDED_BOOKING_EN['TQB-2026-002']!,
  'Thiết kế mạch PCB & Mô phỏng LTspice (Nhóm SEEE)': SEEDED_BOOKING_EN['TQB-2026-003']!,
  'Thảo luận Đồ án Chi tiết máy (Nhóm K67 SME)': SEEDED_BOOKING_EN['TQB-2026-004']!,
  'Chuẩn bị thuyết trình Phân tích Dữ liệu Kinh doanh (SEM)': SEEDED_BOOKING_EN['TQB-2026-005']!,
  'Luyện tập thuật toán ICPC HUST (Ca tối)': SEEDED_BOOKING_EN['TQB-2026-006']!,
  'Workshop An toàn Không gian mạng BKSec CTF Bootcamp 2026': SEEDED_BOOKING_EN['CLB-2026-001']!,
  'Đêm nhạc Chào Tân sinh viên K71 — Glee BK Acoustic Night': SEEDED_BOOKING_EN['CLB-2026-002']!,
  'Seminar Khởi nghiệp Công nghệ & Demo Day SINNO 2026': SEEDED_BOOKING_EN['CLB-2026-003']!,
  'Tọa đàm Truyền thông Đại học & Nhiếp ảnh — HUST Media Club': SEEDED_BOOKING_EN['CLB-2026-004']!,
  'Tập huấn Lập trình Robot tự hành ROS2 — CLB ADC': SEEDED_BOOKING_EN['CLB-2026-005']!,
  'Học bù HE2000 — Nhập môn KT Nhiệt lạnh': SEEDED_BOOKING_EN['HBU-2026-001']!,
  'Học bù IT1108 — Nhập môn lập trình': SEEDED_BOOKING_EN['HBU-2026-002']!,
  'Học bù AC2010 — Kỹ thuật lập trình': SEEDED_BOOKING_EN['HBU-2026-003']!,
  'Học bù MI1016 — Giải tích I': SEEDED_BOOKING_EN['HBU-2026-004']!,
  // Seeded incident titles & descriptions (including live DB wording variants)
  'Điều hòa trung tâm cánh E phòng C7-205 không mát': SEEDED_INCIDENT_EN['INC-2026-001']!.title,
  'Nhiệt độ phòng tăng cao khi lớp đông, cần kiểm tra điều hòa.': SEEDED_INCIDENT_EN['INC-2026-001']!.desc,
  'Khóa điện tử cửa phòng Lab C7-E709 báo pin yếu và kẹt chốt': SEEDED_INCIDENT_EN['INC-2026-002']!.title,
  'Cửa không mở sau khi nhập mã PIN hợp lệ, cần kiểm tra khóa cửa.': SEEDED_INCIDENT_EN['INC-2026-002']!.desc,
  '04 máy trạm dãy B phòng Lab B1-405 mất kết nối mạng LAN': SEEDED_INCIDENT_EN['INC-2026-003']!.title,
  'Các máy PC-12 đến PC-15 không nhận địa chỉ mạng khi thực hành.': SEEDED_INCIDENT_EN['INC-2026-003']!.desc,
  'Máy PC-12..PC-15 không nhận DHCP nội bộ khi thực hành BKCS.': SEEDED_INCIDENT_EN['INC-2026-003']!.desc,
  'Micro không dây số 2 Hội trường B1 bị nhiễu sóng': SEEDED_INCIDENT_EN['INC-2026-004']!.title,
  'Âm thanh chập chờn, cần kiểm tra bộ thu micro trước buổi hội thảo.': SEEDED_INCIDENT_EN['INC-2026-004']!.desc,
  'Nhảy aptomat nhánh ổ cắm bàn thí nghiệm D8-1001': SEEDED_INCIDENT_EN['INC-2026-005']!.title,
  'Mất điện toàn bộ dãy bàn thực hành phía đông.': SEEDED_INCIDENT_EN['INC-2026-005']!.desc,
  'Máy chiếu giảng đường D5-201 không lên hình': SEEDED_INCIDENT_EN['INC-2026-006']!.title,
  'Cổng cáp HDMI bị lỏng, màn chiếu không nhận tín hiệu từ máy tính.': SEEDED_INCIDENT_EN['INC-2026-006']!.desc,
  'Hỏng 03 máng đèn LED khu vực bảng giảng đường D3-201': SEEDED_INCIDENT_EN['INC-2026-007']!.title,
  'Hỏng 03 máng đèn LED khu vực bảng giảng đường D3': SEEDED_INCIDENT_EN['INC-2026-007']!.title,
  'Ba bóng đèn phía trên bảng nhấp nháy và tắt hẳn.': SEEDED_INCIDENT_EN['INC-2026-007']!.desc,
  'Báo qua mã QR phòng D3 -> định tuyến trực tiếp KTV Điện Ban CSVC (0 bước trung gian).':
    SEEDED_INCIDENT_EN['INC-2026-007']!.desc,
  'Bung bản lề 02 bàn ghế dãy cuối giảng đường D9-201': SEEDED_INCIDENT_EN['INC-2026-008']!.title,
  'Cần siết lại ốc và cố định mặt bàn dãy cuối.': SEEDED_INCIDENT_EN['INC-2026-008']!.desc,
  'Sóng Wi-Fi HUST-Edu yếu tại phòng học nhóm TQB-502': SEEDED_INCIDENT_EN['INC-2026-009']!.title,
  'Kết nối mạng thường xuyên ngắt quãng trong giờ học nhóm.': SEEDED_INCIDENT_EN['INC-2026-009']!.desc,
  'Bóng đèn máy chiếu phụ cánh trái Hội trường TQB-F10 mờ': SEEDED_INCIDENT_EN['INC-2026-010']!.title,
  'Hình ảnh chiếu bị tối, cần thay bóng đèn máy chiếu.': SEEDED_INCIDENT_EN['INC-2026-010']!.desc,
  // Seeded lab exception justifications
  'Chạy thực nghiệm mô hình phát hiện xâm nhập mạng cho đồ án tốt nghiệp ngoài giờ hành chính.':
    SEEDED_LAB_EXC_EN['LEX-2026-001']!,
  'Phối hợp đo kiểm độ trễ mạng 5G-IoT cho đề tài NCKH Sinh viên liên ngành SoICT–SEEE.':
    SEEDED_LAB_EXC_EN['LEX-2026-002']!,
  'Hiệu chuẩn tay máy robot dây chuyền Smart Factory chuẩn bị cuộc thi Sáng tạo trẻ.':
    SEEDED_LAB_EXC_EN['LEX-2026-003']!,
  'Mượn 01 máy trạm GPU cấu hình Docker bài tập lớn Học máy.':
    SEEDED_LAB_EXC_EN['LEX-2026-004']!,
  // Generic test club/booking titles
  'Sinh hoạt CLB sau khi được Đoàn duyệt': 'Club Activity Session',
  'Hội thảo học thuật CLB tại D5': 'Club Academic Seminar (Building D5)',
  'Workshop An toàn thông tin CLB': 'Club Information Security Workshop',
};

/**
 * Localizes seeded workflow records and dynamic Vietnamese titles/descriptions cleanly in EN mode.
 */
export function localizeRecordText(
  text: string | null | undefined,
  locale: Locale,
  code?: string | null,
  field: 'title' | 'description' = 'title'
): string {
  if (!text) return '';
  if (locale === 'vi') return text;

  const trimmed = text.trim();
  const upperCode = code?.trim().toUpperCase();

  if (upperCode) {
    if (SEEDED_BOOKING_EN[upperCode] && field === 'title') {
      return SEEDED_BOOKING_EN[upperCode]!;
    }
    if (SEEDED_INCIDENT_EN[upperCode]) {
      return field === 'description'
        ? SEEDED_INCIDENT_EN[upperCode]!.desc
        : SEEDED_INCIDENT_EN[upperCode]!.title;
    }
    if (SEEDED_LAB_EXC_EN[upperCode]) {
      return SEEDED_LAB_EXC_EN[upperCode]!;
    }
  }

  if (EXACT_RECORD_VI_TO_EN[trimmed]) {
    return EXACT_RECORD_VI_TO_EN[trimmed]!;
  }

  let out = trimmed;
  const labExcMatch = /^Ngoại lệ Lab:\s*(.+)$/i.exec(out);
  const relocMatch = /^Chuyển phòng từ\s+(\S+)\s+sang\s+(\S+)/i.exec(out);
  const makeupMatch = /^Học bù\s+(.+)$/i.exec(out);

  if (labExcMatch) {
    const rest = labExcMatch[1]!.trim();
    const lexCode = /\b(LEX-\d{4}-\d{3})\b/i.exec(rest)?.[1]?.toUpperCase();
    if (!hasVietnameseDiacritics(rest)) {
      return `Lab Exception: ${rest}`;
    }
    return lexCode ? `Lab Exception: ${lexCode}` : 'After-hours Lab Exception';
  }
  if (relocMatch) {
    const replaced = out.replace(/^Chuyển phòng từ\s+(\S+)\s+sang\s+(\S+)/i, 'Relocated from $1 to $2');
    return hasVietnameseDiacritics(replaced)
      ? `Relocated from ${relocMatch[1]} to ${relocMatch[2]}`
      : replaced;
  }
  if (makeupMatch) {
    const rest = makeupMatch[1]!.trim();
    if (!hasVietnameseDiacritics(rest)) {
      return `Make-up class ${rest}`;
    }
    const token = /^([A-Z]{2,4}\d{4}|\d{5,7})\b/i.exec(rest)?.[1];
    return token ? `Make-up class ${token}` : 'Make-up class';
  }
  if (/^Lớp\s+/i.test(out)) {
    out = out.replace(/^Lớp\s+/i, 'Class ');
  } else if (/^Sinh hoạt CLB\b/i.test(out)) {
    return 'Club Activity Session';
  } else if (/^Hội thảo học thuật CLB\b/i.test(out)) {
    return 'Club Academic Seminar';
  } else if (/^Workshop An toàn thông tin\b/i.test(out)) {
    return 'Club Information Security Workshop';
  } else if (/^Báo qua mã QR\b/i.test(out)) {
    return 'Reported via room QR code for maintenance review.';
  }

  const hasViPhrase = /\b(Ban CSVC|Ban QLTN|Ban CTSV|Đoàn TN|KTV Điện|giảng đường|phòng học|máy trạm)\b/i.test(out);
  if (!hasVietnameseDiacritics(out) && !hasViPhrase) {
    return out;
  }

  // Fallback for any remaining seeded VI strings containing room/course/section codes
  const codeMatch = /\b([A-Z]{2,4}\d{4}|LEX-\d{4}-\d{3}|[A-Z]\d(?:-[A-Z0-9]+)?|TQB-\d{3}|\d{6})\b/.exec(out);
  if (field === 'description') {
    return 'Facility details recorded in the system.';
  }
  return codeMatch ? `Campus activity (${codeMatch[1]})` : 'Campus facility record';
}

export function humanizeCode(raw: string): string {
  if (!raw) return '—';
  const cleaned = raw.replace(/[._-]+/g, ' ').trim();
  return cleaned ? cleaned.charAt(0).toUpperCase() + cleaned.slice(1) : '—';
}

export function hanoiDateMinToIsoUtc(dateYmd: string, minutesOfDay: number): string {
  const [y, m, d] = dateYmd.split('-').map(Number);
  const hh = Math.floor(minutesOfDay / 60);
  const mm = minutesOfDay % 60;
  const utcMs = Date.UTC(y || 2026, (m || 9) - 1, d || 21, hh - 7, mm, 0);
  return new Date(utcMs).toISOString();
}

function toHanoiParts(iso: string): { dd: string; mm: string; yyyy: string; hh: string; min: string } | null {
  const dt = new Date(iso);
  if (Number.isNaN(dt.getTime())) return null;
  const hanoi = new Date(dt.getTime() + 7 * 60 * 60 * 1000);
  return {
    dd: String(hanoi.getUTCDate()).padStart(2, '0'),
    mm: String(hanoi.getUTCMonth() + 1).padStart(2, '0'),
    yyyy: String(hanoi.getUTCFullYear()),
    hh: String(hanoi.getUTCHours()).padStart(2, '0'),
    min: String(hanoi.getUTCMinutes()).padStart(2, '0'),
  };
}

export function formatIsoHanoiRange(startIso: string, endIso: string): string {
  const s = toHanoiParts(startIso);
  const e = toHanoiParts(endIso);
  if (!s || !e) return `${startIso} – ${endIso}`;
  return `${s.dd}/${s.mm}/${s.yyyy}, ${s.hh}:${s.min}–${e.hh}:${e.min}`;
}

export function formatIsoHanoiTime(iso: string): string {
  const p = toHanoiParts(iso);
  if (!p) return iso;
  return `${p.hh}:${p.min}`;
}

export function formatIsoHanoiDateTime(iso: string): string {
  const p = toHanoiParts(iso);
  if (!p) return iso;
  return `${p.dd}/${p.mm}/${p.yyyy} ${p.hh}:${p.min}`;
}
