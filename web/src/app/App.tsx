import { lazy, Suspense, useEffect, useState } from 'react';
import { Navigate, Route, Routes, useLocation } from 'react-router';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { readSession, replaceSession } from '../api/client';
import { Failure, Pending } from '../shared/Feedback';
import { Status } from '../status/Status';
import { Layout } from './Layout';
import { loginDestination } from './sidebar';
import styles from './app.module.css';

const System = lazy(() => import('../system/System'));
const Network = lazy(() => import('../network/Network'));
const Tasks = lazy(() => import('../tasks/Tasks'));
const Logs = lazy(() => import('../logs/Logs'));
const Settings = lazy(() => import('../settings/Settings'));
const Login = lazy(() => import('../login/Login'));

export function App() {
  const client = useQueryClient();
  const location = useLocation();
  const [accountUpdated, setAccountUpdated] = useState(false);
  const session = useQuery({
    queryKey: ['session'],
    queryFn: ({ signal }) => readSession(signal),
  });

  useEffect(() => {
    // A second tab may have renewed the cookie while the request was in flight.
    const expired = () => { void client.invalidateQueries({ queryKey: ['session'] }); };
    window.addEventListener('pug:expired', expired);
    return () => window.removeEventListener('pug:expired', expired);
  }, [client]);

  useEffect(() => {
    if (session.data === null) {
      client.removeQueries({ predicate: (query) => query.queryKey[0] !== 'session' });
    } else if (session.data) {
      setAccountUpdated(false);
    }
  }, [client, session.data]);

  function onAccountUpdated() {
    // Let the normal signed-out redirect preserve the return path to settings.
    setAccountUpdated(true);
    replaceSession(client, null);
  }

  if (session.isPending) return <div className={styles.center}><Pending /></div>;
  if (session.isError && !session.data) {
    return <div className={styles.center}><Failure error={session.error} retry={session.refetch} /></div>;
  }
  if (!session.data) {
    if (location.pathname !== '/login') {
      return <Navigate to="/login" replace state={{ from: location.pathname + location.search }} />;
    }
    return <Suspense fallback={<Pending />}><Login accountUpdated={accountUpdated} /></Suspense>;
  }

  const redirect = loginDestination(location.state?.from);
  return (
    <Layout username={session.data.username}>
      <Routes>
        <Route path="/" element={<Status />} />
        <Route path="/network" element={<Suspense fallback={<Pending />}><Network /></Suspense>} />
        <Route path="/tasks" element={<Suspense fallback={<Pending />}><Tasks /></Suspense>} />
        <Route path="/system" element={<Suspense fallback={<Pending />}><System /></Suspense>} />
        <Route path="/logs" element={<Suspense fallback={<Pending />}><Logs /></Suspense>} />
        <Route path="/settings" element={
          <Suspense fallback={<Pending />}>
            <Settings username={session.data.username} onAccountUpdated={onAccountUpdated} />
          </Suspense>
        } />
        <Route path="*" element={<Navigate to={redirect} replace />} />
      </Routes>
    </Layout>
  );
}
