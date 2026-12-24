import type { AccessPoint } from './types.ts';

export function speed(mbps: number) {
  return mbps >= 1000 ? `${mbps / 1000} Gbps` : `${mbps} Mbps`;
}

export const security = {
  open: '开放网络',
  wpa: 'WPA/WPA2',
  sae: 'WPA3',
  unsupported: '其他加密方式',
};

function band(mhz: number) {
  if (mhz >= 2400 && mhz < 2500) return '2.4 GHz';
  if (mhz >= 4900 && mhz < 5925) return '5 GHz';
  if (mhz >= 5925 && mhz <= 7125) return '6 GHz';
  return `${mhz} MHz`;
}

export function describe(point: AccessPoint) {
  const { signal, frequency, rate } = point;
  return [
    signal !== null && `信号 ${signal}%`,
    frequency !== null && band(frequency),
    rate !== null && speed(rate),
    security[point.security],
  ].filter(Boolean).join(' · ');
}
