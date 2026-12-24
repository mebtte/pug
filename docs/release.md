# 发布 Pug

在上游仓库 `mebtte/pug` 新建 `x.y.z` 格式的 Git 标签时, [Release 工作流](../.github/workflows/release.yml) 会将标签名写入 `PUG_VERSION`, 在对应架构的 Ubuntu runner 上执行测试并编译. 只有该工作流构建的优化版启用在线更新. 本地构建默认使用 `Cargo.toml` 中的版本号.

## 首次配置

在[上游仓库设置](https://github.com/mebtte/pug/settings)的 Releases 区域勾选 `Enable release immutability`, 启用 [Immutable Releases](https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases). 此后每次发布时, GitHub 都会锁定该版本的标签和附件. 修复已发布的版本时, 使用新的版本号和标签.

在线更新信任 GitHub 提供的附件和摘要. 用仓库规则限制发布标签的创建权限, 并仅向受信任的维护者和发布工作流授予发布权限.

## 发布和验证

发布前按当前配置和数据格式完成[恢复演练](restore.md#恢复演练). 在包含完整源代码和锁文件的提交上创建标签, 例如 `0.1.0`. 版本号采用 `x.y.z` 格式, 每段为无前导零的十进制整数.

工作流通过 [GitHub Actions 队列](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#example-queueing-multiple-pending-runs)依次处理发布. 两个架构均通过测试并构建成功后, 工作流核对程序版本和附件大小, 用[发布命令](https://cli.github.com/manual/gh_release_create)自动生成更新说明, 将以下两个压缩包上传到 Release 草稿后发布.

- `pug-<版本号>-linux-amd64.tar.gz`
- `pug-<版本号>-linux-arm64.tar.gz`

在 [Releases 页面](https://github.com/mebtte/pug/releases)确认新版本带有 `Immutable` 标记和上述两个附件. 每个包的根目录只有一个可执行文件 `pug`. 在对应架构的 Linux 主机上解压并核对版本. 以 AMD64 版 `0.1.0` 为例, 以下命令应输出 `pug 0.1.0`.

```sh
tar -xzf pug-0.1.0-linux-amd64.tar.gz && ./pug --version
```

## 在线更新

升级前请运行 [`sudo pug backup`](restore.md#在源机备份) 并保存生成的归档. 在设置页检查更新或运行 `sudo pug check-update` 时, Pug 从 [GitHub Releases API](https://docs.github.com/en/rest/releases/releases#get-the-latest-release) 获取最新正式版, 按三段数字与本机版本比较.

使用 `sudo pug update` 升级到最新正式版, 或使用 `sudo pug update <版本号>` 指定高于本机版本的正式版.

执行升级时请确认目标版本并保持终端连接. Pug 按目标版本号和本机架构选择压缩包, 下载时校验 GitHub 提供的两个字段.

- `size` 与压缩包的字节数一致.
- `digest` 以 `sha256:` 开头, 后面的 64 位十六进制摘要与本地计算的压缩包 SHA256 一致.

校验通过后, Pug 检查包内只有根目录下的普通文件 `pug`, 将其解压到 `/opt/pug/cache`. 压缩包和解压后的程序大小均须在 1 字节到 256 MiB 之间.

CLI 将候选程序复制到已安装程序所在的文件系统, 执行候选程序的 `--version`. 确认版本号与目标版本一致后, 原子替换 `/opt/pug/bin/pug`, 重启服务并核对 HTTP 返回的版本号. 15 秒内无法确认新版本时, CLI 尝试恢复并启动旧程序.

健康检查通过后, 上一版程序和校验信息保存在 `/opt/pug/backup`, 供 `sudo pug rollback` 使用. 恢复配置和数据时, 按[备份和恢复](restore.md)中的步骤解包升级前生成的归档并执行 `install`.

## 从旧目录升级

如果 `readlink /usr/local/bin/pug` 显示 `/usr/local/lib/pug/pug`, 先保存一份数据备份, 再用 `sudo pug update` 更新程序. 旧版更新器会在原路径启动新版, 继续使用原机的会话库和历史库. 这时可用 `sudo pug rollback` 回到原版本.

确认新版运行正常, 等待正在执行的任务完成后, 运行一次 `sudo pug install`. 使用手动下载并核对过的新版程序时, 直接在原机执行 `sudo ./pug install` 即可. 安装程序暂停调度, 将本机库迁入 `/opt/pug/local`, 更新命令入口和服务, 并在健康检查通过后清理旧文件. 迁移失败时恢复原命令入口和服务. 执行 `readlink /usr/local/bin/pug` 核对新路径 `/opt/pug/bin/pug`.

迁移时, 已有的旧布局回滚文件单独保存在 `/opt/pug/backup/legacy`. 跨目录版本恢复请使用升级前的备份归档和对应版本的程序. 从新布局首次成功更新起, `sudo pug rollback` 可切换回上一个新布局版本.
