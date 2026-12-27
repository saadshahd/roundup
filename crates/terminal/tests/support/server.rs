use std::collections::HashMap;
use std::io::{self, BufRead, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{Queued, Store, lock, new_core, pause, serve, spawn_thread};

const ADMITTED: &[u8; 1] = b"\n";
const FIRST_CLIENT: Duration = Duration::from_secs(10);

struct Server {
    home: PathBuf,
    stores: Mutex<HashMap<String, Arc<Store>>>,
    open: Mutex<HashMap<u64, (Arc<Store>, UnixStream)>>,
    clients: AtomicU64,
}

pub(super) fn listen(home: PathBuf) -> io::Result<()> {
    let listener = UnixListener::bind(home.join("herdr-core.sock"))?;
    std::fs::write(home.join("herdr-core.pid"), std::process::id().to_string())?;
    let server = Arc::new(Server {
        home,
        stores: Mutex::default(),
        open: Mutex::default(),
        clients: AtomicU64::new(0),
    });
    let watched = Arc::clone(&server);
    spawn_thread(move || watched.watch());
    for stream in listener.incoming().flatten() {
        let server = Arc::clone(&server);
        spawn_thread(move || {
            let mut input = io::BufReader::new(stream);
            let mut session = String::new();
            if input.read_line(&mut session).is_ok() {
                server.admit(input, session.trim());
            }
        });
    }
    Ok(())
}

impl Server {
    fn admit(self: &Arc<Self>, mut input: io::BufReader<UnixStream>, session: &str) {
        let (store, client) = {
            let mut stores = lock(&self.stores);
            let store = self.store(&mut stores, session);
            let client = self.register(&store, input.get_ref());
            (store, client)
        };
        if self.answer_at_socket(&store, session).is_ok()
            && input.get_mut().write_all(ADMITTED).is_ok()
        {
            self.welcome(store, input, client);
        }
    }

    fn register(&self, store: &Arc<Store>, stream: &UnixStream) -> u64 {
        let client = self.clients.fetch_add(1, Ordering::SeqCst);
        if let Ok(stream) = stream.try_clone() {
            lock(&self.open).insert(client, (Arc::clone(store), stream));
        }
        client
    }

    fn store(&self, stores: &mut HashMap<String, Arc<Store>>, session: &str) -> Arc<Store> {
        let shared = session.contains("-test-");
        let name = if shared { "shared" } else { session };
        stores.retain(|_, store| !store.stopped.load(Ordering::Relaxed));
        let silent = self.home.join(format!("herdr-core-silent-{name}"));
        let store = stores.entry(name.to_owned()).or_insert_with(|| {
            Arc::new(Store {
                silent,
                ..Store::default()
            })
        });
        Arc::clone(store)
    }

    fn answer_at_socket(self: &Arc<Self>, store: &Arc<Store>, session: &str) -> io::Result<()> {
        let state = self.home.join(".local/state/herdr-core").join(session);
        let socket = state.join(format!("{session}.sock"));
        let mut sockets = lock(&store.sockets);
        if sockets.contains(&socket) && socket.exists() {
            return Ok(());
        }
        std::fs::create_dir_all(&state)?;
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket)?;
        sockets.push(socket);
        let (server, store) = (Arc::clone(self), Arc::clone(store));
        spawn_thread(move || {
            for stream in listener.incoming().flatten() {
                if store.stopped.load(Ordering::Relaxed) {
                    return;
                }
                let (server, store) = (Arc::clone(&server), Arc::clone(&store));
                spawn_thread(move || {
                    let client = server.register(&store, &stream);
                    server.welcome(store, io::BufReader::new(stream), client);
                });
            }
        });
        Ok(())
    }

    fn welcome(&self, store: Arc<Store>, mut input: io::BufReader<UnixStream>, client: u64) {
        let Ok(writer) = input.get_ref().try_clone() else {
            return;
        };
        let core = new_core(Box::new(Queued::new(writer)), store);
        let _ = serve(&core, &mut input);
        core.end();
        lock(&core.attached).clear();
        for t in lock(&core.store.terminals).values() {
            lock(&t.live)
                .channels
                .retain(|(c, _)| !Arc::ptr_eq(c, &core));
        }
        lock(&self.open).remove(&client);
    }

    fn watch(&self) {
        let began = Instant::now();
        let mut kept = false;
        let upgrade = self.home.join("herdr-core-upgrade");
        loop {
            let restarts = upgrade.exists();
            for (store, stream) in lock(&self.open).values() {
                if restarts || store.stopped.load(Ordering::Relaxed) {
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                }
            }
            if restarts {
                let _ = std::fs::remove_file(self.home.join("herdr-core-refuse-saves"));
                let _ = std::fs::remove_file(&upgrade);
            }
            let keeps = self.home.join("herdr-core-persist").exists();
            if kept && !keeps {
                lock(&self.stores).values().for_each(|store| store.reap());
                std::process::exit(0);
            }
            if !keeps {
                self.end_unused(began);
            }
            kept = keeps;
            pause(20);
        }
    }

    fn end_unused(&self, began: Instant) {
        let mut stores = lock(&self.stores);
        let open = lock(&self.open);
        stores.retain(|_, store| {
            let used = open.values().any(|(held, _)| Arc::ptr_eq(held, store));
            if !used {
                store.stop();
            }
            used
        });
        let met = self.clients.load(Ordering::SeqCst) > 0;
        if open.is_empty() && (met || began.elapsed() > FIRST_CLIENT) {
            std::process::exit(0);
        }
    }
}

pub(super) fn proxy(home: &Path, session: &str) -> io::Result<()> {
    use std::os::unix::process::CommandExt;
    std::fs::create_dir_all(home.join(".local/state/herdr-core").join(session))?;
    let socket = home.join("herdr-core.sock");
    let starting = home.join("herdr-core-starting");
    let mut started = false;
    let stream = loop {
        if let Ok(mut stream) = UnixStream::connect(&socket)
            && writeln!(stream, "{session}").is_ok()
            && stream.read_exact(&mut [0]).is_ok()
        {
            break stream;
        }
        if !started
            && std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&starting)
                .is_ok()
        {
            let _ = std::fs::remove_file(&socket);
            std::process::Command::new(std::env::current_exe()?)
                .arg("serve")
                .arg(home)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .process_group(0)
                .spawn()?;
            started = true;
        }
        pause(20);
    };
    if started {
        let _ = std::fs::remove_file(&starting);
    }
    let mut up = stream.try_clone()?;
    spawn_thread(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut up);
        let _ = up.shutdown(std::net::Shutdown::Both);
    });
    let mut down = stream;
    let mut out = io::stdout().lock();
    let mut buf = [0u8; 8192];
    while let Ok(n) = down.read(&mut buf) {
        if n == 0 || buf.get(..n).is_none_or(|b| out.write_all(b).is_err()) || out.flush().is_err()
        {
            break;
        }
    }
    Ok(())
}
