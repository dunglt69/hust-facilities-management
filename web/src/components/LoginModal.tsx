import { useEffect, useState, type FormEvent } from 'react';
import { useMutation } from '@tanstack/react-query';
import { Eye, EyeOff, LogIn } from 'lucide-react';
import { api, type AuthSession } from '@/lib/api';
import { localizeApiError } from '@/lib/hust';
import { t, type Locale } from '@/lib/i18n';
import { ModalDialog } from './ui/ModalDialog';

interface LoginModalProps {
  open: boolean;
  onClose: () => void;
  locale: Locale;
  onLoginSuccess: (session: AuthSession) => void;
}

export function LoginModal({
  open,
  onClose,
  locale,
  onLoginSuccess,
}: LoginModalProps) {
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);

  useEffect(() => {
    if (open) {
      setErrorMessage(null);
      setShowPassword(false);
    }
  }, [open]);

  const loginMutation = useMutation({
    mutationFn: (creds: { email: string; password: string }) => api.login(creds),
    onSuccess: (session) => {
      setErrorMessage(null);
      setPassword('');
      onLoginSuccess(session);
      onClose();
    },
    onError: (err) => {
      setErrorMessage(
        localizeApiError(
          err,
          locale,
          'Unable to sign in. Please check your credentials and try again.'
        )
      );
    },
  });

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    if (!email.trim() || !password) {
      setErrorMessage(
        locale === 'vi'
          ? 'Vui lòng nhập đầy đủ email và mật khẩu.'
          : 'Please enter both email and password.'
      );
      return;
    }
    setErrorMessage(null);
    loginMutation.mutate({ email: email.trim(), password });
  };

  return (
    <ModalDialog
      open={open}
      onClose={onClose}
      locale={locale}
      title={t('login', locale)}
      subtitle={t('systemNameTitle', locale)}
      variant="modal"
    >
      <div className="space-y-4">
        <div
          className="flex items-center gap-3 p-3 rounded-[6px]"
          style={{
            background: 'var(--bg-surface-soft)',
            border: '1px solid var(--border-subtle)',
          }}
        >
          <img
            src="/img/hust-crest.png"
            alt={locale === 'vi' ? 'Logo ĐHBK Hà Nội' : 'HUST Emblem'}
            width={34}
            height={50}
            className="w-[34px] h-[50px] object-contain shrink-0 bg-white border"
            style={{ borderColor: 'var(--border-hair)' }}
          />
          <div className="min-w-0">
            <div
              className="text-[13px] font-bold uppercase tracking-[0.02em]"
              style={{ color: 'var(--ks-primary-color-main)' }}
            >
              {t('institutionName', locale)}
            </div>
            <div className="text-[12.5px] mt-0.5" style={{ color: 'var(--text-secondary)' }}>
              {locale === 'vi'
                ? 'Đăng nhập bằng email và mật khẩu tài khoản hệ thống.'
                : 'Sign in with your account email and password.'}
            </div>
          </div>
        </div>

        <form onSubmit={handleSubmit} className="space-y-3.5" noValidate>
          <label className="block">
            <span className="block text-[12.5px] font-semibold mb-1">
              {locale === 'vi' ? 'Email' : 'Email'}
            </span>
            <input
              type="email"
              name="email"
              data-testid="login-email"
              autoComplete="username"
              required
              value={email}
              onChange={(e) => setEmail(e.target.value)}
              placeholder={locale === 'vi' ? 'Nhập email tài khoản…' : 'Enter account email…'}
              className="bk-input"
            />
          </label>

          <label className="block">
            <span className="block text-[12.5px] font-semibold mb-1">
              {locale === 'vi' ? 'Mật khẩu' : 'Password'}
            </span>
            <div className="relative">
              <input
                type={showPassword ? 'text' : 'password'}
                name="password"
                data-testid="login-password"
                autoComplete="current-password"
                required
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder={locale === 'vi' ? 'Nhập mật khẩu…' : 'Enter password…'}
                className="bk-input"
                style={{ paddingRight: '38px' }}
              />
              <button
                type="button"
                onClick={() => setShowPassword((v) => !v)}
                className="absolute right-2 top-1/2 -translate-y-1/2 p-1 rounded bg-transparent border-0 cursor-pointer"
                style={{ color: 'var(--text-muted)' }}
                aria-label={
                  showPassword
                    ? locale === 'vi'
                      ? 'Ẩn mật khẩu'
                      : 'Hide password'
                    : locale === 'vi'
                      ? 'Hiện mật khẩu'
                      : 'Show password'
                }
              >
                {showPassword ? <EyeOff className="w-4 h-4" /> : <Eye className="w-4 h-4" />}
              </button>
            </div>
          </label>

          {errorMessage ? (
            <div
              role="alert"
              className="p-3 rounded-[6px] text-[13px]"
              style={{
                background: 'var(--status-err-bg)',
                color: 'var(--status-err-ink)',
                border: '1px solid var(--action-primary-border)',
              }}
            >
              {errorMessage}
            </div>
          ) : null}

          <button
            type="submit"
            data-testid="login-submit"
            disabled={loginMutation.isPending}
            className="bk-btn bk-btn-primary w-full"
            style={{ minHeight: '38px' }}
          >
            <LogIn className="w-4 h-4" />
            {loginMutation.isPending
              ? locale === 'vi'
                ? 'Đang đăng nhập…'
                : 'Signing in…'
              : t('login', locale)}
          </button>
        </form>
      </div>
    </ModalDialog>
  );
}
