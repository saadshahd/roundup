//! PH2: the name a phone reaches this Mac by, and the Bonjour record that answers to it.

use std::net::IpAddr;

/// `roundup.<user>.local`, the account name made URL-safe: `saad.shahd` is `saad-shahd`.
pub(crate) fn host_name(account: &str) -> Option<String> {
    let mut slug = String::new();
    for ch in account.chars().flat_map(char::to_lowercase) {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    (!slug.is_empty()).then(|| format!("roundup.{slug}.local"))
}

/// The Mac account that owns `dir`, read from its home path (`/Users/<account>/…`), since the
/// Daemon reads its environment only in `Observers::from_env`.
pub(crate) fn account_of(dir: &std::path::Path) -> Option<String> {
    let mut parts = dir.components().map(|part| part.as_os_str());
    parts.find(|part| *part == "Users" || *part == "home")?;
    Some(parts.next()?.to_string_lossy().into_owned())
}

pub(crate) fn host_of(dir: &std::path::Path) -> Option<String> {
    host_name(&account_of(dir)?)
}

/// Answers for `host` on the local network until dropped. The Mac's own `mDNSResponder` does
/// it, asked through `dns-sd -P`, so no second responder fights it for port 5353.
pub(crate) struct Bonjour(std::process::Child);

/// PH18: runs the command and ends it when its stdin closes, which happens when the Daemon
/// ends however it does, since `dns-sd` itself never reads stdin.
const WATCH: &str = r#""$@" & c=$!; cat >/dev/null; kill "$c""#;

impl Bonjour {
    pub(crate) fn publish(host: &str, ip: IpAddr, port: u16) -> std::io::Result<Self> {
        let registry = rpc::helper::Registry::shared()?;
        Self::publish_via(&registry, &["dns-sd"], host, ip, port)
    }

    /// PH19: an orphaned helper for this name is ended first, so the helper that answers is
    /// this Daemon's own. `command` is the helper's program and leading arguments.
    fn publish_via(
        registry: &rpc::helper::Registry,
        command: &[&str],
        host: &str,
        ip: IpAddr,
        port: u16,
    ) -> std::io::Result<Self> {
        let key = format!("dns-sd-{host}-{port}");
        registry.end_orphan(&key);
        let mut child = None;
        registry.start(&key, std::process::id(), || {
            let made = Self::spawn(
                command,
                &["-P", "roundup", "_https._tcp", "local"],
                &[port.to_string(), host.to_owned(), ip.to_string()],
            )?;
            let pid = made.0.id();
            child = Some(made);
            Ok(pid)
        })?;
        child.ok_or_else(|| std::io::Error::other("another process already publishes this name"))
    }

    fn spawn(command: &[&str], head: &[&str], tail: &[String]) -> std::io::Result<Self> {
        rpc::busy::command("sh")
            .args(["-c", WATCH, "sh"])
            .args(command)
            .args(head)
            .args(tail)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(Self)
    }
}

impl Drop for Bonjour {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        drop(self.0.wait());
    }
}

/// PH18: the pids in a `ps -axo pid=,ppid=,command=` listing that are a `dns-sd -P roundup`
/// whose parent is launchd (1): a helper a killed Daemon left. A live Daemon's helper has the
/// Daemon's shell as its parent, so it is never listed.
fn strays(listing: &str) -> Vec<u32> {
    listing
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let pid = fields.next()?.parse().ok()?;
            let ppid: u32 = fields.next()?.parse().ok()?;
            let mut command = fields.map(|field| field.rsplit('/').next().unwrap_or(field));
            let named = command.next() == Some("dns-sd")
                && command.next() == Some("-P")
                && command.next() == Some("roundup");
            (ppid == 1 && named).then_some(pid)
        })
        .collect()
}

