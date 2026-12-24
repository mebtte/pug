import { useState } from 'react';
import { Button, NativeSelect, TextInput } from '@mantine/core';
import { useDebouncedCallback } from '@mantine/hooks';
import { Search } from 'lucide-react';
import { categories, defaults, results, type Filters } from './api';
import styles from './logs.module.css';

const periods = [1, 7, 30, 90].map(days => ({ value: String(days), label: `近 ${days} 天` }));

export function LogFilters({ filters, change }: { filters: Filters; change: (patch: Partial<Filters>) => void }) {
  const [text, setText] = useState(filters.q);
  const search = useDebouncedCallback((q: string) => change({ q: q.trim() }), 300);

  function reset() {
    search.cancel();
    setText('');
    change(defaults);
  }

  return (
    <div className={styles.filters}>
      <TextInput className={styles.search} type="search" maxLength={100} autoComplete="off"
        aria-label="搜索日志" placeholder="搜索事件, 详情, 账号或 IP" leftSection={<Search size={16} />}
        value={text} onChange={event => {
          setText(event.currentTarget.value);
          search(event.currentTarget.value);
        }} onKeyDown={event => {
          if (event.key === 'Enter' && !event.nativeEvent.isComposing) search.flush();
        }} />
      <NativeSelect aria-label="按类别筛选" value={filters.category}
        onChange={event => change({ category: event.currentTarget.value })}>
        <option value="">全部类别</option>
        {Object.entries(categories).map(([value, label]) => <option value={value} key={value}>{label}</option>)}
      </NativeSelect>
      <NativeSelect aria-label="按结果筛选" value={filters.result}
        onChange={event => change({ result: event.currentTarget.value })}>
        <option value="">全部结果</option>
        {Object.entries(results).map(([value, label]) => <option value={value} key={value}>{label}</option>)}
      </NativeSelect>
      <NativeSelect aria-label="日志时间范围" value={filters.days} data={periods}
        onChange={event => change({ days: event.currentTarget.value })} />
      <Button variant="default" onClick={reset}>重置</Button>
    </div>
  );
}
