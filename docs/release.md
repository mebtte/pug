# 发布 Pug

上游仓库为 `mebtte/pug`. 新建格式为 `x.y.z` 的 Git tag 时, [Release 工作流](../.github/workflows/release.yml) 从标签注入 `PUG_VERSION`, 在对应架构的 Ubuntu runner 上执行测试并编译. 本地构建默认使用 Cargo.toml 中的版本号.

## 首次配置

在受信任的密钥管理环境中生成一对 Ed25519 密钥. 以下示例使用 OpenSSL 3, 在项目目录外的空目录执行.

```sh
umask 077
openssl genpkey -algorithm ED25519 -out pug-release.pem
openssl pkey -in pug-release.pem -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n'
```

在 GitHub 仓库的 Settings → Secrets and variables → Actions 中配置两个值.

| 类型 | 名称 | 内容 |
| --- | --- | --- |
| Variable | `PUG_UPDATE_PUBLIC_KEY` | 上述命令输出的 64 个小写十六进制字符 |
| Secret | `PUG_UPDATE_PRIVATE_KEY` | 私钥 PEM 全文, 包括首尾两行 |

用仓库规则保护发布标签的创建权限. 私钥仅传给 Ubuntu 发布任务的签名步骤. 在线更新功能仅在上游仓库对应标签的 GitHub Actions 优化构建中启用. 该构建会校验公钥格式并嵌入公钥. 本地编译的调试版和优化版均停用在线更新.

## 发布和验证

以 `0.1.0` 为例, tag 必须指向包含完整源代码和锁文件的提交. 发布前检查新的数据库迁移与上一版的兼容性. 构建成功后会生成以下四个 Release 附件.

- `pug-linux-amd64`
- `pug-linux-arm64`
- `manifest.json`, 包含版本号, 文件名, 长度和 SHA256
- `manifest.json.sig`, 清单原始字节的 Ed25519 签名

管理员在已安装的服务器上运行 `sudo pug update` 并确认. Pug 校验清单签名, 版本, 架构, 长度和哈希, 然后原子替换本地文件. CLI 重启服务并核对 HTTP 返回的版本号. 15 秒内无法确认新版本时, CLI 尝试恢复并启动旧程序. 更新过程中请保持终端连接. 程序切换影响 `/opt/pug/pug`, 账号, 配置和数据库保留.
