# 在 Mac 上开发 Pug

Pug 将 React 前端嵌入 Rust 程序, 同一份 Linux 可执行文件提供 Web 服务和 CLI. Ubuntu 上的系统设置通过 D-Bus 读写, systemd 管理主服务和脚本执行器, Pug 服务统一调度脚本, 备份和重启预设.

Mac 负责编辑源码和运行 Vite. Ubuntu 虚拟机负责 Linux 编译, 运行和系统设置测试. 开发后端以 root 身份运行并读写虚拟机里的 `/opt/pug`. 请使用独立的开发虚拟机, 主机名和时区修改会真实生效.

## 准备环境

1. 在 Mac 上准备 Git, Make, Python 3.9+, rsync, OpenSSH 和 Rust stable. 使用 nvm 安装 Node.js 24.
2. 在 Apple Silicon Mac 的 UTM 中选择虚拟化 Linux, 安装 Ubuntu Server 24.04 LTS ARM64. 建议分配 4 核 CPU, 4 GB 内存和 32 GB 磁盘, 选择共享网络, 启用 OpenSSH Server.
3. 在虚拟机创建有 sudo 权限的普通用户, 以这个用户安装 Rust stable 和 Cargo. 在虚拟机执行以下命令安装构建工具.

```sh
sudo apt update
sudo apt install build-essential cmake pkg-config rsync
cargo --version
```

在 Mac 的 `~/.ssh/config` 中配置 SSH 别名, 将示例地址和账号换成虚拟机实际值.

```sshconfig
Host pug-dev
    HostName 192.168.64.2
    User ubuntu
```

先用 `ssh pug-dev` 核对主机指纹, 配置公钥登录并测试连接. 每条涉及虚拟机的命令都支持通过 `VM` 指定其他 SSH 目标, 例如 `make dev VM=ubuntu@192.168.64.2`.

## 在 Mac 上模拟 Wi-Fi

