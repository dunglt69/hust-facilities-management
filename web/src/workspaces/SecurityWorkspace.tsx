import { useMemo, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { RefreshCw } from 'lucide-react';
import { api, unwrapList, type SecurityDoorRosterEntry } from '@/lib/api';
import { Badge, StatusText } from '@/components/ui/Badge';
import { ViDatePicker } from '@/components/ui/DateTimeControls';
import { useToast } from '@/components/ui/ToastProvider';
import {
  formatDateVi,
  formatIsoHanoiDateTime,
  formatIsoHanoiTime,
  formatScheduleKind,
  localizeApiError,
  localizeRecordText,
} from '@/lib/hust';
import type { Locale } from '@/lib/i18n';

interface SecurityWorkspaceProps {
  locale: Locale;
}

export function SecurityWorkspace({ locale }: SecurityWorkspaceProps) {
  const queryClient = useQueryClient();
  const { pushToast } = useToast();

  const [date, setDate] = useState('');
  const [buildingCode, setBuildingCode] = useState('');

  const rosterQuery = useQuery({
    queryKey: ['security-roster', date, buildingCode],
    queryFn: () =>
      api.getSecurityRoster({
        date: date || undefined,
        building_code: buildingCode || undefined,
      }),
  });

  const roster = useMemo(
    () => unwrapList<SecurityDoorRosterEntry>(rosterQuery.data, 'entries', 'roster'),
    [rosterQuery.data]
  );

  const checkMutation = useMutation({
    mutationFn: ({
      roomId,
      allocationId,
      action,
    }: {
      roomId: string;
      roomCode: string;
      allocationId?: string | null;
      action: 'unlocked' | 'locked';
    }) =>
      api.recordSecurityCheck({
        room_id: roomId,
        allocation_id: allocationId ?? null,
        action,
        note:
          action === 'unlocked'
            ? locale === 'vi'
              ? 'Bảo vệ đã kiểm tra lịch và mở cửa phòng'
              : 'Campus Security verified schedule and unlocked room'
            : locale === 'vi'
              ? 'Bảo vệ đã kiểm tra phòng và khóa cửa'
              : 'Campus Security inspected room and locked door',
      }),
    onSuccess: (_res, vars) => {
      void queryClient.invalidateQueries({ queryKey: ['security-roster'] });
      void queryClient.invalidateQueries({ queryKey: ['availability'] });
      pushToast(
        'success',
        vars.action === 'unlocked'
          ? locale === 'vi'
            ? `Đã xác nhận mở cửa phòng ${vars.roomCode}`
            : `Marked ${vars.roomCode} as unlocked`
          : locale === 'vi'
            ? `Đã xác nhận khóa phòng ${vars.roomCode}`
            : `Marked ${vars.roomCode} as locked`
      );
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể cập nhật trạng thái cửa' : 'Could not record door check',
        localizeApiError(err, locale)
      );
    },
  });

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h1 className="text-[22px] font-semibold">
          {locale === 'vi' ? 'Lịch trực bảo vệ' : 'Security Schedule'}
        </h1>
        <span className="text-[13px] bk-num" style={{ color: 'var(--text-muted)' }}>
          {locale === 'vi' ? (
            <>
              Tổng <strong style={{ color: 'var(--text-primary)' }}>{roster.length}</strong> lượt trực
            </>
          ) : (
            <>
              Total <strong style={{ color: 'var(--text-primary)' }}>{roster.length}</strong> entries
            </>
          )}
        </span>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <ViDatePicker
          value={date}
          onChange={setDate}
          allowEmpty
          locale={locale}
          emptyLabel={locale === 'vi' ? 'Tất cả ngày' : 'All dates'}
          ariaLabel={locale === 'vi' ? 'Ngày trực' : 'Duty date'}
          className="w-[172px]"
        />
        {date ? (
          <button type="button" onClick={() => setDate('')} className="bk-btn bk-btn-sm">
            {locale === 'vi' ? 'Xóa ngày' : 'Clear date'}
          </button>
        ) : null}

        <select
          aria-label={locale === 'vi' ? 'Tòa nhà' : 'Building'}
          value={buildingCode}
          onChange={(e) => setBuildingCode(e.target.value)}
          className="bk-select bk-num"
          style={{ width: '140px' }}
        >
          <option value="">{locale === 'vi' ? 'Tất cả tòa nhà' : 'All buildings'}</option>
          {['C7', 'B1', 'D3', 'D3-5', 'D5', 'D6', 'D7', 'D8', 'D9', 'TC', 'TQB', 'C1', 'C2'].map((b) => (
            <option key={b} value={b}>{b}</option>
          ))}
        </select>

        <button
          type="button"
          onClick={() => void rosterQuery.refetch()}
          className="fami-page-btn ml-auto"
          aria-label={locale === 'vi' ? 'Làm mới' : 'Refresh'}
          title={locale === 'vi' ? 'Làm mới' : 'Refresh'}
        >
          <RefreshCw className={`w-3.5 h-3.5 ${rosterQuery.isFetching ? 'animate-spin' : ''}`} />
        </button>
      </div>

      <div
        tabIndex={0}
        role="region"
        aria-label={locale === 'vi' ? 'Bảng lịch trực bảo vệ' : 'Security door schedule'}
        className="bk-table-wrap"
      >
        <table className="bk-table bk-table-responsive">
          <thead>
            <tr>
              <th>{locale === 'vi' ? 'Phòng' : 'Room'}</th>
              <th>{locale === 'vi' ? 'Khung giờ' : 'Time window'}</th>
              <th>{locale === 'vi' ? 'Hoạt động' : 'Activity'}</th>
              <th>{locale === 'vi' ? 'Người phụ trách' : 'Contact'}</th>
              <th>{locale === 'vi' ? 'Trạng thái cửa' : 'Door status'}</th>
              <th>{locale === 'vi' ? 'Xác nhận' : 'Actions'}</th>
            </tr>
          </thead>
          <tbody>
            {rosterQuery.isLoading ? (
              <tr>
                <td colSpan={6} className="text-center py-8" style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi' ? 'Đang tải lịch trực bảo vệ…' : 'Loading security schedule…'}
                </td>
              </tr>
            ) : roster.length === 0 ? (
              <tr>
                <td colSpan={6} className="text-center py-8" style={{ color: 'var(--text-muted)' }}>
                  {date
                    ? locale === 'vi'
                      ? `Không có lịch mở cửa ngày ${formatDateVi(date)}.`
                      : `No scheduled door openings on ${formatDateVi(date)}.`
                    : locale === 'vi'
                      ? 'Chưa có lịch trực hiển thị cho vai trò hiện tại.'
                      : 'No security schedule entries visible for your role.'}
                </td>
              </tr>
            ) : (
              roster.map((row, idx) => (
                <tr key={row.allocation_id ?? `${row.room_id}-${idx}`}>
                  <th scope="row" className="bk-num">
                    {row.room_code}
                  </th>
                  <td data-label={locale === 'vi' ? 'Khung giờ' : 'Time'} className="bk-num whitespace-nowrap">
                    {date
                      ? `${formatIsoHanoiTime(row.open_at)}–${formatIsoHanoiTime(row.close_at)}`
                      : `${formatIsoHanoiDateTime(row.open_at)}–${formatIsoHanoiTime(row.close_at)}`}
                    {row.is_after_hours ? (
                      <Badge tone="gold" className="ml-2">
                        {locale === 'vi' ? 'Ngoài giờ' : 'After hours'}
                      </Badge>
                    ) : null}
                  </td>
                  <td data-label={locale === 'vi' ? 'Hoạt động' : 'Activity'}>
                    <div className="font-medium">{localizeRecordText(row.activity_title, locale)}</div>
                    <div className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                      {formatScheduleKind(row.schedule_kind, locale)}
                    </div>
                  </td>
                  <td data-label={locale === 'vi' ? 'Người phụ trách' : 'Contact'}>
                    <div>{row.pic_name ?? '—'}</div>
                    {row.pic_email ? (
                      <div className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                        {row.pic_email}
                      </div>
                    ) : null}
                  </td>
                  <td data-label={locale === 'vi' ? 'Trạng thái cửa' : 'Door status'}>
                    <StatusText
                      tone={
                        row.latest_check_action === 'unlocked'
                          ? 'free'
                          : row.latest_check_action === 'locked'
                            ? 'neutral'
                            : 'warn'
                      }
                    >
                      {row.latest_check_action === 'unlocked'
                        ? locale === 'vi'
                          ? 'Đã mở cửa'
                          : 'Unlocked'
                        : row.latest_check_action === 'locked'
                          ? locale === 'vi'
                            ? 'Đã khóa cửa'
                            : 'Locked'
                          : locale === 'vi'
                            ? 'Chờ mở cửa'
                            : 'Pending'}
                    </StatusText>
                  </td>
                  <td data-label={locale === 'vi' ? 'Xác nhận' : 'Actions'}>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        disabled={checkMutation.isPending}
                        onClick={() =>
                          checkMutation.mutate({
                            roomId: row.room_id,
                            roomCode: row.room_code,
                            allocationId: row.allocation_id,
                            action: 'unlocked',
                          })
                        }
                        className="bk-btn bk-btn-outline-crimson bk-btn-sm"
                      >
                        {locale === 'vi' ? 'Mở cửa' : 'Unlocked'}
                      </button>
                      <button
                        type="button"
                        disabled={checkMutation.isPending}
                        onClick={() =>
                          checkMutation.mutate({
                            roomId: row.room_id,
                            roomCode: row.room_code,
                            allocationId: row.allocation_id,
                            action: 'locked',
                          })
                        }
                        className="bk-btn bk-btn-sm"
                      >
                        {locale === 'vi' ? 'Khóa cửa' : 'Locked'}
                      </button>
                    </div>
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
}
