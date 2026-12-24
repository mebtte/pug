import { Button, Group, Modal } from '@mantine/core';
import { useMutation } from '@tanstack/react-query';
import { Bookmark, Plus, Radar, RefreshCw } from 'lucide-react';
import { Failure } from '../shared/Feedback';
import { scan } from './api';
import { Nearby, SavedNetworks } from './NetworkLists';
import type { Command, Device, Dialog } from './types';
import styles from './wifi.module.css';

export type ListView = 'nearby' | 'saved';

export function Networks({ device, disabled, pending, view, open, error, submit, ask }: {
  device: Device;
  disabled: boolean;
  pending: boolean;
  view: ListView | null;
  open: (view: ListView | null) => void;
  error: unknown;
  submit: (command: Command) => void;
  ask: (dialog: Dialog) => void;
}) {
  const { name, enabled, saved } = device;
  const search = useMutation({ mutationFn: () => scan(name) });
  const nearby = view === 'nearby';
  const title = nearby ? '附近的网络' : '已保存的网络';
  const simulated = import.meta.env.DEV && device.simulated;

  // Scan on the button click only. Cancelling a connection returns to the same results.
  function showNearby() {
    open('nearby');
    if (!search.isPending) search.mutate();
  }

  return (
    <>
      <Button variant="default" leftSection={<Radar size={16} />} aria-haspopup="dialog"
        disabled={disabled || !enabled} onClick={showNearby}>附近的网络</Button>
      <Button variant="default" leftSection={<Bookmark size={16} />} aria-haspopup="dialog"
        aria-label="已保存的网络" disabled={pending} onClick={() => open('saved')}
        rightSection={<span className={styles.count}>{saved.length}</span>}>已保存的网络</Button>
      {view && (
        <Modal opened centered size="lg" title={<strong>{title}</strong>}
          onClose={() => open(null)} closeButtonProps={{ 'aria-label': '关闭', disabled: pending }}
          closeOnEscape={!pending} closeOnClickOutside={!pending}>
          <div className={styles.picker}>
            <Group justify="space-between" gap="xs">
              <span className={styles.muted}>{simulated && '模拟模式 · '}{name}</span>
              {nearby && enabled && (
                <Group gap="xs">
                  <Button variant="subtle" size="compact-sm" leftSection={<Plus size={15} />}
                    disabled={disabled || search.isPending}
                    onClick={() => ask({ action: 'connect' })}>连接隐藏网络</Button>
                  <Button variant="default" size="xs" leftSection={<RefreshCw size={14} />}
                    disabled={disabled} loading={search.isPending}
                    onClick={() => search.mutate()}>重新扫描</Button>
                </Group>
              )}
            </Group>
            {error != null && <Failure error={error} />}
            {nearby ? <>
              {!enabled && <p className={styles.notice}>Wi-Fi 已关闭</p>}
              {search.error && <Failure error={search.error} />}
              {search.isPending && <p className={styles.notice} role="status">正在扫描附近的网络...</p>}
              {enabled && search.data && (
                <Nearby device={device} points={search.data} disabled={disabled} ask={ask} />
              )}
            </> : <SavedNetworks device={device} disabled={disabled} submit={submit} ask={ask} />}
          </div>
        </Modal>
      )}
    </>
  );
}
