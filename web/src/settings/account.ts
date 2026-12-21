export type AccountFields = {
  username: string;
  currentPassword: string;
  newPassword: string;
  confirmPassword: string;
};

export function prepareAccount(original: string, fields: AccountFields) {
  const { username, currentPassword, newPassword, confirmPassword } = fields;
  const errors: Partial<Record<keyof AccountFields, string>> = {};
  const changed = username !== original || !!newPassword || !!confirmPassword;

  if (!/^[a-zA-Z0-9._-]{1,64}$/.test(username)) {
    errors.username = '用户名限 1-64 位英文字母, 数字, 点, 下划线或短横线';
  }
  if (!currentPassword) errors.currentPassword = '请输入当前密码';

  // Match Rust's chars().count() and UTF-8 byte length for non-ASCII passwords.
  if (newPassword) {
    if ([...newPassword].length < 12 || new TextEncoder().encode(newPassword).length > 1024) {
      errors.newPassword = '新密码至少 12 个字符, 最多 1024 字节';
    } else if (newPassword === currentPassword) {
      errors.newPassword = '请使用与当前密码不同的新密码';
    }
  }
  if (newPassword !== confirmPassword) errors.confirmPassword = '两次输入的新密码不一致';

  // Send only edited credentials and the password needed to authorize the change.
  const change = changed && !Object.keys(errors).length ? {
    currentPassword,
    ...(username !== original && { username }),
    ...(newPassword && { newPassword }),
  } : null;
  return { changed, errors, change };
}
