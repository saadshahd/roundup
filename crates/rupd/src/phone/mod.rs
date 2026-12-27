mod access;
mod authority;
mod desk;
#[cfg(test)]
mod desk_tests;
mod hidden;
mod hub;
mod name;
#[cfg(test)]
mod oe10_tests;
mod peers;
#[cfg(test)]
mod seam_tests;
mod serve;
#[cfg(test)]
mod tests;
pub(crate) mod wire;

#[cfg(any(test, feature = "test-support"))]
pub(crate) use access::SignIn;
pub(crate) use access::{Access, Clock, Ranges};
pub(crate) use authority::Authority;
pub(crate) use desk::Desk;
pub(crate) use hidden::Flags;
pub(crate) use hub::Hub;
use peers::Peers;

use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const PORT: u16 = 443;
const FALLBACK_PORT: u16 = 7443;
const VIEWS: &str = "terminal-views";

pub(crate) struct Aborting(pub(crate) tokio::task::JoinHandle<()>);

impl Drop for Aborting {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(crate) type Feed = Arc<dyn Fn(Arc<Hub>) -> Aborting + Send + Sync>;

pub(crate) struct Phone {
    parts: Parts,
    flags: Arc<Flags>,
    serving: Arc<parking_lot::Mutex<Option<Serving>>>,
    watch: parking_lot::Mutex<Option<Aborting>>,
    peers: Option<Arc<Peers>>,
}

#[derive(Clone)]
struct Parts {
    dir: PathBuf,
    bind: SocketAddr,
    ranges: Ranges,
    access: Arc<Access>,
    hub: Arc<Hub>,
    desk: Arc<Desk>,
    feed: Feed,
    socket: Option<PathBuf>,
    publish: bool,
}

struct Serving {
    _server: serve::Server,
    _bonjour: Option<Aborting>,
    _feed: Aborting,
    _lock: std::fs::File,
}

const RECHECK: std::time::Duration = std::time::Duration::from_millis(500);
const WATCH: std::time::Duration = std::time::Duration::from_secs(2);

impl Phone {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn with_access(
        dir: &Path,
        bind: SocketAddr,
        ranges: Ranges,
        access: Arc<Access>,
        hub: Arc<Hub>,
        desk: Arc<Desk>,
        flags: Arc<Flags>,
        feed: Feed,
    ) -> Self {
        Self {
            parts: Parts {
                dir: dir.to_owned(),
                bind,
                ranges,
                access,
                hub,
                desk,
                feed,
                socket: None,
                publish: false,
            },
            flags,
            serving: Arc::new(parking_lot::Mutex::new(None)),
            watch: parking_lot::Mutex::new(None),
            peers: None,
        }
    }

    pub(crate) fn of_daemon(
        dir: &Path,
        hidden_file: &Path,
        project: &str,
        live: wire::Live,
    ) -> Self {
        let socket = rpc::socket_path().ok();
        let peers = Peers::new(
            dir,
            socket.clone().map(|socket| peers::Entry {
                project: project.to_owned(),
                cwd: live.project.clone(),
                socket,
                hidden: hidden_file.to_owned(),
            }),
        );
        if let Err(err) = peers.register() {
            log::warn!("phone access: this Project is not listed for phone access: {err}");
        }
        let hub = Hub::new(
            Arc::new(wire::Frames),
            Arc::new(wire::Output14(
                Arc::clone(&live.terminals),
                Arc::clone(&peers),
                dir.join(VIEWS),
            )),
        );
        let access = Arc::new(Access::new(Clock::new()));
        let bus = live.bus.clone();
        let announce = bus.clone();
        access.on_change(Arc::new(move || {
            announce.emit(
                contracts::Actor::daemon(),
                contracts::EventData::PhoneChanged,
            );
        }));
        let flags = Arc::new(Flags::open(hidden_file));
        let hidden: desk::Hidden = {
            let flags = Arc::clone(&flags);
            let rail = Arc::clone(&live.rail);
            Arc::new(move |id| {
                !flags.is_empty() && rail.tree().map_or(true, |tree| flags.covers(&tree, id))
            })
        };
        let desk = Desk::among(
            project,
            Arc::new(live),
            peers.clone(),
            Arc::clone(&hub),
            Arc::clone(&access),
            Arc::clone(&hidden),
        );
        let mut phone = Self::with_access(
            dir,
            SocketAddr::from(([0, 0, 0, 0], PORT)),
            Ranges::private(),
            access,
            hub,
            desk,
            flags,
            wire::status_feed(bus, hidden),
        );
        phone.parts.socket = socket;
        phone.parts.publish = true;
        phone.peers = Some(peers);
        phone
    }

