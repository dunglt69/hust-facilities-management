export type Locale = 'vi' | 'en';

export type WorkspaceId =
  | 'rooms'
  | 'map'
  | 'bookings'
  | 'labs'
  | 'incidents'
  | 'security'
  | 'admin';

export const VALID_WORKSPACES: ReadonlySet<WorkspaceId> = new Set<WorkspaceId>([
  'rooms',
  'map',
  'bookings',
  'labs',
  'incidents',
  'security',
  'admin',
]);

export function isWorkspaceId(value: string): value is WorkspaceId {
  return VALID_WORKSPACES.has(value as WorkspaceId);
}

export const WORKSPACE_LABELS: Record<WorkspaceId, { vi: string; en: string }> = {
  rooms: { vi: 'Phòng học', en: 'Classrooms' },
  map: { vi: 'Bản đồ', en: 'Campus Map' },
  bookings: { vi: 'Mượn phòng', en: 'Room Booking' },
  labs: { vi: 'Phòng thí nghiệm', en: 'Laboratories' },
  incidents: { vi: 'Báo hỏng', en: 'Maintenance' },
  security: { vi: 'Trực bảo vệ', en: 'Security' },
  admin: { vi: 'Quản trị', en: 'Administration' },
};

export const WORKSPACE_BREADCRUMBS: Record<WorkspaceId, { vi: string; en: string }> = {
  rooms: { vi: 'Tra cứu phòng học', en: 'Classroom Availability' },
  map: { vi: 'Bản đồ khuôn viên', en: 'Campus Map' },
  bookings: { vi: 'Đăng ký mượn phòng', en: 'Room Booking' },
  labs: { vi: 'Phòng thí nghiệm', en: 'Laboratories' },
  incidents: { vi: 'Báo hỏng cơ sở vật chất', en: 'Facility Maintenance' },
  security: { vi: 'Lịch trực bảo vệ', en: 'Security Schedule' },
  admin: { vi: 'Quản trị hệ thống', en: 'System Administration' },
};

export const UI_TEXT = {
  institutionName: {
    vi: 'ĐẠI HỌC BÁCH KHOA HÀ NỘI',
    en: 'HANOI UNIVERSITY OF SCIENCE AND TECHNOLOGY',
  },
  systemName: {
    vi: 'HỆ THỐNG QUẢN LÝ CƠ SỞ VẬT CHẤT',
    en: 'ONLINE UNIVERSITY FACILITIES MANAGEMENT',
  },
  systemNameTitle: {
    vi: 'Hệ thống Quản lý Cơ sở Vật chất',
    en: 'Online University Facilities Management',
  },
  home: { vi: 'Trang chủ', en: 'Home' },
  overview: { vi: 'Giới thiệu', en: 'Overview' },
  contact: { vi: 'Liên hệ', en: 'Contact' },
  login: { vi: 'Đăng nhập', en: 'Log in' },
  logout: { vi: 'Đăng xuất', en: 'Log out' },
  accountDialogTitle: { vi: 'Tài khoản', en: 'Account' },
  reportFacility: { vi: 'Báo hỏng', en: 'Report issue' },
  close: { vi: 'Đóng', en: 'Close' },
  cancel: { vi: 'Hủy', en: 'Cancel' },
  refresh: { vi: 'Làm mới', en: 'Refresh' },
  loading: { vi: 'Đang tải dữ liệu…', en: 'Loading…' },
  noData: { vi: 'Không có bản ghi phù hợp.', en: 'No matching records.' },
} as const;

export function t(key: keyof typeof UI_TEXT, locale: Locale): string {
  return UI_TEXT[key][locale];
}
