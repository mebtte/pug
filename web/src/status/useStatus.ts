import { useEffect, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import type { Snapshot } from '../api/types';
import { localPath } from '../shared/path';
import { append, type Point } from './history';

export function useStatus() {
  const client = useQueryClient();
  const [snapshot, setSnapshot] = useState<Snapshot>();
  const [history, setHistory] = useState<Point[]>([]);
  const [offline, setOffline] = useState(false);

  useEffect(() => {
    let stream: EventSource;
    let retry: number;

    function connect() {
      stream = new EventSource(localPath('api/status'));
      stream.onmessage = (event) => {
        const sample: Snapshot = JSON.parse(event.data);
        setSnapshot(sample);
        setHistory((previous) => append(previous, sample));
        setOffline(false);
      };
      function reconnect() {
        // The stream belongs to the old cookie. Recheck the browser's current session.
        stream.close();
        setOffline(true);
        void client.invalidateQueries({ queryKey: ['session'] });
        retry = window.setTimeout(connect, 4000);
      }
      stream.addEventListener('expired', reconnect);
      stream.onerror = reconnect;
    }

    connect();
    return () => {
      stream.close();
      window.clearTimeout(retry);
    };
  }, [client]);

  return { snapshot, history, offline };
}
