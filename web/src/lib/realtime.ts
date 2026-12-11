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
      source.close();
      void queryClient.invalidateQueries({ queryKey: ['auth-me'] });
    };

    const handleEvent = () => {
      if (closed) return;
      setStatus('connected');
      setLastEventAt(new Date().toLocaleTimeString('vi-VN', { hour12: false }));
      void queryClient.invalidateQueries({ type: 'active', refetchType: 'active' });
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
