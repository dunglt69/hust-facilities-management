import { useMemo, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { RefreshCw } from 'lucide-react';
import {
  api,
  unwrapList,
  type AuthSession,
  type FacilityIncident,
  type RelocationPreview,
} from '@/lib/api';
import { Badge, StatusText } from '@/components/ui/Badge';
import { ModalDialog } from '@/components/ui/ModalDialog';
import { useToast } from '@/components/ui/ToastProvider';
import {
  formatIncidentSeverity,
  formatIncidentStatus,
  formatIncidentTier,
  formatIsoHanoiDateTime,
  formatIsoHanoiRange,
  getDefaultHustDate,
  hanoiDateMinToIsoUtc,
  localizeApiError,
  localizeRecordText,
} from '@/lib/hust';
import type { Locale } from '@/lib/i18n';

interface IncidentsWorkspaceProps {
  locale: Locale;
  session: AuthSession;
  onOpenNewIncident: (roomCode?: string) => void;
}

export function IncidentsWorkspace({ locale, session, onOpenNewIncident }: IncidentsWorkspaceProps) {
  const queryClient = useQueryClient();
  const { pushToast } = useToast();

  const [statusFilter, setStatusFilter] = useState('');
  const [severityFilter, setSeverityFilter] = useState('');
  const [buildingFilter, setBuildingFilter] = useState('');
  const [relocPreview, setRelocPreview] = useState<RelocationPreview | null>(null);

  const activeRole = session.user.primary_role;
  const canTriage = Boolean(session.capabilities?.can_triage_incidents);
  const canRelocate =
    canTriage && ['facilities_manager', 'academic_affairs', 'building_manager'].includes(activeRole);

  const incidentsQuery = useQuery({
    queryKey: ['incidents', statusFilter, severityFilter, buildingFilter],
    queryFn: () =>
      api.getIncidents({
        status: statusFilter || undefined,
        severity: severityFilter || undefined,
        building: buildingFilter.trim() || undefined,
      }),
  });

  const incidents = useMemo(
    () => unwrapList<FacilityIncident>(incidentsQuery.data, 'incidents'),
    [incidentsQuery.data]
  );

  const statusMutation = useMutation({
    mutationFn: ({ id, status }: { id: string; status: string }) =>
      api.updateIncidentStatus(id, {
        status,
        resolution_note:
          status === 'resolved'
            ? locale === 'vi'
              ? 'Đã khắc phục thiết bị hoạt động ổn định'
              : 'Equipment repaired and verified operational'
            : undefined,
      }),
    onSuccess: (updated) => {
      void queryClient.invalidateQueries({ queryKey: ['incidents'] });
      void queryClient.invalidateQueries({ queryKey: ['availability'] });
      void queryClient.invalidateQueries({ queryKey: ['buildings'] });
      void queryClient.invalidateQueries({ queryKey: ['campus-geojson'] });
      const stLabel = formatIncidentStatus(updated.status, locale).label;
      pushToast(
        'success',
        locale === 'vi'
          ? `Đã cập nhật phiếu ${updated.room_code}: ${stLabel}`
          : `Updated ${updated.room_code}: ${stLabel}`
      );
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể cập nhật phiếu' : 'Could not update ticket',
        localizeApiError(err, locale)
      );
    },
  });

  const relocatePreviewMutation = useMutation({
    mutationFn: (incidentId: string) => api.relocatePreview(incidentId),
    onSuccess: (res) => {
      setRelocPreview(res);
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không tìm được phòng thay thế' : 'Could not load replacement rooms',
        localizeApiError(err, locale)
      );
    },
  });

  const relocateCommitMutation = useMutation({
    mutationFn: ({
      incidentId,
      allocationId,
      targetRoomId,
      title,
      startAt,
      endAt,
    }: {
      incidentId: string;
      allocationId: string | null;
      targetRoomId: string;
      title: string;
      startAt: string;
      endAt: string;
    }) =>
      api.relocateCommit(incidentId, {
        allocation_id: allocationId,
        target_room_id: targetRoomId,
        title,
        start_at: startAt,
        end_at: endAt,
      }),
    onSuccess: (res) => {
      setRelocPreview(null);
      void queryClient.invalidateQueries({ queryKey: ['incidents'] });
      void queryClient.invalidateQueries({ queryKey: ['availability'] });
      void queryClient.invalidateQueries({ queryKey: ['bookings'] });
      void queryClient.invalidateQueries({ queryKey: ['security-roster'] });
      pushToast(
        'success',
        locale === 'vi'
          ? `Đã chuyển phòng từ ${res.from_room_code} sang ${res.to_room_code}`
          : `Relocated class from ${res.from_room_code} to ${res.to_room_code}`
      );
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể đổi phòng thay thế' : 'Could not relocate class',
        localizeApiError(err, locale)
      );
    },
  });

  const colCount = canTriage ? 7 : 6;

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h1 className="text-[22px] font-semibold">
          {locale === 'vi' ? 'Báo hỏng cơ sở vật chất' : 'Facility Maintenance'}
        </h1>
        <button type="button" onClick={() => onOpenNewIncident()} className="bk-btn bk-btn-primary">
          {locale === 'vi' ? 'Báo hỏng' : 'Report issue'}
        </button>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <select
          aria-label={locale === 'vi' ? 'Trạng thái' : 'Status'}
          value={statusFilter}
          onChange={(e) => setStatusFilter(e.target.value)}
          className="bk-select"
          style={{ width: '170px' }}
        >
          <option value="">{locale === 'vi' ? 'Tất cả trạng thái' : 'All statuses'}</option>
          <option value="open">{locale === 'vi' ? 'Mới tiếp nhận' : 'Open'}</option>
          <option value="triaged">{locale === 'vi' ? 'Đã phân loại' : 'Triaged'}</option>
          <option value="in_progress">{locale === 'vi' ? 'Đang sửa chữa' : 'In progress'}</option>
          <option value="escalated_csvc">
            {locale === 'vi' ? 'Chuyển Ban CSVC' : 'Escalated to Department of Facilities'}
          </option>
          <option value="resolved">{locale === 'vi' ? 'Đã khắc phục' : 'Resolved'}</option>
        </select>

        <select
          aria-label={locale === 'vi' ? 'Mức độ' : 'Severity'}
          value={severityFilter}
          onChange={(e) => setSeverityFilter(e.target.value)}
          className="bk-select"
          style={{ width: '148px' }}
        >
          <option value="">{locale === 'vi' ? 'Tất cả mức độ' : 'All severities'}</option>
          <option value="critical">{locale === 'vi' ? 'Khẩn cấp' : 'Urgent'}</option>
          <option value="high">{locale === 'vi' ? 'Cao' : 'High'}</option>
          <option value="medium">{locale === 'vi' ? 'Trung bình' : 'Medium'}</option>
          <option value="low">{locale === 'vi' ? 'Thấp' : 'Low'}</option>
        </select>

        <input
          type="text"
          value={buildingFilter}
          onChange={(e) => setBuildingFilter(e.target.value)}
          placeholder={locale === 'vi' ? 'Lọc tòa (C7, D5, B1…)' : 'Building (C7, D5, B1…)'}
          className="bk-input bk-num"
          style={{ width: '184px' }}
        />

        <div className="ml-auto flex items-center gap-2 text-[13px] bk-num" style={{ color: 'var(--text-muted)' }}>
          <span>
            {locale === 'vi' ? (
              <>
                Tổng <strong style={{ color: 'var(--text-primary)' }}>{incidents.length}</strong> phiếu
              </>
            ) : (
              <>
                Total <strong style={{ color: 'var(--text-primary)' }}>{incidents.length}</strong> tickets
              </>
            )}
          </span>
          <button
            type="button"
            onClick={() => void incidentsQuery.refetch()}
            className="fami-page-btn"
            aria-label={locale === 'vi' ? 'Làm mới' : 'Refresh'}
            title={locale === 'vi' ? 'Làm mới' : 'Refresh'}
          >
            <RefreshCw className={`w-3.5 h-3.5 ${incidentsQuery.isFetching ? 'animate-spin' : ''}`} />
          </button>
        </div>
      </div>

      <div
        tabIndex={0}
        role="region"
        aria-label={locale === 'vi' ? 'Bảng báo hỏng cơ sở vật chất' : 'Maintenance tickets'}
        className="bk-table-wrap"
      >
        <table className="bk-table bk-table-responsive">
          <thead>
            <tr>
              <th>{locale === 'vi' ? 'Phòng / Mã phiếu' : 'Room / Ticket'}</th>
              <th>{locale === 'vi' ? 'Nội dung' : 'Description'}</th>
              <th>{locale === 'vi' ? 'Đơn vị xử lý' : 'Assigned to'}</th>
              <th>{locale === 'vi' ? 'Mức độ' : 'Severity'}</th>
              <th>{locale === 'vi' ? 'Trạng thái' : 'Status'}</th>
              <th>{locale === 'vi' ? 'Hạn xử lý' : 'Due by'}</th>
              {canTriage ? <th>{locale === 'vi' ? 'Thao tác' : 'Actions'}</th> : null}
            </tr>
          </thead>
          <tbody>
            {incidentsQuery.isLoading ? (
              <tr>
                <td colSpan={colCount} className="text-center py-8" style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi' ? 'Đang tải danh sách phiếu báo hỏng…' : 'Loading maintenance tickets…'}
                </td>
              </tr>
            ) : incidents.length === 0 ? (
              <tr>
                <td colSpan={colCount} className="text-center py-8" style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi'
                    ? 'Không có phiếu báo hỏng nào phù hợp.'
                    : 'No matching maintenance tickets.'}
                </td>
              </tr>
            ) : (
              incidents.map((inc) => {
                const st = formatIncidentStatus(inc.status, locale);
                const sev = formatIncidentSeverity(inc.severity, locale);
                const isHighOrCrit = inc.severity === 'critical' || inc.severity === 'high';
                const isClosed = inc.status === 'resolved' || inc.status === 'closed';
                const displayTitle = localizeRecordText(inc.title, locale, inc.ticket_code, 'title');
                const displayDesc = localizeRecordText(inc.description, locale, inc.ticket_code, 'description');

                return (
                  <tr key={inc.id}>
                    <th scope="row" className="bk-num whitespace-nowrap">
                      <div>{inc.room_code}</div>
                      {inc.ticket_code ? (
                        <div className="bk-mono text-[11.5px] font-normal" style={{ color: 'var(--text-muted)' }}>
                          {inc.ticket_code}
                        </div>
                      ) : null}
                    </th>
                    <td data-label={locale === 'vi' ? 'Nội dung' : 'Description'}>
                      <div className="font-medium">{displayTitle}</div>
                      {displayDesc && displayDesc !== displayTitle ? (
                        <div className="text-[12px] mt-0.5" style={{ color: 'var(--text-secondary)' }}>
                          {displayDesc}
                        </div>
                      ) : null}
                      <div className="text-[12px] mt-0.5" style={{ color: 'var(--text-muted)' }}>
                        {inc.reporter_name
                          ? locale === 'vi'
                            ? `Người báo: ${inc.reporter_name}`
                            : `Reported by: ${inc.reporter_name}`
                          : ''}
                        {inc.duplicate_count > 1
                          ? locale === 'vi'
                            ? ` · ${inc.duplicate_count} lượt báo`
                            : ` · ${inc.duplicate_count} reports`
                          : ''}
                      </div>
                    </td>
                    <td
                      data-label={locale === 'vi' ? 'Đơn vị xử lý' : 'Assigned to'}
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      {formatIncidentTier(inc.assigned_tier, locale)}
                    </td>
                    <td data-label={locale === 'vi' ? 'Mức độ' : 'Severity'}>
                      <Badge tone={sev.tone}>{sev.label}</Badge>
                    </td>
                    <td data-label={locale === 'vi' ? 'Trạng thái' : 'Status'}>
                      <StatusText tone={st.tone}>{st.label}</StatusText>
                    </td>
                    <td
                      data-label={locale === 'vi' ? 'Hạn xử lý' : 'Due by'}
                      className="bk-num whitespace-nowrap text-[12.5px]"
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      {inc.sla_due_at ? formatIsoHanoiDateTime(inc.sla_due_at) : '—'}
                    </td>
                    {canTriage ? (
                      <td data-label={locale === 'vi' ? 'Thao tác' : 'Actions'}>
                        <div className="flex flex-wrap items-center gap-1.5">
                          {canRelocate && isHighOrCrit && !isClosed ? (
                            <button
                              type="button"
                              disabled={relocatePreviewMutation.isPending}
                              onClick={() => relocatePreviewMutation.mutate(inc.id)}
                              className="bk-btn bk-btn-outline-crimson bk-btn-sm"
                            >
                              {locale === 'vi' ? 'Đổi phòng' : 'Relocate'}
                            </button>
                          ) : null}

                          {inc.status === 'open' ? (
                            <button
                              type="button"
                              onClick={() => statusMutation.mutate({ id: inc.id, status: 'triaged' })}
                              className="bk-btn bk-btn-sm"
                            >
                              {locale === 'vi' ? 'Tiếp nhận' : 'Triage'}
                            </button>
                          ) : null}

                          {inc.status === 'open' || inc.status === 'triaged' ? (
                            <button
                              type="button"
                              onClick={() => statusMutation.mutate({ id: inc.id, status: 'in_progress' })}
                              className="bk-btn bk-btn-sm"
                            >
                              {locale === 'vi' ? 'Đang sửa' : 'Start repair'}
                            </button>
                          ) : null}

                          {inc.assigned_tier !== 'facilities_manager' &&
                          inc.status !== 'escalated_csvc' &&
                          !isClosed ? (
                            <button
                              type="button"
                              onClick={() => statusMutation.mutate({ id: inc.id, status: 'escalated_csvc' })}
                              className="bk-link bk-link-crimson text-[12.5px]"
                            >
                              {locale === 'vi' ? 'Chuyển Ban CSVC' : 'Escalate'}
                            </button>
                          ) : null}

                          {!isClosed ? (
                            <button
                              type="button"
                              onClick={() => statusMutation.mutate({ id: inc.id, status: 'resolved' })}
                              className="bk-link text-[12.5px]"
                            >
                              {locale === 'vi' ? 'Hoàn tất' : 'Resolve'}
                            </button>
                          ) : (
                            <span style={{ color: 'var(--text-muted)' }}>—</span>
                          )}
                        </div>
                      </td>
                    ) : null}
                  </tr>
                );
              })
            )}
          </tbody>
        </table>
      </div>

      {canRelocate ? (
        <ModalDialog
          open={Boolean(relocPreview)}
          onClose={() => setRelocPreview(null)}
          locale={locale}
          title={
            relocPreview
              ? locale === 'vi'
                ? `Chọn phòng thay thế cho ${relocPreview.source_room_code}`
                : `Replacement rooms for ${relocPreview.source_room_code}`
              : locale === 'vi'
                ? 'Đổi phòng thay thế'
                : 'Relocate class'
          }
        >
          {relocPreview ? (
            <div className="space-y-4">
              {relocPreview.impacted_allocations.length > 0 ? (
                <div
                  className="p-3 rounded-[6px] space-y-1.5 text-[12.5px]"
                  style={{ background: 'var(--status-warn-bg)', border: '1px solid var(--border-subtle)' }}
                >
                  <div className="font-semibold" style={{ color: 'var(--status-warn-ink)' }}>
                    {locale === 'vi'
                      ? `Lịch sử dụng bị ảnh hưởng (${relocPreview.impacted_allocations.length})`
                      : `Affected sessions (${relocPreview.impacted_allocations.length})`}
                  </div>
                  {relocPreview.impacted_allocations.map((a) => (
                    <div key={a.allocation_id} className="flex items-center justify-between gap-2">
                      <span className="font-medium">{localizeRecordText(a.title, locale)}</span>
                      <span className="bk-num">{formatIsoHanoiRange(a.start_at, a.end_at)}</span>
                    </div>
                  ))}
                </div>
              ) : null}

              <div className="space-y-2">
                <div className="text-[13px] font-semibold">
                  {locale === 'vi'
                    ? `Phòng trống gần tòa ${relocPreview.source_building_code} (${relocPreview.suggested_rooms.length})`
                    : `Available rooms near ${relocPreview.source_building_code} (${relocPreview.suggested_rooms.length})`}
                </div>
                {relocPreview.suggested_rooms.length === 0 ? (
                  <div className="text-[13px] py-4 text-center" style={{ color: 'var(--text-muted)' }}>
                    {locale === 'vi'
                      ? 'Không tìm thấy phòng thay thế trống cùng khung giờ.'
                      : 'No available replacement rooms for this time slot.'}
                  </div>
                ) : (
                  <div className="divide-y rounded-[6px]" style={{ border: '1px solid var(--border-subtle)' }}>
                    {relocPreview.suggested_rooms.map((cand, idx) => {
                      const firstImpact = relocPreview.impacted_allocations[0];
                      const fallbackDate = getDefaultHustDate();
                      const mins = Number.isInteger(cand.walk_minutes)
                        ? String(cand.walk_minutes)
                        : cand.walk_minutes.toFixed(1).replace(/\.0$/, '');
                      const walkLabel =
                        cand.building_code.toUpperCase() === relocPreview.source_building_code.toUpperCase() &&
                        cand.walk_minutes <= 0.5
                          ? locale === 'vi'
                            ? `Cùng tòa ${relocPreview.source_building_code}`
                            : `Same building (${relocPreview.source_building_code})`
                          : locale === 'vi'
                            ? `Cách ${relocPreview.source_building_code} ${mins} phút đi bộ`
                            : `${mins} min walk from ${relocPreview.source_building_code}`;
                      return (
                        <div
                          key={cand.room_id}
                          className="p-3 flex items-center justify-between gap-2"
                          style={{ background: idx === 0 ? 'var(--status-free-bg)' : 'var(--bg-surface)' }}
                        >
                          <div>
                            <div className="font-semibold text-[14px] bk-num">{cand.room_code}</div>
                            <div className="text-[12px] mt-0.5 bk-num" style={{ color: 'var(--text-muted)' }}>
                              {locale === 'vi'
                                ? `${cand.effective_capacity} chỗ · Tầng ${cand.floor} · ${walkLabel}`
                                : `${cand.effective_capacity} seats · Floor ${cand.floor} · ${walkLabel}`}
                            </div>
                          </div>
                          <button
                            type="button"
                            disabled={relocateCommitMutation.isPending}
                            onClick={() =>
                              relocateCommitMutation.mutate({
                                incidentId: relocPreview.incident_id,
                                allocationId: firstImpact?.allocation_id ?? null,
                                targetRoomId: cand.room_id,
                                title:
                                  locale === 'vi'
                                    ? `Chuyển phòng từ ${relocPreview.source_room_code} sang ${cand.room_code}`
                                    : `Relocated from ${relocPreview.source_room_code} to ${cand.room_code}`,
                                startAt: firstImpact?.start_at ?? hanoiDateMinToIsoUtc(fallbackDate, 750),
                                endAt: firstImpact?.end_at ?? hanoiDateMinToIsoUtc(fallbackDate, 895),
                              })
                            }
                            className="bk-btn bk-btn-primary bk-btn-sm shrink-0"
                          >
                            {locale === 'vi' ? 'Chọn phòng' : 'Select'}
                          </button>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            </div>
          ) : null}
        </ModalDialog>
      ) : null}
    </div>
  );
}
