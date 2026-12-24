import { useState, type FormEvent } from 'react';
import { Alert, Button, Group, Modal, PasswordInput, Select, Stack, Text, TextInput } from '@mantine/core';
import { AlertTriangle } from 'lucide-react';
import { Failure } from '../shared/Feedback';
import { changedConnection, newConnection, preview, simulationPassword, validate } from './form';
import { security } from './format';
import type { Command, Connection, Device, Dialog } from './types';

const options = (['wpa', 'sae', 'open'] as const).map(value => ({ value, label: security[value] }));

export function WifiDialog({ device, target, disabled, pending, error, submit, close }: {
  device: Device;
  target: Dialog;
  disabled: boolean;
  pending: boolean;
  error: unknown;
  submit: (command: Command) => void;
  close: () => void;
}) {
  const [form, change] = useState<Connection>(() =>
    newConnection(target.action === 'connect' ? target.point : undefined));
  const [initial] = useState(device);
  const [submitted, setSubmitted] = useState(false);
  const errors = submitted ? validate(form, device.backend) : {};
  const { action } = target;
  const simulated = import.meta.env.DEV && device.simulated;
  const stale = (action === 'radio' || action === 'disconnect') && changedConnection(initial, device);
  const { active, name, switching, warning, clearsSettings, globalRadio, pausesReconnect, title, verb } =
    preview(stale ? initial : device, target, form);

  function confirm(event: FormEvent) {
    event.preventDefault();
    if (disabled || stale) return;
    switch (target.action) {
      case 'connect':
        setSubmitted(true);
        if (Object.keys(validate(form, device.backend)).length === 0) submit(form);
        break;
      case 'radio': submit({ action: 'radio', enabled: false }); break;
      case 'disconnect': submit({ action: 'disconnect' }); break;
      default: submit({ action: target.action, id: target.profile.id });
    }
  }

  return (
    <Modal opened centered title={simulated ? `模拟模式 · ${title}` : title}
      onClose={close} closeButtonProps={{ 'aria-label': '关闭', disabled: pending }}>
      <form onSubmit={confirm} noValidate>
        <Stack gap="md">
          <Text size="sm" style={{ overflowWrap: 'anywhere', whiteSpace: 'pre-wrap' }}>
            {device.name}{switching && <> · 当前连接 <bdi>{active}</bdi></>}
            {name && (action !== 'connect' || !form.hidden) && <>
              {switching ? ' → ' : ' · '}<strong><bdi>{name}</bdi></strong>
            </>}
          </Text>
          {action === 'radio' && <Text size="sm">
            {globalRadio ? '关闭 NetworkManager 的全局 Wi-Fi 开关将断开所有无线网卡的连接.' :
              '此操作会关闭所选无线网卡并断开它的连接.'}
          </Text>}
          {action === 'disconnect' && <Text size="sm">将断开当前网络, 无线网卡保持开启.</Text>}
          {action === 'forget' && <Text size="sm">
            {simulated ? '将删除此网络的模拟连接配置.' : '主机将删除此网络的连接配置和密码.'}
          </Text>}
          {clearsSettings && !simulated && (
            <Text size="sm">
              这是该网卡最后一个已保存的网络. 忘记后还会清除该网卡的静态 IP 等配置.
              下次在 Pug 新建连接时, 默认通过 DHCP 获取 IP 地址.
            </Text>
          )}
          {action === 'connect' && <>
            {form.hidden && <>
              <TextInput label="网络名称 (SSID)" required withAsterisk={false} value={form.ssid} data-autofocus
                autoComplete="off" autoCapitalize="none" spellCheck={false} disabled={pending} error={errors.ssid}
                onChange={e => change({ ...form, ssid: e.currentTarget.value })} />
              <Select label="安全性" data={options} allowDeselect={false} value={form.security}
                disabled={pending} onChange={value => {
                  const selected = options.find(option => option.value === value);
                  if (selected) change({ ...form, security: selected.value, password: '' });
                }} />
            </>}
            {form.security !== 'open' && (
              <PasswordInput label="Wi-Fi 密码" autoComplete="new-password" required withAsterisk={false}
                description={simulated ? `请使用模拟密码 ${simulationPassword}` : undefined}
                visibilityToggleFocusable visibilityToggleButtonProps={{ 'aria-label': '切换密码可见性' }}
                data-autofocus={form.hidden ? undefined : true} value={form.password} error={errors.password}
                disabled={pending} onChange={e => change({ ...form, password: e.currentTarget.value })} />
            )}
            <Text size="sm" c="dimmed">保存此网络时, 系统会开启自动连接.</Text>
          </>}
          {stale ? (
            <Alert color="orange" role="alert" icon={<AlertTriangle size={18} />}>
              Wi-Fi 连接状态已变化, 请关闭弹窗后重新确认.
            </Alert>
          ) : warning && (
            <Alert color="orange" role="alert" icon={<AlertTriangle size={18} />}>
              {simulated ? '本次操作仅影响模拟网络. 在真实主机上, 通过 Wi-Fi 访问面板时可能中断连接.' :
                '如果你正通过 Wi-Fi 访问 Pug, 此操作可能中断面板连接. 请确保你有其他方式访问主机.'}
              {pausesReconnect && <div>Pug 自动重连将暂停, 通过面板手动连接成功后恢复.</div>}
            </Alert>
          )}
          {error != null && <Failure error={error} />}
          <Group justify="end">
            <Button type="button" variant="default" onClick={close} disabled={pending} data-autofocus>取消</Button>
            <Button type="submit" loading={pending} disabled={disabled || stale}
              color={action === 'activate' || action === 'connect' ? undefined : 'red.8'}>
              确认{switching ? '切换' : verb}
            </Button>
          </Group>
        </Stack>
      </form>
    </Modal>
  );
}
