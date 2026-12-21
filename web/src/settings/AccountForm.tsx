import { useState, type ChangeEvent, type FormEvent } from 'react';
import { useMutation } from '@tanstack/react-query';
import { Button, Group, PasswordInput, SimpleGrid, Stack, Text, TextInput } from '@mantine/core';
import { LockKeyhole, UserRound } from 'lucide-react';
import { request } from '../api/client';
import { Failure } from '../shared/Feedback';
import shared from '../shared/shared.module.css';
import { prepareAccount, type AccountFields } from './account';

export function AccountForm({ username, onSaved }: { username: string; onSaved: () => void }) {
  const [fields, setFields] = useState<AccountFields>({
    username, currentPassword: '', newPassword: '', confirmPassword: '',
  });
  const [submitted, setSubmitted] = useState(false);
  const { changed, errors, change } = prepareAccount(username, fields);
  const save = useMutation({
    mutationFn: (data: NonNullable<typeof change>) => request<void>('account', 'PUT', data),
    onSuccess: onSaved,
  });

  function input(name: keyof AccountFields) {
    return {
      name, value: fields[name], size: 'md', disabled: save.isPending,
      error: submitted && errors[name],
      onChange: (event: ChangeEvent<HTMLInputElement>) => {
        save.reset();
        setFields({ ...fields, [name]: event.currentTarget.value });
      },
    };
  }

  function submit(event: FormEvent) {
    event.preventDefault();
    setSubmitted(true);
    if (change && !save.isPending) save.mutate(change);
  }

  return (
    <form className={shared.panel} onSubmit={submit} noValidate>
      <Stack gap="lg">
        <h2>账号与密码</h2>
        <SimpleGrid type="container" cols={{ base: 1, '34em': 2 }} spacing="lg">
          <TextInput {...input('username')} label="用户名" autoComplete="username" required withAsterisk={false}
            leftSection={<UserRound size={17} />} autoCapitalize="none" spellCheck={false} />
          <PasswordInput {...input('currentPassword')} label="当前密码" autoComplete="current-password"
            required withAsterisk={false} placeholder="输入当前密码" leftSection={<LockKeyhole size={17} />}
            visibilityToggleFocusable visibilityToggleButtonProps={{ 'aria-label': '切换当前密码可见性' }} />
          <PasswordInput {...input('newPassword')} label="新密码" autoComplete="new-password"
            placeholder="至少 12 个字符, 留空保留原密码" visibilityToggleFocusable
            visibilityToggleButtonProps={{ 'aria-label': '切换新密码可见性' }} />
          <PasswordInput {...input('confirmPassword')} label="确认新密码" autoComplete="new-password"
            placeholder="再次输入新密码" visibilityToggleFocusable
            visibilityToggleButtonProps={{ 'aria-label': '切换确认密码可见性' }} />
        </SimpleGrid>
        {save.error && <Failure error={save.error} />}
        <Group gap="md">
          <Button type="submit" miw={92} disabled={!changed} loading={save.isPending}>保存</Button>
          <Text size="sm" c="var(--muted)">保存后所有设备需重新登录</Text>
        </Group>
      </Stack>
    </form>
  );
}
