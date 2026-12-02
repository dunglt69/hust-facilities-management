import { useMemo } from 'react';
import { Calendar, ChevronLeft, ChevronRight } from 'lucide-react';
import {
  HUST_TIME_OPTIONS,
  formatDateVi,
  formatDateWithWeekdayVi,
  minutesToHHMM,
  shiftIsoDate,
} from '@/lib/hust';
import type { Locale } from '@/lib/i18n';

interface ViDatePickerProps {
  id?: string;
  value: string;
  onChange: (nextIsoDate: string) => void;
  withWeekday?: boolean;
  withStepArrows?: boolean;
  allowEmpty?: boolean;
  emptyLabel?: string;
  locale?: Locale;
  ariaLabel?: string;
  className?: string;
}

/**
 * Guaranteed DD/MM/YYYY date picker using an overlaid native date input.
 */
export function ViDatePicker({
  id,
  value,
  onChange,
  withWeekday = false,
  withStepArrows = false,
  allowEmpty = false,
  emptyLabel,
  locale = 'vi',
  ariaLabel,
  className = '',
}: ViDatePickerProps) {
  const resolvedEmpty = emptyLabel ?? (locale === 'vi' ? 'Tất cả ngày' : 'All dates');
  const resolvedAria = ariaLabel ?? (locale === 'vi' ? 'Chọn ngày' : 'Select date');

  const displayLabel = useMemo(() => {
    if (!value) return resolvedEmpty;
    return withWeekday ? formatDateWithWeekdayVi(value, locale) : formatDateVi(value);
  }, [value, withWeekday, resolvedEmpty, locale]);

  return (
    <div className={`inline-flex items-center gap-1 ${className}`}>
      {withStepArrows && value ? (
        <button
          type="button"
          onClick={() => onChange(shiftIsoDate(value, -1))}
          className="bk-btn bk-btn-sm px-2"
          style={{ minHeight: '34px' }}
          aria-label={locale === 'vi' ? 'Ngày trước' : 'Previous day'}
          title={locale === 'vi' ? 'Ngày trước' : 'Previous day'}
        >
          <ChevronLeft className="w-3.5 h-3.5" />
        </button>
      ) : null}

      <div className="bk-date-trigger min-w-[126px] flex-1">
        <span className="whitespace-nowrap">{displayLabel}</span>
        <Calendar className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--text-muted)' }} aria-hidden="true" />
        <input
          id={id}
          type="date"
          aria-label={resolvedAria}
          value={value}
          onChange={(e) => {
            const next = e.target.value;
            if (next || allowEmpty) onChange(next);
          }}
          className="bk-date-native-overlay"
        />
      </div>

      {withStepArrows && value ? (
        <button
          type="button"
          onClick={() => onChange(shiftIsoDate(value, 1))}
          className="bk-btn bk-btn-sm px-2"
          style={{ minHeight: '34px' }}
          aria-label={locale === 'vi' ? 'Ngày tiếp theo' : 'Next day'}
          title={locale === 'vi' ? 'Ngày tiếp theo' : 'Next day'}
        >
          <ChevronRight className="w-3.5 h-3.5" />
        </button>
      ) : null}
    </div>
  );
}

interface TimeSelect24hProps {
  id?: string;
  value: number;
  onChange: (nextMinutes: number) => void;
  minMinutes?: number;
  locale?: Locale;
  ariaLabel?: string;
  className?: string;
}

/**
 * 24-hour time <select> (06:45–21:30). Prevents browser AM/PM rendering.
 */
export function TimeSelect24h({
  id,
  value,
  onChange,
  minMinutes,
  locale = 'vi',
  ariaLabel,
  className = '',
}: TimeSelect24hProps) {
  const options = useMemo(() => {
    const set = new Set<number>(HUST_TIME_OPTIONS);
    set.add(value);
    return Array.from(set)
      .filter((m) => (minMinutes !== undefined ? m >= minMinutes : true))
      .sort((a, b) => a - b);
  }, [value, minMinutes]);

  return (
    <select
      id={id}
      aria-label={ariaLabel ?? (locale === 'vi' ? 'Chọn giờ' : 'Select time')}
      value={value}
      onChange={(e) => onChange(Number(e.target.value))}
      className={`bk-select bk-num ${className}`}
    >
      {options.map((m) => (
        <option key={m} value={m}>
          {minutesToHHMM(m)}
        </option>
      ))}
    </select>
  );
}
