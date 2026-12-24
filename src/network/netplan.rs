//! Ubuntu's networkd renderer delegates Wi-Fi to per-device wpa_supplicant units.
//! Bundle the helper with Pug so the system Python can use Netplan's YAML dependency.

#[cfg(any(target_os = "linux", test))]
const HELPER: &str = concat!(
    include_str!("netplan/files.py"),
    "\n",
    include_str!("netplan/profiles.py"),
    "\n",
    include_str!("netplan/supplicant.py"),
    "\n",
    include_str!("netplan/controller.py"),
);

#[cfg(target_os = "linux")]
use super::{AccessPoint, Action, Wifi};

#[cfg(target_os = "linux")]
pub(super) async fn status(name: &str) -> Result<Wifi, &'static str> {
    call(name, &serde_json::json!({ "action": "status" })).await
}

#[cfg(target_os = "linux")]
pub(super) async fn scan(name: &str) -> Result<Vec<AccessPoint>, &'static str> {
    call(name, &serde_json::json!({ "action": "scan" })).await
}

#[cfg(target_os = "linux")]
pub(super) async fn change(name: &str, action: &Action) -> Result<(), &'static str> {
    if matches!(action, Action::EnableAutoConnect { .. }) {
        return Err("Netplan 已保存的网络均已开启自动连接");
    }
    call(name, action).await
}

#[cfg(target_os = "linux")]
async fn call<T: serde::de::DeserializeOwned>(
    name: &str,
    request: &impl serde::Serialize,
) -> Result<T, &'static str> {
    use std::process::Stdio;
    use tokio::{io::AsyncWriteExt, process::Command};

    const FAILED: &str = "请检查 Netplan 和 wpa_supplicant 的配置及运行状态";
    let mut child = Command::new("/usr/bin/python3")
        .args(["-I", "-B", "-c", &format!("{HELPER}\nmain()"), name])
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("LANG", "C.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "请安装 Python 3 和 Netplan")?;
    // Credentials only travel over a private pipe. Neither argv nor diagnostic logs
    // include user-supplied passwords or the system's existing network profiles.
    child
        .stdin
        .take()
        .ok_or(FAILED)?
        .write_all(&serde_json::to_vec(request).map_err(|_| FAILED)?)
        .await
        .map_err(|_| FAILED)?;
    let output = child.wait_with_output().await.map_err(|_| FAILED)?;
    if !output.status.success() {
        return Err(FAILED);
    }
    let mut response: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|_| FAILED)?;
    if let Some(code) = response.get("error").and_then(|v| v.as_str()) {
        return Err(match code {
            "packages" => "请在主机安装 netplan.io, python3-yaml 和 wpasupplicant",
            "owner" => "请确认此网卡由 Netplan 和 systemd-networkd 管理",
            "control" => "请检查 Netplan 生成的 wpa_supplicant 控制接口",
            "radio" => "请检查无线硬件开关并开启 Wi-Fi",
            "switch" => "请检查网卡的无线开关支持",
            "config" => "请检查当前网卡的 Netplan 配置文件和访问权限",
            "conflict" => "网络配置已更改, 请刷新后重试",
            "association" => "连接失败, 请检查信号和 Wi-Fi 密码",
            "password" => "Netplan 要求 Wi-Fi 密码至少 8 字节",
            "scan" => "Wi-Fi 扫描失败, 请稍后重试",
            "timeout" => "无线网络操作超时, 请刷新后核对结果",
            "recovery" => "恢复连接失败, 请在主机上检查网络服务",
            _ => FAILED,
        });
    }
    let value = response.get_mut("value").ok_or(FAILED)?.take();
    serde_json::from_value(value).map_err(|_| FAILED)
}

#[cfg(test)]
#[test]
fn restore_netplan_profiles_on_target_host() {
    let tests = include_str!("netplan/tests.py");
    let result = std::process::Command::new("python3")
        .args(["-I", "-B", "-c", &format!("{HELPER}\n{tests}")])
        .status()
        .unwrap();
    assert!(result.success());
}