    pub(crate) fn elsewhere(&self) -> Option<PathBuf> {
        if self.serving.lock().is_some() || !self.enabled() {
            return None;
        }
        let path = PathBuf::from(
            std::fs::read_to_string(self.parts.dir.join("socket"))
                .ok()?
                .trim(),
        );
        (Some(&path) != self.parts.socket.as_ref()).then_some(path)
    }

    fn switch_file(&self) -> PathBuf {
        self.parts.dir.join("enabled")
    }

    pub(crate) fn enabled(&self) -> bool {
        self.switch_file().exists()
    }

    pub(crate) async fn start(&self) -> io::Result<()> {
        if self.enabled() {
            self.listen().await?;
        }
        Ok(())
    }

    pub(crate) async fn turn_on(&self) -> io::Result<()> {
        std::fs::create_dir_all(&self.parts.dir)?;
        self.listen().await?;
        std::fs::write(self.switch_file(), b"")
    }

    pub(crate) fn set_views(&self, on: bool) -> io::Result<()> {
        let file = self.parts.dir.join(VIEWS);
        if !on {
            return clear(&file);
        }
        std::fs::create_dir_all(&self.parts.dir)?;
        std::fs::write(file, b"")
    }

    pub(crate) fn turn_off(&self) -> io::Result<()> {
        clear(&self.switch_file())?;
        self.watch.lock().take();
        self.serving.lock().take();
        self.parts.access.sign_out_all();
        Ok(())
    }

    async fn listen(&self) -> io::Result<()> {
        if self.serving.lock().is_none() {
            let serving = acquire(&self.parts).await?;
            *self.serving.lock() = serving;
        }
        let mut watch = self.watch.lock();
        if watch.is_none() {
            let (parts, serving) = (self.parts.clone(), Arc::downgrade(&self.serving));
            *watch = Some(Aborting(tokio::spawn(async move {
                let mut ticks = tokio::time::interval(WATCH);
                let mut recheck = tokio::time::interval(RECHECK);
                loop {
                    tokio::select! {
                        _ = ticks.tick() => {}
                        _ = recheck.tick() => {
                            parts.desk.end_hidden().await;
                            parts.desk.follow_restarts().await;
                            continue;
                        }
                    }
                    let Some(serving) = serving.upgrade() else {
                        return;
                    };
                    if !parts.dir.join("enabled").exists() {
                        serving.lock().take();
                        parts.access.sign_out_all();
                    } else if serving.lock().is_none()
                        && let Ok(Some(next)) = acquire(&parts).await
                    {
                        *serving.lock() = Some(next);
                    }
                }
            })));
        }
        Ok(())
    }

