use super::{Bytes, Counters};
use crate::network;
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, fs, path::Path};

#[cfg(all(target_os = "macos", debug_assertions))]
mod macos;

pub(super) fn read() -> Result<Counters> {
    if cfg!(target_os = "linux") {
        return read_at(
            Path::new(network::NET),
            Path::new("/proc/sys/kernel/random/boot_id"),
        );
    }
    #[cfg(all(target_os = "macos", debug_assertions))]
    return macos::read();
    #[cfg(not(all(target_os = "macos", debug_assertions)))]
    anyhow::bail!("Physical traffic counters require Linux");
}

fn read_at(net: &Path, boot_id: &Path) -> Result<Counters> {
    let boot = fs::read_to_string(boot_id)?.trim().to_owned();
    ensure!(!boot.is_empty(), "Empty kernel boot ID");
    let mut cards = BTreeMap::new();
    for entry in fs::read_dir(net)? {
        let entry = entry?;
        let path = entry.path();
        if matches!(entry.file_name().to_str(), Some("lo" | "lo0"))
            || network::interface_kind(&path)? == "virtual"
        {
            continue;
        }
        // Reject partial samples so a failed read cannot reset the saved baseline.
        let (index, bytes) =
            counters(&path).with_context(|| format!("Reading {}", path.display()))?;
        ensure!(
            cards.insert(index, bytes).is_none(),
            "Duplicate interface index {index}"
        );
    }
    Ok(Counters { boot, cards })
}

fn counters(path: &Path) -> Result<(u32, Bytes)> {
    let index = || -> Result<u32> { Ok(fs::read_to_string(path.join("ifindex"))?.trim().parse()?) };
    // A renamed card keeps its index. A replacement can reuse its name between reads.
    let before = index()?;
    let bytes = Bytes {
        rx: fs::read_to_string(path.join("statistics/rx_bytes"))?
            .trim()
            .parse()?,
        tx: fs::read_to_string(path.join("statistics/tx_bytes"))?
            .trim()
            .parse()?,
    };
    ensure!(
        before > 0 && before == index()?,
        "Invalid or changed interface index"
    );
    Ok((before, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(net: &Path, name: &str, index: u32, rx: u64, tx: u64) -> Result<()> {
        let path = net.join(name);
        fs::create_dir_all(path.join("statistics"))?;
        fs::write(path.join("ifindex"), format!("{index}\n"))?;
        fs::write(path.join("statistics/rx_bytes"), format!("{rx}\n"))?;
        fs::write(path.join("statistics/tx_bytes"), format!("{tx}\n"))?;
        Ok(())
    }

    #[test]
    fn restore_traffic_reads_physical_cards_on_the_target_host() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        let boot = root.path().join("boot_id");
        fs::write(&boot, "source-boot\n")?;
        card(&source, "eth0", 2, 1000, 2000)?;
        fs::create_dir(source.join("eth0/device"))?;
        assert_eq!(
            read_at(&source, &boot)?.cards[&2],
            Bytes { rx: 1000, tx: 2000 }
        );

        // The same name can now be a virtual card. Hardware is identified by sysfs.
        fs::write(&boot, "target-boot\n")?;
        for (i, name) in ["eth0", "br0", "veth1", "tun0", "lo", "lo0"]
            .iter()
            .enumerate()
        {
            card(&target, name, i as u32 + 1, u64::MAX, u64::MAX)?;
        }
        fs::create_dir(target.join("lo/device"))?;
        fs::create_dir(target.join("lo0/device"))?;
        assert!(read_at(&target, &boot)?.cards.is_empty());

        card(&target, "uplink", 7, 42, 81)?;
        fs::create_dir(target.join("uplink/device"))?;
        fs::write(target.join("uplink/type"), "1\n")?;
        card(&target, "radio", 8, 63, 12)?;
        fs::create_dir(target.join("radio/phy80211"))?;
        let result = read_at(&target, &boot)?;
        assert_eq!(result.boot, "target-boot");
        assert_eq!(
            result.cards,
            BTreeMap::from([(7, Bytes { rx: 42, tx: 81 }), (8, Bytes { rx: 63, tx: 12 }),])
        );
        Ok(())
    }

    #[test]
    fn restore_traffic_rejects_incomplete_counters() -> Result<()> {
        let root = tempfile::tempdir()?;
        let net = root.path().join("net");
        let boot = root.path().join("boot_id");
        fs::write(&boot, "boot\n")?;
        card(&net, "eth0", 3, 8, 10)?;
        fs::create_dir(net.join("eth0/device"))?;
        card(&net, "eth1", 4, 9, 11)?;
        fs::create_dir(net.join("eth1/device"))?;
        fs::write(net.join("eth1/statistics/tx_bytes"), "invalid")?;
        assert!(read_at(&net, &boot).is_err());
        card(&net, "eth1", 3, 9, 11)?;
        assert!(read_at(&net, &boot).is_err());
        Ok(())
    }
}
