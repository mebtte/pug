import { ArrowDown, ArrowUp, Cable, ChevronRight, EthernetPort, Network, Waypoints, Wifi } from 'lucide-react';
import { size } from '../shared/format';
import type { NetworkInfo, NetworkInterface } from './types';
import { speed } from './format';
import styles from './network.module.css';

const kinds = {
  ethernet: { label: '有线', Icon: EthernetPort },
  wifi: { label: '无线', Icon: Wifi },
  virtual: { label: '虚拟', Icon: Waypoints },
  other: { label: '其他', Icon: Cable },
};

function Interface({ item }: { item: NetworkInterface }) {
  const { label, Icon } = kinds[item.kind];
  return (
    <div className={styles.device}>
      <div>
        <div className={styles.title}>
          <Icon size={17} />
          <strong>{item.name}</strong>
          <span className={styles.state} data-active={item.connected}>
            {item.connected ? '已连接' : '未连接'}
          </span>
          {!!item.gateways.length && <span className={styles.route}>默认出口</span>}
        </div>
        <p className={styles.meta}>
          {[label, item.speed && speed(item.speed), item.mac].filter(Boolean).join(' · ')}
        </p>
      </div>
      <dl className={styles.addresses}>
        {['IPv4', 'IPv6'].map((ip, i) => (
          <div key={ip}>
            <dt>{ip}</dt>
            <dd>{item.addresses.filter(address => address.includes(':') === (i === 1)).join('\n') || '—'}</dd>
          </div>
        ))}
      </dl>
      <div className={styles.rates}>
        <span><ArrowDown size={15} color="var(--green)" />下载 <b>{size(item.rxRate)}/s</b></span>
        <span><ArrowUp size={15} color="var(--brand)" />上传 <b>{size(item.txRate)}/s</b></span>
      </div>
    </div>
  );
}

export function Interfaces({ data: { interfaces, dns } }: { data: NetworkInfo }) {
  const hardware = interfaces.filter(item => item.kind !== 'virtual');
  const virtual = interfaces.filter(item => item.kind === 'virtual');
  const gateways = interfaces.flatMap(item => item.gateways.map(address =>
    `${address === '0.0.0.0' || address === '::' ? '直连' : address} (${item.name})`));
  return (
    <section className={styles.panel}>
      <h2><Network size={18} />网络接口</h2>
      <dl className={styles.summary}>
        <div><dt>默认网关</dt><dd>{gateways.join(' · ') || '—'}</dd></div>
        <div><dt>DNS 服务器</dt><dd>{dns.join(' · ') || '—'}</dd></div>
      </dl>
      {hardware.map(item => <Interface item={item} key={item.name} />)}
      {virtual.length > 0 && (
        <details className={styles.virtual}>
          <summary><ChevronRight size={15} />虚拟网卡 ({virtual.length})</summary>
          {virtual.map(item => <Interface item={item} key={item.name} />)}
        </details>
      )}
      {!interfaces.length && <p className={styles.empty}>当前主机暂无网络接口</p>}
    </section>
  );
}
