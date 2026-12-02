import { useEffect, useMemo, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Copy, Eye, EyeOff, RefreshCw, Search } from 'lucide-react';
import {
  api,
  ApiError,
  unwrapList,
  type AuthSession,
  type LabExceptionRequest,
  type LabItem,
  type LabPinRevealResponse,
  type LabRevealAuditEntry,
  type LabRosterEntry,
} from '@/lib/api';
import { StatusText } from '@/components/ui/Badge';
import { TimeSelect24h, ViDatePicker } from '@/components/ui/DateTimeControls';
import { useToast } from '@/components/ui/ToastProvider';
import {
  formatDenialReason,
  formatIsoHanoiDateTime,
  formatIsoHanoiRange,
  formatLabAccessSource,
  formatLabDisplayName,
  formatLabExceptionStatus,
  formatRevealOutcome,
  formatRoleLabel,
  formatSmartLockProvider,
  getDefaultHustDate,
  hanoiDateMinToIsoUtc,
  localizeApiError,
  localizeRecordText,
  sanitizeLabEquipment,
} from '@/lib/hust';
import type { Locale } from '@/lib/i18n';

interface LabsWorkspaceProps {
  locale: Locale;
  session: AuthSession;
  initialSearch?: string;
}

type LabDetailTab = 'vault' | 'roster' | 'exceptions' | 'audit';

const LAB_BUILDINGS = ['ALL', 'B1', 'C7', 'D8', 'C4', 'C5', 'C9', 'C10', 'D3', 'T'];

