import { Button, Group } from '@mantine/core';
import { LockKeyhole, Wifi, WifiHigh, WifiLow } from 'lucide-react';
import { enableAutoConnect } from './form';
import { describe } from './format';
import type { AccessPoint, Command, Device, Dialog } from './types';
import styles from './wifi.module.css';

type Props = {
  device: Device;
  disabled: boolean;
  ask: (dialog: Dialog) => void;
};

export function Nearby({ device, points, disabled, ask }: Props & { points: AccessPoint[] }) {
  if (!points.length) return <p className={styles.notice} role="status">附近暂无可用网络.</p>;
  const { current, saved } = device;
  return (
    <ul className={styles.list}>
      {points.map(point => {
        const { ssid, security, signal } = point;
        const Icon = signal === null || signal >= 70 ? Wifi : signal >= 40 ? WifiHigh : WifiLow;
        const active = current?.ssid === ssid && current.security === security;
        const profiles = saved.filter(p => p.ssid === ssid);
        return (
          <li key={security + ':' + ssid}>
            <Icon size={19} className={active ? styles.active : styles.muted} />
            <div className={styles.text}>
              <strong><bdi>{ssid}</bdi></strong>
              <p className={styles.muted}>
                {security !== 'open' && <LockKeyhole size={12} />} {describe(point)}
              </p>
            </div>
            {active ? <span className={styles.active}>已连接</span> :
              profiles.length > 1 ? <span className={styles.muted}>请从已保存的网络中选择</span> :
              !profiles.length && security === 'unsupported' ? <span className={styles.muted}>需主机配置</span> : (
                <Button size="xs" variant="light" disabled={disabled} aria-label={`连接 ${ssid}`}
                  onClick={() => ask(profiles.length ? { action: 'activate', profile: profiles[0] } :
                    { action: 'connect', point })}>连接</Button>
              )}
          </li>
        );
      })}
    </ul>
  );
}

export function SavedNetworks({ device, disabled, submit, ask }: Props & { submit: (command: Command) => void }) {
  if (!device.saved.length) return <p className={styles.notice}>暂无已保存的网络.</p>;
  return (
    <ul className={styles.list}>
      {device.saved.map(profile => {
        const enable = enableAutoConnect(profile, device.backend);
        return (
          <li key={profile.id} className={styles.saved}>
            <div className={styles.text}>
              <Group gap="xs">
                <strong><bdi>{profile.ssid}</bdi></strong>
                {profile.active && <span className={styles.active}>已连接</span>}
              </Group>
              <p className={styles.muted}>系统自动连接{profile.autoConnect ? '已开启' : '已关闭'}</p>
            </div>
            <Group gap="xs">
              {enable && (
                <Button size="xs" variant="default" aria-label={`为 ${profile.ssid} 开启自动连接`}
                  disabled={disabled} onClick={() => submit(enable)}>开启自动连接</Button>
              )}
              {device.enabled && !profile.active && (
                <Button size="xs" variant="light" aria-label={`连接 ${profile.ssid}`}
                  disabled={disabled} onClick={() => ask({ action: 'activate', profile })}>连接</Button>
              )}
              <Button variant="subtle" size="compact-sm" color="red.8" aria-label={`忘记 ${profile.ssid}`}
                disabled={disabled} onClick={() => ask({ action: 'forget', profile })}>忘记</Button>
            </Group>
          </li>
        );
      })}
    </ul>
  );
}