/// PH18: ends the helpers a killed Daemon left, before this one publishes.
pub(crate) fn reap_strays() {
    let listing = rpc::busy::command("ps")
        .args(["-axo", "pid=,ppid=,command="])
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default();
    for pid in strays(&listing) {
        drop(rpc::busy::command("kill").arg(pid.to_string()).status());
    }
}

/// PH16: how often the Mac's address is looked at.
pub(super) const LOOK: std::time::Duration = std::time::Duration::from_secs(2);

/// PH16: keeps `publish` answering with the address `address` reports now, publishing again
/// when it changes and withdrawing the name while there is none. `None` when `host` is `None`:
/// with the switch off nothing is published or watched.
pub(super) fn follow<G: Send + 'static>(
    host: Option<&str>,
    address: impl Fn() -> Option<IpAddr> + Send + 'static,
    publish: impl Fn(&str, IpAddr) -> Option<G> + Send + 'static,
) -> Option<super::Aborting> {
    let host = host?.to_owned();
    let mut published: Option<(IpAddr, G)> = None;
    Some(super::Aborting(tokio::spawn(async move {
        let mut tick = tokio::time::interval(LOOK);
        loop {
            tick.tick().await;
            let now = address();
            if published.as_ref().map(|(ip, _)| *ip) != now {
                drop(published.take());
                published = now.and_then(|ip| publish(&host, ip).map(|guard| (ip, guard)));
            }
        }
    })))
}

#[cfg(test)]
mod tests {
    use super::{Bonjour, follow, host_name, host_of, strays};
    use std::net::IpAddr;
    use std::sync::{Arc, Mutex};

    type Seen = Arc<Mutex<Vec<IpAddr>>>;

    fn watch(host: Option<&str>) -> (Option<crate::phone::Aborting>, Arc<Mutex<IpAddr>>, Seen) {
        let ip = Arc::new(Mutex::new("192.168.1.5".parse().unwrap()));
        let seen = Seen::default();
        let (now, log) = (Arc::clone(&ip), Arc::clone(&seen));
        let task = follow(
            host,
            move || Some(*now.lock().unwrap()),
            move |_, ip| {
                log.lock().unwrap().push(ip);
                Some(())
            },
        );
        (task, ip, seen)
    }

