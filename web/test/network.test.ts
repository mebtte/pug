import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { apply, historyQuery, readHistory, scan } from '../src/network/api.ts';
import {
  changedConnection, dropLink, enableAutoConnect, newConnection, preview, simulationPassword, validate, validMinutes,
} from '../src/network/form.ts';
import { describe, speed } from '../src/network/format.ts';
import type { Connection, Device } from '../src/network/types.ts';

const connection: Connection = {
  ...newConnection(), ssid: ' 家庭网络 ', password: ' 123456 ',
};
const profile = { id: '1', ssid: 'Studio', autoConnect: true, active: true };
const device: Device = {
  name: 'wlan0', enabled: true, blocked: false, issue: null, backend: 'networkManager',
  current: { ssid: 'Studio', frequency: 5220, signal: 80, security: 'wpa', rate: 867 },
  saved: [profile],
  reconnect: { enabled: false, minutes: 60, paused: false, lastCheck: null, lastAttempt: null, result: null },
};

test('only connected simulated radios can trigger a link drop without manually disconnecting', async t => {
  const radio = { ...device, name: 'sim0', simulated: true };
  assert.equal(dropLink({ ...radio, simulated: false }), null);
  assert.equal(dropLink({ ...device, name: radio.name }), null);
  assert.equal(dropLink({ ...radio, enabled: false }), null);
  assert.equal(dropLink({ ...radio, current: null }), null);
  const action = dropLink(radio);
  assert.ok(action);
  const fetch = t.mock.method(globalThis, 'fetch', async () => new Response(null, { status: 204 }));
  await apply(radio.name, action);
  const [url, init] = fetch.mock.calls[0].arguments;
  assert.equal(url, '/api/network/wifi');
  assert.equal(init?.method, 'POST');
  assert.deepEqual(JSON.parse(String(init?.body)), { name: 'sim0', action: 'dropLink' });
  assert.deepEqual(validate({ ...connection, password: simulationPassword }, 'networkManager'), {});
  assert.deepEqual(validate({ ...connection, security: 'sae', password: simulationPassword }, 'netplan'), {});
});

test('show the access interruption warning before every operation affecting an active link', () => {
  const other = { ...profile, id: '2', ssid: 'Guest', active: false };
  for (const action of ['disconnect', 'radio', 'connect'] as const) {
    assert.equal(preview(device, { action }, connection).warning, true);
  }
  const active = preview(device, { action: 'activate', profile: other }, connection);
  assert.equal(active.warning, true);
  assert.equal(active.active, 'Studio');
  assert.equal(active.name, 'Guest');
  assert.equal(preview(device, { action: 'forget', profile }, connection).warning, true);
  assert.equal(preview(device, { action: 'forget', profile: other }, connection).warning, false);
  assert.equal(preview({ ...device, current: null, saved: [] }, { action: 'connect' }, connection).warning, false);
});

test('confirm disconnect and radio scope for both simulated and physical connections', () => {
  for (const simulated of [true, false]) {
    const radio = { ...device, simulated, reconnect: { ...device.reconnect, enabled: true } };
    const off = preview(radio, { action: 'radio' }, connection);
    const disconnect = preview(radio, { action: 'disconnect' }, connection);
    assert.equal(off.title, '关闭全局 Wi-Fi?');
    assert.equal(off.verb, '关闭');
    assert.equal(disconnect.title, '断开 Wi-Fi 连接?');
    assert.equal(disconnect.verb, '断开');
    for (const dialog of [off, disconnect]) {
      assert.equal(dialog.name, 'Studio');
      assert.ok(dialog.warning && dialog.pausesReconnect);
    }
    const idle = preview({ ...device, simulated, backend: 'netplan', current: null, saved: [] },
      { action: 'radio' }, connection);
    assert.equal(idle.title, '关闭 Wi-Fi?');
    assert.ok(idle.warning && !idle.globalRadio && !idle.pausesReconnect);
  }
});

test('polling invalidates radio and disconnect confirmations only when their target changes', () => {
  assert.equal(changedConnection(device, { ...device, current: { ...device.current!, signal: 45 } }), false);
  assert.equal(changedConnection(device, { ...device, current: null }), true);
  assert.equal(changedConnection(device, { ...device, enabled: false }), true);
  assert.equal(changedConnection(device, { ...device, saved: [{ ...profile, id: '2' }] }), true);
  assert.equal(changedConnection(device, { ...device, current: { ...device.current!, ssid: 'Guest' } }), true);
});

test('only forgetting the last saved Netplan profile clears adapter settings', () => {
  const netplan: Device = { ...device, backend: 'netplan' };
  const guest = { ...profile, id: '2', ssid: 'Guest', active: false };
  const forget = { action: 'forget', profile } as const;
  const last = preview(netplan, forget, connection);
  assert.equal(last.clearsSettings, true);
  assert.equal(last.warning, true);
  const offline = preview({ ...netplan, current: null, saved: [guest] },
    { action: 'forget', profile: guest }, connection);
  assert.equal(offline.clearsSettings, true);
  assert.equal(offline.warning, false);
  assert.equal(preview({ ...netplan, saved: [profile, guest] }, forget, connection).clearsSettings, false);
  assert.equal(preview({ ...netplan, saved: [guest] }, forget, connection).clearsSettings, false);
  assert.equal(preview(netplan, { action: 'activate', profile }, connection).clearsSettings, false);
  assert.equal(preview(device, forget, connection).clearsSettings, false);
});

