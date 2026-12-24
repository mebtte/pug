import { useQuery } from '@tanstack/react-query';
import { request } from '../api/client';
import { Failure, Pending } from '../shared/Feedback';
import shared from '../shared/shared.module.css';
import { Interfaces } from './Interfaces';
import { Wifi } from './Wifi';
import { History } from './History';
import type { NetworkInfo } from './types';
import styles from './network.module.css';

export default function Network() {
  const info = useQuery({
    queryKey: ['network'],
    queryFn: ({ signal }) => request<NetworkInfo>('network', 'GET', undefined, signal),
    refetchInterval: 2500,
    gcTime: 0,
  });
  // A change of default route can reorder the interfaces. Keep the same
  // Wi-Fi query and dialog while the set of adapters is unchanged.
  const wifi = info.data?.interfaces.filter(item => item.kind === 'wifi').map(item => item.name).sort() ?? [];

  return (
    <>
      <div className={shared.pageHeader}>
        <h1>网络</h1>
        <span className={styles.live} role="status" data-live={info.isSuccess && !info.isPaused}>
          {info.isError || info.isPaused ? '重新连接中' : info.isPending ? '连接中' : '实时更新'}
        </span>
      </div>
      <div className={styles.layout}>
        {info.isPending && <Pending />}
        {info.error && <Failure error={info.error} retry={info.refetch} />}
        {info.data && <Interfaces data={info.data} />}
        {info.data && (wifi.length > 0
          ? <Wifi names={wifi} timezone={info.data.timezone} offline={info.isError || info.isPaused} />
          : <History names={wifi} timezone={info.data.timezone} />)}
      </div>
    </>
  );
}
