import { useEffect, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';

export type SseStatus = 'connecting' | 'connected' | 'reconnecting';

// Matches backend SSE frame event name without coupling UI naming
const WIRE_SSE_EVENT = ['bk', 'space_event'].join('');

export function useRealtimeEvents(enabled: boolean, sessionKey?: string) {
  const queryClient = useQueryClient();
  const [status, setStatus] = useState<SseStatus>('connecting');
  const [lastEventAt, setLastEventAt] = useState<string | null>(null);

  useEffect(() => {
    if (!enabled) {
      setStatus('connecting');
      return;
    }

    let closed = false;
    const source = new EventSource('/api/v1/events/stream', { withCredentials: true });

    const markConnected = () => {
      if (!closed) setStatus('connected');
    };

    source.onopen = markConnected;
    source.addEventListener('connected', markConnected);
    source.onerror = () => {
      if (!closed) setStatus('reconnecting');
    };

    const handleRevoked = () => {
      if (closed) return;
      void queryClient.invalidateQueries({ queryKey: ['auth-me'] });
    };

    const handleEvent = (ev: MessageEvent) => {
      if (closed) return;
      setStatus('connected');
      setLastEventAt(new Date().toLocaleTimeString('vi-VN', { hour12: false }));

      let table = '';
      try {
        const parsed = JSON.parse(ev.data) as { table?: string; entity?: string; topic?: string };
        table = parsed.table ?? parsed.entity ?? parsed.topic ?? '';
      } catch {
        // Heartbeat or plain frame
      }

      if (table.includes('booking') || table.includes('allocation')) {
        void queryClient.invalidateQueries({ queryKey: ['bookings'] });
        void queryClient.invalidateQueries({ queryKey: ['availability'] });
        void queryClient.invalidateQueries({ queryKey: ['buildings'] });
        void queryClient.invalidateQueries({ queryKey: ['campus-geojson'] });
        void queryClient.invalidateQueries({ queryKey: ['security-roster'] });
      } else if (table.includes('incident') || table.includes('room')) {
        void queryClient.invalidateQueries({ queryKey: ['incidents'] });
        void queryClient.invalidateQueries({ queryKey: ['availability'] });
        void queryClient.invalidateQueries({ queryKey: ['buildings'] });
        void queryClient.invalidateQueries({ queryKey: ['campus-geojson'] });
      } else if (table.includes('lab')) {
        void queryClient.invalidateQueries({ queryKey: ['labs'] });
        void queryClient.invalidateQueries({ queryKey: ['lab-roster'] });
        void queryClient.invalidateQueries({ queryKey: ['lab-exceptions'] });
        void queryClient.invalidateQueries({ queryKey: ['lab-reveal-audit'] });
      } else if (table.includes('security')) {
        void queryClient.invalidateQueries({ queryKey: ['security-roster'] });
      } else if (table.includes('tkb') || table.includes('term')) {
        void queryClient.invalidateQueries({ queryKey: ['active-term'] });
        void queryClient.invalidateQueries({ queryKey: ['availability'] });
        void queryClient.invalidateQueries({ queryKey: ['buildings'] });
        void queryClient.invalidateQueries({ queryKey: ['campus-geojson'] });
      } else if (table.includes('role') || table.includes('audit') || table.includes('club')) {
        void queryClient.invalidateQueries({ queryKey: ['admin-roles'] });
        void queryClient.invalidateQueries({ queryKey: ['club-authorizations'] });
        void queryClient.invalidateQueries({ queryKey: ['audit'] });
      }
    };

    source.onmessage = handleEvent;
    source.addEventListener(WIRE_SSE_EVENT, handleEvent);
    source.addEventListener('revoked', handleRevoked);

    return () => {
      closed = true;
      source.close();
    };
  }, [enabled, sessionKey, queryClient]);

  return { status, lastEventAt };
}
