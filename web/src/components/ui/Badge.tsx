import type { ReactNode } from 'react';
import { formatGovernanceLabel } from '@/lib/hust';
import type { Locale } from '@/lib/i18n';

export type BadgeTone = 'free' | 'warn' | 'busy' | 'err' | 'gold' | 'neutral';

export function Badge({
  tone = 'neutral',
  dot = false,
  children,
  className = '',
}: {
  tone?: BadgeTone;
  dot?: boolean;
  children: ReactNode;
  className?: string;
}) {
  return (
    <span className={`bk-badge bk-badge-${tone} ${className}`}>
      {dot ? <span className="bk-badge-dot" aria-hidden="true" /> : null}
      {children}
    </span>
  );
}

export function StatusText({
  tone = 'neutral',
  children,
  className = '',
}: {
  tone?: 'free' | 'warn' | 'busy' | 'err' | 'neutral';
  children: ReactNode;
  className?: string;
}) {
  return (
    <span className={`bk-status bk-status-${tone} ${className}`}>
      <span className="bk-status-dot" aria-hidden="true" />
      <span>{children}</span>
    </span>
  );
}

export function GovernanceLabel({
  buildingCode,
  hasBuildingManager,
  locale = 'vi',
  className = '',
}: {
  buildingCode: string;
  hasBuildingManager?: boolean;
  locale?: Locale;
  className?: string;
}) {
  return (
    <span className={`text-[13px] ${className}`} style={{ color: 'var(--text-secondary)' }}>
      {formatGovernanceLabel(buildingCode, hasBuildingManager, locale)}
    </span>
  );
}