    pub(crate) fn address(&self) -> Option<SocketAddr> {
        if let Some(serving) = self.serving.lock().as_ref() {
            return Some(serving._server.address());
        }
        if !self.enabled() {
            return None;
        }
        std::fs::read_to_string(self.parts.dir.join("address"))
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    pub(crate) fn access(&self) -> &Arc<Access> {
        &self.parts.access
    }

    pub(crate) fn add(&self) -> io::Result<contracts::phone::PhoneAdd> {
        let port = self
            .address()
            .ok_or_else(|| io::Error::other("Answer from your phone is off"))?
            .port();
        let plain = self.plain_port().unwrap_or(port);
        let host = name::host_of(&self.parts.dir)
            .or_else(|| {
                serve::local_address().map(|ip| match ip {
                    std::net::IpAddr::V4(v4) => v4.to_string(),
                    std::net::IpAddr::V6(v6) => format!("[{v6}]"),
                })
            })
            .unwrap_or_else(|| "localhost".to_owned());
        let fingerprint = self.fingerprint()?;
        self.parts.access.open_download();
        let sign_in_code = self.parts.access.issue_code();
        let shown = |port: u16, standard: u16| {
            if port == standard {
                String::new()
            } else {
                format!(":{port}")
            }
        };
        let secure = if port == 443 {
            String::new()
        } else {
            format!("?s={port}")
        };
        Ok(contracts::phone::PhoneAdd {
            sign_in_url: format!(
                "http://{host}{}/join{secure}#{sign_in_code}",
                shown(plain, 80)
            ),
            sign_in_code,
            fingerprint,
        })
    }

    fn plain_port(&self) -> Option<u16> {
        if let Some(serving) = self.serving.lock().as_ref() {
            return serving._server.plain_port();
        }
        std::fs::read_to_string(self.parts.dir.join("plain"))
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    pub(crate) async fn disconnect(&self, id: u32) -> bool {
        if !self
            .parts
            .access
            .phones()
            .iter()
            .any(|phone| phone.id == id)
        {
            return false;
        }
        self.parts.desk.end(id).await;
        true
    }

    pub(crate) async fn app_resized(
        &self,
        terminal: &str,
        cols: u16,
        rows: u16,
    ) -> Result<(), rpc::RpcError> {
        self.parts.desk.app_resized(terminal, cols, rows).await
    }

    pub(crate) async fn app_typed(&self, terminal: &str) {
        self.parts.desk.app_typed(terminal).await;
    }

    pub(crate) fn looking(&self) -> Vec<contracts::phone::PhoneLook> {
        let phones = self.parts.access.phones();
        self.parts
            .desk
            .looking()
            .into_iter()
            .filter_map(|(id, agent)| {
                let phone = phones.iter().find(|phone| phone.id == id)?;
                Some(contracts::phone::PhoneLook {
                    phone: id,
                    name: phone.label.clone(),
                    agent,
                })
            })
            .collect()
    }

    pub(crate) fn hidden(&self) -> Vec<String> {
        self.flags.list()
    }

    pub(crate) async fn set_hidden(&self, node: &str, on: bool) -> io::Result<()> {
        self.flags.set(node, on)?;
        self.parts.desk.end_hidden().await;
        self.parts.access.changed();
        Ok(())
    }

    pub(crate) fn fingerprint(&self) -> io::Result<String> {
        Ok(Authority::open(&self.parts.dir)?.fingerprint())
    }
}

const REOPEN_WITHIN: std::time::Duration = std::time::Duration::from_secs(15);

fn clear(flag: &Path) -> io::Result<()> {
    match std::fs::remove_file(flag) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

async fn acquire(parts: &Parts) -> io::Result<Option<Serving>> {
    std::fs::create_dir_all(&parts.dir)?;
    let lock = std::fs::File::create(parts.dir.join("server.lock"))?;
    if lock.try_lock().is_err() {
        return Ok(None);
    }
    let authority = Authority::open(&parts.dir)?;
    parts.access.restore(&parts.dir);
    let names: Vec<String> = parts
        .publish
        .then(|| name::host_of(&parts.dir))
        .flatten()
        .into_iter()
        .collect();
    let start = |bind: SocketAddr| {
        serve::Server::start(
            bind,
            &authority,
            &names,
            serve::Shared {
                access: Arc::clone(&parts.access),
                ranges: parts.ranges.clone(),
                hub: Arc::clone(&parts.hub),
                desk: Arc::clone(&parts.desk),
                certificate: authority.der().to_vec(),
            },
        )
    };
    let mut bound = parts.bind;
    let server = match start(bound).await {
        Err(err)
            if bound.port() == PORT
                && matches!(
                    err.kind(),
                    io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
                ) =>
        {
            bound.set_port(FALLBACK_PORT);
            start(bound).await
        }
        other => other,
    }
    .map_err(|err| in_use(err, bound.port()))?;
    std::fs::write(parts.dir.join("address"), server.address().to_string())?;
    let plain_file = parts.dir.join("plain");
    match server.plain_port() {
        Some(port) => std::fs::write(&plain_file, port.to_string())?,
        None => drop(std::fs::remove_file(&plain_file)),
    }
    let port = server.address().port();
    if !names.is_empty() {
        name::reap_strays();
    }
    let bonjour = name::follow(
        names.first().map(String::as_str),
        serve::local_address,
        move |host, ip| name::Bonjour::publish(host, ip, port).ok(),
    );
    if let Some(socket) = &parts.socket {
        std::fs::write(
            parts.dir.join("socket"),
            socket.as_os_str().as_encoded_bytes(),
        )?;
    }
    let desk = Arc::clone(&parts.desk);
    tokio::spawn(async move {
        tokio::time::sleep(REOPEN_WITHIN).await;
        desk.drop_unviewed();
    });
    let feed = (parts.feed)(Arc::clone(&parts.hub));
    Ok(Some(Serving {
        _server: server,
        _bonjour: bonjour,
        _feed: feed,
        _lock: lock,
    }))
}

fn in_use(err: io::Error, port: u16) -> io::Error {
    if err.kind() != io::ErrorKind::AddrInUse {
        return err;
    }
    let holder = holder_of(port).unwrap_or_else(|| "another process".to_owned());
    io::Error::new(
        io::ErrorKind::AddrInUse,
        format!("Port {port} is in use by {holder}. Quit it, then turn this on again."),
    )
}

fn holder_of(port: u16) -> Option<String> {
    let out = rpc::busy::command("lsof")
        .args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN", "-Fc"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|line| line.strip_prefix('c').map(str::to_owned))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedIn {
    pub id: u32,
    pub label: String,
    pub open: Option<contracts::phone::PhoneOpen>,
    pub last_seen: std::time::Duration,
}

impl crate::Daemon {
    pub(crate) fn phone(&self) -> &Arc<Phone> {
        self.phone.get_or_init(|| {
            let global = crate::data::naming_path(&self.data_dir);
            let dir = global.parent().unwrap_or(&self.data_dir).join("phone");
            let name = self.project.file_name().map_or_else(
                || "Project".into(),
                |name| name.to_string_lossy().into_owned(),
            );
            let live = wire::Live {
                rail: Arc::clone(&self.rail),
                terminals: Arc::clone(&self.terminals),
                agents: self.modules.get("agent").cloned(),
                bus: self.bus.clone(),
                touches: Arc::clone(&self.touches),
                project: self.project.clone(),
            };
            let hidden_file = self.data_dir.join("phone-hidden");
            Arc::new(Phone::of_daemon(&dir, &hidden_file, &name, live))
        })
    }

    pub(crate) async fn relay<T: serde::de::DeserializeOwned>(
        &self,
        method: &str,
        params: impl serde::Serialize,
    ) -> Option<Result<T, rpc::RpcError>> {
        let socket = self.phone().elsewhere()?;
        let client = rpc::Client::connect(&socket).await.ok()?;
        let reply = client.request(method, params).await;
        Some(reply.and_then(|value| serde_json::from_value(value).map_err(rpc::RpcError::internal)))
    }

    pub async fn start_phone(&self) -> io::Result<()> {
        self.phone().start().await
    }

    pub async fn set_phone_access(&self, on: bool) -> io::Result<()> {
        if on {
            self.phone().turn_on().await
        } else {
            self.phone().turn_off()
        }
    }

    pub fn open_phone_download(&self) {
        self.phone().access().open_download();
    }

    pub fn phone_sign_in_code(&self) -> String {
        self.phone().access().issue_code()
    }

    pub fn phone_fingerprint(&self) -> io::Result<String> {
        self.phone().fingerprint()
    }

    pub fn phone_address(&self) -> Option<SocketAddr> {
        self.phone().address()
    }

    pub fn signed_in_phones(&self) -> Vec<SignedIn> {
        self.phone().access().phones()
    }

    pub fn sign_out_phone(&self, id: u32) -> bool {
        self.phone().access().sign_out(id)
    }
}
