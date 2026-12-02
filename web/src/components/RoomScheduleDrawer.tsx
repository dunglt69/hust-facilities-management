import { useQuery } from '@tanstack/react-query';
import { ModalDialog } from './ui/ModalDialog';
import { StatusText } from './ui/Badge';
import { api, type AuthSession } from '@/lib/api';
import {
  formatDateVi,
  formatDay,
  formatGovernanceLabel,
  formatIncidentSeverity,
  formatIsoHanoiRange,
  formatRoomEquipment,
  localizeRecordText,
  minutesToHHMM,
} from '@/lib/hust';
import type { Locale } from '@/lib/i18n';

interface RoomScheduleDrawerProps {
  locale: Locale;
  session: AuthSession;
  roomCode: string | null;
  date: string;
  onClose: () => void;
  onBookRoom: (roomCode: string, roomId?: string) => void;
  onReportIncident: (roomCode: string) => void;
}

export function RoomScheduleDrawer({
  locale,
  session,
  roomCode,
  date,
  onClose,
  onBookRoom,
  onReportIncident,
}: RoomScheduleDrawerProps) {
  const scheduleQuery = useQuery({
    queryKey: ['room-schedule', roomCode, date],
    enabled: Boolean(roomCode),
    queryFn: () => api.getRoomSchedule(roomCode!, { date }),
  });

  const room = scheduleQuery.data?.room;
  const timetableEntries = scheduleQuery.data?.tkb_entries ?? [];
  const allocations = scheduleQuery.data?.allocations ?? [];
  const openIncidents = scheduleQuery.data?.open_incidents ?? [];
  const dateDisplay = formatDateVi(date);
  const isMaintenance = room?.status === 'maintenance' || room?.status === 'degraded';
  const isLabOrUnbookable = room?.kind === 'lab' || room?.is_bookable === false;
  const purposes = session.capabilities?.allowed_booking_purposes ?? [];
  const userCanBookThisRoom =
    Boolean(room) &&
    !isMaintenance &&
    !isLabOrUnbookable &&
    (room?.kind === 'tqb_group_study'
      ? purposes.includes('tqb_group_study')
      : purposes.includes('club_event') || purposes.includes('makeup_class'));

  const subtitle = room
    ? locale === 'vi'
      ? `Tòa ${room.building_code}${room.floor ? `, Tầng ${room.floor}` : ''}${room.wing ? `-${room.wing}` : ''} · ${room.effective_capacity} chỗ · ${dateDisplay}`
      : `Building ${room.building_code}${room.floor ? `, Floor ${room.floor}` : ''}${room.wing ? `-${room.wing}` : ''} · ${room.effective_capacity} seats · ${dateDisplay}`
    : dateDisplay;

  return (
    <ModalDialog
      open={Boolean(roomCode)}
      onClose={onClose}
      locale={locale}
      title={
        roomCode
          ? locale === 'vi'
            ? `Lịch phòng ${roomCode}`
            : `Room ${roomCode} schedule`
          : locale === 'vi'
            ? 'Lịch phòng'
            : 'Room schedule'
      }
      subtitle={subtitle}
      variant="drawer"
      footer={
        roomCode ? (
          <>
            <button
              type="button"
              onClick={() => {
                onClose();
                onReportIncident(roomCode);
              }}
              className="bk-btn"
            >
              {locale === 'vi' ? 'Báo hỏng' : 'Report issue'}
            </button>
            {userCanBookThisRoom ? (
              <button
                type="button"
                onClick={() => {
                  onClose();
                  onBookRoom(roomCode, room?.id);
                }}
                className="bk-btn bk-btn-primary"
              >
                {locale === 'vi' ? 'Mượn phòng' : 'Book room'}
              </button>
            ) : null}
          </>
        ) : undefined
      }
    >
      {scheduleQuery.isLoading ? (
        <div className="py-8 text-center text-[13px]" style={{ color: 'var(--text-muted)' }}>
          {locale === 'vi' ? 'Đang tải lịch phòng…' : 'Loading room schedule…'}
        </div>
      ) : scheduleQuery.isError ? (
        <div
          className="p-3 rounded-[6px] text-[13px]"
          style={{ background: 'var(--status-err-bg)', color: 'var(--status-err-ink)' }}
        >
          {locale === 'vi'
            ? `Không tải được lịch phòng ${roomCode}. Vui lòng thử lại.`
            : `Could not load schedule for ${roomCode}. Please try again.`}
        </div>
      ) : (
        <div className="space-y-5">
          {room ? (
            <dl
              className="grid grid-cols-2 gap-x-4 gap-y-2.5 p-3 rounded-[6px] text-[13px]"
              style={{ background: 'var(--bg-surface-soft)', border: '1px solid var(--border-subtle)' }}
            >
              <div>
                <dt className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi' ? 'Đơn vị quản lý' : 'Managed by'}
                </dt>
                <dd className="font-medium mt-0.5">
                  {formatGovernanceLabel(room.building_code, room.has_building_manager, locale)}
                </dd>
              </div>
              <div>
                <dt className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi' ? 'Trạng thái' : 'Status'}
                </dt>
                <dd className="mt-0.5">
                  <StatusText tone={room.status === 'available' ? 'free' : 'err'}>
                    {room.status === 'available'
                      ? locale === 'vi'
                        ? 'Bình thường'
                        : 'Operational'
                      : locale === 'vi'
                        ? 'Đang bảo trì'
                        : 'Maintenance'}
                  </StatusText>
                </dd>
              </div>
              <div>
                <dt className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi' ? 'Sức chứa' : 'Capacity'}
                </dt>
                <dd className="font-medium bk-num mt-0.5">
                  {room.effective_capacity} / {room.capacity} {locale === 'vi' ? 'chỗ' : 'seats'}
                </dd>
              </div>
              <div>
                <dt className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi' ? 'Thiết bị' : 'Equipment'}
                </dt>
                <dd className="mt-0.5" style={{ color: 'var(--text-secondary)' }}>
                  {formatRoomEquipment(room.equipment, locale)}
                </dd>
              </div>
            </dl>
          ) : null}

          {openIncidents.length > 0 ? (
            <div
              className="p-3 rounded-[6px] space-y-1 text-[13px]"
              style={{ background: 'var(--status-err-bg)', color: 'var(--status-err-ink)' }}
            >
              <div className="font-semibold">
                {locale === 'vi'
                  ? `Phiếu báo hỏng đang xử lý (${openIncidents.length})`
                  : `Open maintenance tickets (${openIncidents.length})`}
              </div>
              {openIncidents.map((inc) => (
                <div key={inc.id}>
                  · {localizeRecordText(inc.title, locale, inc.ticket_code, 'title')} (
                  {formatIncidentSeverity(inc.severity, locale).label})
                </div>
              ))}
            </div>
          ) : null}

          <section>
            <h3 className="text-[14px] font-semibold mb-2">
              {locale === 'vi'
                ? `Lịch học chính khóa (${timetableEntries.length})`
                : `Scheduled classes (${timetableEntries.length})`}
            </h3>
            {timetableEntries.length === 0 ? (
              <div
                className="p-3 rounded-[6px] text-[13px]"
                style={{ background: 'var(--status-free-bg)', color: 'var(--status-free-ink)' }}
              >
                {locale === 'vi'
                  ? `Không có lớp chính khóa ngày ${dateDisplay}.`
                  : `No scheduled classes on ${dateDisplay}.`}
              </div>
            ) : (
              <div className="divide-y rounded-[6px]" style={{ border: '1px solid var(--border-subtle)' }}>
                {timetableEntries.map((slot) => (
                  <div key={slot.id} className="p-3 space-y-0.5">
                    <div className="flex items-center justify-between gap-2 text-[13px]">
                      <span className="font-semibold bk-num" style={{ color: 'var(--action-accent)' }}>
                        {slot.time_text ?? `${minutesToHHMM(slot.start_min)}–${minutesToHHMM(slot.end_min)}`}
                      </span>
                      <span className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                        {formatDay(slot.day_of_week, locale)}
                      </span>
                    </div>
                    <div className="text-[13px] font-medium">
                      <span className="bk-num font-semibold mr-1.5">{slot.course_code}</span>
                      {slot.course_name}
                    </div>
                    <div className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                      {locale === 'vi' ? 'Mã lớp:' : 'Section:'}{' '}
                      <span className="bk-num">{slot.class_code}</span>
                      {slot.lecturer_name
                        ? ` · ${locale === 'vi' ? 'GV:' : 'Instructor:'} ${slot.lecturer_name}`
                        : ''}
                    </div>
                  </div>
                ))}
              </div>
            )}
          </section>

          <section>
            <h3 className="text-[14px] font-semibold mb-2">
              {locale === 'vi'
                ? `Lịch mượn phòng & học bù (${allocations.length})`
                : `Bookings & make-up classes (${allocations.length})`}
            </h3>
            {allocations.length === 0 ? (
              <div className="text-[13px]" style={{ color: 'var(--text-muted)' }}>
                {locale === 'vi'
                  ? `Chưa có lịch mượn bổ sung trong ngày ${dateDisplay}.`
                  : `No additional bookings on ${dateDisplay}.`}
              </div>
            ) : (
              <div className="divide-y rounded-[6px]" style={{ border: '1px solid var(--border-subtle)' }}>
                {allocations.map((alloc) => (
                  <div key={alloc.id} className="p-3 space-y-0.5">
                    <div className="text-[12.5px] font-semibold bk-num" style={{ color: 'var(--text-primary)' }}>
                      {formatIsoHanoiRange(alloc.start_at, alloc.end_at)}
                    </div>
                    <div className="text-[13px] font-medium">
                      {localizeRecordText(alloc.title, locale)}
                    </div>
                    {alloc.owner_name ? (
                      <div className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                        {locale === 'vi' ? 'Người phụ trách:' : 'Coordinator:'} {alloc.owner_name}
                      </div>
                    ) : null}
                  </div>
                ))}
              </div>
            )}
          </section>
        </div>
      )}
    </ModalDialog>
  );
}
