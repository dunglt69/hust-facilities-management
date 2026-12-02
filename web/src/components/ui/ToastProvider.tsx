import { createContext, useCallback, useContext, useState, type ReactNode } from 'react';
import { AlertCircle, CheckCircle2, Info, X } from 'lucide-react';

export type ToastKind = 'success' | 'error' | 'info' | 'warning';

interface ToastItem {
  id: number;
  kind: ToastKind;
  title: string;
  detail?: string;
}

interface ToastCtxValue {
  pushToast: (kind: ToastKind, title: string, detail?: string) => void;
}

const ToastContext = createContext<ToastCtxValue>({
  pushToast: () => {},
});

export function ToastProvider({ children }: { children: ReactNode }) {
  const [items, setItems] = useState<ToastItem[]>([]);

  const dismiss = useCallback((id: number) => {
    setItems((prev) => prev.filter((item) => item.id !== id));
  }, []);

  const pushToast = useCallback((kind: ToastKind, title: string, detail?: string) => {
    const id = Date.now() + Math.floor(Math.random() * 1000);
    setItems((prev) => [...prev.slice(-1), { id, kind, title, detail }]);
    window.setTimeout(() => {
      setItems((prev) => prev.filter((item) => item.id !== id));
    }, 3600);
  }, []);

  return (
    <ToastContext.Provider value={{ pushToast }}>
      {children}
      <div
        role="status"
        aria-live="polite"
        className="fixed bottom-4 right-4 z-[60] flex flex-col gap-2 w-[min(380px,calc(100vw-24px))] pointer-events-none"
      >
        {items.map((item) => {
          const borderColor =
            item.kind === 'success'
              ? 'var(--status-free-dot)'
              : item.kind === 'error'
                ? 'var(--status-err-dot)'
                : item.kind === 'warning'
                  ? 'var(--status-warn-dot)'
                  : 'var(--accent-link)';
          return (
            <div
              key={item.id}
              className="bk-panel pointer-events-auto flex items-start gap-2.5 p-3"
              style={{ borderLeft: `4px solid ${borderColor}`, boxShadow: 'var(--shadow-sm)' }}
            >
              <span className="mt-0.5 shrink-0" style={{ color: borderColor }}>
                {item.kind === 'success' ? (
                  <CheckCircle2 className="w-4 h-4" />
                ) : item.kind === 'error' || item.kind === 'warning' ? (
                  <AlertCircle className="w-4 h-4" />
                ) : (
                  <Info className="w-4 h-4" />
                )}
              </span>
              <div className="min-w-0 flex-1">
                <div className="text-[13px] font-semibold leading-snug">{item.title}</div>
                {item.detail ? (
                  <div className="text-[12px] mt-0.5 break-words" style={{ color: 'var(--text-muted)' }}>
                    {item.detail}
                  </div>
                ) : null}
              </div>
              <button
                type="button"
                onClick={() => dismiss(item.id)}
                className="bk-btn bk-btn-ghost bk-btn-sm shrink-0"
                aria-label="Close notification"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            </div>
          );
        })}
      </div>
    </ToastContext.Provider>
  );
}

export function useToast() {
  return useContext(ToastContext);
}
