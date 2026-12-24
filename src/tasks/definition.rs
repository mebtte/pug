use serde::{Deserialize, Serialize};

use super::{Error, Plan, Result, Tasks, schedule};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub(crate) enum Action {
    Reboot,
    Backup,
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Definition {
    pub name: String,
    // Presets carry an action. Scripts carry their own execution settings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<Action>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub directory: String,
    // An empty filename selects the stable task key for automatic naming.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub filename: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub interpreter: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub user: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub timeout: i64,
    #[serde(default)]
    pub plans: Vec<Plan>,
}

fn is_zero(timeout: &i64) -> bool {
    *timeout == 0
}

impl Definition {
    #[cfg(test)]
    pub(crate) fn reboot(name: String, plans: Vec<Plan>) -> Self {
        Self {
            name,
            action: Some(Action::Reboot),
            plans,
            ..Self::default()
        }
    }

    pub(super) fn summary(&self, id: i64) -> String {
        let kind = match self.action {
            Some(Action::Reboot) => "重启主机".to_owned(),
            Some(Action::Backup) => "备份 Pug".to_owned(),
            None => format!(
                "{} 脚本, 执行用户 {}, 超时 {} 分钟",
                self.interpreter, self.user, self.timeout
            ),
        };
        let schedule = if self.plans.is_empty() {
            "仅手动运行".to_owned()
        } else {
            let active = self.plans.iter().filter(|plan| plan.enabled).count();
            format!("共 {} 条计划, 已启用 {active} 条", self.plans.len())
        };
        format!("任务 #{id} {}, {kind}, {schedule}", self.name)
    }

    // A reviewer can identify a script replacement without retaining either
    // revision of the script after the task is edited or removed.
    pub(super) fn changes(&self, id: i64, previous: &Self) -> String {
        let fields = [
            (self.name != previous.name, "名称"),
            (self.directory != previous.directory, "保存目录"),
            (self.filename != previous.filename, "文件名"),
            (self.code != previous.code, "脚本内容"),
            (self.interpreter != previous.interpreter, "解释器"),
            (self.user != previous.user, "执行用户"),
            (self.timeout != previous.timeout, "超时"),
            (self.plans != previous.plans, "运行计划"),
        ];
        let changed: Vec<_> = fields
            .into_iter()
            .filter_map(|(changed, label)| changed.then_some(label))
            .collect();
        let mut detail = self.summary(id);
        if !changed.is_empty() {
            detail.push_str(&format!(", 已修改{}", changed.join(", ")));
        }
        detail
    }

    // Recheck the shape of restored tasks and worker snapshots. The worker
    // checks the actual destination on the execution host after claiming.
    pub(super) fn validate_action(&self) -> Result<()> {
        let script = !self.code.is_empty()
            || !self.interpreter.is_empty()
            || !self.user.is_empty()
            || self.timeout != 0;
        let destination = !self.directory.is_empty() || !self.filename.is_empty();
        match self.action {
            Some(Action::Reboot) if script || destination => {
                Err(Error::Invalid("重启预设仅接受任务名称和运行计划"))
            }
            Some(Action::Backup) if script => Err(Error::Invalid(
                "备份预设仅接受任务名称, 保存目录, 文件名和运行计划",
            )),
            Some(Action::Backup) => {
                crate::backup::check_path(&self.directory).map_err(Error::Invalid)?;
                crate::backup::check_filename(&self.filename).map_err(Error::Invalid)
            }
            None if destination => Err(Error::Invalid("保存目录和文件名仅适用于备份任务")),
            _ => Ok(()),
        }
    }
}

impl Tasks {
    pub(super) fn validate(&self, task: &Definition) -> Result<()> {
        if task.name.trim().is_empty()
            || task.name.chars().count() > 64
            || task.name.contains(char::is_control)
        {
            return Err(Error::Invalid("请填写 1 到 64 个字符的任务名称"));
        }
        task.validate_action()?;
        if task.action.is_none() {
            if task.code.trim().is_empty() || task.code.len() > 65536 || task.code.contains('\0') {
                return Err(Error::Invalid("请填写有效的脚本内容, 最大 64 KiB"));
            }
            if !matches!(task.interpreter.as_str(), "bash" | "sh" | "python3") {
                return Err(Error::Invalid("请选择支持的脚本解释器"));
            }
            if !self.users().contains(&task.user) {
                return Err(Error::Invalid("请选择主机允许的执行用户"));
            }
            if !(1..=1440).contains(&task.timeout) {
                return Err(Error::Invalid("超时时间应为 1 到 1440 分钟"));
            }
        }
        schedule::validate(&task.plans).map_err(Error::Invalid)
    }
}
