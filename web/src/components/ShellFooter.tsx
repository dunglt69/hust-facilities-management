import { Mail, MapPin, Phone } from 'lucide-react';
import { t, WORKSPACE_LABELS, type Locale, type WorkspaceId } from '@/lib/i18n';

interface ShellFooterProps {
  locale: Locale;
  allowedWorkspaces?: WorkspaceId[];
  onNavigate?: (ws: WorkspaceId) => void;
  onOpenLogin?: () => void;
}

export function ShellFooter({
  locale,
  allowedWorkspaces,
  onNavigate,
  onOpenLogin,
}: ShellFooterProps) {
  const hasAppNav = Boolean(allowedWorkspaces && allowedWorkspaces.length > 0 && onNavigate);

  return (
    <footer id="footer" className="hust-qldt-footer">
      <div className="max-w-[1280px] mx-auto px-4 sm:px-6 pt-8 pb-6">
        <div className="grid grid-cols-1 md:grid-cols-12 gap-8 items-start">
          {/* Left Column: HUST Crest + System Name + Contact in exact required order */}
          <div className="md:col-span-7 flex items-start gap-4">
            <img
              src="/img/hust-crest.png"
              alt={locale === 'vi' ? 'Biểu trưng Đại học Bách khoa Hà Nội' : 'HUST Emblem'}
              width={54}
              height={82}
              decoding="async"
              className="w-[54px] h-[82px] object-contain shrink-0 border border-white bg-white shadow-xs"
            />
            <div className="space-y-2">
              <div>
                <div
                  className="text-[16px] sm:text-[18px] font-bold uppercase tracking-[0.015em] leading-snug"
                  style={{ color: 'var(--ks-primary-color-main)' }}
                >
                  {t('institutionName', locale)}
                </div>
                <div
                  className="text-[13.5px] font-semibold mt-0.5"
                  style={{ color: 'var(--text-primary)' }}
                >
                  {t('systemNameTitle', locale)}
                </div>
              </div>

              <div className="space-y-1.5 text-[13.5px]" style={{ color: 'var(--text-secondary)' }}>
                <div className="flex items-center gap-2">
                  <Mail className="w-4 h-4 shrink-0" style={{ color: 'var(--ks-primary-color-main)' }} />
                  <a
                    href="mailto:abc@hust.edu.vn"
                    className="hover:underline"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    abc@hust.edu.vn
                  </a>
                </div>
                <div className="flex items-center gap-2">
                  <Phone className="w-4 h-4 shrink-0" style={{ color: 'var(--ks-primary-color-main)' }} />
                  <span className="bk-num">012 345 6789</span>
                </div>
                <div className="flex items-start gap-2">
                  <MapPin className="w-4 h-4 shrink-0 mt-0.5" style={{ color: 'var(--ks-primary-color-main)' }} />
                  <span>
                    {locale === 'vi'
                      ? 'Số 1 Đại Cồ Việt, Hai Bà Trưng, Hà Nội'
                      : 'No. 1 Dai Co Viet, Bach Mai, Ha Noi'}
                  </span>
                </div>
              </div>
            </div>
          </div>

          {/* Right Column: Authorized Workspace Links (logged-in) or Portal Anchors (logged-out) */}
          <div className="md:col-span-5 md:justify-self-end">
            <div className="title-panel-footer">
              {locale === 'vi' ? 'Điều hướng' : 'Navigation'}
            </div>
            <div className="divider-title-panel" aria-hidden="true" />
            {hasAppNav ? (
              <div className="grid grid-cols-2 gap-x-8 gap-y-1.5">
                {allowedWorkspaces!.map((wsId) => (
                  <button
                    key={wsId}
                    type="button"
                    onClick={() => onNavigate!(wsId)}
                    className="hust-footer-link"
                  >
                    {WORKSPACE_LABELS[wsId][locale]}
                  </button>
                ))}
              </div>
            ) : (
              <div className="flex flex-col items-start gap-1.5">
                <a href="#top" className="hust-footer-link">
                  {t('home', locale)}
                </a>
                <a href="#landing-overview" className="hust-footer-link">
                  {t('overview', locale)}
                </a>
                {onOpenLogin ? (
                  <button type="button" onClick={onOpenLogin} className="hust-footer-link">
                    {t('login', locale)}
                  </button>
                ) : null}
              </div>
            )}
          </div>
        </div>

        {/* Exact Educational Disclaimer & GitHub Copyright Line */}
        <div
          className="mt-7 pt-4 space-y-1.5 text-[12.5px] leading-relaxed"
          style={{
            borderTop: '1px solid var(--ks-boder-color-2)',
            color: 'var(--text-muted)',
          }}
        >
          <p>
            {locale === 'vi'
              ? 'Trang web phục vụ mục đích học tập, không phải trang web chính thức của Đại học Bách Khoa Hà Nội.'
              : 'This website is only for educational purpose, not an official website of Hanoi University of Science and Technology.'}
          </p>
          <div className="text-[12px]">
            © 2026{' '}
            <a
              href="https://github.com/dunglt69"
              target="_blank"
              rel="noopener noreferrer"
              className="hover:underline"
              style={{ color: 'var(--text-secondary)' }}
            >
              github.com/dunglt69/hust-facilities-management
            </a>
          </div>
        </div>
      </div>
    </footer>
  );
}
