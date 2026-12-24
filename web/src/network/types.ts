export type NetworkInterface = {
  name: string;
  kind: 'ethernet' | 'wifi' | 'virtual' | 'other';
  connected: boolean;
  mac: string;
  addresses: string[];
  speed: number | null;
  rxRate: number;
  txRate: number;
  gateways: string[];
};

export type NetworkInfo = {
  timezone: string;
  interfaces: NetworkInterface[];
  dns: string[];
};

export type AccessPoint = {
  ssid: string;
  security: 'open' | 'wpa' | 'sae' | 'unsupported';
  signal: number | null;
  frequency: number | null;
  rate: number | null;
};

export type Saved = {
  id: string;
  ssid: string;
  autoConnect: boolean;
  active: boolean;
};

export type Device = {
  name: string;
  simulated?: boolean;
  backend: 'networkManager' | 'netplan' | 'unavailable';
  enabled: boolean;
  blocked: boolean;
  issue: string | null;
  current: AccessPoint | null;
  saved: Saved[];
  reconnect: Reconnect;
};

export type Connection = {
  action: 'connect';
  ssid: string;
  security: Exclude<AccessPoint['security'], 'unsupported'>;
  password: string;
  hidden: boolean;
};

export type Command =
  | { action: 'radio'; enabled: boolean }
  | { action: 'disconnect' | 'dropLink' }
  | { action: 'activate' | 'forget' | 'enableAutoConnect'; id: string }
  | { action: 'reconnect'; enabled: boolean; minutes: number }
  | Connection;

export type Reconnect = {
  enabled: boolean;
  minutes: number;
  paused: boolean;
  lastCheck: number | null;
  lastAttempt: number | null;
  result: string | null;
};

export type WifiHistory = {
  total: number;
  names: string[];
  items: Array<{
    id: number;
    time: number;
    name: string;
    ssid: string;
    event: 'connected' | 'disconnected' | 'failed';
    reason: string;
  }>;
};

export type Dialog =
  | { action: 'radio' | 'disconnect' }
  | { action: 'activate' | 'forget'; profile: Saved }
  | { action: 'connect'; point?: AccessPoint };
