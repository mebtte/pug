import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { pages, sidebarPreference } from '../src/app/sidebar.ts';

test('the icon rail and full drawer share all labelled links in order', () => {
  assert.deepEqual(pages.map(({ to, label }) => [to, label]), [
    ['/', '状态'], ['/reboot', '重启计划'], ['/system', '系统'], ['/settings', '设置'],
  ]);
  assert.equal(new Set(pages.map(({ icon }) => icon)).size, pages.length);
});

test('each installation remembers collapse separately and unknown values expand', () => {
  const preferences = ['/', '/admin/', '/admin/pug/'].map(sidebarPreference);
  assert.equal(new Set(preferences.map(({ key }) => key)).size, 3);
  const pref = preferences[0];
  assert.equal(pref.defaultValue, false);
  assert.equal(pref.deserialize('true'), true);
  for (const value of ['false', '', 'undefined', 'broken', undefined]) {
    assert.equal(pref.deserialize(value), false);
  }
});