安装好本机 Rust 和 Node.js 24 后, 在项目根目录运行 `make dev-wifi`, 打开 [网络页面](http://localhost:19527/network). 本地预览用普通用户运行, Vite 和调试版 API 分别监听 `127.0.0.1:19527` 和 `127.0.0.1:19528`. 首次启动的登录凭据保存在 `.dev/preview-data/initial-login.json`.

- `sim0` 模拟 NetworkManager, 初始连接 `Pug-Studio`, 全局 Wi-Fi 开关控制两张模拟网卡.
- `sim1` 模拟 Netplan, 初始空闲, 可单独开关. 点击"附近的网络"后试连 `Pug-Lab` (WPA3) 或 `Pug-Guest` (开放网络). 模拟加密网络统一使用 `pug-wifi`.
- 测试重连时, 在已连接的网卡上开启"Pug 断线自动重连", 选择 1 分钟并保存, 点击"模拟掉线". 保持服务运行, 在下一次检查后查看连接记录. 点击"断开连接"会暂停自动重连, 手动连接成功后恢复.

模拟网卡、已保存网络、重连策略和连接记录保存在本机 `.dev/preview-data/wifi-sim.db`. 重新执行 `make dev-wifi` 会恢复上次状态. 使用 Ctrl+C 停止, 再运行 `make dev-local` 可切回普通 Mac 预览, 两种模式共用预览账号和登录会话. 真实无线设备、系统设置和任务执行通过下方 Ubuntu 环境联调.

## 第一次启动

在 Mac 上进入项目根目录, 执行以下命令.

```sh
make deploy
ssh -t pug-dev 'sudo pug stop'
make dev
```

`make deploy` 在 Mac 上构建前端, 将 Rust 源码和前端产物同步到虚拟机, 使用普通用户构建 Linux 优化版, 再通过 `sudo` 运行安装命令. 请保存安装终端显示的初始登录凭据. 重复安装沿用已有账号和配置. 开发会话使用相同的配置和数据库, 启动前需要停止已安装的 systemd 服务, 为调试后端释放 9527 端口.

打开 [http://localhost:19527](http://localhost:19527). 开发虚拟机的 `/opt/pug/config.toml` 应使用默认监听地址 `127.0.0.1:9527`.

开发子路径时, 先将虚拟机配置中的 `http.base_path` 设为 `"/ops/pug/"`, 然后在 Mac 执行 `PUG_BASE_PATH=/ops/pug/ make dev`. 打开 [http://localhost:19527/ops/pug/](http://localhost:19527/ops/pug/). Vite 会保留 API 路径前缀. 单文件程序在运行时读取 `config.toml`, 同一份二进制文件可部署在不同路径.

| 位置 | 地址 | 用途 |
| --- | --- | --- |
| Mac | `127.0.0.1:19527` | Vite 前端和 `/api` 代理 |
| Mac | `127.0.0.1:19528` | SSH 本地转发 |
| Ubuntu | `127.0.0.1:9527` | Pug 后端 |

## 日常调试

运行 `make dev` 后, Vite 负责前端热更新. 后端源文件, 构建脚本, 迁移或配置模板改变时, 开发脚本通过 rsync 增量同步, 编译成功后重启前台服务. 重新建立 SSH 终端时, 按需要输入虚拟机的 sudo 密码. 编译失败时, 运行中的后端继续提供上一次构建的版本.

按 Ctrl+C 结束开发会话. 需要恢复安装版时, 在 Mac 执行 `ssh -t pug-dev 'sudo pug start'`. 虚拟机重启后 systemd 会启动安装版, 再次开发前执行 `ssh -t pug-dev 'sudo pug stop'`.

| 命令 | 用途 |
| --- | --- |
| `make dev-web` | 单独启动前端 |
| `make dev-server` | 单独启动后端和 SSH 转发 |
| `make test` | 在 Mac 上运行前端, 开发脚本和 Rust 测试 |
| `make test-restore` | 在 Mac 上运行恢复回归测试, Linux 实机验证见[恢复演练](restore.md#恢复演练) |
| `make test-linux` | 在 Ubuntu 上运行 Rust 测试 |
| `make build-web` | 在 Mac 上生成 `web/dist` |
| `make build` | 在 Ubuntu 构建优化版并取回到 Mac 的 `build/pug-linux-arm64` 或 `build/pug-linux-amd64` |
| `make deploy` | 构建优化版并在 Ubuntu 调用 `pug install` |

虚拟机的源码快照和 Cargo 缓存保存在开发用户的 `~/.cache/pug-dev/`. 多次编译共用 `target` 目录. 本地构建统一标为开发版, 包括 `make build` 和 `make deploy` 使用的优化构建. 设置页会显示开发版提示, 在线检查和升级入口均已停用. 开发时通过源码构建新版本, 以 `make dev` 启动最新后端.

## 联调要点

### 配置和数据

程序安装在 `/opt/pug/bin/pug`, 命令入口为 `/usr/local/bin/pug`. 安装程序创建 systemd 服务 `/etc/systemd/system/pug.service`. `/opt/pug/backup` 保存用于回滚的上一版程序和校验信息, `/opt/pug/cache` 存放更新缓存.

[配置模板](../config.example.toml) 对应虚拟机中的 `/opt/pug/config.toml`. 出站代理按字段读取 `proxy.http`, `proxy.https` 和 `proxy.no_proxy`. 空字段分别回退到进程环境中的 `HTTP_PROXY`, `HTTPS_PROXY` 和 `NO_PROXY`. 排查代理问题时, 分别核对前台进程和 systemd 服务的环境.

管理员账号和任务定义保存在 `/opt/pug/data/pug.db`. `sudo pug backup` 和备份任务生成的归档只含 `pug/config.toml` 和 `pug/data/pug.db` 两个文件. 跨主机迁移时, 在目标机解包归档后用目标架构的程序执行 `sudo ./pug install`, 具体步骤见[备份和恢复](restore.md).

登录会话保存在 `/opt/pug/local/sessions.db`, 任务运行记录和输出保存在 `/opt/pug/local/task-runs.db`. 两个本机库仅由 root 管理. 正常重启和重复安装会保留有效会话和运行历史. 在新系统恢复后需要重新登录, 运行历史从首次执行任务开始记录.

每条会话同时记录管理员修订号和账号指纹. 指纹由用户名与主库中的带盐密码哈希计算得出. 服务启动时只保留指纹和修订号均匹配的有效会话. 签发, 查询和续期时再次校验账号.

CLI 和 Web 服务通过 `/run/pug-maintenance.lock` 协调维护操作, 通过 `/run/pug-service.lock` 保证单实例运行.

在设置页的"账号与密码"中输入当前密码, 可以单独或同时修改用户名和密码. 新密码留空时保留原密码. 保存成功后, 所有设备都需要重新登录.

### 操作和事件日志

登录后通过 `GET /api/logs` 读取[操作和事件日志](logs.md). 接口支持页码 `page`, 分类 `category` (auth, system, network, tasks), 结果 `result` (success, failure, info), 天数 `days` (1, 7, 30, 90) 和关键词 `q` (最多 100 个字符). 按时间和编号倒序分页, 每页 20 条. 时间戳使用 Unix 秒, `timezone` 为主机时区.

事件摘要按操作选取允许展示的字段. 任务变更和手动触发在受理事务中记录, 运行结果由本机历史库的触发器随状态变更写入. 独立执行器在面板停服期间完成的脚本也会留下结果. 底层诊断信息通过 `pug logs` 查看.

### 网络和无线管理

[网络页面](network.md)按主机实际网卡和管理服务提供功能. 在独立 Linux 环境使用支持无线网卡的设备或 mac80211_hwsim 虚拟无线电, 分别验证 NetworkManager 和 Netplan. 保持独立的控制台连接. 开发脚本会将 Netplan 辅助程序随 Rust 源码同步, 构建时嵌入可执行文件.

### 实时状态和并发编辑

[状态采集器](../src/system/monitor.rs) 每 2 秒通过 SSE 推送一次快照, [前端](../web/src/status/history.ts) 保留最近 60 秒的趋势. 通过反向代理联调时, 保留完整的子路径并关闭 SSE 响应缓冲.

编辑系统设置和定时任务时携带修订号 `revision`. 任务修订号包含主机时区. 更新时缺少修订号返回 HTTP 428, 修订冲突返回 HTTP 409. 系统设置响应附带最新值 `current`, 任务编辑器通过详情接口回读最新值. [前端](../web/src/api/revision.ts) 更新服务器快照并保留本地草稿, 便于复现和核对多客户端冲突.

### 定时任务

[定时任务](tasks.md) 支持编辑脚本, 备份和重启预设, 预览运行计划和查看运行记录. 在 Linux 虚拟机上使用 systemd 验证实际执行和超时处理.

创建和更新任务时提交完整定义. 省略 `task.plans` 或传入空数组都表示仅手动运行, 更新时会清空原有计划. 自定义脚本保存后使用返回的 `revision` 调用 `POST /api/tasks/{id}/run` 手动执行一次, 运行记录中 `trigger` 为 `manual`.

面板为每次手动运行生成独立的 `requestId` (32 位小写十六进制字符串), 随运行请求一起提交. 响应丢失时, 使用 `GET /api/tasks/{id}/run?requestId=原请求标识` 查询该次运行的状态和退出码. 查询范围为本机保留的运行记录. HTTP 404 表示暂时查不到匹配记录, 脚本可能已经执行. 再次运行需要用户重新确认.

任务创建时生成固定的 `task_key`. 任务修订号和本机运行记录都关联该标识, 主库切换后可区分编号相同的不同任务.

`GET /api/tasks/runs` 返回最近 90 天内最新的 30 条运行记录摘要. 指定 `taskId` 后按运行编号降序查询单个任务, `limit` 取 1 到 100, 默认 100. 翻页时传入 `before` 为上一页最后显示的运行编号, 读取更早的记录. 展开输出时使用 `GET /api/tasks/runs/{id}`.

[删除任务](../src/tasks/deletion.rs)分三次提交. 主库先清空任务定义和创建请求标识, 用空定义标记待清理任务. 调度和历史查询只处理仍有定义的任务. 本机历史库按 `task_key` 清理已结束的运行记录, 最后主库移除对应标记. 服务启动时和每次核对执行器状态后都会重试待清理任务.

调度器核对执行用户的授权后, 把本次运行的脚本和参数暂存在本机历史库中. systemd 临时服务 `pug-worker-<运行编号>.service` 调用当前程序的内部命令 `task-worker` 领取一次, 再由 `pug-task-<任务编号>.service` 以指定的执行用户运行脚本. 执行器负责采集输出, 将结果写入本机历史库后退出. 服务启动时及运行期间会核对这两个单元, 确认均已结束且缺少结果时才标记为已中断.

### 在线备份

备份任务使用 `action: "backup"`, `name`, `directory` 和可选的 `filename`, `plans`. 保存自定义文件名时补全 `.tar.gz` 后缀. 通过已登录的 `POST /api/tasks/backup-directories` 传入 `{"path":"/"}` 浏览服务器目录. 新建和修改路径时检查目录, 运行时再次检查. 手动运行复用 `POST /api/tasks/{id}/run`, 执行器从已保存的任务快照读取路径.

CLI 和执行器共用[在线备份](../src/backup/mod.rs)逻辑. 获取维护锁后, 使用独立 SQLite 连接执行 `VACUUM main INTO`, 校验配置, 完整性和迁移版本, 将快照打包到目标目录中的临时文件, 同步完成后发布. CLI 只创建新文件. 任务执行器使用领取时的文件名, 留空时按 `task_key` 生成固定文件名 `pug-task-<task_key>.tar.gz`, 通过同目录原子重命名替换同名归档. 运行记录的 `action` 用于区分备份和重启, 归档路径写入本机运行输出.

### 重启预设和开关机记录

在定时任务接口中, 重启预设的定义只含 `name`, `action: "reboot"` 和可选的 `plans`. 保存时核对类型, 版本和时区. 手动执行预设时向 `POST /api/tasks/{id}/reboot` 提交 `revision`, `requestId` 和 `confirm: true`. 系统页单独使用 `POST /api/reboot/now` 并提交 `confirm: true`.

**两种入口和定时触发都会重启整台 Linux 主机.** [重启请求](../src/reboot/request.rs)先尝试获取维护锁, 再由 systemd 受理. 接受请求后, 锁文件中的开机时长标记保护后续 30 秒, 主机重启时由系统清理. 重启预设与脚本共用任务历史, 成功表示系统已受理请求, 系统忙时记为已跳过. 重启执行结果保存在本机历史库, `user` 为空串, `exitCode` 为 `null`.

"日志"页的"开关机记录"标签 (`/logs?tab=power`) 通过 `GET /api/reboot/history` 读取主机记录. 手动重启后, 页面每 4 秒通过同一接口核对本次开机时长, 最多等待 2 分钟. 开关机记录取自 wtmp, wtmpdb 或 systemd journal, 最多返回最近 30 个事件. 页面按相邻的开机和关机事件计算运行时长, 本次开机优先使用内核报告的运行时长.

## 发布

双架构构建, Immutable Releases 设置和更新校验流程见[发布文档](release.md).
