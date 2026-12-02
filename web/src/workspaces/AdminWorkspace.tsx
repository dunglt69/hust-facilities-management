import { useEffect, useMemo, useRef, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { FileSpreadsheet, Upload } from 'lucide-react';
import {
  api,
  ApiError,
  unwrapList,
  type ActiveTermInfo,
  type AdminTabId,
  type AuditLogEntry,
  type AuditVerifyResult,
  type AuthSession,
  type ClubAuthorization,
  type RoleAssignment,
  type StudentClub,
  type TimetableImportResult,
} from '@/lib/api';
import { StatusText } from '@/components/ui/Badge';
import { ViDatePicker } from '@/components/ui/DateTimeControls';
import { useToast } from '@/components/ui/ToastProvider';
import {
  formatAuditAction,
  formatAuditOutcome,
  formatAuditResource,
  formatClubDisplayName,
  formatDateVi,
  formatGovernanceLabel,
  formatIsoHanoiDateTime,
  formatRoleLabel,
  formatScopeLabel,
  GOVERNED_BUILDINGS,
  hanoiDateMinToIsoUtc,
  HUST_ROLES,
  localizeApiError,
  type HustRoleCode,
} from '@/lib/hust';
import type { Locale } from '@/lib/i18n';

interface AdminWorkspaceProps {
  locale: Locale;
  session: AuthSession;
  activeTerm?: ActiveTermInfo | null;
}

const ADMIN_TAB_LABELS: Record<AdminTabId, { vi: string; en: string }> = {
  rbac: { vi: 'Phân quyền', en: 'Role Management' },
  club_auth: { vi: 'Duyệt đại diện CLB', en: 'Club Representatives' },
  timetable_import: { vi: 'Đồng bộ TKB (Excel)', en: 'Timetable Sync (Excel)' },
  audit: { vi: 'Nhật ký hoạt động', en: 'Activity Log' },
};

const SCOPE_OPTIONS = [
  { code: '', labelVi: 'Toàn trường', labelEn: 'All campus' },
  { code: 'C7', labelVi: 'Tòa C7', labelEn: 'Building C7' },
  { code: 'B1', labelVi: 'Tòa B1', labelEn: 'Building B1' },
  { code: 'D8', labelVi: 'Tòa D8', labelEn: 'Building D8' },
  { code: 'D3', labelVi: 'Nhà D3', labelEn: 'Building D3' },
  { code: 'D5', labelVi: 'Nhà D5', labelEn: 'Building D5' },
  { code: 'D7', labelVi: 'Nhà D7', labelEn: 'Building D7' },
  { code: 'D9', labelVi: 'Nhà D9', labelEn: 'Building D9' },
  { code: 'TC', labelVi: 'Nhà TC', labelEn: 'Building TC' },
  { code: 'TQB', labelVi: 'Thư viện TQB', labelEn: 'Ta Quang Buu Library' },
] as const;

function formatAssignError(
  err: unknown,
  role: HustRoleCode,
  buildingCode: string | null | undefined,
  locale: Locale
): string {
  const apiErr = err instanceof ApiError ? err : null;
  const code = (buildingCode ?? '').toUpperCase();

  if (
    apiErr?.code === 'governance_violation' ||
    (role === 'building_manager' && code && !GOVERNED_BUILDINGS.has(code))
  ) {
    const bNameVi = code === 'TQB' ? 'Thư viện TQB' : `Nhà ${code}`;
    const bNameEn = code === 'TQB' ? 'Ta Quang Buu Library' : `Building ${code}`;
    return locale === 'vi'
      ? `Không thể cấp quyền: ${bNameVi} không có Ban Quản lý Tòa nhà riêng (chỉ áp dụng cho C7, B1 và D8).`
      : `Cannot assign role: ${bNameEn} does not have a Building Management Board (only C7, B1, and D8).`;
  }

  if (apiErr?.code === 'sod_violation') {
    return locale === 'vi'
      ? 'Không thể cấp quyền: vai trò này không thể kiêm nhiệm cùng vai trò quản trị hiện có của tài khoản.'
      : 'Cannot assign role: this role conflicts with an existing administrative role on this account.';
  }

  if (apiErr?.code === 'duplicate_assignment') {
    return locale === 'vi'
      ? 'Tài khoản đã được cấp vai trò này trong cùng phạm vi.'
      : 'This account already holds the selected role for this scope.';
  }

  if (apiErr?.status === 403) {
    return locale === 'vi'
      ? 'Tài khoản hiện tại không có quyền thay đổi phân quyền.'
      : 'Your current account does not have permission to assign roles.';
  }

  return localizeApiError(
    err,
    locale,
    'Could not assign role. Please verify the selected scope and try again.'
  );
}

export function AdminWorkspace({
  locale,
  session,
  activeTerm,
}: AdminWorkspaceProps) {
  const queryClient = useQueryClient();
  const { pushToast } = useToast();

  const allowedTabs = useMemo<AdminTabId[]>(() => {
    const raw = session.capabilities?.allowed_admin_tabs ?? [];
    return raw.filter((tab): tab is AdminTabId =>
      ['rbac', 'club_auth', 'timetable_import', 'audit'].includes(tab)
    );
  }, [session.capabilities?.allowed_admin_tabs]);

  const [subTab, setSubTab] = useState<AdminTabId>(() => allowedTabs[0] ?? 'rbac');

  useEffect(() => {
    if (allowedTabs.length > 0 && !allowedTabs.includes(subTab)) {
      setSubTab(allowedTabs[0]!);
    }
  }, [allowedTabs, subTab]);

  // 1. RBAC state
  const [manualUserEmail, setManualUserEmail] = useState<string>('');
  const [role, setRole] = useState<HustRoleCode>('building_manager');
  const [buildingCode, setBuildingCode] = useState('C7');
  const [formFeedback, setFormFeedback] = useState<{ ok: boolean; message: string } | null>(null);

  // 2. Club Representatives state
  const [clubStudentInput, setClubStudentInput] = useState('');
  const [selectedClubId, setSelectedClubId] = useState('');
  const [clubExpiryDate, setClubExpiryDate] = useState('');

  // 3. Timetable Import state
  const fileInputRef = useRef<HTMLInputElement>(null);
  const [selectedFile, setSelectedFile] = useState<File | null>(null);
  const [importResult, setImportResult] = useState<TimetableImportResult | null>(null);

  // 4. Activity Log state
  const [verifyResult, setVerifyResult] = useState<AuditVerifyResult | null>(null);

  // Queries strictly enabled only for allowed active tabs
  const rolesQuery = useQuery({
    queryKey: ['admin-roles'],
    enabled: subTab === 'rbac' && allowedTabs.includes('rbac'),
    queryFn: () => api.getAdminRoles(),
  });

  const clubAuthQuery = useQuery({
    queryKey: ['club-authorizations'],
    enabled: subTab === 'club_auth' && allowedTabs.includes('club_auth'),
    queryFn: () => api.getClubAuthorizations(),
  });

  const clubsQuery = useQuery({
    queryKey: ['clubs'],
    enabled: subTab === 'club_auth' && allowedTabs.includes('club_auth'),
    queryFn: () => api.getClubs(),
    staleTime: 10 * 60 * 1000,
  });

  const auditQuery = useQuery({
    queryKey: ['audit'],
    enabled: subTab === 'audit' && allowedTabs.includes('audit'),
    queryFn: () => api.getAuditLog({ page: 1, page_size: 80 }),
  });

  const assignments = useMemo(
    () => unwrapList<RoleAssignment>(rolesQuery.data, 'assignments'),
    [rolesQuery.data]
  );

  const clubAuths = useMemo(
    () => unwrapList<ClubAuthorization>(clubAuthQuery.data, 'authorizations'),
    [clubAuthQuery.data]
  );

  const clubs = useMemo(
    () => unwrapList<StudentClub>(clubsQuery.data, 'clubs'),
    [clubsQuery.data]
  );

  const auditEntries = useMemo(
    () => unwrapList<AuditLogEntry>(auditQuery.data, 'entries'),
    [auditQuery.data]
  );

  // Mutations
  const assignMutation = useMutation({
    mutationFn: (payload: {
      user_id?: string;
      user_email?: string;
      role: HustRoleCode;
      building_code?: string | null;
    }) => api.assignAdminRole(payload),
    onSuccess: (_created, vars) => {
      void queryClient.invalidateQueries({ queryKey: ['admin-roles'] });
      void queryClient.invalidateQueries({ queryKey: ['audit'] });
      const roleName = formatRoleLabel(vars.role, locale);
      const scopeName = formatScopeLabel({ building_code: vars.building_code }, locale);
      const msg =
        locale === 'vi'
          ? `Đã cấp quyền ${roleName} (${scopeName}).`
          : `Assigned ${roleName} (${scopeName}).`;
      setFormFeedback({ ok: true, message: msg });
      pushToast('success', msg);
    },
    onError: (err, vars) => {
      const msg = formatAssignError(err, vars.role, vars.building_code, locale);
      setFormFeedback({ ok: false, message: msg });
      pushToast('warning', locale === 'vi' ? 'Không thể cấp quyền' : 'Role assignment blocked', msg);
    },
  });

  const revokeMutation = useMutation({
    mutationFn: (id: string) => api.revokeAdminRole(id),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['admin-roles'] });
      void queryClient.invalidateQueries({ queryKey: ['audit'] });
      pushToast('info', locale === 'vi' ? 'Đã thu hồi quyền tài khoản' : 'Role revoked');
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể thu hồi quyền' : 'Could not revoke role',
        localizeApiError(err, locale)
      );
    },
  });

  const grantClubAuthMutation = useMutation({
    mutationFn: () =>
      api.grantClubAuthorization({
        user_email: clubStudentInput.trim(),
        club_id: selectedClubId,
        valid_until: clubExpiryDate ? hanoiDateMinToIsoUtc(clubExpiryDate, 1439) : null,
      }),
    onSuccess: (created) => {
      setClubStudentInput('');
      setClubExpiryDate('');
      void queryClient.invalidateQueries({ queryKey: ['club-authorizations'] });
      void queryClient.invalidateQueries({ queryKey: ['admin-roles'] });
      void queryClient.invalidateQueries({ queryKey: ['audit'] });
      pushToast(
        'success',
        locale === 'vi'
          ? `Đã duyệt đại diện CLB cho ${created.user_name}`
          : `Authorized ${created.user_name} for ${created.club_code}`
      );
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể phê duyệt đại diện CLB' : 'Could not authorize representative',
        localizeApiError(err, locale)
      );
    },
  });

  const revokeClubAuthMutation = useMutation({
    mutationFn: (id: string) => api.revokeClubAuthorization(id),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['club-authorizations'] });
      void queryClient.invalidateQueries({ queryKey: ['admin-roles'] });
      void queryClient.invalidateQueries({ queryKey: ['audit'] });
      pushToast(
        'info',
        locale === 'vi' ? 'Đã thu hồi quyền đại diện CLB' : 'Club representative authorization revoked'
      );
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể thu hồi quyền' : 'Could not revoke authorization',
        localizeApiError(err, locale)
      );
    },
  });

  const importTimetableMutation = useMutation({
    mutationFn: (file: File) => api.importTimetable(file),
    onSuccess: (res) => {
      setImportResult(res);
      setSelectedFile(null);
      if (fileInputRef.current) fileInputRef.current.value = '';
      void queryClient.invalidateQueries({ queryKey: ['active-term'] });
      void queryClient.invalidateQueries({ queryKey: ['availability'] });
      void queryClient.invalidateQueries({ queryKey: ['buildings'] });
      void queryClient.invalidateQueries({ queryKey: ['campus-geojson'] });
      void queryClient.invalidateQueries({ queryKey: ['room-schedule'] });
      void queryClient.invalidateQueries({ queryKey: ['audit'] });
      pushToast(
        'success',
        locale === 'vi'
          ? `Đã đồng bộ thời khóa biểu học kỳ ${res.term_code}`
          : `Imported timetable for term ${res.term_code}`,
        locale === 'vi'
          ? `${res.imported_rows.toLocaleString('vi-VN')} lớp học phần · ${res.rooms_matched} phòng`
          : `${res.imported_rows.toLocaleString('en-US')} classes · ${res.rooms_matched} rooms`
      );
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể đồng bộ tệp thời khóa biểu' : 'Timetable import failed',
        localizeApiError(err, locale)
      );
    },
  });

  const verifyMutation = useMutation({
    mutationFn: () => api.verifyAuditChain(),
    onSuccess: (res) => {
      setVerifyResult(res);
      pushToast(
        res.valid ? 'success' : 'error',
        res.valid
          ? locale === 'vi'
            ? `Dữ liệu hợp lệ (${res.checked_count} bản ghi)`
            : `Integrity verified (${res.checked_count} records)`
          : locale === 'vi'
            ? `Phát hiện bất thường tại bản ghi #${res.tampered_seq ?? '?'}`
            : `Tampering detected at record #${res.tampered_seq ?? '?'}`
      );
    },
    onError: () => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể xác minh toàn vẹn dữ liệu' : 'Could not verify log integrity'
      );
    },
  });

  if (allowedTabs.length === 0) {
    return (
      <div className="bk-panel p-6 text-center text-[13.5px]" style={{ color: 'var(--text-muted)' }}>
        {locale === 'vi'
          ? 'Tài khoản hiện tại không có quyền truy cập mục quản trị.'
          : 'Your account does not have access to administration tools.'}
      </div>
    );
  }

  return (
    <div className="space-y-4">
      <h1 className="text-[22px] font-semibold">
        {locale === 'vi' ? 'Quản trị hệ thống' : 'System Administration'}
      </h1>

      {/* Strictly Server-Gated Admin Sub-Tabs */}
      <div
        role="tablist"
        aria-label={locale === 'vi' ? 'Mục quản trị hệ thống' : 'Administration sections'}
        className="bk-card-tabs"
      >
        {allowedTabs.map((tabId) => (
          <button
            key={tabId}
            type="button"
            role="tab"
            aria-selected={subTab === tabId}
            onClick={() => setSubTab(tabId)}
            className="bk-card-tab"
          >
            {ADMIN_TAB_LABELS[tabId][locale]}
          </button>
        ))}
      </div>

      {/* 1. Role Management (system_admin only) */}
      {subTab === 'rbac' && allowedTabs.includes('rbac') ? (
        <div className="grid grid-cols-1 xl:grid-cols-12 gap-4 items-start">
          <section className="xl:col-span-5 bk-panel p-4 space-y-3.5">
            <div>
              <h2 className="text-[15.5px] font-semibold">
                {locale === 'vi' ? 'Cấp quyền truy cập' : 'Assign role'}
              </h2>
              <p className="text-[12.5px] mt-1" style={{ color: 'var(--text-muted)' }}>
                {locale === 'vi'
                  ? 'Ban Quản lý Tòa nhà chỉ áp dụng cho C7, B1 và D8.'
                  : 'Building Management Board roles apply only to C7, B1, and D8.'}
              </p>
            </div>

            <div className="space-y-2.5">
              <label className="block">
                <span className="block text-[12.5px] font-semibold mb-1">
                  {locale === 'vi' ? 'Email tài khoản' : 'Account email'}
                </span>
                <input
                  type="email"
                  value={manualUserEmail}
                  onChange={(e) => setManualUserEmail(e.target.value)}
                  placeholder={locale === 'vi' ? 'Nhập email người dùng…' : 'Enter user email…'}
                  className="bk-input"
                />
              </label>

              <label className="block">
                <span className="block text-[12.5px] font-semibold mb-1">
                  {locale === 'vi' ? 'Vai trò' : 'Role'}
                </span>
                <select
                  value={role}
                  onChange={(e) => {
                    setRole(e.target.value as HustRoleCode);
                    setFormFeedback(null);
                  }}
                  className="bk-select"
                >
                  {HUST_ROLES.map((r) => (
                    <option key={r.code} value={r.code}>
                      {locale === 'vi' ? r.labelVi : r.labelEn}
                    </option>
                  ))}
                </select>
              </label>

              <label className="block">
                <span className="block text-[12.5px] font-semibold mb-1">
                  {locale === 'vi' ? 'Phạm vi' : 'Scope'}
                </span>
                <select
                  value={buildingCode}
                  onChange={(e) => {
                    setBuildingCode(e.target.value);
                    setFormFeedback(null);
                  }}
                  className="bk-select"
                >
                  {SCOPE_OPTIONS.map((opt) => (
                    <option key={opt.code || 'all'} value={opt.code}>
                      {locale === 'vi' ? opt.labelVi : opt.labelEn}
                    </option>
                  ))}
                </select>
              </label>

              <button
                type="button"
                disabled={assignMutation.isPending || !manualUserEmail.trim()}
                onClick={() =>
                  assignMutation.mutate({
                    user_email: manualUserEmail.trim(),
                    role,
                    building_code: buildingCode || null,
                  })
                }
                className="bk-btn bk-btn-primary w-full"
              >
                {locale === 'vi' ? 'Cấp quyền' : 'Assign role'}
              </button>
            </div>

            {formFeedback ? (
              <div
                role="status"
                aria-live="polite"
                className="p-3 rounded-[6px] text-[12.5px]"
                style={{
                  background: formFeedback.ok ? 'var(--status-free-bg)' : 'var(--status-err-bg)',
                  color: formFeedback.ok ? 'var(--status-free-ink)' : 'var(--status-err-ink)',
                  border: `1px solid ${formFeedback.ok ? 'var(--ks-success-color-border)' : 'var(--action-primary-border)'}`,
                }}
              >
                {formFeedback.message}
              </div>
            ) : null}
          </section>

          <section className="xl:col-span-7 space-y-2.5">
            <h2 className="text-[15.5px] font-semibold">
              {locale === 'vi'
                ? `Quyền đang hiệu lực (${assignments.length})`
                : `Active permissions (${assignments.length})`}
            </h2>

            <div
              tabIndex={0}
              role="region"
              aria-label={locale === 'vi' ? 'Bảng phân quyền' : 'Permissions table'}
              className="bk-table-wrap bk-table-scroll"
            >
              <table className="bk-table bk-table-responsive">
                <thead>
                  <tr>
                    <th>{locale === 'vi' ? 'Tài khoản' : 'Account'}</th>
                    <th>{locale === 'vi' ? 'Vai trò' : 'Role'}</th>
                    <th>{locale === 'vi' ? 'Phạm vi' : 'Scope'}</th>
                    <th>{locale === 'vi' ? 'Đơn vị quản lý' : 'Managed by'}</th>
                    <th>{locale === 'vi' ? 'Thao tác' : 'Action'}</th>
                  </tr>
                </thead>
                <tbody>
                  {assignments.length === 0 ? (
                    <tr>
                      <td colSpan={5} className="text-center py-6" style={{ color: 'var(--text-muted)' }}>
                        {locale === 'vi' ? 'Chưa có bản ghi phân quyền.' : 'No role assignments found.'}
                      </td>
                    </tr>
                  ) : (
                    assignments.map((a) => (
                      <tr key={a.id}>
                        <th scope="row">
                          <div className="text-[13px] font-semibold">{a.user_name ?? a.user_email ?? '—'}</div>
                          {a.user_email ? (
                            <div className="text-[12px] font-normal" style={{ color: 'var(--text-muted)' }}>
                              {a.user_email}
                            </div>
                          ) : null}
                        </th>
                        <td data-label={locale === 'vi' ? 'Vai trò' : 'Role'} className="text-[13px] font-medium">
                          {formatRoleLabel(a.role, locale)}
                        </td>
                        <td data-label={locale === 'vi' ? 'Phạm vi' : 'Scope'} className="bk-num">
                          {formatScopeLabel(a, locale)}
                        </td>
                        <td
                          data-label={locale === 'vi' ? 'Đơn vị quản lý' : 'Managed by'}
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          {a.building_code
                            ? formatGovernanceLabel(a.building_code, undefined, locale)
                            : locale === 'vi'
                              ? 'Cấp Đại học'
                              : 'University-wide'}
                        </td>
                        <td data-label={locale === 'vi' ? 'Thao tác' : 'Action'}>
                          {!a.revoked_at ? (
                            <button
                              type="button"
                              disabled={revokeMutation.isPending}
                              onClick={() => revokeMutation.mutate(a.id)}
                              className="bk-link bk-link-crimson text-[12.5px]"
                            >
                              {locale === 'vi' ? 'Thu hồi' : 'Revoke'}
                            </button>
                          ) : (
                            <span style={{ color: 'var(--text-muted)' }}>
                              {locale === 'vi' ? 'Đã thu hồi' : 'Revoked'}
                            </span>
                          )}
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </section>
        </div>
      ) : null}

      {/* 2. Club Representatives (union_officer, student_affairs, system_admin) */}
      {subTab === 'club_auth' && allowedTabs.includes('club_auth') ? (
        <div className="grid grid-cols-1 xl:grid-cols-12 gap-4 items-start">
          <section className="xl:col-span-5 bk-panel p-4 space-y-3.5">
            <div>
              <h2 className="text-[15.5px] font-semibold">
                {locale === 'vi' ? 'Phê duyệt đại diện câu lạc bộ' : 'Authorize club representative'}
              </h2>
              <p className="text-[12.5px] mt-1" style={{ color: 'var(--text-muted)' }}>
                {locale === 'vi'
                  ? 'Sinh viên được duyệt sẽ có quyền gửi đơn mượn phòng hoạt động cho câu lạc bộ tương ứng.'
                  : 'Authorized students can submit room booking requests for their assigned club.'}
              </p>
            </div>

            <div className="space-y-3">
              <label className="block">
                <span className="block text-[12.5px] font-semibold mb-1">
                  {locale === 'vi' ? 'Email hoặc MSSV sinh viên *' : 'Student email or ID *'}
                </span>
                <input
                  type="text"
                  value={clubStudentInput}
                  onChange={(e) => setClubStudentInput(e.target.value)}
                  placeholder={locale === 'vi' ? 'VD: sv@oufm.demo hoặc 20990001' : 'e.g. email or student ID'}
                  className="bk-input"
                />
              </label>

              <label className="block">
                <span className="block text-[12.5px] font-semibold mb-1">
                  {locale === 'vi' ? 'Câu lạc bộ *' : 'Student club *'}
                </span>
                <select
                  value={selectedClubId}
                  onChange={(e) => setSelectedClubId(e.target.value)}
                  className="bk-select"
                >
                  <option value="">{locale === 'vi' ? 'Chọn câu lạc bộ' : 'Select a club'}</option>
                  {clubs.map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.code} · {formatClubDisplayName(c, locale)}
                    </option>
                  ))}
                </select>
              </label>

              <label className="block">
                <span className="block text-[12.5px] font-semibold mb-1">
                  {locale === 'vi' ? 'Ngày hết hạn (tùy chọn)' : 'Expiry date (optional)'}
                </span>
                <div className="flex items-center gap-2">
                  <ViDatePicker
                    value={clubExpiryDate}
                    onChange={setClubExpiryDate}
                    allowEmpty
                    emptyLabel={locale === 'vi' ? 'Không giới hạn' : 'No expiry'}
                    locale={locale}
                    ariaLabel={locale === 'vi' ? 'Ngày hết hạn ủy quyền' : 'Authorization expiry date'}
                    className="flex-1"
                  />
                  {clubExpiryDate ? (
                    <button
                      type="button"
                      onClick={() => setClubExpiryDate('')}
                      className="bk-btn bk-btn-sm"
                    >
                      {locale === 'vi' ? 'Xóa' : 'Clear'}
                    </button>
                  ) : null}
                </div>
              </label>

              <button
                type="button"
                disabled={
                  grantClubAuthMutation.isPending ||
                  !clubStudentInput.trim() ||
                  !selectedClubId
                }
                onClick={() => grantClubAuthMutation.mutate()}
                className="bk-btn bk-btn-primary w-full"
              >
                {grantClubAuthMutation.isPending
                  ? locale === 'vi'
                    ? 'Đang phê duyệt…'
                    : 'Authorizing…'
                  : locale === 'vi'
                    ? 'Phê duyệt đại diện CLB'
                    : 'Approve representative'}
              </button>
            </div>
          </section>

          <section className="xl:col-span-7 space-y-2.5">
            <h2 className="text-[15.5px] font-semibold">
              {locale === 'vi'
                ? `Danh sách đại diện CLB (${clubAuths.length})`
                : `Authorized club representatives (${clubAuths.length})`}
            </h2>

            <div
              tabIndex={0}
              role="region"
              aria-label={locale === 'vi' ? 'Bảng đại diện CLB' : 'Club representatives table'}
              className="bk-table-wrap bk-table-scroll"
            >
              <table className="bk-table bk-table-responsive">
                <thead>
                  <tr>
                    <th>{locale === 'vi' ? 'Sinh viên' : 'Student'}</th>
                    <th>{locale === 'vi' ? 'Câu lạc bộ' : 'Club'}</th>
                    <th>{locale === 'vi' ? 'Hiệu lực' : 'Validity'}</th>
                    <th>{locale === 'vi' ? 'Trạng thái' : 'Status'}</th>
                    <th>{locale === 'vi' ? 'Thao tác' : 'Action'}</th>
                  </tr>
                </thead>
                <tbody>
                  {clubAuthQuery.isLoading ? (
                    <tr>
                      <td colSpan={5} className="text-center py-6" style={{ color: 'var(--text-muted)' }}>
                        {locale === 'vi' ? 'Đang tải danh sách đại diện CLB…' : 'Loading club authorizations…'}
                      </td>
                    </tr>
                  ) : clubAuths.length === 0 ? (
                    <tr>
                      <td colSpan={5} className="text-center py-6" style={{ color: 'var(--text-muted)' }}>
                        {locale === 'vi' ? 'Chưa có đại diện CLB nào được duyệt.' : 'No authorized club representatives yet.'}
                      </td>
                    </tr>
                  ) : (
                    clubAuths.map((auth) => (
                      <tr key={auth.id}>
                        <th scope="row">
                          <div className="text-[13px] font-semibold">{auth.user_name}</div>
                          <div className="text-[12px] font-normal bk-num" style={{ color: 'var(--text-muted)' }}>
                            {auth.student_or_staff_id ? `${auth.student_or_staff_id} · ` : ''}
                            {auth.user_email}
                          </div>
                        </th>
                        <td data-label={locale === 'vi' ? 'Câu lạc bộ' : 'Club'}>
                          <div className="font-medium text-[13px]">
                            {formatClubDisplayName(
                              {
                                code: auth.club_code,
                                name_vi: auth.club_name_vi,
                                name_en: auth.club_name_en,
                              },
                              locale
                            )}
                          </div>
                          <div className="text-[11.5px] bk-num" style={{ color: 'var(--text-muted)' }}>
                            {auth.club_code}
                          </div>
                        </td>
                        <td
                          data-label={locale === 'vi' ? 'Hiệu lực' : 'Validity'}
                          className="text-[12px] bk-num"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          <div>{formatDateVi(auth.valid_from)}</div>
                          {auth.valid_until ? (
                            <div style={{ color: 'var(--text-muted)' }}>
                              → {formatDateVi(auth.valid_until)}
                            </div>
                          ) : null}
                        </td>
                        <td data-label={locale === 'vi' ? 'Trạng thái' : 'Status'}>
                          {auth.revoked_at ? (
                            <StatusText tone="neutral">
                              {locale === 'vi' ? 'Đã thu hồi' : 'Revoked'}
                            </StatusText>
                          ) : (
                            <StatusText tone="free">
                              {locale === 'vi' ? 'Đang hiệu lực' : 'Active'}
                            </StatusText>
                          )}
                        </td>
                        <td data-label={locale === 'vi' ? 'Thao tác' : 'Action'}>
                          {!auth.revoked_at ? (
                            <button
                              type="button"
                              disabled={revokeClubAuthMutation.isPending}
                              onClick={() => revokeClubAuthMutation.mutate(auth.id)}
                              className="bk-link bk-link-crimson text-[12.5px]"
                            >
                              {locale === 'vi' ? 'Thu hồi' : 'Revoke'}
                            </button>
                          ) : (
                            <span style={{ color: 'var(--text-muted)' }}>—</span>
                          )}
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </section>
        </div>
      ) : null}

      {/* 3. Timetable Sync Excel (academic_affairs, system_admin) */}
      {subTab === 'timetable_import' && allowedTabs.includes('timetable_import') ? (
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-4 items-start">
          {/* Active Term Card */}
          <section className="lg:col-span-5 bk-panel p-4 space-y-3">
            <div className="flex items-center gap-2">
              <FileSpreadsheet className="w-4.5 h-4.5" style={{ color: 'var(--action-accent)' }} />
              <h2 className="text-[15.5px] font-semibold">
                {locale === 'vi' ? 'Học kỳ đang áp dụng' : 'Current active term'}
              </h2>
            </div>

            <dl
              className="grid grid-cols-2 gap-3 p-3.5 rounded-[6px] text-[13px]"
              style={{ background: 'var(--bg-surface-soft)', border: '1px solid var(--border-subtle)' }}
            >
              <div>
                <dt className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi' ? 'Mã học kỳ' : 'Term code'}
                </dt>
                <dd className="text-[18px] font-bold bk-num mt-0.5" style={{ color: 'var(--action-accent)' }}>
                  {activeTerm?.term_code ?? '—'}
                </dd>
              </div>
              <div>
                <dt className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi' ? 'Số lớp học phần' : 'Scheduled rows'}
                </dt>
                <dd className="text-[18px] font-bold bk-num mt-0.5">
                  {activeTerm ? activeTerm.row_count.toLocaleString(locale === 'vi' ? 'vi-VN' : 'en-US') : '—'}
                </dd>
              </div>
              <div className="col-span-2">
                <dt className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi' ? 'Tệp nguồn gần nhất' : 'Source file'}
                </dt>
                <dd className="font-medium bk-mono text-[12.5px] mt-0.5 break-all">
                  {activeTerm?.source_filename || '—'}
                </dd>
              </div>
              <div className="col-span-2">
                <dt className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi' ? 'Cập nhật lúc' : 'Last synced'}
                </dt>
                <dd className="bk-num mt-0.5" style={{ color: 'var(--text-secondary)' }}>
                  {activeTerm?.updated_at ? formatIsoHanoiDateTime(activeTerm.updated_at) : '—'}
                </dd>
              </div>
            </dl>
          </section>

          {/* Upload Excel Form */}
          <section className="lg:col-span-7 bk-panel p-4 space-y-4">
            <div>
              <h2 className="text-[15.5px] font-semibold">
                {locale === 'vi' ? 'Tải lên tệp thời khóa biểu (.xlsx)' : 'Upload timetable workbook (.xlsx)'}
              </h2>
              <p className="text-[12.5px] mt-1" style={{ color: 'var(--text-muted)' }}>
                {locale === 'vi'
                  ? 'Hệ thống đọc trực tiếp tệp Excel thời khóa biểu một học kỳ, cập nhật trạng thái phòng học và tự động điều chỉnh sức chứa khi lớp vượt ngưỡng hiện tại.'
                  : 'Upload a single-term HUST timetable Excel file (.xlsx) to atomically replace schedules and update room availability.'}
              </p>
            </div>

            <div
              className="p-4 rounded-[6px] space-y-3"
              style={{
                background: 'var(--bg-surface-soft)',
                border: '1px dashed var(--border-strong)',
              }}
            >
              <input
                ref={fileInputRef}
                type="file"
                accept=".xlsx"
                data-testid="timetable-xlsx-input"
                onChange={(e) => {
                  const file = e.target.files?.[0] ?? null;
                  setSelectedFile(file);
                  setImportResult(null);
                }}
                className="block w-full text-[13px] file:mr-3 file:py-1.5 file:px-3 file:rounded-[5px] file:border file:border-[#D9D9D9] file:bg-white file:text-[13px] file:font-medium file:cursor-pointer"
              />

              {selectedFile ? (
                <div className="text-[12.5px] bk-num" style={{ color: 'var(--text-secondary)' }}>
                  {locale === 'vi' ? 'Đã chọn:' : 'Selected:'}{' '}
                  <strong>{selectedFile.name}</strong> ({(selectedFile.size / 1024).toFixed(1)} KB)
                </div>
              ) : null}

              <button
                type="button"
                data-testid="timetable-upload-btn"
                disabled={!selectedFile || importTimetableMutation.isPending}
                onClick={() => {
                  if (selectedFile) importTimetableMutation.mutate(selectedFile);
                }}
                className="bk-btn bk-btn-primary"
              >
                <Upload className="w-4 h-4" />
                {importTimetableMutation.isPending
                  ? locale === 'vi'
                    ? 'Đang đồng bộ dữ liệu…'
                    : 'Syncing timetable…'
                  : locale === 'vi'
                    ? 'Tải lên & Đồng bộ'
                    : 'Upload & Sync'}
              </button>
            </div>

            {importResult ? (
              <div
                role="status"
                aria-live="polite"
                className="p-4 rounded-[6px] space-y-2"
                style={{
                  background: 'var(--status-free-bg)',
                  border: '1px solid var(--ks-success-color-border)',
                  color: 'var(--status-free-ink)',
                }}
              >
                <div className="text-[14px] font-semibold">
                  {locale === 'vi'
                    ? `Đồng bộ thành công học kỳ ${importResult.term_code}`
                    : `Timetable synced for term ${importResult.term_code}`}
                </div>
                <dl className="grid grid-cols-2 sm:grid-cols-4 gap-2.5 text-[12.5px] bk-num">
                  <div>
                    <dt className="opacity-80">{locale === 'vi' ? 'Đã nhập' : 'Imported'}</dt>
                    <dd className="text-[15px] font-bold">{importResult.imported_rows}</dd>
                  </div>
                  <div>
                    <dt className="opacity-80">{locale === 'vi' ? 'Bỏ qua' : 'Skipped'}</dt>
                    <dd className="text-[15px] font-bold">{importResult.skipped_rows}</dd>
                  </div>
                  <div>
                    <dt className="opacity-80">{locale === 'vi' ? 'Phòng khớp' : 'Rooms matched'}</dt>
                    <dd className="text-[15px] font-bold">{importResult.rooms_matched}</dd>
                  </div>
                  <div>
                    <dt className="opacity-80">{locale === 'vi' ? 'Cập nhật sức chứa' : 'Cap. upgraded'}</dt>
                    <dd className="text-[15px] font-bold">{importResult.rooms_capacity_upgraded}</dd>
                  </div>
                </dl>
              </div>
            ) : null}
          </section>
        </div>
      ) : null}

      {/* 4. Activity Log (system_admin only) */}
      {subTab === 'audit' && allowedTabs.includes('audit') ? (
        <div className="space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <span className="text-[13px] bk-num" style={{ color: 'var(--text-muted)' }}>
              {locale === 'vi' ? (
                <>
                  Hiển thị <strong style={{ color: 'var(--text-primary)' }}>{auditEntries.length}</strong> hoạt động gần nhất
                </>
              ) : (
                <>
                  Showing <strong style={{ color: 'var(--text-primary)' }}>{auditEntries.length}</strong> recent records
                </>
              )}
            </span>
            <button
              type="button"
              disabled={verifyMutation.isPending}
              onClick={() => verifyMutation.mutate()}
              className="bk-btn bk-btn-primary"
            >
              {verifyMutation.isPending
                ? locale === 'vi'
                  ? 'Đang xác minh…'
                  : 'Verifying…'
                : locale === 'vi'
                  ? 'Xác minh toàn vẹn'
                  : 'Verify integrity'}
            </button>
          </div>

          {verifyResult ? (
            <div
              role="status"
              aria-live="polite"
              className="p-3.5 rounded-[6px] text-[13px] font-medium bk-num"
              style={{
                background: verifyResult.valid ? 'var(--status-free-bg)' : 'var(--status-err-bg)',
                color: verifyResult.valid ? 'var(--status-free-ink)' : 'var(--status-err-ink)',
                border: `1px solid ${verifyResult.valid ? 'var(--ks-success-color-border)' : 'var(--action-primary-border)'}`,
              }}
            >
              {verifyResult.valid
                ? locale === 'vi'
                  ? `Dữ liệu hợp lệ: đã xác minh ${verifyResult.checked_count} bản ghi, không phát hiện chỉnh sửa trái phép.`
                  : `Integrity verified: ${verifyResult.checked_count} records checked, no tampering detected.`
                : locale === 'vi'
                  ? `Phát hiện bất thường tại bản ghi #${verifyResult.tampered_seq ?? '?'}.`
                  : `Integrity check failed at record #${verifyResult.tampered_seq ?? '?'}.`}
            </div>
          ) : null}

          <div
            tabIndex={0}
            role="region"
            aria-label={locale === 'vi' ? 'Bảng nhật ký hoạt động' : 'Activity log table'}
            className="bk-table-wrap bk-table-scroll"
          >
            <table className="bk-table bk-table-responsive">
              <thead>
                <tr>
                  <th>{locale === 'vi' ? 'STT' : '#'}</th>
                  <th>{locale === 'vi' ? 'Thời gian' : 'Time'}</th>
                  <th>{locale === 'vi' ? 'Người thực hiện' : 'User'}</th>
                  <th>{locale === 'vi' ? 'Hoạt động' : 'Activity'}</th>
                  <th>{locale === 'vi' ? 'Đối tượng' : 'Target'}</th>
                  <th>{locale === 'vi' ? 'Kết quả' : 'Result'}</th>
                  <th>{locale === 'vi' ? 'Mã lưu' : 'Ref'}</th>
                </tr>
              </thead>
              <tbody>
                {auditEntries.length === 0 ? (
                  <tr>
                    <td colSpan={7} className="text-center py-8" style={{ color: 'var(--text-muted)' }}>
                      {locale === 'vi' ? 'Chưa có bản ghi hoạt động nào.' : 'No activity records yet.'}
                    </td>
                  </tr>
                ) : (
                  auditEntries.map((row) => {
                    const out = formatAuditOutcome(row.outcome, locale);
                    return (
                      <tr key={row.seq}>
                        <th scope="row" className="bk-num">
                          {row.seq}
                        </th>
                        <td
                          data-label={locale === 'vi' ? 'Thời gian' : 'Time'}
                          className="bk-num whitespace-nowrap"
                        >
                          {formatIsoHanoiDateTime(row.occurred_at)}
                        </td>
                        <td data-label={locale === 'vi' ? 'Người thực hiện' : 'User'}>
                          <div className="font-medium">
                            {row.actor_name ?? (locale === 'vi' ? 'Hệ thống' : 'System')}
                          </div>
                          {row.actor_role ? (
                            <div className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                              {formatRoleLabel(row.actor_role, locale)}
                            </div>
                          ) : null}
                        </td>
                        <td data-label={locale === 'vi' ? 'Hoạt động' : 'Activity'}>
                          {formatAuditAction(row.action, locale)}
                        </td>
                        <td
                          data-label={locale === 'vi' ? 'Đối tượng' : 'Target'}
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          {formatAuditResource(row.resource_type, locale)}
                        </td>
                        <td data-label={locale === 'vi' ? 'Kết quả' : 'Result'}>
                          <StatusText tone={out.tone}>{out.label}</StatusText>
                        </td>
                        <td
                          data-label={locale === 'vi' ? 'Mã lưu' : 'Ref'}
                          className="bk-mono text-[11.5px]"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {row.entry_hash_hex.slice(0, 10)}
                        </td>
                      </tr>
                    );
                  })
                )}
              </tbody>
            </table>
          </div>
        </div>
      ) : null}
    </div>
  );
}