export function LabsWorkspace({ locale, session, initialSearch = '' }: LabsWorkspaceProps) {
  const queryClient = useQueryClient();
  const { pushToast } = useToast();

  const [building, setBuilding] = useState('ALL');
  const [search, setSearch] = useState(initialSearch);
  const [selectedLabId, setSelectedLabId] = useState<string | null>(null);
  const [detailTab, setDetailTab] = useState<LabDetailTab>('vault');

  const [revealed, setRevealed] = useState<LabPinRevealResponse | null>(null);
  const [secondsLeft, setSecondsLeft] = useState<number>(0);

  const [rosterInput, setRosterInput] = useState('');

  const [excDate, setExcDate] = useState(getDefaultHustDate);
  const [excStart, setExcStart] = useState(1080);
  const [excEnd, setExcEnd] = useState(1230);
  const [excReason, setExcReason] = useState('');

  const canApproveLabAccess = Boolean(session.capabilities?.can_approve_lab_access);

  const labsQuery = useQuery({
    queryKey: ['labs', building, search],
    queryFn: () =>
      api.getLabs({
        building: building === 'ALL' ? undefined : building,
        q: search.trim() || undefined,
      }),
  });

  const labs = useMemo(() => {
    const raw = unwrapList<LabItem>(labsQuery.data, 'labs');
    const score = (lab: LabItem) =>
      (lab.can_manage_lab ? 4 : 0) +
      (lab.can_reveal_pin ? 2 : 0) +
      (lab.my_access_status === 'authorized' || lab.my_access_status === 'manager' ? 1 : 0);
    return [...raw].sort((a, b) => score(b) - score(a) || a.room_code.localeCompare(b.room_code));
  }, [labsQuery.data]);

  useEffect(() => {
    setSelectedLabId(null);
  }, [session.user.id]);

  const selectedLab = useMemo(
    () => labs.find((l) => l.id === selectedLabId) ?? labs[0] ?? null,
    [labs, selectedLabId]
  );

  // Per-lab management authority (true for lab_manager AND assigned lecturer / school_office / TA)
  const canManageSelectedLab = Boolean(selectedLab?.can_manage_lab);
  const canRotatePin = Boolean(canManageSelectedLab && canApproveLabAccess);
  const canRevealSelectedPin = Boolean(selectedLab?.can_reveal_pin);
  const canViewRevealAudit = canManageSelectedLab;

  const visibleDetailTabs = useMemo<Array<{ id: LabDetailTab; label: string }>>(() => {
    const tabs: Array<{ id: LabDetailTab; label: string }> = [
      { id: 'vault', label: locale === 'vi' ? 'Mã mở cửa' : 'Door PIN' },
    ];
    if (canManageSelectedLab) {
      tabs.push({
        id: 'roster',
        label:
          locale === 'vi'
            ? `Thành viên (${selectedLab?.roster_count ?? 0})`
            : `Members (${selectedLab?.roster_count ?? 0})`,
      });
    }
    tabs.push({
      id: 'exceptions',
      label:
        locale === 'vi'
          ? `Đơn xin vào (${selectedLab?.pending_exceptions_count ?? 0})`
          : `Access requests (${selectedLab?.pending_exceptions_count ?? 0})`,
    });
    if (canViewRevealAudit) {
      tabs.push({
        id: 'audit',
        label: locale === 'vi' ? 'Lịch sử xem mã' : 'Access log',
      });
    }
    return tabs;
  }, [canManageSelectedLab, canViewRevealAudit, selectedLab?.roster_count, selectedLab?.pending_exceptions_count, locale]);

  useEffect(() => {
    const allowedIds = visibleDetailTabs.map((t) => t.id);
    if (!allowedIds.includes(detailTab)) {
      setDetailTab('vault');
    }
  }, [visibleDetailTabs, detailTab]);

  useEffect(() => {
    setRevealed(null);
    setSecondsLeft(0);
  }, [selectedLab?.id]);

  useEffect(() => {
    if (!revealed || secondsLeft <= 0) {
      if (revealed && secondsLeft <= 0) setRevealed(null);
      return;
    }
    const timer = window.setInterval(() => {
      setSecondsLeft((prev) => {
        if (prev <= 1) {
          setRevealed(null);
          return 0;
        }
        return prev - 1;
      });
    }, 1000);
    return () => window.clearInterval(timer);
  }, [revealed, secondsLeft]);

  const rosterQuery = useQuery({
    queryKey: ['lab-roster', selectedLab?.id],
    enabled: Boolean(selectedLab?.id && detailTab === 'roster' && canManageSelectedLab),
    queryFn: () => api.getLabRoster(selectedLab!.id),
  });

  const exceptionsQuery = useQuery({
    queryKey: ['lab-exceptions', selectedLab?.id],
    enabled: Boolean(selectedLab?.id && detailTab === 'exceptions'),
    queryFn: () => api.getLabExceptions({ lab_id: selectedLab!.id }),
  });

  const revealAuditQuery = useQuery({
    queryKey: ['lab-reveal-audit', selectedLab?.id],
    enabled: Boolean(selectedLab?.id && detailTab === 'audit' && canViewRevealAudit),
    queryFn: () => api.getLabRevealAudit(selectedLab!.id),
  });

  const roster = useMemo(
    () => unwrapList<LabRosterEntry>(rosterQuery.data, 'entries', 'roster'),
    [rosterQuery.data]
  );
  const exceptions = useMemo(
    () => unwrapList<LabExceptionRequest>(exceptionsQuery.data, 'exceptions', 'entries'),
    [exceptionsQuery.data]
  );
  const revealAudits = useMemo(
    () => unwrapList<LabRevealAuditEntry>(revealAuditQuery.data, 'entries'),
    [revealAuditQuery.data]
  );

  const revealMutation = useMutation({
    mutationFn: (labId: string) => api.revealLabPin(labId),
    onSuccess: (res) => {
      const ttl = res.display_ttl_secs || 30;
      setRevealed(res);
      setSecondsLeft(ttl);
      void queryClient.invalidateQueries({ queryKey: ['lab-reveal-audit', res.lab_id] });
      pushToast(
        'success',
        locale === 'vi'
          ? `Đã hiển thị mã mở cửa phòng ${selectedLab?.room_code ?? res.lab_code}`
          : `Door PIN displayed for ${selectedLab?.room_code ?? res.lab_code}`,
        locale === 'vi' ? `Mã sẽ tự ẩn sau ${ttl} giây.` : `Auto-hides after ${ttl} seconds.`
      );
    },
    onError: (err) => {
      const apiErr = err instanceof ApiError ? err : null;
      const reason = apiErr?.code
        ? formatDenialReason(apiErr.code, locale)
        : localizeApiError(err, locale);
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể xem mã PIN cửa' : 'Cannot view door PIN',
        reason
      );
    },
  });

  const rotateMutation = useMutation({
    mutationFn: (labId: string) =>
      api.rotateLabPin(labId, { rotation_reason: 'manual_security_rotation', valid_days: 14 }),
    onSuccess: () => {
      setRevealed(null);
      setSecondsLeft(0);
      void queryClient.invalidateQueries({ queryKey: ['labs'] });
      pushToast(
        'success',
        locale === 'vi' ? 'Đã đổi mã PIN cửa mới' : 'Door PIN reset',
        locale === 'vi'
          ? 'Mã cũ đã hết hiệu lực và đồng bộ sang khóa cửa.'
          : 'The previous PIN has been deactivated and the door lock updated.'
      );
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể đổi mã PIN cửa' : 'Could not reset door PIN',
        localizeApiError(err, locale)
      );
    },
  });

  const addRosterMutation = useMutation({
    mutationFn: (labId: string) => {
      const val = rosterInput.trim();
      const isEmail = val.includes('@');
      return api.addLabRoster(labId, {
        email: isEmail ? val : undefined,
        student_or_staff_id: !isEmail ? val : undefined,
        access_source: 'research_member',
      });
    },
    onSuccess: () => {
      setRosterInput('');
      void queryClient.invalidateQueries({ queryKey: ['lab-roster', selectedLab?.id] });
      void queryClient.invalidateQueries({ queryKey: ['labs'] });
      pushToast(
        'success',
        locale === 'vi' ? 'Đã thêm thành viên vào phòng thí nghiệm' : 'Member added to laboratory'
      );
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể thêm thành viên' : 'Could not add member',
        localizeApiError(err, locale)
      );
    },
  });

  const removeRosterMutation = useMutation({
    mutationFn: ({ labId, entryId }: { labId: string; entryId: string }) =>
      api.removeLabRoster(labId, entryId),
    onSuccess: (res) => {
      setRevealed(null);
      void queryClient.invalidateQueries({ queryKey: ['lab-roster', selectedLab?.id] });
      void queryClient.invalidateQueries({ queryKey: ['labs'] });
      pushToast(
        res.pin_auto_rotated ? 'warning' : 'success',
        res.pin_auto_rotated
          ? locale === 'vi'
            ? 'Đã thu hồi quyền và cập nhật mã PIN mới'
            : 'Access revoked and door PIN updated'
          : locale === 'vi'
            ? 'Đã thu hồi quyền vào phòng thí nghiệm'
            : 'Laboratory access revoked',
        res.pin_auto_rotated
          ? locale === 'vi'
            ? 'Mã PIN cửa cũ đã được thay đổi tự động.'
            : 'The previous door PIN was replaced automatically.'
          : undefined
      );
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể thu hồi quyền' : 'Could not revoke access',
        localizeApiError(err, locale)
      );
    },
  });

  const createExceptionMutation = useMutation({
    mutationFn: (labId: string) =>
      api.createLabException({
        lab_id: labId,
        justification: excReason.trim(),
        start_at: hanoiDateMinToIsoUtc(excDate, excStart),
        end_at: hanoiDateMinToIsoUtc(excDate, excEnd),
      }),
    onSuccess: () => {
      setExcReason('');
      void queryClient.invalidateQueries({ queryKey: ['lab-exceptions'] });
      void queryClient.invalidateQueries({ queryKey: ['labs'] });
      pushToast(
        'success',
        locale === 'vi' ? 'Đã gửi đơn xin vào phòng thí nghiệm' : 'Access request submitted'
      );
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể gửi đơn xin vào' : 'Could not submit request',
        localizeApiError(err, locale)
      );
    },
  });

  const decideExceptionMutation = useMutation({
    mutationFn: ({ id, decision }: { id: string; decision: 'approve' | 'reject' }) =>
      api.decideLabException(id, {
        decision,
        note:
          decision === 'approve'
            ? locale === 'vi'
              ? 'Đồng ý cấp quyền sử dụng phòng thí nghiệm theo khung giờ đăng ký'
              : 'Approved laboratory access for requested time window'
            : locale === 'vi'
              ? 'Không phù hợp lịch sử dụng phòng thí nghiệm'
              : 'Request does not match laboratory schedule',
      }),
    onSuccess: (_res, vars) => {
      void queryClient.invalidateQueries({ queryKey: ['lab-exceptions'] });
      void queryClient.invalidateQueries({ queryKey: ['lab-roster'] });
      void queryClient.invalidateQueries({ queryKey: ['labs'] });
      void queryClient.invalidateQueries({ queryKey: ['security-roster'] });
      pushToast(
        'success',
        vars.decision === 'approve'
          ? locale === 'vi'
            ? 'Đã duyệt đơn xin vào phòng thí nghiệm'
            : 'Access request approved'
          : locale === 'vi'
            ? 'Đã từ chối đơn xin vào'
            : 'Access request rejected'
      );
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể xử lý đơn' : 'Could not process request',
        localizeApiError(err, locale)
      );
    },
  });

  const handleCopyPin = () => {
    if (!revealed?.pin) return;
    void navigator.clipboard?.writeText(revealed.pin);
    pushToast('info', locale === 'vi' ? 'Đã sao chép mã mở cửa' : 'Door PIN copied');
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h1 className="text-[22px] font-semibold">
          {locale === 'vi' ? 'Phòng thí nghiệm' : 'Laboratories'}
        </h1>
        <span className="text-[13px] bk-num" style={{ color: 'var(--text-muted)' }}>
          {locale === 'vi' ? (
            <>
              Tổng <strong style={{ color: 'var(--text-primary)' }}>{labs.length}</strong> phòng thí nghiệm
            </>
          ) : (
            <>
              Total <strong style={{ color: 'var(--text-primary)' }}>{labs.length}</strong> laboratories
            </>
          )}
        </span>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <select
          aria-label={locale === 'vi' ? 'Tòa nhà' : 'Building'}
          value={building}
          onChange={(e) => setBuilding(e.target.value)}
          className="bk-select bk-num"
          style={{ width: '152px' }}
        >
          {LAB_BUILDINGS.map((b) => (
            <option key={b} value={b}>
              {b === 'ALL'
                ? locale === 'vi'
                  ? 'Tất cả tòa nhà'
                  : 'All buildings'
                : locale === 'vi'
                  ? `Tòa ${b}`
                  : `Building ${b}`}
            </option>
          ))}
        </select>

        <div className="relative flex-1 min-w-[200px] sm:max-w-[320px] sm:ml-auto">
          <input
            type="search"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={locale === 'vi' ? 'Tìm mã phòng, tên phòng thí nghiệm…' : 'Search room or lab name…'}
            className="bk-input"
            style={{ paddingRight: '34px' }}
          />
          <Search
            className="w-4 h-4 absolute right-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
            style={{ color: 'var(--action-accent)' }}
            aria-hidden="true"
          />
        </div>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-4 items-start">
        <aside className="lg:col-span-5 bk-panel overflow-hidden flex flex-col max-h-[640px]">
          <div
            className="px-3.5 py-2.5 text-[14px] font-semibold"
            style={{ borderBottom: '1px solid var(--border-table-head)', background: 'var(--bg-table-header)' }}
          >
            {locale === 'vi'
              ? `Danh sách phòng thí nghiệm (${labs.length})`
              : `Laboratories (${labs.length})`}
          </div>

          <div className="overflow-y-auto divide-y" style={{ borderColor: 'var(--border-hair)' }}>
            {labsQuery.isLoading ? (
              <div className="p-6 text-center text-[13px]" style={{ color: 'var(--text-muted)' }}>
                {locale === 'vi' ? 'Đang tải danh sách phòng thí nghiệm…' : 'Loading laboratories…'}
              </div>
            ) : labs.length === 0 ? (
              <div className="p-6 text-center text-[13px]" style={{ color: 'var(--text-muted)' }}>
                {locale === 'vi' ? 'Không có phòng thí nghiệm phù hợp.' : 'No matching laboratories.'}
              </div>
            ) : (
              labs.map((lab) => {
                const isSelected = selectedLab?.id === lab.id;
                const authorized =
                  lab.can_reveal_pin ||
                  lab.my_access_status === 'authorized' ||
                  lab.my_access_status === 'exception_approved' ||
                  lab.my_access_status === 'manager';
                return (
                  <button
                    key={lab.id}
                    type="button"
                    onClick={() => setSelectedLabId(lab.id)}
                    className="w-full text-left px-3.5 py-2.5 cursor-pointer border-0 transition-colors hover:bg-[var(--bg-row-hover)]"
                    style={{
                      background: isSelected ? 'var(--action-primary-soft)' : 'transparent',
                      boxShadow: isSelected ? 'inset 3px 0 0 var(--action-accent)' : 'none',
                    }}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[13.5px] font-semibold bk-num">
                        {lab.room_code}
                        {lab.unit_code ? (
                          <span className="ml-2 font-normal text-[12px]" style={{ color: 'var(--text-muted)' }}>
                            {lab.unit_code}
                          </span>
                        ) : null}
                      </span>
                      <StatusText tone={authorized ? 'free' : 'warn'} className="text-[12px]">
                        {lab.can_manage_lab
                          ? locale === 'vi'
                            ? 'Quản lý'
                            : 'Manager'
                          : authorized
                            ? locale === 'vi'
                              ? 'Có quyền vào'
                              : 'Authorized'
                            : locale === 'vi'
                              ? 'Chưa cấp quyền'
                              : 'Restricted'}
                      </StatusText>
                    </div>
                    <div className="text-[13px] font-medium mt-0.5">
                      {formatLabDisplayName(lab, locale)}
                    </div>
                    <div className="text-[12px] mt-0.5 bk-num" style={{ color: 'var(--text-muted)' }}>
                      {formatSmartLockProvider(lab.smart_lock_provider, locale)}
                      {lab.workstation_count
                        ? locale === 'vi'
                          ? ` · ${lab.working_workstations ?? lab.workstation_count}/${lab.workstation_count} máy trạm`
                          : ` · ${lab.working_workstations ?? lab.workstation_count}/${lab.workstation_count} workstations`
                        : ''}
                    </div>
                  </button>
                );
              })
            )}
          </div>
        </aside>

        <section className="lg:col-span-7 bk-panel overflow-hidden">
          {selectedLab ? (
            <>
              <div
                className="p-4"
                style={{ borderBottom: '1px solid var(--border-hair)', background: 'var(--bg-surface-soft)' }}
              >
                <div className="flex items-baseline gap-2 flex-wrap">
                  <span className="text-[16px] font-bold bk-num" style={{ color: 'var(--action-accent)' }}>
                    {selectedLab.room_code}
                  </span>
                  <span className="text-[12.5px] font-medium" style={{ color: 'var(--text-secondary)' }}>
                    {selectedLab.unit_code ?? selectedLab.building_code}
                  </span>
                </div>
                <h2 className="text-[15px] font-semibold mt-1">
                  {formatLabDisplayName(selectedLab, locale)}
                </h2>
                <div className="text-[12.5px] mt-0.5" style={{ color: 'var(--text-muted)' }}>
                  {sanitizeLabEquipment(
                    selectedLab.equipment_summary,
                    selectedLab.smart_lock_provider,
                    selectedLab.workstation_count,
                    selectedLab.working_workstations,
                    locale
                  )}
                </div>
              </div>

              {/* Strictly Authorized Sub-Tabs */}
              <div
                role="tablist"
                aria-label={locale === 'vi' ? 'Mục phòng thí nghiệm' : 'Laboratory sections'}
                className="bk-card-tabs px-4 pt-3"
              >
                {visibleDetailTabs.map((tab) => (
                  <button
                    key={tab.id}
                    type="button"
                    role="tab"
                    aria-selected={detailTab === tab.id}
                    onClick={() => setDetailTab(tab.id)}
                    className="bk-card-tab"
                  >
                    {tab.label}
                  </button>
                ))}
              </div>

              <div className="p-4">
                {detailTab === 'vault' ? (
                  <div
                    className="p-4 rounded-[6px] space-y-3"
                    style={{ background: 'var(--bg-surface-soft)', border: '1px solid var(--border-subtle)' }}
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div>
                        <div className="text-[14.5px] font-semibold">
                          {locale === 'vi' ? 'Mã mở cửa phòng' : 'Room door PIN'}
                        </div>
                        <div className="text-[12.5px] mt-0.5" style={{ color: 'var(--text-muted)' }}>
                          {canRevealSelectedPin
                            ? locale === 'vi'
                              ? 'Mã tự ẩn sau 30 giây. Tối đa 3 lần xem trong 15 phút.'
                              : 'Auto-hides after 30s. Up to 3 views per 15 minutes.'
                            : locale === 'vi'
                              ? 'Chỉ thành viên được cấp quyền hoặc giảng viên phụ trách mới xem được mã mở cửa.'
                              : 'Only authorized lab members or assigned faculty can view the door PIN.'}
                        </div>
                      </div>
                      {canRotatePin ? (
                        <button
                          type="button"
                          disabled={rotateMutation.isPending}
                          onClick={() => rotateMutation.mutate(selectedLab.id)}
                          className="bk-btn bk-btn-sm"
                        >
                          <RefreshCw className={`w-3.5 h-3.5 ${rotateMutation.isPending ? 'animate-spin' : ''}`} />
                          {locale === 'vi' ? 'Đổi mã mới' : 'Reset PIN'}
                        </button>
                      ) : null}
                    </div>

                    {revealed ? (
                      <div
                        className="p-4 rounded-[6px] space-y-2.5"
                        style={{ background: 'var(--bg-surface)', border: '1.5px solid var(--action-accent)' }}
                      >
                        <div className="flex items-center justify-between gap-2 flex-wrap">
                          <span className="text-[13px] font-semibold bk-num" style={{ color: 'var(--action-accent)' }}>
                            {selectedLab.room_code}
                          </span>
                          <div className="flex items-center gap-1.5">
                            <button type="button" onClick={handleCopyPin} className="bk-btn bk-btn-sm">
                              <Copy className="w-3.5 h-3.5" /> {locale === 'vi' ? 'Sao chép' : 'Copy'}
                            </button>
                            <button
                              type="button"
                              onClick={() => {
                                setRevealed(null);
                                setSecondsLeft(0);
                              }}
                              className="bk-btn bk-btn-sm"
                            >
                              <EyeOff className="w-3.5 h-3.5" /> {locale === 'vi' ? 'Ẩn' : 'Hide'}
                            </button>
                          </div>
                        </div>
                        <div className="bk-pin-display text-center py-2">{revealed.pin}</div>
                        <div className="text-[12.5px] text-center bk-num" style={{ color: 'var(--text-muted)' }}>
                          {locale === 'vi'
                            ? `Người xem: ${session.user.full_name} · Tự ẩn sau ${secondsLeft} giây`
                            : `Viewed by: ${session.user.full_name} · Hides in ${secondsLeft}s`}
                        </div>
                      </div>
                    ) : canRevealSelectedPin ? (
                      <div className="flex flex-wrap items-center justify-between gap-3 py-2">
                        <div
                          className="bk-mono text-[22px] tracking-[0.22em] font-bold"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          ••••••
                        </div>
                        <button
                          type="button"
                          disabled={revealMutation.isPending}
                          onClick={() => revealMutation.mutate(selectedLab.id)}
                          className="bk-btn bk-btn-primary"
                        >
                          <Eye className="w-4 h-4" />
                          {revealMutation.isPending
                            ? locale === 'vi'
                              ? 'Đang kiểm tra…'
                              : 'Checking…'
                            : locale === 'vi'
                              ? 'Xem mã'
                              : 'Show PIN'}
                        </button>
                      </div>
                    ) : (
                      <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
                        <span className="text-[13px]" style={{ color: 'var(--text-secondary)' }}>
                          {locale === 'vi'
                            ? 'Bạn chưa có quyền mở cửa phòng thí nghiệm này.'
                            : 'You do not currently have door access to this laboratory.'}
                        </span>
                        <button
                          type="button"
                          onClick={() => setDetailTab('exceptions')}
                          className="bk-btn bk-btn-outline-crimson bk-btn-sm"
                        >
                          {locale === 'vi' ? 'Gửi đơn xin vào' : 'Request access'}
                        </button>
                      </div>
                    )}
                  </div>
                ) : detailTab === 'roster' && canManageSelectedLab ? (
                  <div className="space-y-3">
                    <div className="flex flex-wrap items-center gap-2">
                      <input
                        type="text"
                        value={rosterInput}
                        onChange={(e) => setRosterInput(e.target.value)}
                        placeholder={
                          locale === 'vi'
                            ? 'Email hoặc MSSV sinh viên…'
                            : 'Student email or ID…'
                        }
                        className="bk-input flex-1 min-w-[200px]"
                      />
                      <button
                        type="button"
                        disabled={!rosterInput.trim() || addRosterMutation.isPending}
                        onClick={() => addRosterMutation.mutate(selectedLab.id)}
                        className="bk-btn bk-btn-primary bk-btn-sm"
                      >
                        {locale === 'vi' ? 'Thêm thành viên' : 'Add member'}
                      </button>
                    </div>

                    <div
                      tabIndex={0}
                      role="region"
                      aria-label={locale === 'vi' ? 'Danh sách thành viên' : 'Lab members'}
                      className="bk-table-wrap"
                    >
                      <table className="bk-table">
                        <thead>
                          <tr>
                            <th>{locale === 'vi' ? 'Thành viên' : 'Member'}</th>
                            <th>{locale === 'vi' ? 'MSSV / Email' : 'ID / Email'}</th>
                            <th>{locale === 'vi' ? 'Phân loại' : 'Access type'}</th>
                            <th>{locale === 'vi' ? 'Thao tác' : 'Action'}</th>
                          </tr>
                        </thead>
                        <tbody>
                          {roster.length === 0 ? (
                            <tr>
                              <td colSpan={4} className="text-center py-6" style={{ color: 'var(--text-muted)' }}>
                                {locale === 'vi'
                                  ? 'Chưa có thành viên nào trong danh sách.'
                                  : 'No members in this laboratory roster.'}
                              </td>
                            </tr>
                          ) : (
                            roster.map((entry) => (
                              <tr key={entry.id}>
                                <th scope="row">
                                  <div>{entry.full_name}</div>
                                  {entry.revoked_at ? (
                                    <div className="text-[12px] font-normal" style={{ color: 'var(--status-err-ink)' }}>
                                      {locale === 'vi' ? 'Đã thu hồi' : 'Revoked'}
                                    </div>
                                  ) : null}
                                </th>
                                <td className="bk-num text-[12.5px]" style={{ color: 'var(--text-secondary)' }}>
                                  {entry.student_or_staff_id ? `${entry.student_or_staff_id} · ` : ''}
                                  {entry.email}
                                </td>
                                <td className="text-[12.5px]" style={{ color: 'var(--text-secondary)' }}>
                                  {formatLabAccessSource(entry.access_source, locale)}
                                </td>
                                <td>
                                  {!entry.revoked_at ? (
                                    <button
                                      type="button"
                                      disabled={removeRosterMutation.isPending}
                                      onClick={() =>
                                        removeRosterMutation.mutate({ labId: selectedLab.id, entryId: entry.id })
                                      }
                                      className="bk-link bk-link-crimson text-[12.5px]"
                                    >
                                      {locale === 'vi' ? 'Thu hồi quyền' : 'Revoke'}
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
                  </div>
                ) : detailTab === 'exceptions' ? (
                  <div className="space-y-4">
                    <div
                      className="p-3.5 rounded-[6px] space-y-2.5"
                      style={{ background: 'var(--bg-surface-soft)', border: '1px solid var(--border-subtle)' }}
                    >
                      <div className="text-[13.5px] font-semibold">
                        {locale === 'vi'
                          ? `Đăng ký vào phòng ${selectedLab.room_code}`
                          : `Request access to ${selectedLab.room_code}`}
                      </div>
                      <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                        <ViDatePicker
                          value={excDate}
                          onChange={setExcDate}
                          locale={locale}
                          ariaLabel={locale === 'vi' ? 'Ngày xin vào phòng' : 'Request date'}
                          className="w-full"
                        />
                        <TimeSelect24h
                          value={excStart}
                          onChange={(v) => {
                            setExcStart(v);
                            if (excEnd <= v) setExcEnd(Math.min(1290, v + 60));
                          }}
                          locale={locale}
                        />
                        <TimeSelect24h
                          value={excEnd}
                          onChange={setExcEnd}
                          minMinutes={excStart + 15}
                          locale={locale}
                        />
                      </div>
                      <div className="flex flex-wrap items-center gap-2">
                        <input
                          type="text"
                          value={excReason}
                          onChange={(e) => setExcReason(e.target.value)}
                          placeholder={
                            locale === 'vi'
                              ? 'Nhập lý do thực hành hoặc nghiên cứu (tối thiểu 8 ký tự)…'
                              : 'Enter purpose of visit (at least 8 characters)…'
                          }
                          className="bk-input flex-1 min-w-[200px]"
                        />
                        <button
                          type="button"
                          disabled={createExceptionMutation.isPending || excReason.trim().length < 8}
                          onClick={() => createExceptionMutation.mutate(selectedLab.id)}
                          className="bk-btn bk-btn-primary bk-btn-sm shrink-0"
                        >
                          {locale === 'vi' ? 'Gửi đơn' : 'Submit request'}
                        </button>
                      </div>
                    </div>

                    <div className="divide-y rounded-[6px]" style={{ border: '1px solid var(--border-subtle)' }}>
                      {exceptions.length === 0 ? (
                        <div className="text-center py-6 text-[13px]" style={{ color: 'var(--text-muted)' }}>
                          {locale === 'vi'
                            ? 'Chưa có đơn xin vào phòng thí nghiệm này.'
                            : 'No access requests for this laboratory.'}
                        </div>
                      ) : (
                        exceptions.map((ex) => {
                          const st = formatLabExceptionStatus(ex.status, locale);
                          const canDecide =
                            (canManageSelectedLab || canApproveLabAccess) &&
                            ex.requester_id !== session.user.id &&
                            (ex.status === 'pending_lab_manager' || ex.status === 'pending_sponsor');
                          return (
                            <div key={ex.id} className="p-3 flex flex-wrap items-center justify-between gap-2">
                              <div className="min-w-0">
                                <div className="flex items-center gap-2 flex-wrap">
                                  <span className="font-semibold text-[13px]">{ex.requester_name}</span>
                                  <StatusText tone={st.tone} className="text-[12px]">
                                    {st.label}
                                  </StatusText>
                                </div>
                                <div className="text-[12.5px] mt-0.5">
                                  {localizeRecordText(ex.justification, locale, ex.request_code, 'description')}
                                </div>
                                <div className="text-[12px] bk-num mt-0.5" style={{ color: 'var(--text-muted)' }}>
                                  {formatIsoHanoiRange(ex.start_at, ex.end_at)}
                                  {ex.sponsor_lecturer_name
                                    ? ` · ${locale === 'vi' ? 'GVHD:' : 'Lecturer:'} ${ex.sponsor_lecturer_name}`
                                    : ''}
                                </div>
                              </div>

                              {canDecide ? (
                                <div className="flex items-center gap-2">
                                  <button
                                    type="button"
                                    disabled={decideExceptionMutation.isPending}
                                    onClick={() => decideExceptionMutation.mutate({ id: ex.id, decision: 'approve' })}
                                    className="bk-btn bk-btn-outline-crimson bk-btn-sm"
                                  >
                                    {locale === 'vi' ? 'Duyệt' : 'Approve'}
                                  </button>
                                  <button
                                    type="button"
                                    disabled={decideExceptionMutation.isPending}
                                    onClick={() => decideExceptionMutation.mutate({ id: ex.id, decision: 'reject' })}
                                    className="bk-link bk-link-crimson text-[12.5px]"
                                  >
                                    {locale === 'vi' ? 'Từ chối' : 'Reject'}
                                  </button>
                                </div>
                              ) : null}
                            </div>
                          );
                        })
                      )}
                    </div>
                  </div>
                ) : detailTab === 'audit' && canViewRevealAudit ? (
                  <div
                    tabIndex={0}
                    role="region"
                    aria-label={locale === 'vi' ? 'Lịch sử xem mã mở cửa' : 'Door PIN access log'}
                    className="bk-table-wrap"
                  >
                    <table className="bk-table">
                      <thead>
                        <tr>
                          <th>{locale === 'vi' ? 'Thời gian' : 'Time'}</th>
                          <th>{locale === 'vi' ? 'Người thực hiện' : 'User'}</th>
                          <th>{locale === 'vi' ? 'Vai trò' : 'Role'}</th>
                          <th>{locale === 'vi' ? 'Kết quả' : 'Result'}</th>
                        </tr>
                      </thead>
                      <tbody>
                        {revealAuditQuery.isLoading ? (
                          <tr>
                            <td colSpan={4} className="text-center py-6" style={{ color: 'var(--text-muted)' }}>
                              {locale === 'vi' ? 'Đang tải lịch sử xem mã…' : 'Loading access log…'}
                            </td>
                          </tr>
                        ) : revealAudits.length === 0 ? (
                          <tr>
                            <td colSpan={4} className="text-center py-6" style={{ color: 'var(--text-muted)' }}>
                              {locale === 'vi'
                                ? 'Chưa có lượt xem mã nào được ghi nhận.'
                                : 'No access records yet.'}
                            </td>
                          </tr>
                        ) : (
                          revealAudits.map((row) => {
                            const out = formatRevealOutcome(row.outcome, locale);
                            return (
                              <tr key={row.id}>
                                <th scope="row" className="bk-num text-[12.5px]">
                                  {formatIsoHanoiDateTime(row.revealed_at ?? row.occurred_at ?? '')}
                                </th>
                                <td>{row.actor_name ?? row.user_name ?? '—'}</td>
                                <td style={{ color: 'var(--text-secondary)' }}>
                                  {formatRoleLabel(row.actor_role ?? row.role, locale)}
                                </td>
                                <td>
                                  <StatusText tone={out.tone}>{out.label}</StatusText>
                                  {row.denial_reason && row.outcome !== 'revealed' ? (
                                    <div className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                                      {formatDenialReason(row.denial_reason, locale)}
                                    </div>
                                  ) : null}
                                </td>
                              </tr>
                            );
                          })
                        )}
                      </tbody>
                    </table>
                  </div>
                ) : null}
              </div>
            </>
          ) : null}
        </section>
      </div>
    </div>
  );
}
