import { Building2, CalendarCheck2, Wrench } from 'lucide-react';
import type { ActiveTermInfo } from '@/lib/api';
import { t, type Locale } from '@/lib/i18n';
import { ShellFooter } from './ShellFooter';

interface LandingPageProps {
  locale: Locale;
  onSetLocale: (next: Locale) => void;
  onOpenLogin: () => void;
  activeTerm?: ActiveTermInfo | null;
}

export function LandingPage({
  locale,
  onSetLocale,
  onOpenLogin,
  activeTerm,
}: LandingPageProps) {
  const scrollTo = (id: string) => {
    if (id === 'top') {
      window.scrollTo({ top: 0, behavior: 'smooth' });
      return;
    }
    document.getElementById(id)?.scrollIntoView({ behavior: 'smooth' });
  };

  const features =
    locale === 'vi'
      ? [
          {
            icon: Building2,
            title: 'Tra cứu phòng học & Bản đồ 3D',
            description:
              'Kiểm tra trạng thái phòng trống theo ngày, khung giờ học và định vị trực quan các tòa nhà trong khuôn viên.',
          },
          {
            icon: CalendarCheck2,
            title: 'Đăng ký mượn phòng & Phòng thí nghiệm',
            description:
              'Đặt phòng học nhóm Thư viện TQB, đăng ký phòng hoạt động CLB, sắp xếp phòng học bù và quản lý ra vào phòng thí nghiệm.',
          },
          {
            icon: Wrench,
            title: 'Báo hỏng & Vận hành cơ sở vật chất',
            description:
              'Ghi nhận nhanh sự cố thiết bị giảng đường, theo dõi tiến độ bảo trì và lịch trực mở cửa hàng ngày.',
          },
        ]
      : [
          {
            icon: Building2,
            title: 'Classrooms & 3D Campus Map',
            description:
              'Check real-time classroom availability by date and time slot, and locate academic buildings across campus.',
          },
          {
            icon: CalendarCheck2,
            title: 'Room Booking & Laboratories',
            description:
              'Reserve Ta Quang Buu Library group study rooms, submit club event or make-up class bookings, and manage laboratory access.',
          },
          {
            icon: Wrench,
            title: 'Maintenance & Campus Operations',
            description:
              'Report classroom equipment issues, track maintenance status, and coordinate daily building security schedules.',
          },
        ];

  return (
    <div id="top" className="min-h-dvh w-full flex flex-col bg-white">
      {/* Full-Viewport HUST Campus Hero matching official portal aesthetics */}
      <section className="oufm-hero" aria-label={t('systemName', locale)}>
        <img
          src="/img/hust-campus-hero.jpg"
          alt={
            locale === 'vi'
              ? 'Khuôn viên Đại học Bách khoa Hà Nội'
              : 'Hanoi University of Science and Technology campus'
          }
          className="oufm-hero-img"
        />
        <div className="oufm-hero-overlay" aria-hidden="true" />

        <header className="oufm-hero-header">
          <div className="flex items-center justify-between gap-4">
            <div className="flex items-center gap-3.5 min-w-0">
              <img
                src="/img/hust-crest.png"
                alt={locale === 'vi' ? 'Logo Đại học Bách khoa Hà Nội' : 'HUST Emblem'}
                width={40}
                height={58}
                className="w-[38px] h-[56px] sm:w-[42px] sm:h-[62px] object-contain shrink-0 bg-white p-[1px] shadow-sm"
              />
              <div className="min-w-0 text-white">
                <div className="text-[13.5px] sm:text-[16.5px] font-bold uppercase tracking-[0.02em] leading-tight truncate">
                  {t('institutionName', locale)}
                </div>
                <div className="text-[11px] sm:text-[12.5px] font-medium uppercase tracking-[0.03em] text-white/90 mt-0.5 truncate">
                  {t('systemName', locale)}
                </div>
              </div>
            </div>

            <div className="flex items-center gap-2.5 sm:gap-3 shrink-0">
              <div
                className="oufm-hero-lang-group"
                role="group"
                aria-label={locale === 'vi' ? 'Chọn ngôn ngữ' : 'Select language'}
              >
                <button
                  type="button"
                  aria-pressed={locale === 'vi'}
                  onClick={() => onSetLocale('vi')}
                  className="oufm-hero-lang-btn"
                >
                  VI
                </button>
                <button
                  type="button"
                  aria-pressed={locale === 'en'}
                  onClick={() => onSetLocale('en')}
                  className="oufm-hero-lang-btn"
                >
                  EN
                </button>
              </div>

              <span className="hidden sm:inline-block w-[1px] h-5 bg-white/40" aria-hidden="true" />

              <button
                type="button"
                data-testid="landing-login-btn"
                onClick={onOpenLogin}
                className="oufm-hero-outline-btn"
              >
                {t('login', locale)}
              </button>
            </div>
          </div>

          <nav
            aria-label={locale === 'vi' ? 'Điều hướng trang chủ' : 'Landing navigation'}
            className="mt-3 sm:mt-3.5 sm:pl-[56px] flex items-center gap-6 sm:gap-8"
          >
            <button type="button" onClick={() => scrollTo('top')} className="oufm-hero-nav-link">
              {t('home', locale)}
            </button>
            <button
              type="button"
              onClick={() => scrollTo('landing-overview')}
              className="oufm-hero-nav-link"
            >
              {t('overview', locale)}
            </button>
            <button type="button" onClick={() => scrollTo('footer')} className="oufm-hero-nav-link">
              {t('contact', locale)}
            </button>
          </nav>
        </header>
      </section>

      {/* Clean Concise Overview Below the Fold */}
      <main id="landing-overview" className="bg-white py-12 sm:py-16">
        <div className="max-w-[1220px] mx-auto px-5 sm:px-8 space-y-8">
          <div className="flex flex-wrap items-end justify-between gap-4 border-b pb-5" style={{ borderColor: 'var(--border-hair)' }}>
            <div>
              <h1 className="text-[22px] sm:text-[24px] font-semibold" style={{ color: 'var(--text-heading)' }}>
                {t('systemNameTitle', locale)}
              </h1>
              <p className="text-[14px] mt-1.5" style={{ color: 'var(--text-muted)' }}>
                {locale === 'vi'
                  ? 'Cổng thông tin tra cứu phòng học, mượn phòng và quản lý cơ sở vật chất dành cho sinh viên, giảng viên và cán bộ.'
                  : 'Facilities portal for classroom availability, room bookings, laboratories, and campus maintenance.'}
              </p>
            </div>

            <div className="flex items-center gap-3">
              {activeTerm?.term_code ? (
                <span
                  className="bk-badge bk-badge-neutral bk-num text-[12.5px] px-3 py-1"
                >
                  {locale === 'vi'
                    ? `Học kỳ ${activeTerm.term_code}`
                    : `Term ${activeTerm.term_code}`}
                </span>
              ) : null}
              <button
                type="button"
                onClick={onOpenLogin}
                className="bk-btn bk-btn-primary"
              >
                {t('login', locale)}
              </button>
            </div>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-3 gap-5">
            {features.map((feat) => {
              const Icon = feat.icon;
              return (
                <article
                  key={feat.title}
                  className="bk-panel p-5 space-y-2.5"
                  style={{ borderTop: '3px solid var(--ks-primary-color-main)' }}
                >
                  <div
                    className="w-9 h-9 rounded-[6px] flex items-center justify-center"
                    style={{
                      background: 'var(--action-primary-soft)',
                      color: 'var(--ks-primary-color-main)',
                    }}
                  >
                    <Icon className="w-4.5 h-4.5" aria-hidden="true" />
                  </div>
                  <h2 className="text-[15.5px] font-semibold" style={{ color: 'var(--text-heading)' }}>
                    {feat.title}
                  </h2>
                  <p className="text-[13.5px] leading-relaxed" style={{ color: 'var(--text-secondary)' }}>
                    {feat.description}
                  </p>
                </article>
              );
            })}
          </div>
        </div>
      </main>

      <ShellFooter locale={locale} onOpenLogin={onOpenLogin} />
    </div>
  );
}
