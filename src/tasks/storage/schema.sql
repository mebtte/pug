CREATE TABLE IF NOT EXISTS history.task_run (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER NOT NULL,
    task_key TEXT NOT NULL,
    name TEXT NOT NULL,
    user TEXT NOT NULL,
    action TEXT,
    revision TEXT NOT NULL,
    trigger TEXT NOT NULL CHECK (trigger IN ('scheduled', 'manual')),
    started_at INTEGER NOT NULL,
    duration_ms INTEGER,
    status TEXT NOT NULL CHECK (status IN ('running', 'success', 'failed', 'timeout', 'skipped', 'interrupted')),
    exit_code INTEGER,
    output TEXT NOT NULL DEFAULT '',
    request_id TEXT,
    UNIQUE (task_key, request_id)
);
CREATE INDEX IF NOT EXISTS history.task_history ON task_run(task_key, id DESC);
CREATE INDEX IF NOT EXISTS history.task_expiry ON task_run(started_at) WHERE status <> 'running';
-- The systemd script unit is named by its numeric ID on this host.
CREATE UNIQUE INDEX IF NOT EXISTS history.task_running ON task_run(task_id) WHERE status = 'running';
CREATE UNIQUE INDEX IF NOT EXISTS history.task_minute ON task_run(task_key, started_at / 60) WHERE trigger = 'scheduled';

-- Freeze the authorized definition until a single worker takes it.
CREATE TABLE IF NOT EXISTS history.task_worker (
    run_id INTEGER PRIMARY KEY REFERENCES task_run(id) ON DELETE CASCADE,
    definition TEXT NOT NULL
);

-- The same transition commits the outcome and its audit record, including
-- when a standalone worker publishes after the panel exits. Script output
-- stays in task_run. Presets have an empty execution user.
CREATE TRIGGER IF NOT EXISTS history.audit_task_result
AFTER UPDATE OF status ON task_run
WHEN OLD.status = 'running' AND NEW.status <> 'running'
BEGIN
    INSERT INTO audit_log(time, category, result, action, detail, actor)
    VALUES (
        unixepoch(), 'tasks',
        CASE NEW.status WHEN 'success' THEN 'success' ELSE 'failure' END,
        CASE NEW.action
            WHEN 'reboot' THEN '提交重启请求'
            WHEN 'backup' THEN '备份 Pug'
            ELSE '执行脚本'
        END,
        '任务 #' || NEW.task_id || ' ' || NEW.name ||
        CASE NEW.trigger WHEN 'manual' THEN ', 手动运行 #' ELSE ', 定时运行 #' END || NEW.id ||
        CASE WHEN NEW.user = '' THEN '' ELSE ', 执行用户 ' || NEW.user END ||
        CASE
            WHEN NEW.status = 'interrupted' THEN ', 运行中断, 结果未知'
            WHEN NEW.status = 'timeout' THEN ', 运行超时'
            WHEN NEW.status = 'skipped' THEN ', 系统忙, 已跳过'
            WHEN NEW.action = 'reboot' AND NEW.status = 'success' THEN ', 系统已受理'
            WHEN NEW.exit_code IS NOT NULL THEN ', 退出码 ' || NEW.exit_code
            ELSE ''
        END ||
        CASE WHEN NEW.duration_ms IS NULL THEN '' ELSE ', 耗时 ' || NEW.duration_ms || ' ms' END,
        '系统'
    );
END;
