import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { prepareAccount } from '../src/settings/account.ts';
import { canCheckUpdates } from '../src/settings/version.ts';

test('only a release frontend and an explicitly enabled backend offer online updates', () => {
  const version = '1.2.3';
  for (const dev of [true, false]) {
    assert.equal(canCheckUpdates(undefined, dev), false);
    assert.equal(canCheckUpdates({ version }, dev), false);
    assert.equal(canCheckUpdates({ version, updatesEnabled: false }, dev), false);
    assert.equal(canCheckUpdates({ version, updatesEnabled: true }, dev), !dev);
  }
});

const original = 'root';
const currentPassword = 'current-password';
const fields = { username: original, currentPassword, newPassword: '', confirmPassword: '' };
const username = 'Admin_01.test-2';
const newPassword = '  前后空格也属于密码  ';

test('account submissions require changes and only include edited credentials', () => {
  assert.equal(prepareAccount(original, fields).change, null);
  assert.deepEqual(prepareAccount(original, { ...fields, username }).change, { currentPassword, username });
  const password = { ...fields, newPassword, confirmPassword: newPassword };
  assert.deepEqual(prepareAccount(original, password).change, { currentPassword, newPassword });
  assert.deepEqual(prepareAccount(original, { ...password, username }).change, {
    currentPassword, username, newPassword,
  });
});

test('account edits validate usernames, current password and confirmation together', () => {
  for (const invalid of ['', 'with space', '用户名', 'x'.repeat(65)]) {
    assert.ok(prepareAccount(original, { ...fields, username: invalid }).errors.username);
  }
  assert.ok(prepareAccount(original, { ...fields, username: 'x'.repeat(64) }).change);
  for (const patch of [
    { currentPassword: '' }, { newPassword }, { confirmPassword: newPassword },
    { newPassword, confirmPassword: newPassword.trim() },
    { newPassword: currentPassword, confirmPassword: currentPassword },
  ]) {
    assert.equal(prepareAccount(original, { ...fields, username, ...patch }).change, null);
  }
});

test('password limits count Unicode characters and UTF-8 bytes', () => {
  function change(password: string) {
    return prepareAccount(original, { ...fields, newPassword: password, confirmPassword: password }).change;
  }
  assert.equal(change('🐶'.repeat(11)), null);
  assert.ok(change('🐶'.repeat(12)));
  assert.ok(change('🐶'.repeat(256)));
  assert.equal(change('🐶'.repeat(256) + 'a'), null);
});
