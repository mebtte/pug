//! Custom task filenames are optional. Only a single filename component may reach
//! the worker, since it publishes the file with root privileges.
const SUFFIX: &str = ".tar.gz";

pub(crate) fn check_filename(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Ok(());
    }
    let stem = name.strip_suffix(SUFFIX).unwrap_or(name);
    if matches!(stem, "" | "." | "..")
        || stem.trim() != stem
        || stem.contains(['/', '\\'])
        || stem.chars().any(char::is_control)
    {
        return Err("请填写有效的文件名, 目录请在保存目录中指定");
    }
    if stem.len() + SUFFIX.len() > 255 {
        return Err("文件名含 .tar.gz 后缀最多 255 字节");
    }
    Ok(())
}

pub(crate) fn normalize_filename(name: &str) -> Result<String, &'static str> {
    check_filename(name)?;
    Ok(if name.is_empty() || name.ends_with(SUFFIX) {
        name.to_owned()
    } else {
        format!("{name}{SUFFIX}")
    })
}
