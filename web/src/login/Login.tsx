import { useEffect, type FormEvent } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Alert, Button, PasswordInput, TextInput } from '@mantine/core';
import { ArrowRight, LockKeyhole, UserRound } from 'lucide-react';
import { ApiError, message, replaceSession, request } from '../api/client';
import type { Session } from '../api/types';
import { Brand } from '../shared/Brand';
import { Illustration } from './Illustration';
import styles from './login.module.css';

export default function Login({ accountUpdated }: { accountUpdated: boolean }) {
  const client = useQueryClient();
  useEffect(() => { document.title = '登录 · Pug'; }, []);

  const login = useMutation({
    mutationFn: (data: FormData) => request<Session>('login', 'POST', {
      username: data.get('username'), password: data.get('password'),
    }),
    onSuccess: (session) => replaceSession(client, session),
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!login.isPending) login.mutate(new FormData(event.currentTarget));
  }

  return (
    <main className={styles.screen}>
      <div className={styles.card}>
        <div className={styles.art}>
          <Brand />
          <div className={styles.scene}><Illustration /></div>
        </div>
        <form className={styles.form} onSubmit={submit}>
          <h1>登录面板</h1>
          {accountUpdated && login.isIdle && (
            <Alert color="green" role="status">账号信息已更新, 请重新登录</Alert>
          )}
          <TextInput name="username" required withAsterisk={false} autoComplete="username"
            label="用户名" placeholder="输入用户名" size="md"
            leftSection={<UserRound size={17} />} />
          <PasswordInput name="password" required withAsterisk={false} autoComplete="current-password"
            label="密码" placeholder="输入密码" size="md" leftSection={<LockKeyhole size={17} />}
            visibilityToggleFocusable visibilityToggleButtonProps={{ 'aria-label': '切换密码可见性' }} />
          {login.error && (
            <Alert color="red">
              {login.error instanceof ApiError && login.error.status === 401
                ? '用户名或密码错误' : message(login.error)}
            </Alert>
          )}
          <Button type="submit" size="md" fullWidth loading={login.isPending} mt={9}
            rightSection={<ArrowRight size={18} />}>登录</Button>
        </form>
      </div>
    </main>
  );
}
