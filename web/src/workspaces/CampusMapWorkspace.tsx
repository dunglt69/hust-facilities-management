import { useMemo, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { X } from 'lucide-react';
import {
  api,
  unwrapList,
  type AuthSession,
  type BuildingSummary,
  type RoomAvailabilityItem,
} from '@/lib/api';
import { HustCampusMap, type RelocationArc } from '@/components/HustCampusMap';
import { StatusText } from '@/components/ui/Badge';
import {
  formatBuildingMarkerLabel,
  formatDateVi,
  formatGovernanceLabel,
  getDefaultHustDate,
  hasVietnameseDiacritics,
  localizeRecordText,
} from '@/lib/hust';
import type { Locale } from '@/lib/i18n';

interface CampusMapWorkspaceProps {
  locale: Locale;
  session: AuthSession;
  initialBuildingCode?: string | null;
  onBookRoom: (roomCode: string, roomId?: string) => void;
  onViewSchedule: (roomCode: string) => void;
  onReportIncident: (roomCode: string) => void;
}

function canUserBookRoom(room: RoomAvailabilityItem, session: AuthSession): boolean {
  if (room.kind === 'lab' || room.is_bookable === false) return false;
  if (
    room.availability_state === 'maintenance' ||
    room.status === 'maintenance' ||
    room.status === 'degraded'
  ) {
    return false;
  }
  const purposes = session.capabilities?.allowed_booking_purposes ?? [];
  if (room.kind === 'tqb_group_study') {
    return purposes.includes('tqb_group_study');
  }
  return purposes.includes('club_event') || purposes.includes('makeup_class');
}

export function CampusMapWorkspace({
  locale,
  session,
  initialBuildingCode = null,
  onBookRoom,
  onViewSchedule,
  onReportIncident,
}: CampusMapWorkspaceProps) {
  const [selectedCode, setSelectedCode] = useState<string | null>(initialBuildingCode);
  const [floorFilter, setFloorFilter] = useState<string>('all');
  const [wingFilter, setWingFilter] = useState<string>('all');
  const [zoneListFilter, setZoneListFilter] = useState<string>('all');

  const date = getDefaultHustDate();

  const geoQuery = useQuery({
    queryKey: ['campus-geojson', date],
    queryFn: () => api.getCampusGeoJson({ date }),
    staleTime: 2 * 60 * 1000,
  });

  const buildingsQuery = useQuery({
    queryKey: ['buildings', date],
    queryFn: () => api.getBuildings({ date }),
  });

  const detailQuery = useQuery({
    queryKey: ['building-detail', selectedCode, date],
    enabled: Boolean(selectedCode),
    queryFn: () => api.getBuildingDetail(selectedCode!, { date }),
  });

  const buildings = useMemo(
    () => unwrapList<BuildingSummary>(buildingsQuery.data, 'buildings'),
    [buildingsQuery.data]
  );

  const buildingByCode = useMemo(() => {
    const map = new Map<string, BuildingSummary>();
    for (const b of buildings) map.set(b.code.toUpperCase(), b);
    return map;
  }, [buildings]);

  const filteredBuildings = useMemo(() => {
    if (zoneListFilter === 'all') return buildings;
    return buildings.filter((b) => b.zone.toUpperCase() === zoneListFilter.toUpperCase());
  }, [buildings, zoneListFilter]);

  const detail = detailQuery.data;
  const detailIncidents = detail?.incidents ?? detail?.open_incidents ?? [];
  const detailWalkTimes = detail?.nearby_walk_times ?? detail?.walking_times ?? [];

  const walkingArcs = useMemo<RelocationArc[]>(() => {
    if (!detail || !selectedCode) return [];
    const origin = buildingByCode.get(selectedCode.toUpperCase());
    if (!origin) return [];
    const arcs: RelocationArc[] = [];
    for (const edge of detailWalkTimes.slice(0, 5)) {
      const dest = buildingByCode.get(edge.to_building_code.toUpperCase());
      if (!dest) continue;
      arcs.push({
        fromLng: origin.lng,
        fromLat: origin.lat,
        toLng: dest.lng,
        toLat: dest.lat,
        label: locale === 'vi' ? `${edge.walk_minutes} phút` : `${edge.walk_minutes} min`,
        crossesRoad: Boolean(edge.crosses_public_road),
      });
    }
    return arcs;
  }, [detail, detailWalkTimes, selectedCode, buildingByCode, locale]);

  const floors = useMemo(() => {
    const set = new Set<number>();
    for (const r of detail?.rooms ?? []) set.add(r.floor);
    return Array.from(set).sort((a, b) => a - b);
  }, [detail]);

  const wings = useMemo(() => {
    const set = new Set<string>();
    for (const r of detail?.rooms ?? []) {
      if (r.wing) set.add(r.wing);
    }
    return Array.from(set).sort();
  }, [detail]);

  const visibleRooms = useMemo(() => {
    return (detail?.rooms ?? []).filter((r) => {
      if (floorFilter !== 'all' && String(r.floor) !== floorFilter) return false;
      if (wingFilter !== 'all' && (r.wing ?? '') !== wingFilter) return false;
      return true;
    });
  }, [detail, floorFilter, wingFilter]);

  const handleSelectBuilding = (code: string) => {
    setSelectedCode(code);
    setFloorFilter('all');
    setWingFilter('all');
  };

  const getBuildingName = (b?: BuildingSummary | null, fallbackCode?: string) => {
    const code = b?.code ?? fallbackCode ?? '';
    if (locale === 'en') {
      if (b?.name_en && !hasVietnameseDiacritics(b.name_en)) return b.name_en;
      if (code.toUpperCase() === 'TQB') return 'Ta Quang Buu Library';
      const formatted = formatBuildingMarkerLabel(code, 'en');
      if (/(Court|Yard|Hall|Dorm|Bldg|Library|Center|House|Hub)/i.test(formatted)) {
        return formatted;
      }
      return `Building ${formatted}`;
    }
    if (!b) return `Tòa ${fallbackCode ?? ''}`;
    return b.name_vi;
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h1 className="text-[22px] font-semibold">
          {locale === 'vi' ? 'Bản đồ khuôn viên' : 'Campus Map'}
        </h1>
        <span className="text-[13px] bk-num" style={{ color: 'var(--text-muted)' }}>
          {locale === 'vi' ? `Ngày ${formatDateVi(date)}` : formatDateVi(date)}
        </span>
      </div>

      {/* Map on Left (8 cols), Building & Binary Room Availability Panel on Right (4 cols) */}
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-4 items-start">
        <div className="lg:col-span-8 xl:col-span-8">
          <HustCampusMap
            geoJson={geoQuery.data}
            buildings={buildings}
            selectedBuildingCode={selectedCode}
            onSelectBuilding={handleSelectBuilding}
            locale={locale}
            relocationArcs={walkingArcs}
            heightClass="h-[640px]"
          />
        </div>

        <aside className="lg:col-span-4 xl:col-span-4 bk-panel overflow-hidden flex flex-col max-h-[640px]">
          {selectedCode ? (
            <>
              <div
                className="p-3.5 flex items-start justify-between gap-2 shrink-0"
                style={{
                  borderBottom: '1px solid var(--border-table-head)',
                  background: 'var(--bg-table-header)',
                }}
              >
                <div className="min-w-0">
                  <div className="flex items-baseline gap-2">
                    <span className="text-[17px] font-bold bk-num" style={{ color: 'var(--action-accent)' }}>
                      {formatBuildingMarkerLabel(selectedCode, locale)}
                    </span>
                    <span className="text-[12px]" style={{ color: 'var(--text-secondary)' }}>
                      {formatGovernanceLabel(selectedCode, detail?.building.has_building_manager, locale)}
                    </span>
                  </div>
                  <div className="text-[13.5px] font-semibold mt-0.5 truncate">
                    {getBuildingName(detail?.building ?? buildingByCode.get(selectedCode.toUpperCase()), selectedCode)}
                  </div>
                  <div className="text-[12px] mt-0.5 bk-num" style={{ color: 'var(--text-muted)' }}>
                    {locale === 'vi'
                      ? `${detail?.building.floors ?? '?'} tầng · ${detail?.building.free_rooms ?? 0}/${detail?.building.total_rooms ?? 0} phòng trống`
                      : `${detail?.building.floors ?? '?'} floors · ${detail?.building.free_rooms ?? 0}/${detail?.building.total_rooms ?? 0} free`}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => setSelectedCode(null)}
                  className="bk-btn bk-btn-ghost bk-btn-sm shrink-0"
                  aria-label={locale === 'vi' ? 'Quay lại danh sách tòa nhà' : 'Back to building list'}
                >
                  <X className="w-4 h-4" />
                </button>
              </div>

              <div className="overflow-y-auto flex-1 p-3.5 space-y-4">
                {detailQuery.isLoading ? (
                  <div className="py-8 text-center text-[13px]" style={{ color: 'var(--text-muted)' }}>
                    {locale === 'vi' ? `Đang tải dữ liệu tòa ${selectedCode}…` : `Loading building ${selectedCode}…`}
                  </div>
                ) : detail ? (
                  <>
                    <div className="flex flex-wrap items-center gap-2">
                      <select
                        aria-label={locale === 'vi' ? 'Lọc theo tầng' : 'Filter by floor'}
                        value={floorFilter}
                        onChange={(e) => setFloorFilter(e.target.value)}
                        className="bk-select flex-1"
                        style={{ minWidth: '120px' }}
                      >
                        <option value="all">{locale === 'vi' ? 'Tất cả tầng' : 'All floors'}</option>
                        {floors.map((f) => (
                          <option key={f} value={String(f)}>
                            {selectedCode === 'TQB' && f === 5
                              ? locale === 'vi'
                                ? 'Tầng 5 (P.501–508)'
                                : 'Floor 5 (P.501–508)'
                              : locale === 'vi'
                                ? `Tầng ${f}`
                                : `Floor ${f}`}
                          </option>
                        ))}
                      </select>

                      {wings.length > 0 ? (
                        <select
                          aria-label={locale === 'vi' ? 'Lọc theo cánh' : 'Filter by wing'}
                          value={wingFilter}
                          onChange={(e) => setWingFilter(e.target.value)}
                          className="bk-select flex-1"
                          style={{ minWidth: '110px' }}
                        >
                          <option value="all">{locale === 'vi' ? 'Tất cả cánh' : 'All wings'}</option>
                          {wings.map((w) => (
                            <option key={w} value={w}>
                              {locale === 'vi' ? `Cánh ${w}` : `Wing ${w}`}
                            </option>
                          ))}
                        </select>
                      ) : null}
                    </div>

                    {detailIncidents.length > 0 ? (
                      <div
                        className="p-2.5 rounded-[6px] space-y-1 text-[12.5px]"
                        style={{ background: 'var(--status-err-bg)', border: '1px solid var(--action-primary-border)' }}
                      >
                        <div className="font-semibold" style={{ color: 'var(--status-err-ink)' }}>
                          {locale === 'vi'
                            ? `Phiếu báo hỏng đang mở (${detailIncidents.length})`
                            : `Open maintenance tickets (${detailIncidents.length})`}
                        </div>
                        {detailIncidents.slice(0, 4).map((inc) => (
                          <div key={inc.id} className="truncate">
                            <strong className="bk-num">{inc.room_code}</strong>:{' '}
                            {localizeRecordText(inc.title, locale, inc.ticket_code, 'title')}
                          </div>
                        ))}
                      </div>
                    ) : null}

                    {detailWalkTimes.length > 0 ? (
                      <div>
                        <div className="text-[12.5px] font-semibold mb-1.5" style={{ color: 'var(--text-secondary)' }}>
                          {locale === 'vi' ? 'Đi bộ tới tòa lân cận' : 'Walking distance nearby'}
                        </div>
                        <div className="grid grid-cols-2 gap-1.5">
                          {detailWalkTimes.slice(0, 6).map((w) => (
                            <button
                              key={w.to_building_code}
                              type="button"
                              onClick={() => handleSelectBuilding(w.to_building_code)}
                              className="p-2 rounded-[6px] text-left cursor-pointer hover:bg-[var(--bg-row-hover)]"
                              style={{
                                background: 'var(--bg-surface)',
                                border: '1px solid var(--border-subtle)',
                              }}
                            >
                              <div className="flex items-center justify-between gap-1 bk-num">
                                <span className="text-[13px] font-semibold">
                                  {formatBuildingMarkerLabel(w.to_building_code, locale)}
                                </span>
                                <span className="text-[12px] font-semibold" style={{ color: 'var(--action-accent)' }}>
                                  {w.walk_minutes.toFixed(1)} {locale === 'vi' ? 'phút' : 'min'}
                                </span>
                              </div>
                              <div className="text-[11.5px] bk-num mt-0.5" style={{ color: 'var(--text-muted)' }}>
                                {w.distance_meters ? `${Math.round(w.distance_meters)} m` : ''}
                              </div>
                            </button>
                          ))}
                        </div>
                      </div>
                    ) : null}

                    <div>
                      <div className="text-[12.5px] font-semibold mb-1.5" style={{ color: 'var(--text-secondary)' }}>
                        {locale === 'vi'
                          ? `Danh sách phòng (${visibleRooms.length})`
                          : `Rooms (${visibleRooms.length})`}
                      </div>
                      <div className="divide-y rounded-[6px]" style={{ border: '1px solid var(--border-subtle)' }}>
                        {visibleRooms.slice(0, 40).map((r) => {
                          const maint =
                            r.availability_state === 'maintenance' ||
                            r.status === 'maintenance' ||
                            r.status === 'degraded';
                          const isFree = !maint && r.availability_state === 'free';
                          const bookable = isFree && canUserBookRoom(r, session);

                          return (
                            <div
                              key={r.id}
                              className="px-3 py-2 flex items-center justify-between gap-2"
                            >
                              <div className="min-w-0">
                                <div className="flex items-baseline gap-2">
                                  <span className="text-[13px] font-semibold bk-num">{r.code}</span>
                                  <span className="text-[12px] bk-num" style={{ color: 'var(--text-muted)' }}>
                                    {r.effective_capacity} {locale === 'vi' ? 'chỗ' : 'seats'}
                                  </span>
                                </div>
                                <div className="text-[12px] truncate mt-0.5">
                                  {maint ? (
                                    <StatusText tone="err" className="text-[12px]">
                                      {locale === 'vi' ? 'Đang bảo trì' : 'Maintenance'}
                                    </StatusText>
                                  ) : isFree ? (
                                    <StatusText tone="free" className="text-[12px]">
                                      {locale === 'vi' ? 'Còn trống' : 'Available'}
                                    </StatusText>
                                  ) : (
                                    <StatusText tone="busy" className="text-[12px]">
                                      {locale === 'vi' ? 'Đang sử dụng' : 'In use'}
                                    </StatusText>
                                  )}
                                </div>
                              </div>
                              <div className="flex items-center gap-2 shrink-0">
                                {bookable ? (
                                  <button
                                    type="button"
                                    onClick={() => onBookRoom(r.code, r.id)}
                                    className="bk-link bk-link-crimson text-[12.5px]"
                                  >
                                    {locale === 'vi' ? 'Mượn phòng' : 'Book'}
                                  </button>
                                ) : (
                                  <button
                                    type="button"
                                    onClick={() => onReportIncident(r.code)}
                                    className="bk-link bk-link-crimson text-[12.5px]"
                                  >
                                    {locale === 'vi' ? 'Báo hỏng' : 'Report'}
                                  </button>
                                )}
                                <button
                                  type="button"
                                  onClick={() => onViewSchedule(r.code)}
                                  className="bk-link text-[12.5px]"
                                >
                                  {locale === 'vi' ? 'Xem lịch' : 'Schedule'}
                                </button>
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    </div>
                  </>
                ) : null}
              </div>
            </>
          ) : (
            <>
              <div
                className="p-3.5 shrink-0"
                style={{
                  borderBottom: '1px solid var(--border-table-head)',
                  background: 'var(--bg-table-header)',
                }}
              >
                <div className="flex items-center justify-between gap-2">
                  <h2 className="text-[14px] font-semibold">
                    {locale === 'vi'
                      ? `Tòa nhà (${filteredBuildings.length})`
                      : `Buildings (${filteredBuildings.length})`}
                  </h2>
                  <select
                    aria-label={locale === 'vi' ? 'Lọc theo khu vực' : 'Filter by zone'}
                    value={zoneListFilter}
                    onChange={(e) => setZoneListFilter(e.target.value)}
                    className="bk-select"
                    style={{ width: '122px', minHeight: '28px', padding: '2px 8px', fontSize: '12.5px' }}
                  >
                    <option value="all">{locale === 'vi' ? 'Toàn trường' : 'All zones'}</option>
                    <option value="C">{locale === 'vi' ? 'Khu C' : 'Zone C'}</option>
                    <option value="D">{locale === 'vi' ? 'Khu D' : 'Zone D'}</option>
                    <option value="B">{locale === 'vi' ? 'Khu B' : 'Zone B'}</option>
                    <option value="TQB">
                      {locale === 'vi' ? 'Thư viện TQB' : 'Ta Quang Buu Library'}
                    </option>
                    <option value="TC">{locale === 'vi' ? 'Khu TC' : 'Zone TC'}</option>
                  </select>
                </div>
              </div>

              <div className="overflow-y-auto flex-1 divide-y" style={{ borderColor: 'var(--border-hair)' }}>
                {filteredBuildings.map((b) => (
                  <button
                    key={b.code}
                    type="button"
                    onClick={() => handleSelectBuilding(b.code)}
                    className="w-full text-left px-3.5 py-2.5 flex items-center justify-between gap-2 bg-transparent border-0 cursor-pointer hover:bg-[var(--bg-row-hover)]"
                  >
                    <div className="min-w-0">
                      <div className="flex items-baseline gap-2">
                        <span className="text-[13.5px] font-semibold bk-num">
                          {formatBuildingMarkerLabel(b.code, locale)}
                        </span>
                        <span className="text-[12px] truncate" style={{ color: 'var(--text-muted)' }}>
                          {formatGovernanceLabel(b.code, b.has_building_manager, locale)}
                        </span>
                      </div>
                      <div className="text-[12.5px] truncate mt-0.5" style={{ color: 'var(--text-secondary)' }}>
                        {getBuildingName(b)}
                      </div>
                    </div>
                    <div className="text-right shrink-0 bk-num">
                      <div className="text-[12.5px] font-semibold" style={{ color: 'var(--status-free-ink)' }}>
                        {b.free_rooms}/{b.total_rooms} {locale === 'vi' ? 'trống' : 'free'}
                      </div>
                      <div className="text-[11.5px]" style={{ color: 'var(--text-muted)' }}>
                        {b.occupied_rooms} {locale === 'vi' ? 'đang dùng' : 'in use'}
                        {b.open_incidents > 0
                          ? locale === 'vi'
                            ? ` · ${b.open_incidents} báo hỏng`
                            : ` · ${b.open_incidents} issue(s)`
                          : ''}
                      </div>
                    </div>
                  </button>
                ))}
              </div>
            </>
          )}
        </aside>
      </div>
    </div>
  );
}
