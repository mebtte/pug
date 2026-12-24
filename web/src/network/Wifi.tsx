import { useRef, useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Alert, Button, Group, Select, Switch } from '@mantine/core';
import { FlaskConical, Wifi as Icon, WifiOff } from 'lucide-react';
import { ApiError, request } from '../api/client';
import { Failure, Pending } from '../shared/Feedback';
import { apply } from './api';
import { dropLink, simulationPassword } from './form';
import { describe } from './format';
import { History } from './History';
import { Networks, type ListView } from './Networks';
import { ReconnectSettings } from './ReconnectSettings';
import { WifiDialog } from './WifiDialog';
import type { Device, Dialog, Command } from './types';
import styles from './network.module.css';
import wifi from './wifi.module.css';

const backends = { networkManager: 'NetworkManager', netplan: 'Netplan', unavailable: '' };

type WifiProps = { names: string[]; timezone: string; offline: boolean };

function Controls({ device, names, choose, timezone, offline }: WifiProps & {
  device: Device;
  choose: (name: string) => void;
}) {
  const client = useQueryClient();
  const [list, setList] = useState<ListView | null>(null);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [error, setError] = useState<unknown>();
  const [pending, setPending] = useState<Command['action']>();
  const busy = useRef(false);
  const { name, enabled, backend, issue, blocked, current } = device;
  const unavailable = !!issue || blocked || backend === 'unavailable';
  const locked = offline || !!pending || unavailable;
  const drop = import.meta.env.DEV && dropLink(device);

  function openList(view: ListView | null) {
    if (busy.current) return;
    setError(undefined);
    setList(view);
  }

  function ask(target: Dialog | null) {
    if (busy.current) return;
    setError(undefined);
    setDialog(target);
  }

  async function submit(command: Command) {
    if (locked || busy.current) return false;
    // Serialize changes across this adapter. Credentials stay in the form and
    // the request itself, outside the query client's mutation cache.
    busy.current = true;
    setPending(command.action);
    setError(undefined);
    try {
      await apply(name, command);
      if (command.action === 'connect' || command.action === 'activate') setList(null);
      setDialog(null);
      return true;
    } catch (failure) {
      if (failure instanceof ApiError) {
        setError(failure);
      } else {
        setDialog(null);
        setError(new ApiError(0, '连接中断, 请在恢复访问后核对主机的实际连接状态.'));
      }
      return false;
    } finally {
      // A connection change can also alter addresses, routes and history.
      await client.invalidateQueries({ queryKey: ['network'] });
      busy.current = false;
      setPending(undefined);
    }
  }

  return (
    <>
      <div className={wifi.heading}>
        <h2><Icon size={18} />Wi-Fi</h2>
        <Group gap="sm" className={wifi.backend}>
          {names.length > 1 ? (
            <Select aria-label="选择无线网卡" value={name} data={names} size="xs" disabled={!!pending}
              w={136} allowDeselect={false} onChange={value => value && choose(value)} />
          ) : <span className={wifi.muted}>{name}</span>}
          <span className={wifi.muted}>{backends[backend]}</span>
        </Group>
        {backend !== 'unavailable' && (
          <Switch label={backend === 'networkManager' ? '全局 Wi-Fi' : '启用网卡'} labelPosition="left"
            checked={enabled} disabled={locked} onChange={() =>
              enabled ? ask({ action: 'radio' }) : submit({ action: 'radio', enabled: true })} />
        )}
      </div>
      {import.meta.env.DEV && device.simulated && (
        <div className={wifi.simulation}>
          <strong><FlaskConical size={15} />模拟模式</strong>
          <span>加密网络密码 <code>{simulationPassword}</code></span>
          <Button variant="default" size="xs" disabled={locked || !drop} loading={pending === 'dropLink'}
            onClick={() => drop && submit(drop)}>模拟掉线</Button>
        </div>
      )}
      {unavailable && (
        <Alert color="orange">{blocked ? '无线网卡已被硬件锁定, 请检查主机的无线开关.' :
          issue || '请检查主机上的 NetworkManager 或 Netplan 和 wpa_supplicant 配置.'}</Alert>
      )}
      {!dialog && (!list || unavailable) && error != null && <Failure error={error} />}
      {(current || !unavailable) && (
        <div className={wifi.current} data-active={!!current}>
          {current ? <Icon size={22} /> : <WifiOff size={21} />}
          <div className={wifi.text}>
            {current ? <>
              <div className={styles.title}>
                <strong><bdi>{current.ssid || '隐藏网络'}</bdi></strong>
                <span className={styles.state} data-active="true">已连接</span>
              </div>
              <p className={styles.meta}>{describe(current)}</p>
            </> : <span>{enabled ? '当前未连接 Wi-Fi' : 'Wi-Fi 已关闭'}</span>}
          </div>
          {current && !unavailable && (
            <Button variant="default" size="xs" disabled={locked} onClick={() => ask({ action: 'disconnect' })}>
              断开连接
            </Button>
          )}
        </div>
      )}
      {!unavailable && (
        <ReconnectSettings value={device.reconnect} timezone={timezone} disabled={locked}
          saving={pending === 'reconnect'} submit={submit} />
      )}
      <div className={wifi.networks}>
        {!unavailable && (
          <Networks key={String(enabled)} device={device} disabled={locked} pending={!!pending}
            view={dialog ? null : list} open={openList} error={error} ask={ask} submit={submit} />
        )}
        <History names={names} timezone={timezone} />
      </div>
      {dialog && <WifiDialog device={device} target={dialog} submit={submit} close={() => ask(null)}
        pending={!!pending} disabled={locked} error={error} />}
    </>
  );
}

export function Wifi({ names, timezone, offline }: WifiProps) {
  const [selected, choose] = useState('');
  const query = useQuery({
    queryKey: ['network', 'wifi', names],
    queryFn: ({ signal }) => request<Device[]>('network/wifi', 'GET', undefined, signal),
    refetchInterval: 7000,
    gcTime: 0,
  });
  const devices = query.data?.filter(item => names.includes(item.name)) ?? [];
  const device = devices.find(d => d.name === selected) ?? devices[0];
  return (
    <section className={`${styles.panel} ${wifi.panel}`}>
      {!device && <h2><Icon size={18} />Wi-Fi</h2>}
      {query.isPending && <Pending />}
      {query.error && <Failure error={query.error} retry={query.refetch} />}
      {!device && query.isSuccess && <p className={wifi.muted}>正在等待无线网卡就绪...</p>}
      {device ? (
        // Remount the dialog and scan results when switching between real and simulated radios.
        <Controls key={[device.name, device.backend, import.meta.env.DEV && !!device.simulated].join(':')} device={device}
          names={devices.map(d => d.name)} choose={choose} timezone={timezone}
          offline={offline || query.isError || query.isPaused} />
      ) : <History names={names} timezone={timezone} />}
    </section>
  );
}
