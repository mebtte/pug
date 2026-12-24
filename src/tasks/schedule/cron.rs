use super::Plan;

// All five fields fit in a single machine word each. Lists, ranges and steps
// share the same membership test at preview time and when the scheduler ticks.
struct Field(u64);

impl Field {
    fn contains(&self, n: i8) -> bool {
        self.0 & (1 << n) != 0
    }

    fn parse(field: &str, min: u8, max: u8) -> Option<Self> {
        let mut bits = 0;
        for part in field.split(',') {
            let (range, step) = match part.split_once('/') {
                Some((range, step)) if range == "*" || range.contains('-') => {
                    (range, step.parse::<usize>().ok()?)
                }
                Some(_) => return None,
                None => (part, 1),
            };
            let (start, end) = match range.split_once('-') {
                _ if range == "*" => (min, max),
                Some((a, b)) => (a.parse().ok()?, b.parse().ok()?),
                None => {
                    let n = range.parse().ok()?;
                    (n, n)
                }
            };
            if start < min || start > end || end > max || step == 0 {
                return None;
            }
            for n in (start..=end).step_by(step) {
                bits |= 1 << n;
            }
        }
        Some(Self(bits))
    }
}

// Structured editors only display the fields they control. A richer expression
// must be labelled as custom so that editing cannot silently change its meaning.
fn matches_kind(kind: &str, fields: [&str; 5]) -> bool {
    let number = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    match (kind, fields) {
        ("daily", [m, h, "*", "*", "*"]) => number(m) && number(h),
        ("week", [m, h, "*", "*", days]) => {
            let mut seen = std::collections::HashSet::new();
            number(m)
                && number(h)
                && days
                    .split(',')
                    .all(|d| matches!(d.as_bytes(), [b'0'..=b'6']) && seen.insert(d))
        }
        ("month", [m, h, d, "*", "*"]) => number(m) && number(h) && number(d),
        ("hour", [m, "*", "*", "*", "*"]) => number(m),
        ("step", [m, "*", "*", "*", "*"]) => {
            matches!(m, "*/1" | "*/5" | "*/10" | "*/15" | "*/20" | "*/30")
        }
        ("cron", _) => true,
        _ => false,
    }
}

pub(super) struct Rule {
    minutes: Field,
    hours: Field,
    days: Field,
    months: Field,
    weekdays: Field,
    either_day: bool,
}

impl Rule {
    pub(super) fn parse(plan: &Plan) -> Result<Self, &'static str> {
        if plan.cron.len() > 256 {
            return Err("Cron 表达式最多 256 字节");
        }
        if !plan
            .cron
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b' ' | b'\t' | b'*' | b',' | b'-' | b'/'))
        {
            return Err("Cron 支持数字, * , - 和 /");
        }
        let fields: [&str; 5] = plan
            .cron
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| "请按 分 时 日 月 星期 填写 5 个字段")?;
        if !matches_kind(&plan.kind, fields) {
            return Err("请核对计划类型和 Cron 表达式");
        }
        let [m, h, d, month, w] = fields;
        let rule = Self {
            minutes: Field::parse(m, 0, 59).ok_or("请检查分钟字段 (0-59)")?,
            hours: Field::parse(h, 0, 23).ok_or("请检查小时字段 (0-23)")?,
            days: Field::parse(d, 1, 31).ok_or("请检查日期字段 (1-31)")?,
            months: Field::parse(month, 1, 12).ok_or("请检查月份字段 (1-12)")?,
            weekdays: Field::parse(w, 0, 7).ok_or("请检查星期字段 (0-7)")?,
            // Cron takes the union of day-of-month and day-of-week when both
            // are restricted. With a wildcard (including */n), require both.
            either_day: !d.starts_with('*') && !w.starts_with('*'),
        };
        // February 29 is possible, and a weekday can still match February 31
        // expressions under the union rule.
        let lengths = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        if !rule.either_day
            && !(1..=12).any(|month| {
                rule.months.contains(month)
                    && (1..=lengths[month as usize - 1]).any(|day| rule.days.contains(day))
            })
        {
            return Err("请检查月份和日期组合");
        }
        Ok(rule)
    }

    pub(super) fn matches_date(&self, month: i8, day: i8, weekday: i8) -> bool {
        let dom = self.days.contains(day);
        let dow = self.weekdays.contains(weekday) || (weekday == 0 && self.weekdays.contains(7));
        self.months.contains(month)
            && if self.either_day {
                dom || dow
            } else {
                dom && dow
            }
    }

    // Skip the rest of the month when all allowed dates have passed. With
    // day-of-week union semantics, weekdays can independently match later.
    pub(super) fn later_in_month(&self, month: i8, day: i8) -> bool {
        self.months.contains(month) && (self.either_day || self.days.0 >> (day + 1) != 0)
    }

    // The first matching wall-clock minute on one date, from (hour, minute) inclusive.
    pub(super) fn at_or_after(&self, hour: i8, minute: i8) -> Option<(i8, i8)> {
        for h in hour..24 {
            if self.hours.contains(h) {
                let start = if h == hour { minute } else { 0 };
                if let Some(m) = (start..60).find(|&m| self.minutes.contains(m)) {
                    return Some((h, m));
                }
            }
        }
        None
    }
}
