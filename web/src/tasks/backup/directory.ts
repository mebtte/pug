import { request } from '../../api/client.ts';

export type Listing = {
  path: string;
  directories: string[];
  selectable: boolean;
  truncated: boolean;
};

// Preserve spaces in directory names. The host checks existence and permissions.
export function directoryProblem(path: string) {
  if (!path) return '请选择保存目录或输入绝对路径';
  if (!path.startsWith('/')) return '请输入以 / 开头的绝对路径';
  if (path.split('/').includes('..')) return '请移除路径中的 .. 目录段';
  if (/\p{Cc}/u.test(path)) return '请移除路径中的控制字符';
  if (new TextEncoder().encode(path).length >= 4096) return '保存目录的路径最多 4095 字节';
  return null;
}

export function browseFrom(path: string) {
  if (directoryProblem(path)) return '/';
  return '/' + path.split('/').filter(part => part && part !== '.').join('/');
}

export function readDirectories(path: string, signal: AbortSignal) {
  return request<Listing>('tasks/backup-directories', 'POST', { path },
    AbortSignal.any([signal, AbortSignal.timeout(10_000)]));
}
