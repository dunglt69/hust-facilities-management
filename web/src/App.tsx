import { useCallback, useEffect, useMemo, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { api, type AuthSession } from '@/lib/api';
import { getDefaultHustDate } from '@/lib/hust';
import {
  isWorkspaceId,
  t,
  WORKSPACE_BREADCRUMBS,
  type Locale,
  type WorkspaceId,
} from '@/lib/i18n';
import { useRealtimeEvents } from '@/lib/realtime';
import { LandingPage } from '@/components/LandingPage';
import { LoginModal } from '@/components/LoginModal';
import { ShellHeader } from '@/components/ShellHeader';
import { ShellFooter } from '@/components/ShellFooter';
import { QuickIncidentModal } from '@/components/QuickIncidentModal';
import { RoomScheduleDrawer } from '@/components/RoomScheduleDrawer';
import { useToast } from '@/components/ui/ToastProvider';
import { EmptyRoomsWorkspace } from '@/workspaces/EmptyRoomsWorkspace';
import { CampusMapWorkspace } from '@/workspaces/CampusMapWorkspace';
import { BookingsWorkspace } from '@/workspaces/BookingsWorkspace';
import { LabsWorkspace } from '@/workspaces/LabsWorkspace';
import { IncidentsWorkspace } from '@/workspaces/IncidentsWorkspace';
import { SecurityWorkspace } from '@/workspaces/SecurityWorkspace';
import { AdminWorkspace } from '@/workspaces/AdminWorkspace';

const LANG_STORAGE_KEY = 'oufm_lang';

function readStoredLocale(): Locale {
  try {
    const val = window.localStorage.getItem(LANG_STORAGE_KEY);
    if (val === 'en' || val === 'vi') return val;
  } catch {
    // Storage unavailable
  }
  return 'vi';
}

export function App() {
  const queryClient = useQueryClient();
  const { pushToast } = useToast();

  const [locale, setLocaleState] = useState<Locale>(readStoredLocale);
  const [activeWorkspace, setActiveWorkspace] = useState<WorkspaceId>('rooms');
  const [loginModalOpen, setLoginModalOpen] = useState(false);

  const [incidentModalState, setIncidentModalState] = useState<{
    open: boolean;
    roomCode?: string;
    qrToken?: string;
  }>({ open: false });
  const [scheduleDrawerState, setScheduleDrawerState] = useState<{
    roomCode: string | null;
    date: string;
  }>({
    roomCode: null,
    date: getDefaultHustDate(),
  });
  const [mapFocusBuilding, setMapFocusBuilding] = useState<string | null>(null);
  const [bookingPrefillRoom, setBookingPrefillRoom] = useState<{
    roomCode: string;
    roomId?: string;
    date?: string;
    startMin?: number;
    endMin?: number;
  } | null>(null);

  const setLocale = useCallback((next: Locale) => {
    setLocaleState(next);
    try {
      window.localStorage.setItem(LANG_STORAGE_KEY, next);
    } catch {
      // Storage unavailable
    }
  }, []);

  useEffect(() => {
    document.documentElement.lang = locale;
    document.title =
      locale === 'vi'
        ? 'Hệ thống Quản lý Cơ sở Vật chất — Đại học Bách khoa Hà Nội'
        : 'Online University Facilities Management — Hanoi University of Science and Technology';
  }, [locale]);

  // Boot queries: strictly zero auto-login. `/auth/me` returns 200 { authenticated: false } when logged out.
  const meQuery = useQuery<AuthSession | null>({
    queryKey: ['auth-me'],
    retry: false,
    queryFn: () => api.getMe(),
  });

  const activeTermQuery = useQuery({
    queryKey: ['active-term'],
    queryFn: () => api.getActiveTerm(),
    staleTime: 5 * 60 * 1000,
  });

  const session = meQuery.data?.authenticated ? meQuery.data : null;

  const allowedWorkspaces = useMemo<WorkspaceId[]>(() => {
    if (!session) return [];
    const list = (session.capabilities?.allowed_workspaces ?? []).filter(isWorkspaceId);
    return list.length > 0 ? list : ['rooms'];
  }, [session]);

  // Keep active workspace strictly inside server-authoritative `allowed_workspaces`
  useEffect(() => {
    if (session && allowedWorkspaces.length > 0 && !allowedWorkspaces.includes(activeWorkspace)) {
      setActiveWorkspace(allowedWorkspaces[0]!);
    }
  }, [session, allowedWorkspaces, activeWorkspace]);

  // Connect SSE only while authenticated; disconnect immediately on logout
  useRealtimeEvents(Boolean(session?.authenticated), session?.user.id);

  // Support direct QR deep-link (?qr_room=C7-204&sig=...) once signed in
  useEffect(() => {
    if (!session) return;
    const sp = new URLSearchParams(window.location.search);
    const qrRoom = sp.get('qr_room') ?? sp.get('r');
    const sig = sp.get('sig') ?? undefined;
    if (qrRoom) {
      setIncidentModalState({ open: true, roomCode: qrRoom, qrToken: sig });
    }
  }, [session]);

  const handleLoginSuccess = useCallback(
    (newSession: AuthSession) => {
      if (window.location.hash.startsWith('#landing')) {
        window.history.replaceState(null, '', window.location.pathname + window.location.search);
      }
      const nextAllowed = (newSession.capabilities?.allowed_workspaces ?? []).filter(isWorkspaceId);
      void queryClient.cancelQueries({
        predicate: (q) => q.queryKey[0] !== 'auth-me' && q.queryKey[0] !== 'active-term',
      });
      queryClient.setQueryData(['auth-me'], newSession);
      setActiveWorkspace(nextAllowed[0] ?? 'rooms');
      window.setTimeout(() => {
        void queryClient.invalidateQueries({
          predicate: (q) => q.queryKey[0] !== 'auth-me',
        });
      }, 0);
      pushToast(
        'success',
        locale === 'vi' ? 'Đăng nhập thành công' : 'Signed in',
        newSession.user.full_name
      );
    },
    [locale, pushToast, queryClient]
  );

  const logoutMutation = useMutation({
    mutationFn: () => api.logout(),
    onSettled: () => {
      void queryClient.cancelQueries();
      queryClient.setQueryData(['auth-me'], null);
      queryClient.removeQueries({
        predicate: (q) => q.queryKey[0] !== 'auth-me' && q.queryKey[0] !== 'active-term',
      });
      setIncidentModalState({ open: false });
      setScheduleDrawerState({ roomCode: null, date: getDefaultHustDate() });
      setBookingPrefillRoom(null);
      setMapFocusBuilding(null);
      pushToast('info', locale === 'vi' ? 'Đã đăng xuất' : 'Signed out');
    },
  });

  const handleBookRoom = useCallback(
    (roomCode: string, roomId?: string, date?: string, startMin?: number, endMin?: number) => {
      if (!allowedWorkspaces.includes('bookings')) return;
      setBookingPrefillRoom({ roomCode, roomId, date, startMin, endMin });
      setActiveWorkspace('bookings');
    },
    [allowedWorkspaces]
  );

  const handleViewSchedule = useCallback((roomCode: string, date?: string) => {
    setScheduleDrawerState({ roomCode, date: date ?? getDefaultHustDate() });
  }, []);

  const handleReportIncident = useCallback((roomCode?: string) => {
    setIncidentModalState({ open: true, roomCode });
  }, []);

  const handleSelectWorkspace = useCallback(
    (ws: WorkspaceId) => {
      if (!allowedWorkspaces.includes(ws)) return;
      if (ws !== 'map') setMapFocusBuilding(null);
      setActiveWorkspace(ws);
    },
    [allowedWorkspaces]
  );

  // Initial session probe
  if (meQuery.isLoading) {
    return (
      <div className="min-h-dvh w-full flex items-center justify-center bg-white">
        <div className="text-[13.5px]" style={{ color: 'var(--text-muted)' }}>
          {t('loading', locale)}
        </div>
      </div>
    );
  }

  // Logged-Out Landing Page + Real Login Modal
  if (!session) {
    return (
      <>
        <LandingPage
          locale={locale}
          onSetLocale={setLocale}
          onOpenLogin={() => setLoginModalOpen(true)}
          activeTerm={activeTermQuery.data}
        />
        <LoginModal
          open={loginModalOpen}
          onClose={() => setLoginModalOpen(false)}
          locale={locale}
          onLoginSuccess={handleLoginSuccess}
        />
      </>
    );
  }

  const currentWs: WorkspaceId = allowedWorkspaces.includes(activeWorkspace)
    ? activeWorkspace
    : allowedWorkspaces[0] ?? 'rooms';

  return (
    <div className="min-h-dvh w-full max-w-full flex flex-col">
      <a href="#main-content" className="hust-skip-link">
        {locale === 'vi' ? 'Chuyển đến nội dung chính' : 'Skip to main content'}
      </a>

      <ShellHeader
        session={session}
        activeTerm={activeTermQuery.data}
        allowedWorkspaces={allowedWorkspaces}
        activeWorkspace={currentWs}
        onSelectWorkspace={handleSelectWorkspace}
        onLogout={() => logoutMutation.mutate()}
        loggingOut={logoutMutation.isPending}
        onOpenQuickIncident={() => handleReportIncident()}
        locale={locale}
        onSetLocale={setLocale}
      />

      <main
        id="main-content"
        className="flex-1 w-full min-w-0 max-w-[1360px] mx-auto px-4 sm:px-6 pt-4 pb-10"
      >
        <nav
          aria-label={locale === 'vi' ? 'Đường dẫn' : 'Breadcrumb'}
          className="text-[13.5px] mb-3 flex items-center gap-1.5"
        >
          <button
            type="button"
            onClick={() => handleSelectWorkspace(allowedWorkspaces[0] ?? 'rooms')}
            className="bg-transparent border-0 p-0 cursor-pointer hover:underline"
            style={{ color: 'var(--text-muted)' }}
          >
            {t('home', locale)}
          </button>
          <span style={{ color: 'var(--text-muted)' }}>/</span>
          <span className="font-medium" style={{ color: 'var(--crumb-active)' }}>
            {WORKSPACE_BREADCRUMBS[currentWs][locale]}
          </span>
        </nav>

        {currentWs === 'rooms' ? (
          <EmptyRoomsWorkspace
            locale={locale}
            session={session}
            activeTerm={activeTermQuery.data}
            onBookRoom={(code, id, date, start, end) => handleBookRoom(code, id, date, start, end)}
            onViewSchedule={handleViewSchedule}
            onReportIncident={handleReportIncident}
          />
        ) : currentWs === 'map' ? (
          <CampusMapWorkspace
            locale={locale}
            session={session}
            initialBuildingCode={mapFocusBuilding}
            onBookRoom={(code, id) => handleBookRoom(code, id)}
            onViewSchedule={(code) => handleViewSchedule(code)}
            onReportIncident={handleReportIncident}
          />
        ) : currentWs === 'bookings' ? (
          <BookingsWorkspace
            locale={locale}
            session={session}
            prefillRoom={bookingPrefillRoom}
          />
        ) : currentWs === 'labs' ? (
          <LabsWorkspace locale={locale} session={session} />
        ) : currentWs === 'incidents' ? (
          <IncidentsWorkspace
            locale={locale}
            session={session}
            onOpenNewIncident={handleReportIncident}
          />
        ) : currentWs === 'security' ? (
          <SecurityWorkspace locale={locale} />
        ) : (
          <AdminWorkspace
            locale={locale}
            session={session}
            activeTerm={activeTermQuery.data}
          />
        )}
      </main>

      <ShellFooter
        locale={locale}
        allowedWorkspaces={allowedWorkspaces}
        onNavigate={handleSelectWorkspace}
      />

      <QuickIncidentModal
        locale={locale}
        open={incidentModalState.open}
        onClose={() => setIncidentModalState({ open: false })}
        initialRoomCode={incidentModalState.roomCode}
        initialQrToken={incidentModalState.qrToken}
      />

      <RoomScheduleDrawer
        locale={locale}
        session={session}
        roomCode={scheduleDrawerState.roomCode}
        date={scheduleDrawerState.date}
        onClose={() => setScheduleDrawerState((prev) => ({ ...prev, roomCode: null }))}
        onBookRoom={(code, id) => handleBookRoom(code, id, scheduleDrawerState.date)}
        onReportIncident={handleReportIncident}
      />
    </div>
  );
}
