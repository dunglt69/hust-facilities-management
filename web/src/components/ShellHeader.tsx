import { useState } from 'react';
import { ChevronDown, LogOut } from 'lucide-react';
import { ModalDialog } from './ui/ModalDialog';
import type { ActiveTermInfo, AuthSession } from '@/lib/api';
import { ROLE_MAP, type HustRoleCode } from '@/lib/hust';
import { t, WORKSPACE_LABELS, type Locale, type WorkspaceId } from '@/lib/i18n';

interface ShellHeaderProps {
  session: AuthSession;
  activeTerm?: ActiveTermInfo | null;
  allowedWorkspaces: WorkspaceId[];
  activeWorkspace: WorkspaceId;
  onSelectWorkspace: (ws: WorkspaceId) => void;
  onLogout: () => void;
  loggingOut: boolean;
  onOpenQuickIncident: () => void;
  locale: Locale;
  onSetLocale: (next: Locale) => void;
}

export function ShellHeader({
  session,
  activeTerm,
  allowedWorkspaces,
  activeWorkspace,
  onSelectWorkspace,
  onLogout,
  loggingOut,
  onOpenQuickIncident,
  locale,
  onSetLocale,
}: ShellHeaderProps) {
  const [accountDialogOpen, setAccountDialogOpen] = useState(false);

  const user = session.user;
  const activeRole: HustRoleCode =
    user.primary_role ?? session.role_assignments?.[0]?.role ?? 'student';
  const roleMeta = ROLE_MAP[activeRole] ?? ROLE_MAP.student;

  const displayName = user.full_name || (locale === 'vi' ? roleMeta.labelVi : roleMeta.labelEn);
  const roleLabel = locale === 'vi' ? roleMeta.labelVi : roleMeta.labelEn;
  const unitLabel =
    locale === 'en'
      ? (user.unit_name_en ?? user.unit_name_vi ?? user.unit_code ?? null)
      : (user.unit_name_vi ?? user.unit_code ?? null);
  const initialChar = (displayName.trim().slice(0, 1) || 'H').toUpperCase();
  const homeWorkspace = allowedWorkspaces[0] ?? 'rooms';
  const canReportIncident = allowedWorkspaces.includes('incidents');

  return (
    <>
      <header id="main-header" className="header-profile-panel">
        <div className="hust-header-bg-strip" aria-hidden="true" />
        <div className="hust-header-inner">
          <button
            type="button"
            onClick={() => onSelectWorkspace(homeWorkspace)}
            className="section-nav-logo"
            aria-label={t('systemName', locale)}
          >
            <img
              src="/img/hust-crest.png"
              alt={locale === 'vi' ? 'Logo Đại học Bách khoa Hà Nội' : 'HUST Emblem'}
              width={60}
              height={90}
              decoding="async"
              className="section-nav-logo-img"
            />
          </button>

          {/* Tier 1: Crimson Institutional Strip */}
          <div className="hust-tier1">
            <div className="hust-tier1-brand">
              {t('institutionName', locale)} · {t('systemName', locale)}
            </div>

            <div className="hust-tier1-actions">
              {activeTerm?.term_code ? (
                <span className="hidden md:inline text-[12px] font-medium bk-num text-white/90">
                  {locale === 'vi' ? `HK ${activeTerm.term_code}` : `Term ${activeTerm.term_code}`}
                </span>
              ) : null}

              {canReportIncident ? (
                <button
                  type="button"
                  onClick={onOpenQuickIncident}
                  className="hust-top-link"
                >
                  {t('reportFacility', locale)}
                </button>
              ) : null}

              <button
                type="button"
                data-testid="logout-btn"
                disabled={loggingOut}
                onClick={onLogout}
                className="hust-top-link inline-flex items-center gap-1"
              >
                <LogOut className="w-3.5 h-3.5" aria-hidden="true" />
                <span>{t('logout', locale)}</span>
              </button>

              <span className="hust-tier1-divider" aria-hidden="true" />

              <div
                className="hust-lang-switch"
                role="group"
                aria-label={locale === 'vi' ? 'Chọn ngôn ngữ' : 'Select language'}
              >
                <button
                  type="button"
                  aria-pressed={locale === 'en'}
                  onClick={() => onSetLocale('en')}
                  className="hust-lang-btn"
                >
                  EN
                </button>
                <button
                  type="button"
                  aria-pressed={locale === 'vi'}
                  onClick={() => onSetLocale('vi')}
                  className="hust-lang-btn"
                >
                  VI
                </button>
              </div>
            </div>
          </div>

          {/* Tier 2: Pure-White Server-Driven Navigation Row (ZERO "More" button) */}
          <div className="hust-tier2">
            <nav
              aria-label={locale === 'vi' ? 'Điều hướng chính' : 'Primary navigation'}
              className="hust-nav-scroller"
            >
              {allowedWorkspaces.map((wsId) => {
                const isCurrent = activeWorkspace === wsId;
                return (
                  <button
                    key={wsId}
                    type="button"
                    onClick={() => onSelectWorkspace(wsId)}
                    aria-current={isCurrent ? 'page' : undefined}
                    className="hust-nav-link"
                  >
                    {WORKSPACE_LABELS[wsId][locale]}
                  </button>
                );
              })}
            </nav>

            <button
              type="button"
              data-testid="user-menu-btn"
              onClick={() => setAccountDialogOpen(true)}
              className="hust-user-trigger"
              aria-label={t('accountDialogTitle', locale)}
            >
              <span className="hust-user-avatar" aria-hidden="true">
                {initialChar}
              </span>
              <span className="hidden sm:flex flex-col leading-tight max-w-[180px]">
                <span className="text-[13px] font-semibold truncate">{displayName}</span>
                <span className="text-[11.5px] truncate" style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi' ? roleMeta.shortLabelVi : roleMeta.shortLabelEn}
                </span>
              </span>
              <ChevronDown className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--text-muted)' }} />
            </button>
          </div>
        </div>
      </header>

      {/* Account Dialog */}
      <ModalDialog
        open={accountDialogOpen}
        onClose={() => setAccountDialogOpen(false)}
        title={t('accountDialogTitle', locale)}
        subtitle={roleLabel}
        variant="modal"
        locale={locale}
      >
        <div className="space-y-4">
          <dl
            className="p-3.5 rounded-[6px] space-y-2.5 text-[13px]"
            style={{ background: 'var(--bg-surface-soft)', border: '1px solid var(--border-subtle)' }}
          >
            <div className="flex flex-wrap items-baseline justify-between gap-2">
              <dt style={{ color: 'var(--text-muted)' }}>
                {locale === 'vi' ? 'Họ và tên' : 'Full name'}
              </dt>
              <dd className="font-semibold text-right" style={{ color: 'var(--text-primary)' }}>
                {displayName}
              </dd>
            </div>
            <div className="flex flex-wrap items-baseline justify-between gap-2">
              <dt style={{ color: 'var(--text-muted)' }}>Email</dt>
              <dd className="bk-mono text-[12.5px] text-right" style={{ color: 'var(--text-primary)' }}>
                {user.email}
              </dd>
            </div>
            {user.student_or_staff_id ? (
              <div className="flex flex-wrap items-baseline justify-between gap-2">
                <dt style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi' ? 'Mã số' : 'Student / Staff ID'}
                </dt>
                <dd className="bk-num text-right" style={{ color: 'var(--text-primary)' }}>
                  {user.student_or_staff_id}
                </dd>
              </div>
            ) : null}
            <div className="flex flex-wrap items-baseline justify-between gap-2">
              <dt style={{ color: 'var(--text-muted)' }}>
                {locale === 'vi' ? 'Vai trò' : 'Role'}
              </dt>
              <dd className="font-medium text-right" style={{ color: 'var(--text-primary)' }}>
                {roleLabel}
              </dd>
            </div>
            {unitLabel ? (
              <div className="flex flex-wrap items-baseline justify-between gap-2">
                <dt style={{ color: 'var(--text-muted)' }}>
                  {locale === 'vi' ? 'Đơn vị' : 'Unit'}
                </dt>
                <dd className="text-right" style={{ color: 'var(--text-primary)' }}>
                  {unitLabel}
                </dd>
              </div>
            ) : null}
          </dl>

          <div className="flex justify-end">
            <button
              type="button"
              data-testid="account-logout-btn"
              disabled={loggingOut}
              onClick={() => {
                setAccountDialogOpen(false);
                onLogout();
              }}
              className="bk-btn bk-btn-primary bk-btn-sm"
            >
              <LogOut className="w-3.5 h-3.5" />
              {t('logout', locale)}
            </button>
          </div>
        </div>
      </ModalDialog>
    </>
  );
}