test('validate credentials by byte length and selected wireless backend', () => {
  const check = (fields: Partial<Connection>) => validate({ ...connection, ...fields }, 'networkManager');
  assert.deepEqual(check({ ssid: '网'.repeat(10) + 'ab' }), {});
  for (const ssid of ['', 'abc\n', 'a\u0080', '网'.repeat(11)]) assert.ok(check({ ssid }).ssid);
  assert.deepEqual(check({ password: 'fA'.repeat(32) }), {});
  for (const password of ['短', 'x'.repeat(64), 'password\t']) assert.ok(check({ password }).password);
  const sae = { ...connection, security: 'sae' as const, password: 'short' };
  assert.ok(validate(sae, 'netplan').password);
  assert.deepEqual(validate(sae, 'networkManager'), {});
  assert.deepEqual(check({ security: 'open', password: '' }), {});
});

test('new hidden and scanned networks use the system auto-connect default', () => {
  assert.deepEqual(newConnection(), {
    action: 'connect', ssid: '', hidden: true, security: 'wpa', password: '',
  });
  assert.deepEqual(newConnection({ ...device.current!, security: 'sae' }), {
    action: 'connect', ssid: 'Studio', hidden: false, security: 'sae', password: '',
  });
});

test('only manual NetworkManager profiles offer system auto-connect and Pug reconnection stays independent', async t => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => new Response(null, { status: 204 }));
  const manual = { ...profile, autoConnect: false };
  assert.equal(enableAutoConnect(profile, 'networkManager'), null);
  assert.equal(enableAutoConnect(manual, 'netplan'), null);
  assert.equal(enableAutoConnect(manual, 'unavailable'), null);
  const enable = enableAutoConnect(manual, 'networkManager');
  assert.ok(enable);
  await apply('wlan0', enable);
  await apply('wlan0', { action: 'reconnect', enabled: false, minutes: 15 });
  assert.deepEqual(fetch.mock.calls.map(call => JSON.parse(String(call.arguments[1]?.body))), [
    { name: 'wlan0', action: 'enableAutoConnect', id: profile.id },
    { name: 'wlan0', action: 'reconnect', enabled: false, minutes: 15 },
  ]);
});

test('scan and submit only to the selected adapter, preserving spaces and keeping credentials in the body', async t => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => new Response(null, { status: 204 }));
  await scan('wlan0');
  await apply('wlan1', connection);
  await apply('wlan1', { action: 'reconnect', enabled: true, minutes: 5 });
  const requests = fetch.mock.calls.map(({ arguments: [url, init] }) => [
    url, init?.method, new Headers(init?.headers).get('x-pug-request'), JSON.parse(String(init?.body)),
  ]);
  assert.deepEqual(requests, [
    ['/api/network/wifi/scan', 'POST', '1', { name: 'wlan0' }],
    ['/api/network/wifi', 'POST', '1', { name: 'wlan1', ...connection }],
    ['/api/network/wifi', 'POST', '1', { name: 'wlan1', action: 'reconnect', enabled: true, minutes: 5 }],
  ]);
});

test('Wi-Fi history refreshes in the dialog and stays discoverable after adapter removal', () => {
  const closed = historyQuery(false, ['wlan0'], 1, '');
  assert.equal(closed.enabled, false);
  assert.equal(closed.refetchInterval, false);
  const open = historyQuery(true, ['wlan0'], 2, 'wlan0');
  assert.equal(open.enabled, true);
  assert.equal(open.refetchInterval, 8000);
  assert.deepEqual(open.queryKey, ['network', 'history', 'wlan0', 2]);
  const removed = historyQuery(false, [], 1, '');
  assert.equal(removed.enabled, true);
  assert.equal(removed.refetchInterval, false);
  assert.equal(removed.refetchOnWindowFocus, false);
});

test('connection history encodes adapter names and supports the complete unfiltered first page', async t => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json({ total: 0, names: [], items: [] }));
  await readHistory(1, '');
  await readHistory(2, 'wlan#3&a');
  assert.deepEqual(fetch.mock.calls.map(call => call.arguments[0]), [
    '/api/network/history?page=1',
    '/api/network/history?page=2&name=wlan%233%26a',
  ]);
});

test('check interval covers whole minutes 1 through 60', () => {
  for (const valid of [1, 15, 60]) assert.ok(validMinutes(valid));
  for (const invalid of ['', '5', 0, 0.5, 61, NaN]) assert.equal(validMinutes(invalid), false);
});

test('network details distinguish missing measurements from zero signal and render bands and link rates', () => {
  assert.equal(speed(2500), '2.5 Gbps');
  assert.equal(describe(device.current!), '信号 80% · 5 GHz · 867 Mbps · WPA/WPA2');
  assert.equal(describe({ ...device.current!, rate: null, signal: 0, frequency: 2412 }), '信号 0% · 2.4 GHz · WPA/WPA2');
  assert.equal(describe({ ...device.current!, rate: null, signal: null, frequency: 6105 }), '6 GHz · WPA/WPA2');
});