    async fn pass(seconds: u64) {
        tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn ph16_an_address_change_republishes_the_name_within_five_seconds() {
        let (_task, ip, seen) = watch(Some("roundup.a.local"));
        pass(1).await;
        let new: IpAddr = "10.0.0.7".parse().unwrap();
        *ip.lock().unwrap() = new;
        pass(5).await;
        assert_eq!(seen.lock().unwrap().last(), Some(&new));
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn ph16_an_unchanged_address_republishes_nothing() {
        let (_task, _ip, seen) = watch(Some("roundup.a.local"));
        pass(30).await;
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn ph16_off_publishes_and_watches_nothing() {
        let (task, _ip, seen) = watch(None);
        pass(30).await;
        assert!(task.is_none());
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn ph2_the_name_is_the_account_made_url_safe() {
        assert_eq!(
            host_name("saad.shahd").as_deref(),
            Some("roundup.saad-shahd.local")
        );
        assert_eq!(host_name("Ana_B").as_deref(), Some("roundup.ana-b.local"));
        assert_eq!(host_name("..."), None);
        let home = std::path::Path::new("/Users/saad.shahd/Library/Application Support/x/phone");
        assert_eq!(host_of(home).as_deref(), Some("roundup.saad-shahd.local"));
    }

    const LISTING: &str = "  10 1 /usr/bin/dns-sd -P roundup _https._tcp local 443 h 1.2.3.4\n\
         11 1 dns-sd -P roundup _https._tcp local 443 h 1.2.3.4\n\
         12 500 dns-sd -P roundup _https._tcp local 443 h 1.2.3.4\n\
         13 1 dns-sd -B _ssh._tcp\n\
         14 1 sh -c dns-sd -P roundup";

    #[test]
    fn ph18_start_ends_a_stray_helper_it_did_not_start() {
        assert_eq!(strays(LISTING), vec![10, 11]);
    }

    #[test]
    fn ph18_start_leaves_a_live_daemons_helper_alone() {
        assert!(!strays(LISTING).contains(&12));
    }

    fn alive(pid: &str) -> bool {
        let out = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", pid])
            .output()
            .unwrap();
        let stat = String::from_utf8_lossy(&out.stdout);
        !stat.trim().is_empty() && !stat.trim().starts_with('Z')
    }

    /// Runs as the parent process of the helper in the test below.
    #[test]
    fn ph18_parent() {
        if std::env::var_os("PH18_PARENT").is_none() {
            return;
        }
        let helper = Bonjour::spawn(&["sleep"], &[], &["300".to_owned()]).unwrap();
        println!("{}", helper.0.id());
        std::thread::sleep(std::time::Duration::from_secs(60));
    }

    #[test]
    fn ph18_the_helper_ends_within_two_seconds_of_its_parent_being_killed() {
        let mut parent = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "phone::name::tests::ph18_parent", "--nocapture"])
            .env("PH18_PARENT", "1")
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let pid = std::io::BufRead::lines(std::io::BufReader::new(parent.stdout.take().unwrap()))
            .map_while(Result::ok)
            .find_map(|line| line.trim().parse::<u32>().ok())
            .expect("the helper never started")
            .to_string();
        assert!(alive(&pid));
        parent.kill().unwrap();
        parent.wait().unwrap();
        std::thread::sleep(std::time::Duration::from_secs(2));
        let still = alive(&pid);
        if still {
            drop(std::process::Command::new("kill").arg(&pid).status());
        }
        assert!(!still, "the helper outlived its parent");
    }

    #[test]
    fn ph18_off_starts_and_ends_nothing() {
        assert!(follow(None, || None, |_, _| Some(())).is_none());
    }

    fn fake() -> [&'static str; 4] {
        ["sh", "-c", "exec sleep 300", "sh"]
    }

    fn user(wait: bool) -> std::process::Child {
        let mut child = std::process::Command::new("sleep")
            .arg(if wait { "300" } else { "0" })
            .spawn()
            .unwrap();
        if !wait {
            child.wait().unwrap();
        }
        child
    }

    fn registry_with_helper(user: u32) -> (rpc::helper::Registry, tempfile::TempDir, Bonjour) {
        let dir = tempfile::tempdir().unwrap();
        let registry = rpc::helper::Registry::new(dir.path());
        let helper = Bonjour::spawn(&fake(), &[], &[]).unwrap();
        registry
            .start("dns-sd-h-443", user, || Ok(helper.0.id()))
            .unwrap();
        (registry, dir, helper)
    }

    #[test]
    fn ph19_publish_replaces_an_orphaned_helper_and_owns_the_new_one() {
        let mut dead = user(false);
        let (registry, _dir, orphan) = registry_with_helper(dead.id());
        let old = orphan.0.id().to_string();
        drop(
            std::process::Command::new("pkill")
                .args(["-P", &old])
                .status(),
        );
        let ip: IpAddr = "10.0.0.7".parse().unwrap();
        let mine = Bonjour::publish_via(&registry, &fake(), "h", ip, 443).unwrap();
        assert!(!alive(&old));
        assert_ne!(mine.0.id().to_string(), old);
        assert!(alive(&mine.0.id().to_string()));
        drop(dead.wait());
        drop(orphan);
        drop(mine);
    }

    #[test]
    fn ph19_publish_leaves_a_helper_with_a_live_user_alone() {
        let mut live = user(true);
        let (registry, _dir, helper) = registry_with_helper(live.id());
        let ip: IpAddr = "10.0.0.7".parse().unwrap();
        assert!(Bonjour::publish_via(&registry, &fake(), "h", ip, 443).is_err());
        assert!(alive(&helper.0.id().to_string()));
        drop(helper);
        drop(live.kill());
        drop(live.wait());
    }
}
