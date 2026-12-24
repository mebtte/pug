use std::{
    collections::HashMap,
    fs,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};

// Linux exposes IPv4 addresses in native byte order in /proc/net/route.
fn ipv4(line: &str) -> Option<(&str, IpAddr, u32)> {
    let f: Vec<_> = line.split_ascii_whitespace().collect();
    if f.len() < 8 || f[1] != "00000000" || f[7] != "00000000" {
        return None;
    }
    let gateway = u32::from_str_radix(f[2], 16).ok()?;
    Some((
        f[0],
        Ipv4Addr::from(gateway.to_ne_bytes()).into(),
        u32::from_str_radix(f[3], 16).ok()?,
    ))
}

fn ipv6(line: &str) -> Option<(&str, IpAddr, u32)> {
    let f: Vec<_> = line.split_ascii_whitespace().collect();
    if f.len() < 10 || f[1] != "00" || f[3] != "00" {
        return None;
    }
    let gateway = u128::from_str_radix(f[4], 16).ok()?;
    Some((
        f[9],
        Ipv6Addr::from(gateway).into(),
        u32::from_str_radix(f[8], 16).ok()?,
    ))
}

pub(super) fn defaults(v4: &str, v6: &str) -> HashMap<String, Vec<String>> {
    let mut routes = HashMap::<String, Vec<String>>::new();
    for (name, gateway, flags) in v4
        .lines()
        .filter_map(ipv4)
        .chain(v6.lines().filter_map(ipv6))
    {
        // Include on-link defaults, skip down and reject routes (including IPv6 ::/0 on lo).
        if flags & 0x201 == 1 {
            let values = routes.entry(name.into()).or_default();
            let addr = gateway.to_string();
            if !values.contains(&addr) {
                values.push(addr);
            }
        }
    }
    routes
}

pub(super) fn dns(contents: &str) -> Vec<String> {
    let mut servers = Vec::new();
    for line in contents.lines() {
        let mut fields = line.split_ascii_whitespace();
        if fields.next() == Some("nameserver")
            && let Some(addr) = fields.next()
            && addr
                .split('%')
                .next()
                .is_some_and(|ip| ip.parse::<IpAddr>().is_ok())
            && !servers.iter().any(|s| s == addr)
        {
            servers.push(addr.to_owned());
        }
    }
    servers
}

pub(super) fn nameservers() -> Vec<String> {
    let conf = fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
    let local = dns(&conf);
    // Resolve systemd-resolved's stub only when it is actually in use.
    if local.iter().any(|s| s == "127.0.0.53" || s == "127.0.0.54")
        && let Ok(file) = fs::read_to_string("/run/systemd/resolve/resolv.conf")
    {
        let upstream = dns(&file);
        if !upstream.is_empty() {
            return upstream;
        }
    }
    local
}
