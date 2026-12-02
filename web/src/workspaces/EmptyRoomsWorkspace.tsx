import { useMemo, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { ChevronLeft, ChevronRight, RefreshCw, Search } from 'lucide-react';
import {
  api,
  type ActiveTermInfo,
  type AuthSession,
  type RoomAvailabilityItem,
} from '@/lib/api';
import {
  HUST_SHIFTS,
  HUST_SIDEBAR_BUILDINGS,
  KHU_C_BUILDINGS,
  formatGovernanceLabel,
  formatRoomEquipment,
  formatRoomKind,
  getDefaultHustDate,
  minutesToHHMM,
} from '@/lib/hust';
import { Badge, StatusText } from '@/components/ui/Badge';
import { TimeSelect24h, ViDatePicker } from '@/components/ui/DateTimeControls';
import type { Locale } from '@/lib/i18n';

interface EmptyRoomsWorkspaceProps {
  locale: Locale;
  session: AuthSession;
  activeTerm?: ActiveTermInfo | null;
  onBookRoom: (roomCode: string, roomId: string, date: string, startMin: number, endMin: number) => void;
  onViewSchedule: (roomCode: string, date: string) => void;
  onReportIncident: (roomCode?: string) => void;
}

const ROOM_KINDS = [
  { id: '', labelVi: 'Loại phòng', labelEn: 'Room type' },
  { id: 'classroom', labelVi: 'Phòng học', labelEn: 'Classroom' },
  { id: 'lecture_hall', labelVi: 'Giảng đường', labelEn: 'Lecture Hall' },
  { id: 'lab', labelVi: 'Phòng thí nghiệm', labelEn: 'Laboratory' },
  { id: 'tqb_group_study', labelVi: 'Phòng nhóm TQB', labelEn: 'Library Group Study Room' },
  { id: 'auditorium', labelVi: 'Hội trường', labelEn: 'Auditorium' },
  { id: 'workshop', labelVi: 'Xưởng thực hành', labelEn: 'Workshop' },
];

const STATUS_FILTERS = [
  { id: 'all', labelVi: 'Trạng thái', labelEn: 'Status' },
  { id: 'free', labelVi: 'Còn trống', labelEn: 'Available' },
  { id: 'occupied', labelVi: 'Đang có lớp', labelEn: 'Occupied' },
  { id: 'maintenance', labelVi: 'Đang bảo trì', labelEn: 'Maintenance' },
];

function isMaintenanceRoom(room: RoomAvailabilityItem): boolean {
  return (
    room.availability_state === 'maintenance' ||
    room.status === 'maintenance' ||
    room.status === 'degraded'
  );
}

function canUserBookRoom(room: RoomAvailabilityItem, session: AuthSession): boolean {
  if (room.kind === 'lab' || room.is_bookable === false) return false;
  if (isMaintenanceRoom(room)) return false;
  const purposes = session.capabilities?.allowed_booking_purposes ?? [];
  if (room.kind === 'tqb_group_study') {
    return purposes.includes('tqb_group_study');
  }
  return purposes.includes('club_event') || purposes.includes('makeup_class');
}

export function EmptyRoomsWorkspace({
  locale,
  session,
  activeTerm,
  onBookRoom,
  onViewSchedule,
  onReportIncident,
}: EmptyRoomsWorkspaceProps) {
  const [date, setDate] = useState(getDefaultHustDate);
  const [startMin, setStartMin] = useState<number>(505); // 08:25
  const [endMin, setEndMin] = useState<number>(605); // 10:05
  const [shiftPreset, setShiftPreset] = useState<string>('custom');

  const [building, setBuilding] = useState<string>('ALL');
  const [roomKind, setRoomKind] = useState<string>('');
  const [statusFilter, setStatusFilter] = useState<string>('all');
  const [search, setSearch] = useState<string>('');

  const [page, setPage] = useState<number>(1);
  const [pageSize, setPageSize] = useState<number>(25);

  const termCode = activeTerm?.term_code || '20261';
  const apiBuilding = building === 'ALL' || building === 'KHU_C' ? undefined : building;

  const query = useQuery({
    queryKey: ['availability', date, startMin, endMin, apiBuilding, roomKind, search],
    queryFn: () =>
      api.getRoomAvailability({
        date,
        start_min: startMin,
        end_min: endMin,
        building: apiBuilding,
        kind: roomKind || undefined,
        q: search.trim() || undefined,
      }),
  });

  const handleShiftChange = (presetId: string) => {
    setShiftPreset(presetId);
    const found = HUST_SHIFTS.find((s) => s.id === presetId);
    if (found) {
      setStartMin(found.start);
      setEndMin(found.end);
      setPage(1);
    }
  };

  const handleStartChange = (next: number) => {
    setShiftPreset('custom');
    setStartMin(next);
    if (endMin <= next) setEndMin(Math.min(1290, next + 60));
    setPage(1);
  };

  const handleEndChange = (next: number) => {
    setShiftPreset('custom');
    setEndMin(next);
    setPage(1);
  };

  const scopedRooms = useMemo(() => {
    let rows = query.data?.rooms ?? [];
    if (building === 'KHU_C') {
      rows = rows.filter((r) => KHU_C_BUILDINGS.has(r.building_code.toUpperCase()));
    }
    return rows;
  }, [query.data?.rooms, building]);

  const counts = useMemo(() => {
    let free = 0;
    let occupied = 0;
    let maint = 0;
    for (const r of scopedRooms) {
      if (isMaintenanceRoom(r)) maint += 1;
      else if (r.availability_state === 'free') free += 1;
      else occupied += 1;
    }
    return { total: scopedRooms.length, free, occupied, maint };
  }, [scopedRooms]);

  const filteredRooms = useMemo(() => {
    if (statusFilter === 'all') return scopedRooms;
    if (statusFilter === 'maintenance') return scopedRooms.filter(isMaintenanceRoom);
    if (statusFilter === 'free') {
      return scopedRooms.filter((r) => !isMaintenanceRoom(r) && r.availability_state === 'free');
    }
    return scopedRooms.filter((r) => !isMaintenanceRoom(r) && r.availability_state !== 'free');
  }, [scopedRooms, statusFilter]);

  const totalItems = filteredRooms.length;
  const totalPages = Math.max(1, Math.ceil(totalItems / pageSize));
  const safePage = Math.min(page, totalPages);
  const startIdx = (safePage - 1) * pageSize;
  const pagedRooms = filteredRooms.slice(startIdx, startIdx + pageSize);

  const hasFilters =
    building !== 'ALL' || roomKind !== '' || statusFilter !== 'all' || search.trim() !== '';

  const clearFilters = () => {
    setBuilding('ALL');
    setRoomKind('');
    setStatusFilter('all');
    setSearch('');
    setPage(1);
  };

  const pageNumbers = useMemo(() => {
    const pages: number[] = [];
    const maxButtons = 5;
    let start = Math.max(1, safePage - 2);
    const end = Math.min(totalPages, start + maxButtons - 1);
    start = Math.max(1, end - maxButtons + 1);
    for (let i = start; i <= end; i += 1) pages.push(i);
    return pages;
  }, [safePage, totalPages]);

  const renderStatus = (room: RoomAvailabilityItem) => {
    if (isMaintenanceRoom(room)) {
      return <StatusText tone="err">{locale === 'vi' ? 'Đang bảo trì' : 'Maintenance'}</StatusText>;
    }
    if (room.availability_state === 'free') {
      return <StatusText tone="free">{locale === 'vi' ? 'Còn trống' : 'Available'}</StatusText>;
    }
    return <StatusText tone="busy">{locale === 'vi' ? 'Đang có lớp' : 'Occupied'}</StatusText>;
  };

  const renderScheduleSummary = (room: RoomAvailabilityItem) => {
    if (isMaintenanceRoom(room)) {
      return (
        <span style={{ color: 'var(--status-err-ink)' }}>
          {room.open_incident_count > 0
            ? locale === 'vi'
              ? `${room.open_incident_count} phiếu báo hỏng đang xử lý`
              : `${room.open_incident_count} open maintenance ticket(s)`
            : locale === 'vi'
              ? 'Tạm ngừng để bảo trì'
              : 'Temporarily closed for maintenance'}
        </span>
      );
    }
    if (room.availability_state !== 'free') {
      if (room.next_class) {
        return (
          <span className="bk-num">
            <strong>{room.next_class.course_code}</strong> · {room.next_class.course_name} ({room.next_class.time_text})
          </span>
        );
      }
      return (
        <span style={{ color: 'var(--text-secondary)' }}>
          {locale === 'vi' ? 'Đang sử dụng trong khung giờ này' : 'Occupied during this slot'}
        </span>
      );
    }
    if (room.free_until_text || room.free_until_min) {
      const until = room.free_until_text ?? minutesToHHMM(room.free_until_min!);
      return (
        <span className="bk-num" style={{ color: 'var(--text-secondary)' }}>
          {locale === 'vi' ? `Trống đến ${until}` : `Free until ${until}`}
          {room.next_class
            ? locale === 'vi'
              ? ` · Kế tiếp ${room.next_class.course_code}`
              : ` · Next ${room.next_class.course_code}`
            : ''}
        </span>
      );
    }
    return (
      <span className="bk-num" style={{ color: 'var(--text-secondary)' }}>
        {locale === 'vi' ? 'Trống đến 21:30' : 'Free until 21:30'}
      </span>
    );
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2.5 flex-wrap">
          <h1 className="text-[22px] font-semibold">
            {locale === 'vi' ? 'Tra cứu phòng học' : 'Classroom Availability'}
          </h1>
          <Badge tone="neutral" className="bk-num">
            {locale === 'vi' ? `Học kỳ ${termCode}` : `Term ${termCode}`}
          </Badge>
        </div>

        <button
          type="button"
          onClick={() => onReportIncident()}
          className="bk-link bk-link-crimson text-[13px]"
        >
          {locale === 'vi' ? 'Báo hỏng thiết bị' : 'Report issue'}
        </button>
      </div>

      {/* Single Filter Toolbar */}
      <section className="flex flex-wrap items-center gap-2">
        <ViDatePicker
          id="er-date"
          value={date}
          onChange={(next) => {
            setDate(next);
            setPage(1);
          }}
          withStepArrows
          locale={locale}
          ariaLabel={locale === 'vi' ? 'Ngày tra cứu' : 'Date'}
          className="w-auto shrink-0"
        />

        <div className="inline-flex items-center gap-1 shrink-0">
          <TimeSelect24h
            value={startMin}
            onChange={handleStartChange}
            locale={locale}
            ariaLabel={locale === 'vi' ? 'Giờ bắt đầu' : 'Start time'}
            className="w-[80px]"
          />
          <span className="text-[13px]" style={{ color: 'var(--text-muted)' }}>–</span>
          <TimeSelect24h
            value={endMin}
            onChange={handleEndChange}
            minMinutes={startMin + 15}
            locale={locale}
            ariaLabel={locale === 'vi' ? 'Giờ kết thúc' : 'End time'}
            className="w-[80px]"
          />
        </div>

        <select
          aria-label={locale === 'vi' ? 'Kíp học' : 'Shift'}
          value={shiftPreset}
          onChange={(e) => handleShiftChange(e.target.value)}
          className="bk-select w-[154px] shrink-0"
        >
          <option value="custom">{locale === 'vi' ? 'Kíp học' : 'Shift'}</option>
          {HUST_SHIFTS.map((s) => (
            <option key={s.id} value={s.id}>
              {locale === 'vi' ? s.labelVi : s.labelEn}
            </option>
          ))}
        </select>

        <select
          aria-label={locale === 'vi' ? 'Tòa nhà' : 'Building'}
          value={building}
          onChange={(e) => {
            setBuilding(e.target.value);
            setPage(1);
          }}
          className="bk-select w-[142px] shrink-0"
        >
          {HUST_SIDEBAR_BUILDINGS.map((b) => (
            <option key={b.id} value={b.id}>
              {locale === 'vi' ? b.labelVi : b.labelEn}
            </option>
          ))}
        </select>

        <select
          aria-label={locale === 'vi' ? 'Loại phòng' : 'Room type'}
          value={roomKind}
          onChange={(e) => {
            setRoomKind(e.target.value);
            setPage(1);
          }}
          className="bk-select w-[138px] shrink-0"
        >
          {ROOM_KINDS.map((k) => (
            <option key={k.id} value={k.id}>
              {locale === 'vi' ? k.labelVi : k.labelEn}
            </option>
          ))}
        </select>

        <select
          aria-label={locale === 'vi' ? 'Trạng thái' : 'Status'}
          value={statusFilter}
          onChange={(e) => {
            setStatusFilter(e.target.value);
            setPage(1);
          }}
          className="bk-select w-[134px] shrink-0"
        >
          {STATUS_FILTERS.map((sf) => (
            <option key={sf.id} value={sf.id}>
              {locale === 'vi' ? sf.labelVi : sf.labelEn}
            </option>
          ))}
        </select>

        <div className="relative flex-1 min-w-[180px] sm:max-w-[240px]">
          <input
            type="search"
            value={search}
            onChange={(e) => {
              setSearch(e.target.value);
              setPage(1);
            }}
            placeholder={locale === 'vi' ? 'Tìm phòng, môn học…' : 'Search room, course…'}
            className="bk-input"
            style={{ paddingRight: '34px' }}
          />
          <Search
            className="w-4 h-4 absolute right-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
            style={{ color: 'var(--action-accent)' }}
            aria-hidden="true"
          />
        </div>

        {hasFilters ? (
          <button type="button" onClick={clearFilters} className="bk-link bk-link-crimson text-[12.5px]">
            {locale === 'vi' ? 'Xóa lọc' : 'Clear'}
          </button>
        ) : null}
      </section>

      {/* Binary Availability Summary Line */}
      <div
        role="status"
        aria-live="polite"
        className="text-[13px] bk-num"
        style={{ color: 'var(--text-muted)' }}
      >
        {locale === 'vi' ? (
          <>
            Tổng <strong style={{ color: 'var(--text-primary)' }}>{counts.total}</strong> phòng ·{' '}
            <strong style={{ color: 'var(--text-primary)' }}>{counts.free}</strong> còn trống ·{' '}
            <strong style={{ color: 'var(--text-primary)' }}>{counts.occupied}</strong> đang có lớp ·{' '}
            <strong style={{ color: 'var(--text-primary)' }}>{counts.maint}</strong> bảo trì
          </>
        ) : (
          <>
            Total <strong style={{ color: 'var(--text-primary)' }}>{counts.total}</strong> rooms ·{' '}
            <strong style={{ color: 'var(--text-primary)' }}>{counts.free}</strong> available ·{' '}
            <strong style={{ color: 'var(--text-primary)' }}>{counts.occupied}</strong> occupied ·{' '}
            <strong style={{ color: 'var(--text-primary)' }}>{counts.maint}</strong> maintenance
          </>
        )}
      </div>

      {/* Room Table */}
      <div
        tabIndex={0}
        role="region"
        aria-label={locale === 'vi' ? 'Danh sách phòng học' : 'Classrooms table'}
        className="bk-table-wrap"
      >
        <table className="bk-table bk-table-responsive">
          <thead>
            <tr>
              <th>{locale === 'vi' ? 'Phòng' : 'Room'}</th>
              <th>{locale === 'vi' ? 'Đơn vị quản lý' : 'Managed by'}</th>
              <th>{locale === 'vi' ? 'Loại & Sức chứa' : 'Type & Capacity'}</th>
              <th>{locale === 'vi' ? 'Thiết bị' : 'Equipment'}</th>
              <th>{locale === 'vi' ? 'Trạng thái' : 'Status'}</th>
              <th>{locale === 'vi' ? 'Lịch sử dụng' : 'Schedule'}</th>
              <th>{locale === 'vi' ? 'Thao tác' : 'Action'}</th>
            </tr>
          </thead>
          <tbody>
            {query.isLoading ? (
              <tr>
                <td colSpan={7} className="text-center py-10" style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi'
                    ? `Đang tải danh sách phòng học kỳ ${termCode}…`
                    : `Loading classroom availability for term ${termCode}…`}
                </td>
              </tr>
            ) : query.isError ? (
              <tr>
                <td colSpan={7} className="text-center py-8" style={{ color: 'var(--status-err-ink)' }}>
                  {locale === 'vi'
                    ? 'Không tải được dữ liệu phòng học. Vui lòng thử làm mới.'
                    : 'Could not load room availability. Please refresh.'}
                </td>
              </tr>
            ) : pagedRooms.length === 0 ? (
              <tr>
                <td colSpan={7} className="text-center py-10" style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi'
                    ? 'Không có phòng học phù hợp với bộ lọc hiện tại.'
                    : 'No classrooms match the current filters.'}
                </td>
              </tr>
            ) : (
              pagedRooms.map((room) => {
                const maint = isMaintenanceRoom(room);
                const isFree = !maint && room.availability_state === 'free';
                const showBookBtn = isFree && canUserBookRoom(room, session);

                return (
                  <tr key={room.id}>
                    <th scope="row" className="whitespace-nowrap">
                      <div
                        className="text-[13.5px] font-semibold bk-num whitespace-nowrap"
                        style={{ color: 'var(--text-primary)' }}
                      >
                        {room.code}
                      </div>
                      <div
                        className="text-[12px] font-normal bk-num whitespace-nowrap"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {locale === 'vi'
                          ? `Tầng ${room.floor}${room.wing ? `-${room.wing}` : ''}`
                          : `Floor ${room.floor}${room.wing ? `-${room.wing}` : ''}`}
                      </div>
                    </th>
                    <td
                      data-label={locale === 'vi' ? 'Đơn vị quản lý' : 'Managed by'}
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      {formatGovernanceLabel(room.building_code, room.has_building_manager, locale)}
                    </td>
                    <td
                      data-label={locale === 'vi' ? 'Loại & Sức chứa' : 'Type & Capacity'}
                      className="bk-num"
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      {formatRoomKind(room.kind, locale)} ({room.effective_capacity}{' '}
                      {locale === 'vi' ? 'chỗ' : 'seats'})
                    </td>
                    <td
                      data-label={locale === 'vi' ? 'Thiết bị' : 'Equipment'}
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      {formatRoomEquipment(room.equipment, locale)}
                    </td>
                    <td data-label={locale === 'vi' ? 'Trạng thái' : 'Status'}>{renderStatus(room)}</td>
                    <td data-label={locale === 'vi' ? 'Lịch sử dụng' : 'Schedule'}>
                      {renderScheduleSummary(room)}
                    </td>
                    <td data-label={locale === 'vi' ? 'Thao tác' : 'Action'}>
                      <div className="flex items-center gap-2 whitespace-nowrap">
                        {showBookBtn ? (
                          <>
                            <button
                              type="button"
                              onClick={() => onBookRoom(room.code, room.id, date, startMin, endMin)}
                              className="bk-btn bk-btn-outline-crimson bk-btn-sm"
                            >
                              {locale === 'vi' ? 'Mượn phòng' : 'Book room'}
                            </button>
                            <button
                              type="button"
                              onClick={() => onViewSchedule(room.code, date)}
                              className="bk-link text-[12.5px]"
                            >
                              {locale === 'vi' ? 'Xem lịch' : 'Schedule'}
                            </button>
                          </>
                        ) : (
                          <>
                            <button
                              type="button"
                              onClick={() => onViewSchedule(room.code, date)}
                              className="bk-link text-[13px]"
                            >
                              {locale === 'vi' ? 'Xem lịch' : 'View schedule'}
                            </button>
                            <button
                              type="button"
                              onClick={() => onReportIncident(room.code)}
                              className="bk-link bk-link-crimson text-[12.5px]"
                            >
                              {locale === 'vi' ? 'Báo hỏng' : 'Report'}
                            </button>
                          </>
                        )}
                      </div>
                    </td>
                  </tr>
                );
              })
            )}
          </tbody>
        </table>
      </div>

      {/* Pagination Footer */}
      <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
        <div className="text-[13px] bk-num" style={{ color: 'var(--text-muted)' }}>
          {locale === 'vi' ? (
            <>
              Tổng <strong style={{ color: 'var(--text-primary)' }}>{totalItems}</strong> kết quả
            </>
          ) : (
            <>
              Total <strong style={{ color: 'var(--text-primary)' }}>{totalItems}</strong> results
            </>
          )}
        </div>

        <div className="flex items-center gap-1.5 flex-wrap">
          <button
            type="button"
            disabled={safePage <= 1}
            onClick={() => setPage((p) => Math.max(1, p - 1))}
            className="fami-page-btn"
            aria-label={locale === 'vi' ? 'Trang trước' : 'Previous page'}
          >
            <ChevronLeft className="w-3.5 h-3.5" />
          </button>

          {pageNumbers[0] && pageNumbers[0] > 1 ? (
            <>
              <button type="button" onClick={() => setPage(1)} className="fami-page-btn">
                1
              </button>
              {pageNumbers[0] > 2 ? (
                <span className="px-1 text-[12px]" style={{ color: 'var(--text-muted)' }}>
                  …
                </span>
              ) : null}
            </>
          ) : null}

          {pageNumbers.map((num) => (
            <button
              key={num}
              type="button"
              aria-current={num === safePage ? 'page' : undefined}
              onClick={() => setPage(num)}
              className="fami-page-btn"
            >
              {num}
            </button>
          ))}

          {pageNumbers[pageNumbers.length - 1] && pageNumbers[pageNumbers.length - 1]! < totalPages ? (
            <>
              {pageNumbers[pageNumbers.length - 1]! < totalPages - 1 ? (
                <span className="px-1 text-[12px]" style={{ color: 'var(--text-muted)' }}>
                  …
                </span>
              ) : null}
              <button type="button" onClick={() => setPage(totalPages)} className="fami-page-btn">
                {totalPages}
              </button>
            </>
          ) : null}

          <button
            type="button"
            disabled={safePage >= totalPages}
            onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
            className="fami-page-btn"
            aria-label={locale === 'vi' ? 'Trang sau' : 'Next page'}
          >
            <ChevronRight className="w-3.5 h-3.5" />
          </button>
        </div>

        <div className="flex items-center gap-2 text-[13px]" style={{ color: 'var(--text-muted)' }}>
          <span>{locale === 'vi' ? 'Hiển thị' : 'Show'}</span>
          <select
            aria-label={locale === 'vi' ? 'Số dòng mỗi trang' : 'Rows per page'}
            value={pageSize}
            onChange={(e) => {
              setPageSize(Number(e.target.value));
              setPage(1);
            }}
            className="bk-select bk-num"
            style={{ width: '132px', minHeight: '32px', padding: '2px 8px' }}
          >
            <option value={15}>{locale === 'vi' ? '15 dòng/trang' : '15 / page'}</option>
            <option value={25}>{locale === 'vi' ? '25 dòng/trang' : '25 / page'}</option>
            <option value={50}>{locale === 'vi' ? '50 dòng/trang' : '50 / page'}</option>
          </select>
          <button
            type="button"
            onClick={() => void query.refetch()}
            className="fami-page-btn"
            aria-label={locale === 'vi' ? 'Làm mới' : 'Refresh'}
            title={locale === 'vi' ? 'Làm mới' : 'Refresh'}
          >
            <RefreshCw className={`w-3.5 h-3.5 ${query.isFetching ? 'animate-spin' : ''}`} />
          </button>
        </div>
      </div>
    </div>
  );
}
