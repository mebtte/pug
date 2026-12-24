export const archiveSuffix = '.tar.gz';

// The editor reserves the suffix for a read-only section of the input.
export function filenameStem(name = '') {
  return name.endsWith(archiveSuffix) ? name.slice(0, -archiveSuffix.length) : name;
}

// Compare and confirm the same filename the worker will use after a restore.
export function archiveName(name = '') {
  return !name || name.endsWith(archiveSuffix) ? name : name + archiveSuffix;
}

export function filenameProblem(name = '') {
  if (!name) return null;
  const stem = filenameStem(name);
  if (!stem || stem === '.' || stem === '..' || stem !== stem.trim() || /[/\\\p{Cc}]/u.test(stem)) {
    return '请填写有效的文件名, 目录请在保存目录中指定';
  }
  if (new TextEncoder().encode(archiveName(name)).length > 255) {
    return '文件名含 .tar.gz 后缀最多 255 字节';
  }
  return null;
}
