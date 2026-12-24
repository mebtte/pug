import type { AccessPoint, Connection, Device, Dialog, Saved } from './types.ts';

export const simulationPassword = 'pug-wifi';

// Use the backend flag even if a real adapter has the same name as a simulated one.
export function dropLink(device: Device) {
  if (!device.simulated || !device.enabled || !device.current) return null;
  return { action: 'dropLink' } as const;
}

export function newConnection(point?: AccessPoint): Connection {
  return {
    action: 'connect', hidden: !point, ssid: point?.ssid ?? '',
    security: point && point.security !== 'unsupported' ? point.security : 'wpa',
    password: '',
  };
}

// NetworkManager can have externally managed profiles with auto-connect off.
export function enableAutoConnect(profile: Saved, backend: Device['backend']) {
  if (backend !== 'networkManager' || profile.autoConnect) return null;
  return { action: 'enableAutoConnect', id: profile.id } as const;
}

// Count bytes on the wire. SSIDs and passphrases can contain meaningful spaces.
export function validate(input: Connection, backend: Device['backend']) {
  const utf8 = new TextEncoder();
  const length = utf8.encode(input.ssid).length;
  const errors: { ssid?: string; password?: string } = {};
  if (!length || length > 32 || /\p{Cc}/u.test(input.ssid)) {
    errors.ssid = '请输入 1 至 32 字节的 Wi-Fi 名称';
  }
  const size = utf8.encode(input.password).length;
  if (input.security === 'wpa' && (size < 8 || size > 63) && !/^[\da-f]{64}$/i.test(input.password)) {
    errors.password = '请输入 8 至 63 字节的密码或 64 位十六进制密钥';
  }
  const minimum = backend === 'netplan' ? 8 : 1;
  if (input.security === 'sae' && (size < minimum || size > 63)) {
    errors.password = `请输入 ${minimum} 至 63 字节的密码`;
  }
  if (/\p{Cc}/u.test(input.password)) errors.password = '请使用可打印字符';
  return errors;
}

export function validMinutes(minutes: number | string): minutes is number {
  return typeof minutes === 'number' && Number.isInteger(minutes) && minutes >= 1 && minutes <= 60;
}

// Bind confirmation to the connection the user saw, ignoring signal and speed fluctuations.
export function changedConnection(initial: Device, latest: Device) {
  return initial.name !== latest.name || initial.backend !== latest.backend ||
    !!initial.simulated !== !!latest.simulated || initial.enabled !== latest.enabled ||
    initial.current?.ssid !== latest.current?.ssid || initial.current?.security !== latest.current?.security ||
    initial.saved.find(p => p.active)?.id !== latest.saved.find(p => p.active)?.id;
}

// Include an active network discovered by polling after the dialog opened.
export function preview(device: Device, target: Dialog, form: Connection) {
  const { action } = target;
  const active = device.current?.ssid ?? device.saved.find(p => p.active)?.ssid;
  const switching = !!active && (action === 'connect' || action === 'activate');
  const interrupt = action === 'disconnect' || action === 'radio';
  const globalRadio = action === 'radio' && device.backend === 'networkManager';
  const pausesReconnect = interrupt && device.reconnect.enabled && !device.reconnect.paused;
  const warning = switching || interrupt ||
    (action === 'forget' && (target.profile.active || active === target.profile.ssid));
  // Netplan shares interface settings across the adapter's saved networks.
  const clearsSettings = action === 'forget' && device.backend === 'netplan' &&
    device.saved.length === 1 && device.saved[0].id === target.profile.id;
  const verb = { connect: '连接', activate: '连接', disconnect: '断开', radio: '关闭', forget: '忘记' }[action];
  const title = globalRadio ? '关闭全局 Wi-Fi?' : action === 'disconnect' ? '断开 Wi-Fi 连接?' :
    action === 'connect' && form.hidden ? '连接隐藏网络' :
    switching ? '切换 Wi-Fi?' : `${verb} Wi-Fi?`;
  const name = action === 'connect' ? form.ssid : 'profile' in target ? target.profile.ssid : active;
  return { active, name, switching, warning, clearsSettings, globalRadio, pausesReconnect, title, verb };
}
