import { useEffect, useId, useRef, type ReactNode } from 'react';
import { X } from 'lucide-react';
import type { Locale } from '@/lib/i18n';

interface ModalDialogProps {
  open: boolean;
  onClose: () => void;
  title: string;
  subtitle?: string;
  variant?: 'modal' | 'drawer';
  locale?: Locale;
  children: ReactNode;
  footer?: ReactNode;
}

export function ModalDialog({
  open,
  onClose,
  title,
  subtitle,
  variant = 'modal',
  locale = 'vi',
  children,
  footer,
}: ModalDialogProps) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const titleId = useId();

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;

    if (open) {
      if (!dialog.open) {
        dialog.showModal();
      }
    } else if (dialog.open) {
      dialog.close();
    }
  }, [open]);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;

    const handleClose = () => {
      dialog.returnValue = '';
      if (open) onClose();
    };
    dialog.addEventListener('close', handleClose);

    let onPointerDown: ((e: PointerEvent) => void) | null = null;
    let onPointerUp: ((e: PointerEvent) => void) | null = null;
    if (!('closedBy' in HTMLDialogElement.prototype)) {
      const isOutside = (e: PointerEvent) => {
        const rect = dialog.getBoundingClientRect();
        return (
          e.clientX < rect.left ||
          e.clientX > rect.right ||
          e.clientY < rect.top ||
          e.clientY > rect.bottom
        );
      };
      let pressedOutside = false;
      onPointerDown = (e: PointerEvent) => {
        pressedOutside = isOutside(e);
      };
      onPointerUp = (e: PointerEvent) => {
        if (pressedOutside && isOutside(e)) {
          dialog.close();
        }
        pressedOutside = false;
      };
      dialog.addEventListener('pointerdown', onPointerDown);
      dialog.addEventListener('pointerup', onPointerUp);
    }

    return () => {
      dialog.removeEventListener('close', handleClose);
      if (onPointerDown) dialog.removeEventListener('pointerdown', onPointerDown);
      if (onPointerUp) dialog.removeEventListener('pointerup', onPointerUp);
    };
  }, [open, onClose]);

  const dialogAttrs = { closedby: 'any' } as Record<string, string>;

  return (
    <dialog
      ref={dialogRef}
      {...dialogAttrs}
      aria-labelledby={titleId}
      className={`bk-dialog ${variant === 'drawer' ? 'bk-dialog-drawer' : 'bk-dialog-modal'}`}
    >
      <div
        className="flex items-start justify-between gap-3 px-4 py-3.5 shrink-0"
        style={{ borderBottom: '1px solid var(--border-subtle)' }}
      >
        <div className="min-w-0">
          <h2 id={titleId} className="text-[16px] font-semibold leading-snug">
            {title}
          </h2>
          {subtitle ? (
            <p className="text-[12.5px] mt-0.5" style={{ color: 'var(--text-muted)' }}>
              {subtitle}
            </p>
          ) : null}
        </div>
        <button
          type="button"
          onClick={onClose}
          className="bk-btn bk-btn-ghost bk-btn-sm shrink-0"
          aria-label={locale === 'vi' ? 'Đóng hộp thoại' : 'Close dialog'}
        >
          <X className="w-4 h-4" />
        </button>
      </div>

      <div className="overflow-y-auto flex-1 px-4 py-4">{children}</div>

      {footer ? (
        <div
          className="flex items-center justify-end gap-2 px-4 py-3 shrink-0"
          style={{
            borderTop: '1px solid var(--border-subtle)',
            background: 'var(--bg-surface-soft)',
          }}
        >
          {footer}
        </div>
      ) : null}
    </dialog>
  );
}
