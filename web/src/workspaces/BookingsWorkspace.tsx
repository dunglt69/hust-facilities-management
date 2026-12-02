import { useEffect, useMemo, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { RefreshCw } from 'lucide-react';
import {
  api,
  unwrapList,
  type AuthSession,
  type BookingRecord,
  type RankedRoomRecommendation,
  type StudentClub,
} from '@/lib/api';
import { Badge, StatusText } from '@/components/ui/Badge';
import { TimeSelect24h, ViDatePicker } from '@/components/ui/DateTimeControls';
import { useToast } from '@/components/ui/ToastProvider';
import {
  formatBookingStatus,
  formatClubDisplayName,
  formatIsoHanoiRange,
  getDefaultHustDate,
  hanoiDateMinToIsoUtc,
  localizeApiError,
  localizeRecordText,
} from '@/lib/hust';
import type { Locale } from '@/lib/i18n';

interface BookingsWorkspaceProps {
  locale: Locale;
  session: AuthSession;
  prefillRoom?: { roomCode: string; roomId?: string; date?: string; startMin?: number; endMin?: number } | null;
}

type BookingSubTab = 'tqb' | 'club' | 'makeup' | 'queue' | 'mine';

const TQB_ROOMS = ['TQB-501', 'TQB-502', 'TQB-503', 'TQB-504', 'TQB-505', 'TQB-506', 'TQB-507', 'TQB-508'];

function formatWalkDistance(rec: RankedRoomRecommendation, origin: string, locale: Locale): string {
  if (rec.building_code.toUpperCase() === origin.toUpperCase() && rec.walk_minutes <= 0.5) {
    return locale === 'vi' ? `Cùng tòa ${origin}` : `Same building (${origin})`;
  }
  const mins = Number.isInteger(rec.walk_minutes)
    ? String(rec.walk_minutes)
    : rec.walk_minutes.toFixed(1).replace(/\.0$/, '');
  return locale === 'vi'
    ? `Cách ${origin} ${mins} phút đi bộ`
    : `${mins} min walk from ${origin}`;
}

export function BookingsWorkspace({
  locale,
  session,
  prefillRoom,
}: BookingsWorkspaceProps) {
  const queryClient = useQueryClient();
  const { pushToast } = useToast();

  const allowedPurposes = useMemo(
    () => session.capabilities?.allowed_booking_purposes ?? [],
    [session.capabilities?.allowed_booking_purposes]
  );
  const canBookTqb = allowedPurposes.includes('tqb_group_study');
  const canBookClub = allowedPurposes.includes('club_event');
  const canBookMakeup = allowedPurposes.includes('makeup_class');
  const canEndorseRole = Boolean(session.capabilities?.can_endorse);
  const canApproveRole = Boolean(session.capabilities?.can_approve);
  const isApprover = canEndorseRole || canApproveRole;
  const hasAnyBookingPurpose = canBookTqb || canBookClub || canBookMakeup;

  const availableTabs = useMemo<Array<{ id: BookingSubTab; label: string }>>(() => {
    const tabs: Array<{ id: BookingSubTab; label: string }> = [];
    if (isApprover && !hasAnyBookingPurpose) {
      tabs.push({
        id: 'queue',
        label: locale === 'vi' ? 'Hàng đợi duyệt' : 'Approval queue',
      });
      return tabs;
    }
    if (isApprover) {
      tabs.push({
        id: 'queue',
        label: locale === 'vi' ? 'Hàng đợi duyệt' : 'Approval queue',
      });
    }
    if (canBookTqb) {
      tabs.push({
        id: 'tqb',
        label: locale === 'vi' ? 'Thư viện TQB' : 'Ta Quang Buu Library',
      });
    }
    if (canBookClub) {
      tabs.push({
        id: 'club',
        label: locale === 'vi' ? 'CLB / Sự kiện' : 'Club Events',
      });
    }
    if (canBookMakeup) {
      tabs.push({
        id: 'makeup',
        label: locale === 'vi' ? 'Học bù' : 'Make-up Class',
      });
    }
    if (hasAnyBookingPurpose) {
      tabs.push({
        id: 'mine',
        label: locale === 'vi' ? 'Yêu cầu của tôi' : 'My requests',
      });
    }
    return tabs;
  }, [isApprover, hasAnyBookingPurpose, canBookTqb, canBookClub, canBookMakeup, locale]);

  const [activeTab, setActiveTab] = useState<BookingSubTab>(() => availableTabs[0]?.id ?? 'mine');

  // Keep active tab strictly inside server-authorized tabs
  useEffect(() => {
    const validIds = availableTabs.map((item) => item.id);
    if (validIds.length > 0 && !validIds.includes(activeTab)) {
      setActiveTab(validIds[0]!);
    }
  }, [availableTabs, activeTab]);

  // Authorized clubs for club_officer
  const authorizedClubIds = useMemo(
    () =>
      session.role_assignments
        .filter((a) => a.role === 'club_officer' && a.club_id && !a.revoked_at)
        .map((a) => a.club_id!),
    [session.role_assignments]
  );

  // TQB Group Study Form (strictly empty text defaults)
  const [tqbRoomCode, setTqbRoomCode] = useState('TQB-501');
  const [tqbDate, setTqbDate] = useState(getDefaultHustDate);
  const [tqbStart, setTqbStart] = useState(540);
  const [tqbEnd, setTqbEnd] = useState(660);
  const [tqbTitle, setTqbTitle] = useState('');
  const [tqbMssvs, setTqbMssvs] = useState('');

  // Club Event Form (strictly empty text defaults)
  const [clubId, setClubId] = useState<string>(() => authorizedClubIds[0] ?? '');
  const [clubRoomCode, setClubRoomCode] = useState('');
  const [clubRoomIdOverride, setClubRoomIdOverride] = useState<string | undefined>(undefined);
  const [clubDate, setClubDate] = useState(getDefaultHustDate);
  const [clubStart, setClubStart] = useState(1080);
  const [clubEnd, setClubEnd] = useState(1200);
  const [clubTitle, setClubTitle] = useState('');
  const [clubAttendees, setClubAttendees] = useState(60);

  useEffect(() => {
    if (authorizedClubIds.length > 0 && !authorizedClubIds.includes(clubId)) {
      setClubId(authorizedClubIds[0]!);
    }
  }, [authorizedClubIds, clubId]);

  // Make-up Room Finder (strictly empty text defaults)
  const [makeupSection, setMakeupSection] = useState('');
  const [makeupOrigin, setMakeupOrigin] = useState('C7');
  const [makeupDate, setMakeupDate] = useState(getDefaultHustDate);
  const [makeupStart, setMakeupStart] = useState(750);
  const [makeupEnd, setMakeupEnd] = useState(895);
  const [makeupCap, setMakeupCap] = useState(60);
  const [reqProjector, setReqProjector] = useState(true);
  const [reqAc, setReqAc] = useState(true);
  const [recommendations, setRecommendations] = useState<RankedRoomRecommendation[]>([]);

  useEffect(() => {
    if (!prefillRoom?.roomCode) return;
    const code = prefillRoom.roomCode.toUpperCase();
    if (code.startsWith('TQB-5') && canBookTqb) {
      setActiveTab('tqb');
      setTqbRoomCode(code);
      if (prefillRoom.date) setTqbDate(prefillRoom.date);
      if (prefillRoom.startMin) setTqbStart(prefillRoom.startMin);
      if (prefillRoom.endMin) setTqbEnd(prefillRoom.endMin);
    } else if (canBookClub) {
      setActiveTab('club');
      setClubRoomCode(code);
      setClubRoomIdOverride(prefillRoom.roomId);
      if (prefillRoom.date) setClubDate(prefillRoom.date);
      if (prefillRoom.startMin) setClubStart(prefillRoom.startMin);
      if (prefillRoom.endMin) setClubEnd(prefillRoom.endMin);
    } else if (canBookMakeup) {
      setActiveTab('makeup');
      if (prefillRoom.date) setMakeupDate(prefillRoom.date);
      if (prefillRoom.startMin) setMakeupStart(prefillRoom.startMin);
      if (prefillRoom.endMin) setMakeupEnd(prefillRoom.endMin);
    }
  }, [prefillRoom, canBookTqb, canBookClub, canBookMakeup]);

  const roomsLookupQuery = useQuery({
    queryKey: ['rooms-lookup-all'],
    enabled: canBookTqb || canBookClub,
    queryFn: () => api.getRoomAvailability({ date: getDefaultHustDate(), start_min: 405, end_min: 500 }),
    staleTime: 5 * 60 * 1000,
  });

  const roomByCode = useMemo(() => {
    const map = new Map<string, { id: string; kind: string; is_bookable: boolean }>();
    for (const r of roomsLookupQuery.data?.rooms ?? []) {
      map.set(r.code.toUpperCase(), { id: r.id, kind: r.kind, is_bookable: r.is_bookable });
    }
    return map;
  }, [roomsLookupQuery.data]);

  const clubsQuery = useQuery({
    queryKey: ['clubs'],
    enabled: canBookClub,
    queryFn: () => api.getClubs(),
    staleTime: 10 * 60 * 1000,
  });

  const bookingsQuery = useQuery({
    queryKey: ['bookings'],
    queryFn: () => api.getBookings(),
  });

  const clubs = useMemo(() => {
    const all = unwrapList<StudentClub>(clubsQuery.data, 'clubs');
    if (authorizedClubIds.length === 0) return all;
    const allowedSet = new Set(authorizedClubIds);
    const filtered = all.filter((c) => allowedSet.has(c.id));
    return filtered.length > 0 ? filtered : all;
  }, [clubsQuery.data, authorizedClubIds]);

  const allBookings = useMemo(
    () => unwrapList<BookingRecord>(bookingsQuery.data, 'bookings'),
    [bookingsQuery.data]
  );

  const user = session.user;

  const myBookings = useMemo(
    () => allBookings.filter((b) => b.requester_id === user.id),
    [allBookings, user.id]
  );

  const queueBookings = useMemo(
    () =>
      allBookings.filter(
        (b) =>
          b.status === 'pending_endorsement' ||
          b.status === 'pending_approval' ||
          b.can_endorse ||
          b.can_approve
      ),
    [allBookings]
  );

  const parsedStudentIds = useMemo(
    () =>
      tqbMssvs
        .split(/[\s,;]+/)
        .map((s) => s.trim())
        .filter(Boolean),
    [tqbMssvs]
  );

  const myTqbCount = useMemo(
    () =>
      myBookings.filter(
        (b) => b.purpose === 'tqb_group_study' && b.status !== 'cancelled' && b.status !== 'rejected'
      ).length,
    [myBookings]
  );

  const refreshBookings = () => {
    void queryClient.invalidateQueries({ queryKey: ['bookings'] });
    void queryClient.invalidateQueries({ queryKey: ['availability'] });
    void queryClient.invalidateQueries({ queryKey: ['security-roster'] });
  };

  const createBookingMutation = useMutation({
    mutationFn: api.createBooking,
    onSuccess: (created) => {
      refreshBookings();
      if (created.purpose === 'tqb_group_study') {
        setTqbTitle('');
        setTqbMssvs('');
      } else if (created.purpose === 'club_event') {
        setClubTitle('');
        setClubRoomCode('');
        setClubRoomIdOverride(undefined);
      } else if (created.purpose === 'makeup_class') {
        setMakeupSection('');
      }
      const st = formatBookingStatus(created.status, locale).label;
      pushToast(
        'success',
        locale === 'vi'
          ? `Đã tạo đơn ${created.request_code ?? ''} (${created.room_code})`
          : `Booking created ${created.request_code ?? ''} (${created.room_code})`,
        locale === 'vi' ? `Trạng thái: ${st}` : `Status: ${st}`
      );
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể gửi đơn mượn phòng' : 'Could not create booking',
        localizeApiError(err, locale)
      );
    },
  });

  const endorseMutation = useMutation({
    mutationFn: (id: string) =>
      api.endorseBooking(
        id,
        locale === 'vi' ? 'Xác nhận hoạt động hợp lệ' : 'Endorsed valid club activity'
      ),
    onSuccess: () => {
      refreshBookings();
      pushToast(
        'success',
        locale === 'vi' ? 'Đã xác nhận đơn CLB' : 'Club booking endorsed',
        locale === 'vi' ? 'Đơn đã chuyển sang bước duyệt cấp phòng.' : 'Forwarded for room approval.'
      );
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể xác nhận đơn' : 'Could not endorse booking',
        localizeApiError(err, locale)
      );
    },
  });

  const approveMutation = useMutation({
    mutationFn: (id: string) =>
      api.approveBooking(id, locale === 'vi' ? 'Phê duyệt cấp phòng' : 'Approved room booking'),
    onSuccess: () => {
      refreshBookings();
      pushToast(
        'success',
        locale === 'vi' ? 'Đã duyệt mượn phòng' : 'Booking approved',
        locale === 'vi'
          ? 'Lịch phòng đã được cập nhật sang Lịch trực bảo vệ.'
          : 'Room schedule synced to Campus Security Schedule.'
      );
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể duyệt đơn' : 'Could not approve booking',
        localizeApiError(err, locale)
      );
    },
  });

  const rejectMutation = useMutation({
    mutationFn: (id: string) =>
      api.rejectBooking(
        id,
        locale === 'vi'
          ? 'Trùng lịch hoặc chưa đủ điều kiện phòng'
          : 'Schedule conflict or unmet room requirements'
      ),
    onSuccess: () => {
      refreshBookings();
      pushToast('info', locale === 'vi' ? 'Đã từ chối đơn mượn phòng' : 'Booking rejected');
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể từ chối đơn' : 'Could not reject booking',
        localizeApiError(err, locale)
      );
    },
  });

  const checkinMutation = useMutation({
    mutationFn: ({ id, qr }: { id: string; qr?: string | null }) => api.checkinBooking(id, qr),
    onSuccess: (b) => {
      refreshBookings();
      pushToast(
        'success',
        locale === 'vi' ? `Đã nhận phòng ${b.room_code}` : `Checked in to ${b.room_code}`
      );
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể nhận phòng' : 'Check-in failed',
        localizeApiError(err, locale)
      );
    },
  });

  const recommendMutation = useMutation({
    mutationFn: () => {
      const reqEq: string[] = [];
      const prefEq: string[] = [];
      if (reqProjector) reqEq.push('projector');
      if (reqAc) prefEq.push('ac');
      return api.recommendRooms({
        anchor_building_code: makeupOrigin,
        purpose: 'makeup_class',
        date: makeupDate,
        start_min: makeupStart,
        end_min: makeupEnd,
        attendees: makeupCap,
        required_equipment: reqEq,
        preferred_equipment: prefEq,
        preset: 'makeup_class',
        limit: 8,
      });
    },
    onSuccess: (res) => {
      setRecommendations(res.ranked ?? []);
      if ((res.ranked ?? []).length === 0) {
        pushToast(
          'warning',
          locale === 'vi'
            ? 'Không có phòng trống đáp ứng đủ tiêu chí.'
            : 'No available rooms match your criteria.'
        );
      }
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không tìm được phòng trống' : 'Could not find available rooms',
        localizeApiError(err, locale)
      );
    },
  });

  const submitTqbBooking = () => {
    const room = roomByCode.get(tqbRoomCode.toUpperCase());
    if (!room) {
      pushToast(
        'error',
        locale === 'vi'
          ? `Không tìm thấy phòng ${tqbRoomCode}. Vui lòng chọn phòng trong P.501–508.`
          : `Room ${tqbRoomCode} not found. Please select P.501–508.`
      );
      return;
    }
    createBookingMutation.mutate({
      room_id: room.id,
      purpose: 'tqb_group_study',
      title: tqbTitle.trim(),
      start_at: hanoiDateMinToIsoUtc(tqbDate, tqbStart),
      end_at: hanoiDateMinToIsoUtc(tqbDate, tqbEnd),
      attendee_count: parsedStudentIds.length,
      member_mssvs: parsedStudentIds,
    });
  };

  const submitClubBooking = () => {
    const code = clubRoomCode.trim().toUpperCase();
    const matched = roomByCode.get(code);
    if (matched && (matched.kind === 'lab' || matched.is_bookable === false)) {
      pushToast(
        'error',
        locale === 'vi'
          ? 'Phòng thí nghiệm không cho phép đăng ký mượn.'
          : 'Laboratories cannot be booked.'
      );
      return;
    }
    const roomId = clubRoomIdOverride ?? matched?.id;
    if (!roomId) {
      pushToast(
        'error',
        locale === 'vi'
          ? `Không tìm thấy phòng "${code}". Vui lòng nhập mã hợp lệ như C2, D5-201 hoặc C7-205.`
          : `Room "${code}" not found. Enter a valid code such as C2, D5-201, or C7-205.`
      );
      return;
    }
    createBookingMutation.mutate({
      room_id: roomId,
      purpose: 'club_event',
      title: clubTitle.trim(),
      start_at: hanoiDateMinToIsoUtc(clubDate, clubStart),
      end_at: hanoiDateMinToIsoUtc(clubDate, clubEnd),
      attendee_count: clubAttendees,
      club_id: clubId || null,
      member_mssvs: [],
    });
  };

  const clubSteps =
    locale === 'vi'
      ? ['1. CLB gửi', '2. Đoàn / Hội', '3. Duyệt phòng', '4. Bảo vệ']
      : ['1. Club', '2. Endorse', '3. Approve', '4. Security'];

  const renderBookingTable = (rows: BookingRecord[], emptyText: string) => (
    <div
      tabIndex={0}
      role="region"
      aria-label={locale === 'vi' ? 'Bảng đơn mượn phòng' : 'Room booking requests'}
      className="bk-table-wrap bk-table-scroll"
    >
      <table className="bk-table bk-table-responsive">
        <thead>
          <tr>
            <th>{locale === 'vi' ? 'Phòng / Mã đơn' : 'Room / Code'}</th>
            <th>{locale === 'vi' ? 'Nội dung' : 'Details'}</th>
            <th>{locale === 'vi' ? 'Thời gian' : 'Time'}</th>
            <th>{locale === 'vi' ? 'Trạng thái' : 'Status'}</th>
            <th>{locale === 'vi' ? 'Thao tác' : 'Actions'}</th>
          </tr>
        </thead>
        <tbody>
          {bookingsQuery.isLoading ? (
            <tr>
              <td colSpan={5} className="text-center py-8" style={{ color: 'var(--text-muted)' }}>
                {locale === 'vi' ? 'Đang tải danh sách đơn mượn phòng…' : 'Loading booking requests…'}
              </td>
            </tr>
          ) : rows.length === 0 ? (
            <tr>
              <td colSpan={5} className="text-center py-8" style={{ color: 'var(--text-muted)' }}>
                {emptyText}
              </td>
            </tr>
          ) : (
            rows.map((b) => {
              const st = formatBookingStatus(b.status, locale);
              const isSelfRequester = b.requester_id === user.id;
              const allowEndorse = Boolean(b.can_endorse) && b.status === 'pending_endorsement';
              const allowApprove = Boolean(b.can_approve) && b.status === 'pending_approval';
              const allowCheckin =
                b.purpose === 'tqb_group_study' && b.status === 'approved' && Boolean(b.can_checkin);
              const allowReject =
                (allowEndorse || allowApprove) &&
                (b.status === 'pending_endorsement' || b.status === 'pending_approval');
              const hasAnyAction = allowCheckin || allowEndorse || allowApprove || allowReject;
              const step =
                b.status === 'pending_endorsement'
                  ? 1
                  : b.status === 'pending_approval'
                    ? 2
                    : b.status === 'approved' || b.status === 'checked_in'
                      ? 4
                      : 0;

              return (
                <tr key={b.id}>
                  <th scope="row" className="bk-num whitespace-nowrap">
                    <div>{b.room_code}</div>
                    {b.request_code ? (
                      <div className="bk-mono text-[11.5px] font-normal" style={{ color: 'var(--text-muted)' }}>
                        {b.request_code}
                      </div>
                    ) : null}
                  </th>
                  <td data-label={locale === 'vi' ? 'Nội dung' : 'Details'}>
                    <div className="font-medium">
                      {localizeRecordText(b.title, locale, b.request_code, 'title')}
                    </div>
                    <div className="text-[12px]" style={{ color: 'var(--text-muted)' }}>
                      {b.requester_name}
                      {b.club_name_vi
                        ? ` · ${formatClubDisplayName({ name_vi: b.club_name_vi, name_en: b.club_name_en }, locale)}`
                        : ''}
                      {b.member_mssvs?.length
                        ? locale === 'vi'
                          ? ` · ${b.member_mssvs.length} thành viên`
                          : ` · ${b.member_mssvs.length} members`
                        : ''}
                    </div>
                    {b.purpose === 'club_event' ? (
                      <div className="flex flex-wrap items-center gap-1 mt-1.5 text-[11.5px]">
                        {clubSteps.map((lbl, idx) => (
                          <span
                            key={lbl}
                            className="px-1.5 py-0.5 rounded-[4px]"
                            style={{
                              background: step >= idx + 1 ? 'var(--status-free-bg)' : 'var(--bg-surface-soft)',
                              color: step >= idx + 1 ? 'var(--status-free-ink)' : 'var(--text-muted)',
                              border: '1px solid var(--border-hair)',
                            }}
                          >
                            {lbl}
                          </span>
                        ))}
                      </div>
                    ) : null}
                    {b.purpose === 'tqb_group_study' && b.status === 'approved' ? (
                      <div className="text-[12px] mt-1" style={{ color: 'var(--status-warn-ink)' }}>
                        {locale === 'vi'
                          ? `Nhận phòng tại cửa ${b.room_code} trong 15 phút đầu.`
                          : `Check in at ${b.room_code} within 15 minutes of start time.`}
                      </div>
                    ) : null}
                  </td>
                  <td
                    data-label={locale === 'vi' ? 'Thời gian' : 'Time'}
                    className="bk-num whitespace-nowrap text-[12.5px]"
                  >
                    {formatIsoHanoiRange(b.start_at, b.end_at)}
                  </td>
                  <td data-label={locale === 'vi' ? 'Trạng thái' : 'Status'}>
                    <StatusText tone={st.tone}>{st.label}</StatusText>
                  </td>
                  <td data-label={locale === 'vi' ? 'Thao tác' : 'Actions'}>
                    <div className="flex flex-wrap items-center gap-1.5">
                      {allowCheckin ? (
                        <button
                          type="button"
                          disabled={checkinMutation.isPending}
                          onClick={() => checkinMutation.mutate({ id: b.id, qr: b.checkin_qr_token })}
                          className="bk-btn bk-btn-outline-crimson bk-btn-sm"
                        >
                          {locale === 'vi' ? 'Nhận phòng' : 'Check in'}
                        </button>
                      ) : null}

                      {allowEndorse ? (
                        <button
                          type="button"
                          disabled={endorseMutation.isPending || isSelfRequester}
                          onClick={() => endorseMutation.mutate(b.id)}
                          className="bk-btn bk-btn-outline-crimson bk-btn-sm"
                        >
                          {locale === 'vi' ? 'Xác nhận' : 'Endorse'}
                        </button>
                      ) : null}

                      {allowApprove ? (
                        <button
                          type="button"
                          disabled={approveMutation.isPending || isSelfRequester}
                          onClick={() => approveMutation.mutate(b.id)}
                          className="bk-btn bk-btn-outline-crimson bk-btn-sm"
                        >
                          {locale === 'vi' ? 'Duyệt' : 'Approve'}
                        </button>
                      ) : null}

                      {allowReject ? (
                        <button
                          type="button"
                          disabled={rejectMutation.isPending}
                          onClick={() => rejectMutation.mutate(b.id)}
                          className="bk-link bk-link-crimson text-[12.5px]"
                        >
                          {locale === 'vi' ? 'Từ chối' : 'Reject'}
                        </button>
                      ) : null}

                      {!hasAnyAction ? <span style={{ color: 'var(--text-muted)' }}>—</span> : null}
                    </div>
                  </td>
                </tr>
              );
            })
          )}
        </tbody>
      </table>
    </div>
  );

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h1 className="text-[22px] font-semibold">
          {locale === 'vi' ? 'Đăng ký mượn phòng' : 'Room Booking'}
        </h1>
        <button
          type="button"
          onClick={refreshBookings}
          className="fami-page-btn"
          aria-label={locale === 'vi' ? 'Làm mới danh sách' : 'Refresh list'}
          title={locale === 'vi' ? 'Làm mới' : 'Refresh'}
        >
          <RefreshCw className={`w-3.5 h-3.5 ${bookingsQuery.isFetching ? 'animate-spin' : ''}`} />
        </button>
      </div>

      {/* Strictly Capability-Gated Sub-Tabs */}
      {availableTabs.length > 0 ? (
        <div
          role="tablist"
          aria-label={locale === 'vi' ? 'Mục mượn phòng' : 'Booking sections'}
          className="bk-card-tabs"
        >
          {availableTabs.map((tab) => (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={activeTab === tab.id}
              onClick={() => setActiveTab(tab.id)}
              className="bk-card-tab"
            >
              {tab.label}
              {tab.id === 'queue' && queueBookings.length > 0 ? ` (${queueBookings.length})` : ''}
              {tab.id === 'mine' && myBookings.length > 0 ? ` (${myBookings.length})` : ''}
            </button>
          ))}
        </div>
      ) : null}

      {/* Full-width Queue or My Requests view */}
      {activeTab === 'queue' ? (
        <section className="space-y-2.5">
          <div className="text-[13px]" style={{ color: 'var(--text-muted)' }}>
            {locale === 'vi'
              ? `Đơn chờ xử lý (${queueBookings.length}) · Tổng cộng ${allBookings.length} đơn`
              : `Pending queue (${queueBookings.length}) · ${allBookings.length} total requests`}
          </div>
          {renderBookingTable(
            allBookings,
            locale === 'vi' ? 'Hiện không có đơn mượn phòng nào trong hàng đợi.' : 'No booking requests in the queue.'
          )}
        </section>
      ) : activeTab === 'mine' ? (
        <section className="space-y-2.5">
          {renderBookingTable(
            myBookings,
            locale === 'vi' ? 'Bạn chưa gửi đơn mượn phòng nào.' : 'You have not submitted any booking requests yet.'
          )}
        </section>
      ) : (
        <div className="grid grid-cols-1 xl:grid-cols-12 gap-4 items-start">
          <section className="xl:col-span-5 bk-panel p-4 space-y-3.5">
            {activeTab === 'tqb' && canBookTqb ? (
              <>
                <div className="flex items-center justify-between gap-2">
                  <h2 className="text-[15.5px] font-semibold">
                    {locale === 'vi'
                      ? 'Phòng học nhóm TQB (P.501–P.508)'
                      : 'Ta Quang Buu Library Study Rooms (P.501–P.508)'}
                  </h2>
                  <Badge tone="gold" className="bk-num shrink-0">
                    {locale === 'vi'
                      ? `${Math.min(myTqbCount, 3)}/3 lượt tuần`
                      : `${Math.min(myTqbCount, 3)}/3 weekly`}
                  </Badge>
                </div>

                <label className="block">
                  <span className="block text-[12.5px] font-semibold mb-1">
                    {locale === 'vi' ? 'Phòng tầng 5' : 'Floor 5 room'}
                  </span>
                  <select
                    value={tqbRoomCode}
                    onChange={(e) => setTqbRoomCode(e.target.value)}
                    className="bk-select bk-num"
                  >
                    {TQB_ROOMS.map((rc) => (
                      <option key={rc} value={rc}>{rc}</option>
                    ))}
                  </select>
                </label>

                <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                  <label className="block">
                    <span className="block text-[12.5px] font-semibold mb-1">
                      {locale === 'vi' ? 'Ngày' : 'Date'}
                    </span>
                    <ViDatePicker
                      value={tqbDate}
                      onChange={setTqbDate}
                      locale={locale}
                      ariaLabel={locale === 'vi' ? 'Ngày mượn phòng TQB' : 'TQB booking date'}
                      className="w-full"
                    />
                  </label>
                  <label className="block">
                    <span className="block text-[12.5px] font-semibold mb-1">
                      {locale === 'vi' ? 'Bắt đầu' : 'Start'}
                    </span>
                    <TimeSelect24h
                      value={tqbStart}
                      onChange={(v) => {
                        setTqbStart(v);
                        if (tqbEnd <= v) setTqbEnd(Math.min(1290, v + 60));
                      }}
                      locale={locale}
                      ariaLabel={locale === 'vi' ? 'Giờ bắt đầu' : 'Start time'}
                    />
                  </label>
                  <label className="block">
                    <span className="block text-[12.5px] font-semibold mb-1">
                      {locale === 'vi' ? 'Kết thúc' : 'End'}
                    </span>
                    <TimeSelect24h
                      value={tqbEnd}
                      onChange={setTqbEnd}
                      minMinutes={tqbStart + 15}
                      locale={locale}
                      ariaLabel={locale === 'vi' ? 'Giờ kết thúc' : 'End time'}
                    />
                  </label>
                </div>

                <label className="block">
                  <span className="block text-[12.5px] font-semibold mb-1">
                    {locale === 'vi' ? 'Nội dung học nhóm *' : 'Study topic *'}
                  </span>
                  <input
                    type="text"
                    value={tqbTitle}
                    onChange={(e) => setTqbTitle(e.target.value)}
                    placeholder={
                      locale === 'vi'
                        ? 'VD: Thảo luận bài tập nhóm…'
                        : 'e.g. Group project discussion…'
                    }
                    className="bk-input"
                  />
                </label>

                <label className="block">
                  <div className="flex items-center justify-between mb-1">
                    <span className="text-[12.5px] font-semibold">
                      {locale === 'vi' ? 'MSSV thành viên (3–8 SV) *' : 'Student IDs (3–8 members) *'}
                    </span>
                    <span
                      className="text-[12px] font-medium bk-num"
                      style={{
                        color:
                          parsedStudentIds.length >= 3 && parsedStudentIds.length <= 8
                            ? 'var(--status-free-ink)'
                            : 'var(--text-muted)',
                      }}
                    >
                      {parsedStudentIds.length} {locale === 'vi' ? 'MSSV' : 'IDs'}
                    </span>
                  </div>
                  <textarea
                    value={tqbMssvs}
                    onChange={(e) => setTqbMssvs(e.target.value)}
                    placeholder={
                      locale === 'vi'
                        ? 'Nhập 3–8 MSSV, cách nhau bằng dấu phẩy…'
                        : 'Enter 3–8 student IDs separated by commas…'
                    }
                    className="bk-textarea bk-num"
                    style={{ minHeight: '64px' }}
                  />
                </label>

                <button
                  type="button"
                  disabled={
                    createBookingMutation.isPending ||
                    tqbTitle.trim().length < 3 ||
                    parsedStudentIds.length < 3 ||
                    parsedStudentIds.length > 8
                  }
                  onClick={submitTqbBooking}
                  className="bk-btn bk-btn-primary w-full"
                >
                  {locale === 'vi' ? `Đăng ký phòng ${tqbRoomCode}` : `Book ${tqbRoomCode}`}
                </button>
              </>
            ) : activeTab === 'club' && canBookClub ? (
              <>
                <h2 className="text-[15.5px] font-semibold">
                  {locale === 'vi' ? 'Đăng ký phòng cho CLB / Sự kiện' : 'Club & Event Room Booking'}
                </h2>

                <label className="block">
                  <span className="block text-[12.5px] font-semibold mb-1">
                    {locale === 'vi' ? 'Câu lạc bộ *' : 'Student club *'}
                  </span>
                  <select value={clubId} onChange={(e) => setClubId(e.target.value)} className="bk-select">
                    <option value="">{locale === 'vi' ? 'Chọn câu lạc bộ' : 'Select a club'}</option>
                    {clubs.map((c) => (
                      <option key={c.id} value={c.id}>
                        {formatClubDisplayName(c, locale)}
                      </option>
                    ))}
                  </select>
                </label>

                <div className="grid grid-cols-2 gap-2">
                  <label className="block">
                    <span className="block text-[12.5px] font-semibold mb-1">
                      {locale === 'vi' ? 'Mã phòng / Hội trường *' : 'Room / Hall *'}
                    </span>
                    <input
                      type="text"
                      value={clubRoomCode}
                      onChange={(e) => {
                        setClubRoomCode(e.target.value);
                        setClubRoomIdOverride(undefined);
                      }}
                      placeholder={locale === 'vi' ? 'VD: C2, D5-201, C7-205' : 'e.g. C2, D5-201, C7-205'}
                      className="bk-input bk-num"
                    />
                  </label>
                  <label className="block">
                    <span className="block text-[12.5px] font-semibold mb-1">
                      {locale === 'vi' ? 'Số người tham dự' : 'Expected attendees'}
                    </span>
                    <input
                      type="number"
                      min={10}
                      max={1000}
                      value={clubAttendees}
                      onChange={(e) => setClubAttendees(Number(e.target.value))}
                      className="bk-input bk-num"
                    />
                  </label>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                  <label className="block">
                    <span className="block text-[12.5px] font-semibold mb-1">
                      {locale === 'vi' ? 'Ngày' : 'Date'}
                    </span>
                    <ViDatePicker
                      value={clubDate}
                      onChange={setClubDate}
                      locale={locale}
                      ariaLabel={locale === 'vi' ? 'Ngày sự kiện' : 'Event date'}
                      className="w-full"
                    />
                  </label>
                  <label className="block">
                    <span className="block text-[12.5px] font-semibold mb-1">
                      {locale === 'vi' ? 'Bắt đầu' : 'Start'}
                    </span>
                    <TimeSelect24h
                      value={clubStart}
                      onChange={(v) => {
                        setClubStart(v);
                        if (clubEnd <= v) setClubEnd(Math.min(1290, v + 60));
                      }}
                      locale={locale}
                    />
                  </label>
                  <label className="block">
                    <span className="block text-[12.5px] font-semibold mb-1">
                      {locale === 'vi' ? 'Kết thúc' : 'End'}
                    </span>
                    <TimeSelect24h value={clubEnd} onChange={setClubEnd} minMinutes={clubStart + 15} locale={locale} />
                  </label>
                </div>

                <label className="block">
                  <span className="block text-[12.5px] font-semibold mb-1">
                    {locale === 'vi' ? 'Tên sự kiện *' : 'Event title *'}
                  </span>
                  <input
                    type="text"
                    value={clubTitle}
                    onChange={(e) => setClubTitle(e.target.value)}
                    placeholder={
                      locale === 'vi'
                        ? 'VD: Sinh hoạt chuyên đề CLB…'
                        : 'e.g. Club workshop…'
                    }
                    className="bk-input"
                  />
                </label>

                <button
                  type="button"
                  disabled={
                    createBookingMutation.isPending ||
                    !clubRoomCode.trim() ||
                    clubTitle.trim().length < 3 ||
                    !clubId
                  }
                  onClick={submitClubBooking}
                  className="bk-btn bk-btn-primary w-full"
                >
                  {locale === 'vi' ? 'Gửi đơn mượn phòng' : 'Submit request'}
                </button>
              </>
            ) : activeTab === 'makeup' && canBookMakeup ? (
              <>
                <h2 className="text-[15.5px] font-semibold">
                  {locale === 'vi' ? 'Tìm phòng học bù' : 'Find make-up room'}
                </h2>

                <div className="grid grid-cols-2 gap-2">
                  <label className="block">
                    <span className="block text-[12.5px] font-semibold mb-1">
                      {locale === 'vi' ? 'Mã lớp / Học phần *' : 'Section / Course *'}
                    </span>
                    <input
                      type="text"
                      value={makeupSection}
                      onChange={(e) => setMakeupSection(e.target.value)}
                      placeholder={locale === 'vi' ? 'VD: 161234 (IT3080)' : 'e.g. 161234 (IT3080)'}
                      className="bk-input bk-num"
                    />
                  </label>
                  <label className="block">
                    <span className="block text-[12.5px] font-semibold mb-1">
                      {locale === 'vi' ? 'Tòa hiện tại' : 'Origin building'}
                    </span>
                    <select
                      value={makeupOrigin}
                      onChange={(e) => setMakeupOrigin(e.target.value)}
                      className="bk-select bk-num"
                    >
                      {['C7', 'B1', 'D3', 'D3-5', 'D5', 'D6', 'D7', 'D8', 'D9', 'TC', 'C1', 'C9', 'C10'].map((b) => (
                        <option key={b} value={b}>{b}</option>
                      ))}
                    </select>
                  </label>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                  <label className="block">
                    <span className="block text-[12.5px] font-semibold mb-1">
                      {locale === 'vi' ? 'Ngày' : 'Date'}
                    </span>
                    <ViDatePicker
                      value={makeupDate}
                      onChange={setMakeupDate}
                      locale={locale}
                      ariaLabel={locale === 'vi' ? 'Ngày học bù' : 'Make-up date'}
                      className="w-full"
                    />
                  </label>
                  <label className="block">
                    <span className="block text-[12.5px] font-semibold mb-1">
                      {locale === 'vi' ? 'Từ' : 'From'}
                    </span>
                    <TimeSelect24h
                      value={makeupStart}
                      onChange={(v) => {
                        setMakeupStart(v);
                        if (makeupEnd <= v) setMakeupEnd(Math.min(1290, v + 60));
                      }}
                      locale={locale}
                    />
                  </label>
                  <label className="block">
                    <span className="block text-[12.5px] font-semibold mb-1">
                      {locale === 'vi' ? 'Đến' : 'To'}
                    </span>
                    <TimeSelect24h
                      value={makeupEnd}
                      onChange={setMakeupEnd}
                      minMinutes={makeupStart + 15}
                      locale={locale}
                    />
                  </label>
                </div>

                <div className="flex flex-wrap items-center gap-3">
                  <label className="flex items-center gap-1.5 text-[12.5px] font-medium">
                    {locale === 'vi' ? 'Sĩ số:' : 'Seats:'}
                    <input
                      type="number"
                      min={10}
                      max={400}
                      value={makeupCap}
                      onChange={(e) => setMakeupCap(Number(e.target.value))}
                      className="bk-input bk-num"
                      style={{ width: '78px', minHeight: '30px' }}
                    />
                  </label>
                  <label className="inline-flex items-center gap-1.5 text-[12.5px] cursor-pointer">
                    <input type="checkbox" checked={reqProjector} onChange={(e) => setReqProjector(e.target.checked)} />
                    {locale === 'vi' ? 'Máy chiếu' : 'Projector'}
                  </label>
                  <label className="inline-flex items-center gap-1.5 text-[12.5px] cursor-pointer">
                    <input type="checkbox" checked={reqAc} onChange={(e) => setReqAc(e.target.checked)} />
                    {locale === 'vi' ? 'Điều hòa' : 'AC'}
                  </label>
                </div>

                <button
                  type="button"
                  disabled={recommendMutation.isPending}
                  onClick={() => recommendMutation.mutate()}
                  className="bk-btn bk-btn-primary w-full"
                >
                  {recommendMutation.isPending
                    ? locale === 'vi'
                      ? 'Đang tìm phòng…'
                      : 'Searching…'
                    : locale === 'vi'
                      ? 'Tìm phòng trống'
                      : 'Find available rooms'}
                </button>

                {recommendations.length > 0 ? (
                  <div className="space-y-2 pt-3" style={{ borderTop: '1px solid var(--border-hair)' }}>
                    <div className="text-[12.5px] font-semibold" style={{ color: 'var(--text-muted)' }}>
                      {locale === 'vi'
                        ? `Phòng trống gần tòa ${makeupOrigin} (${recommendations.length})`
                        : `Available rooms near ${makeupOrigin} (${recommendations.length})`}
                    </div>
                    <div className="divide-y rounded-[6px]" style={{ border: '1px solid var(--border-subtle)' }}>
                      {recommendations.map((rec, idx) => (
                        <div
                          key={rec.room_id}
                          className="p-2.5 flex items-center justify-between gap-2"
                          style={{ background: idx === 0 ? 'var(--status-free-bg)' : 'var(--bg-surface)' }}
                        >
                          <div className="min-w-0">
                            <div className="font-semibold text-[13.5px] bk-num">{rec.room_code}</div>
                            <div className="text-[12px] mt-0.5 bk-num" style={{ color: 'var(--text-muted)' }}>
                              {locale === 'vi'
                                ? `${rec.effective_capacity} chỗ · Tầng ${rec.floor} · ${formatWalkDistance(rec, makeupOrigin, locale)}`
                                : `${rec.effective_capacity} seats · Floor ${rec.floor} · ${formatWalkDistance(rec, makeupOrigin, locale)}`}
                            </div>
                          </div>
                          <button
                            type="button"
                            disabled={createBookingMutation.isPending || makeupSection.trim().length < 2}
                            onClick={() =>
                              createBookingMutation.mutate({
                                room_id: rec.room_id,
                                purpose: 'makeup_class',
                                title:
                                  locale === 'vi'
                                    ? `Học bù ${makeupSection.trim()}`
                                    : `Make-up class ${makeupSection.trim()}`,
                                section_code: makeupSection.trim(),
                                start_at: hanoiDateMinToIsoUtc(makeupDate, makeupStart),
                                end_at: hanoiDateMinToIsoUtc(makeupDate, makeupEnd),
                                attendee_count: makeupCap,
                                member_mssvs: [],
                              })
                            }
                            className="bk-btn bk-btn-outline-crimson bk-btn-sm shrink-0"
                          >
                            {locale === 'vi' ? 'Chọn phòng' : 'Select'}
                          </button>
                        </div>
                      ))}
                    </div>
                  </div>
                ) : null}
              </>
            ) : null}
          </section>

          <section className="xl:col-span-7 space-y-2.5">
            <h2 className="text-[15.5px] font-semibold">
              {locale === 'vi'
                ? `Yêu cầu của tôi (${myBookings.length})`
                : `My requests (${myBookings.length})`}
            </h2>
            {renderBookingTable(
              myBookings,
              locale === 'vi' ? 'Chưa có đơn mượn phòng nào.' : 'No booking requests yet.'
            )}
          </section>
        </div>
      )}
    </div>
  );
}
