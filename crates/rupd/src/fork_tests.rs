//! FK5977a–FK5977e: `data.fork` on real SQLite files in a temporary data folder.
use super::*;
use crate::tests::ask;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;

struct Live {
    _tmp: tempfile::TempDir,
    data: PathBuf,
    /// The two Projects' keys.
    keys: [String; 2],
    daemon: Daemon,
    _others: Vec<Daemon>,
}

impl Live {
    fn project(&self, key: &str) -> PathBuf {
        self.data.join("projects").join(key)
    }

    fn fork_dir(&self, name: &str) -> PathBuf {
        self._tmp.path().join("forks").join(name)
    }
}

fn seed(dir: &Path, tag: &str) {
    let db = Connection::open(dir.join("project.db")).unwrap();
    for n in 0..2 {
        db.execute(
            "INSERT INTO nodes(kind,name,parent,ord) VALUES('agent',?1,NULL,?2)",
            rusqlite::params![format!("{tag}-agent{n}"), n],
        )
        .unwrap();
    }
    let ids: Vec<i64> = db
        .prepare("SELECT id FROM nodes WHERE kind='agent' ORDER BY id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for id in &ids {
        db.execute(
            "INSERT INTO messages(from_actor,to_id,kind,body,status,at) VALUES('{\"kind\":\"user\",\"id\":\"you\",\"parent\":null}',?1,'note',?2,'delivered',1)",
            rusqlite::params![id.to_string(), format!("{tag} message to {id}")],
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("agents")).unwrap();
        std::fs::write(dir.join(format!("agents/{id}.settings.json")), "{}").unwrap();
    }
    db.execute(
        "INSERT INTO todos(title,body,created_at) VALUES(?1,'b',1)",
        [format!("{tag} todo")],
    )
    .unwrap();
    db.execute(
        "INSERT INTO pads(key,name,text,updated_at) VALUES('p','note','text',1)",
        [],
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("pads")).unwrap();
    std::fs::write(dir.join("pads/note.md"), "text").unwrap();
    db.execute(
        "INSERT INTO touches(actor_kind,actor_id,verb,item,at) VALUES('user','you','add','todo:1',1)",
        [],
    )
    .unwrap();
}

fn live() -> Live {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let mut keys = Vec::new();
    let mut daemons = Vec::new();
    for tag in ["alpha", "beta"] {
        let project = tmp.path().join(tag);
        std::fs::create_dir_all(&project).unwrap();
        let opened = Daemon::open_project(&project, &data).unwrap().0;
        let dir = data::project_data(&data, &project).unwrap();
        seed(&dir, tag);
        keys.push(dir.file_name().unwrap().to_string_lossy().into_owned());
        daemons.push(opened);
    }
    let keys = [keys.remove(0), keys.remove(0)];
    // Let each Daemon's startup writes land: the checksums below are taken with them idle.
    std::thread::sleep(std::time::Duration::from_millis(500));
    Live {
        _tmp: tmp,
        data,
        keys,
        daemon: daemons.remove(0),
        _others: daemons,
    }
}

async fn fork(live: &Live, folder: &Path, extra: Value) -> Value {
    let mut params = json!({"name":"Try","colour":"teal","path":folder});
    params
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    ask(
        &live.daemon,
        &json!({"id":1,"method":"data.fork","params":params}).to_string(),
    )
    .await
}

fn count(db: &Path, table: &str) -> i64 {
    Connection::open(db)
        .unwrap()
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

/// Every file under `root` with its checksum.
fn same(a: &BTreeMap<PathBuf, String>, b: &BTreeMap<PathBuf, String>, when: &str) {
    // `-shm` is SQLite's shared-memory index, which any reader takes a read mark in; it holds no data.
    let changed: Vec<_> = a
        .keys()
        .chain(b.keys())
        .filter(|k| !k.to_string_lossy().ends_with("-shm") && a.get(*k) != b.get(*k))
        .collect();
    assert!(changed.is_empty(), "{when}: {changed:?}");
}

fn checksums(root: &Path) -> BTreeMap<PathBuf, String> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let rel = path.strip_prefix(root).unwrap().to_owned();
            if path.is_dir() {
                out.insert(rel, String::new());
                walk(root, &path, out);
            } else {
                let sum = Sha256::digest(std::fs::read(&path).unwrap());
                out.insert(rel, format!("{sum:x}"));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

#[tokio::test]
async fn fk5977a_the_full_copy_reads_back_through_a_second_daemon() {
    let live = live();
    let folder = live.fork_dir("all");
    let reply = fork(&live, &folder, json!({})).await;
    let result = &reply["result"];
    assert_eq!(result["projects"].as_array().unwrap().len(), 2, "{reply}");
    for key in &live.keys {
        let (from, to) = (live.project(key), folder.join("projects").join(key));
        for table in ["todos", "pads", "messages", "touches", "nodes"] {
            assert_eq!(
                count(&from.join("project.db"), table),
                count(&to.join("project.db"), table),
                "{table}"
            );
        }
        assert_eq!(
            std::fs::read_to_string(to.join("pads/note.md")).unwrap(),
            "text"
        );
        assert_eq!(std::fs::read_dir(to.join("agents")).unwrap().count(), 2);
    }
    // The same Project folder opens its copy.
    let second = Daemon::open(&folder.join("projects").join(&live.keys[0]))
        .unwrap()
        .0;
    let todos = ask(
        &second,
        &json!({"id":1,"method":"todo.list","params":null}).to_string(),
    )
    .await;
    assert!(
        todos["result"].to_string().contains("alpha todo"),
        "{todos}"
    );
}

/// FOP5978b: an owner record names a Terminal of the live App, so the copy holds none.
#[tokio::test]
async fn fop5978b_the_copy_carries_no_owner_record() {
    let live = live();
    let owners = live.project(&live.keys[0]).join("owners");
    std::fs::create_dir_all(&owners).unwrap();
    std::fs::write(owners.join("1.json"), "{}").unwrap();
    let folder = live.fork_dir("owners");
    let reply = fork(&live, &folder, json!({})).await;
    assert!(reply.get("error").is_none(), "{reply}");
    let copy = folder.join("projects").join(&live.keys[0]);
    assert!(copy.join("project.db").is_file());
    assert!(!copy.join("owners").exists(), "an owner record was copied");
}

#[tokio::test]
async fn fk5977a_a_folder_inside_around_or_filled_is_refused_and_writes_nothing() {
    let live = live();
    for folder in [
        live.data.join("projects/inner"),
        live.data.parent().unwrap().to_path_buf(),
    ] {
        let reply = fork(&live, &folder, json!({})).await;
        assert_eq!(reply["error"]["code"], code::INVALID_PARAMS, "{reply}");
    }
    let filled = live.fork_dir("filled");
    std::fs::create_dir_all(&filled).unwrap();
    std::fs::write(filled.join("mine"), "x").unwrap();
    let reply = fork(&live, &filled, json!({})).await;
    assert_eq!(reply["error"]["code"], code::INVALID_PARAMS, "{reply}");
    assert_eq!(std::fs::read_dir(&filled).unwrap().count(), 1);
    assert!(!live.data.join("projects/inner").exists());
}

#[tokio::test]
async fn fk5977b_each_pick_leaves_out_exactly_what_it_names() {
    let live = live();
    let key = &live.keys[0];
    let agent: i64 = count(&live.project(key).join("project.db"), "nodes");
    assert_eq!(agent, 2);
    let first: i64 = Connection::open(live.project(key).join("project.db"))
        .unwrap()
        .query_row("SELECT min(id) FROM nodes", [], |r| r.get(0))
        .unwrap();
    let folder = live.fork_dir("picked");
    let picks = json!({"projects":[{"key":key,"agents":[first.to_string()],"todos":false,"pads":false,"messages":false,"history":false}]});
    let reply = fork(&live, &folder, picks).await;
    assert!(reply.get("error").is_none(), "{reply}");
    let to = folder.join("projects").join(key);
    let db = to.join("project.db");
    assert!(!folder.join("projects").join(&live.keys[1]).exists());
    assert_eq!(count(&db, "nodes"), 1);
    assert_eq!(count(&db, "todos"), 0);
    assert_eq!(count(&db, "pads"), 0);
    assert_eq!(count(&db, "messages"), 0);
    assert_eq!(count(&db, "touches"), 0);
    assert!(!to.join("pads").exists());
    let files: Vec<_> = std::fs::read_dir(to.join("agents")).unwrap().collect();
    assert_eq!(files.len(), 1);

    // An unpicked Agent has no row, launch file or Message.
    let folder = live.fork_dir("one-agent");
    let reply = fork(
        &live,
        &folder,
        json!({"name":"Solo","colour":"pink","projects":[{"key":key,"agents":[first.to_string()]}]}),
    )
    .await;
    assert!(reply.get("error").is_none(), "{reply}");
    let db = folder.join("projects").join(key).join("project.db");
    assert_eq!(count(&db, "nodes"), 1);
    assert_eq!(count(&db, "messages"), 1);
    assert_eq!(count(&db, "todos"), 1);
}

/// A Fork of the first live Project keeping only its first Agent, after `extra` ran on the live
/// folder; returns the live folder, the copied database and the kept Agent's id.
async fn fork_keeping_first(extra: &str) -> (Live, PathBuf, i64) {
    let live = live();
    let key = &live.keys[0];
    let db = live.project(key).join("project.db");
    let conn = Connection::open(&db).unwrap();
    let ids: Vec<i64> = conn
        .prepare("SELECT id FROM nodes WHERE kind='agent' ORDER BY id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let (kept, left) = (ids[0], ids[1]);
    let actor = |id: i64| format!("{{\"kind\":\"agent\",\"id\":\"{id}\",\"parent\":null}}");
    conn.execute("DELETE FROM todos", []).unwrap();
    conn.execute("DELETE FROM messages", []).unwrap();
    for (n, owner) in [(0, Some(left)), (1, Some(kept)), (2, None)] {
        conn.execute(
            "INSERT INTO todos(title,body,created_at,owner,pos) VALUES(?1,'b',1,?2,?3)",
            rusqlite::params![format!("todo {n}"), owner.map(actor), n],
        )
        .unwrap();
    }
    for (from, to) in [(left, kept), (kept, left), (kept, kept)] {
        conn.execute(
            "INSERT INTO messages(from_actor,to_id,kind,body,status,at) VALUES(?1,?2,'note',?3,'delivered',1)",
            rusqlite::params![actor(from), to.to_string(), extra],
        )
        .unwrap();
    }
    drop(conn);
    let folder = live.fork_dir("left-out");
    let picks = json!({"projects":[{"key":key,"agents":[kept.to_string()]}]});
    let reply = fork(&live, &folder, picks).await;
    assert!(reply.get("error").is_none(), "{reply}");
    let copy = folder.join("projects").join(key).join("project.db");
    (live, copy, kept)
}

#[tokio::test]
async fn fop5978e_left_out_agent_todo_is_unassigned() {
    let (_live, db, kept) = fork_keeping_first("m").await;
    let rows: Vec<(String, Option<String>)> = Connection::open(db)
        .unwrap()
        .prepare("SELECT title, owner FROM todos ORDER BY pos")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0], ("todo 0".into(), None));
    assert!(
        rows[1]
            .1
            .as_deref()
            .unwrap()
            .contains(&format!("\"{kept}\""))
    );
    assert_eq!(rows[2], ("todo 2".into(), None));
}

#[tokio::test]
async fn fop5978e_left_out_agent_messages_are_dropped() {
    let (_live, db, kept) = fork_keeping_first("m").await;
    let rows: Vec<(String, String)> = Connection::open(db)
        .unwrap()
        .prepare("SELECT from_actor, to_id FROM messages")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1, kept.to_string());
    assert!(rows[0].0.contains(&format!("\"{kept}\"")));
}

#[tokio::test]
async fn fk5977b_an_unknown_key_or_agent_is_refused_and_writes_nothing() {
    let live = live();
    for picks in [
        json!({"projects":[{"key":"nope-0000"}]}),
        json!({"projects":[{"key":live.keys[0],"agents":["9999"]}]}),
    ] {
        let folder = live.fork_dir("bad");
        let reply = fork(&live, &folder, picks).await;
        assert_eq!(reply["error"]["code"], code::INVALID_PARAMS, "{reply}");
        assert!(!folder.exists());
    }
}

#[tokio::test]
async fn fk5977c_a_fork_racing_a_writer_is_whole_and_holds_every_finished_row() {
    let live = live();
    let db = live.project(&live.keys[0]).join("project.db");
    // Kept open without checkpoints, so the WAL holds committed rows the main file lacks.
    let pinned = Connection::open(&db).unwrap();
    pinned.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    pinned
        .execute(
            "INSERT INTO todos(title,body,created_at) VALUES('wal','b',1)",
            [],
        )
        .unwrap();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (started, wrote) = std::sync::mpsc::channel();
    let handle = std::thread::spawn({
        let (stop, db) = (stop.clone(), db.clone());
        move || {
            let writer = Connection::open(&db).unwrap();
            let mut rows = 0;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                writer
                    .execute(
                        "INSERT INTO todos(title,body,created_at) VALUES('w','b',1)",
                        [],
                    )
                    .unwrap();
                rows += 1;
                if rows == 50 {
                    started.send(()).unwrap();
                }
                std::thread::yield_now();
            }
        }
    });
    wrote.recv().unwrap();
    let finished = count(&db, "todos");
    let folder = live.fork_dir("race");
    let reply = fork(&live, &folder, json!({})).await;
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    handle.join().unwrap();
    assert!(reply.get("error").is_none(), "{reply}");
    let copy = folder
        .join("projects")
        .join(&live.keys[0])
        .join("project.db");
    let check: String = Connection::open(&copy)
        .unwrap()
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(check, "ok");
    assert!(count(&copy, "todos") >= finished);
}

#[tokio::test]
async fn fk5977d_the_record_holds_the_name_colour_source_and_picks() {
    let live = live();
    let folder = live.fork_dir("rec");
    let picks = json!({"projects":[{"key":live.keys[0],"todos":false}]});
    let reply = fork(&live, &folder, picks.clone()).await;
    assert!(reply.get("error").is_none(), "{reply}");
    let record: Value =
        serde_json::from_str(&std::fs::read_to_string(folder.join("fork.json")).unwrap()).unwrap();
    assert_eq!(record["name"], "Try");
    assert_eq!(record["colour"], "teal");
    assert_eq!(
        record["source"],
        live.data.canonicalize().unwrap().to_str().unwrap()
    );
    assert!(record["created_ms"].as_u64().unwrap() > 0);
    assert_eq!(record["projects"][0]["key"], live.keys[0]);
    assert_eq!(record["projects"][0]["todos"], false);
}

#[tokio::test]
async fn fk5977d_a_bad_colour_or_name_is_refused_with_nothing_written() {
    let live = live();
    let folder = live.fork_dir("refused");
    for (name, colour) in [("Try", "mauve"), ("", "red"), ("tab\there", "red")] {
        let params = json!({"name":name,"colour":colour,"folder":folder});
        let reply = ask(
            &live.daemon,
            &json!({"id":1,"method":"data.fork","params":params}).to_string(),
        )
        .await;
        assert_eq!(reply["error"]["code"], code::INVALID_PARAMS, "{reply}");
    }
    let long = "x".repeat(41);
    let reply = fork(&live, &folder, json!({"name":long})).await;
    assert_eq!(reply["error"]["code"], code::INVALID_PARAMS, "{reply}");
    assert!(!folder.exists());
}

#[tokio::test]
async fn fk5977d_a_failed_copy_removes_the_folder_it_made() {
    let live = live();
    // A database the copy cannot read.
    std::fs::write(
        live.project(&live.keys[1]).join("broken.db"),
        "not sqlite at all",
    )
    .unwrap();
    let folder = live.fork_dir("fails");
    let reply = fork(&live, &folder, json!({})).await;
    assert_eq!(reply["error"]["code"], code::INTERNAL, "{reply}");
    assert!(!folder.exists());
}

#[tokio::test]
async fn fk5977e_the_live_folder_is_unchanged_by_a_fork_and_by_a_write_in_it() {
    // No Daemon is open on the live folder: its own writes are not the Fork's.
    let live = live();
    let Live {
        data,
        keys,
        _tmp,
        daemon,
        _others,
    } = live;
    drop((daemon, _others));
    let params = |name: &str, projects: Option<Vec<contracts::data::ForkProject>>| {
        request(contracts::data::ForkParams {
            name: name.into(),
            colour: if name == "full" {
                contracts::data::ForkColour::Teal
            } else {
                contracts::data::ForkColour::Pink
            },
            path: _tmp
                .path()
                .join("forks")
                .join(name)
                .to_string_lossy()
                .into_owned(),
            projects,
        })
    };
    let before = checksums(&data);
    let picked =
        vec![serde_json::from_value(json!({"key":keys[0],"agents":"none","pads":false})).unwrap()];
    for (name, projects) in [("full", None), ("picked", Some(picked))] {
        crate::fork::fork(&data, &params(name, projects)).unwrap();
        same(&checksums(&data), &before, name);
    }
    let copy = Daemon::open(&_tmp.path().join("forks/full/projects").join(&keys[0]))
        .unwrap()
        .0;
    let added = ask(
        &copy,
        &json!({"id":1,"method":"todo.create","params":{"title":"in the fork"}}).to_string(),
    )
    .await;
    assert!(added.get("error").is_none(), "{added}");
    same(&checksums(&data), &before, "after a write in the Fork");
}

#[tokio::test]
async fn fk5977f_a_database_at_rest_gains_no_wal_or_shm_from_a_fork() {
    let Live {
        data,
        keys,
        _tmp,
        daemon,
        _others,
    } = live();
    drop((daemon, _others));
    // Checkpoint and close every database so only the `.db` files remain.
    let mut dbs = vec![];
    for key in &keys {
        for entry in std::fs::read_dir(data.join("projects").join(key)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "db") {
                dbs.push(path);
            }
        }
    }
    for db in &dbs {
        let conn = Connection::open(db).unwrap();
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
        // The Daemon's handles outlive its drop here; the truncated side files hold nothing.
        for suffix in ["-wal", "-shm"] {
            let mut side = db.as_os_str().to_owned();
            side.push(suffix);
            let _ = std::fs::remove_file(side);
        }
    }
    let before = checksums(&data);
    assert!(
        before.keys().all(|k| {
            let name = k.to_string_lossy();
            !name.ends_with("-wal") && !name.ends_with("-shm")
        }),
        "fixture still holds a side file: {before:?}"
    );
    let picked = vec![serde_json::from_value(json!({"key":keys[0],"agents":"all"})).unwrap()];
    for (name, projects) in [("full", None), ("picked", Some(picked))] {
        let params = request(contracts::data::ForkParams {
            name: name.into(),
            colour: if name == "full" {
                contracts::data::ForkColour::Teal
            } else {
                contracts::data::ForkColour::Pink
            },
            path: _tmp
                .path()
                .join("forks")
                .join(name)
                .to_string_lossy()
                .into_owned(),
            projects,
        });
        crate::fork::fork(&data, &params).unwrap();
        assert_eq!(checksums(&data), before, "{name}");
    }
    let copy = _tmp.path().join("forks/full/projects").join(&keys[0]);
    assert_eq!(count(&copy.join("project.db"), "nodes"), 2);
}

fn request(params: contracts::data::ForkParams) -> crate::fork::ForkRequest {
    params.try_into().unwrap()
}

#[test]
fn c6629a_a_bad_fork_name_fails_to_parse() {
    let parse = |name: &str| {
        rpc::params::<crate::fork::ForkRequest>(
            json!({"name": name, "colour": "teal", "path": "/tmp/x"}),
        )
    };
    for bad in ["", &"x".repeat(41), "a\nb"] {
        let err = parse(bad).unwrap_err();
        assert_eq!(err.code, rpc::code::INVALID_PARAMS);
        assert!(
            err.message
                .contains("A Fork name is 1 to 40 characters with no control character.")
        );
    }
    parse("x").unwrap();
    parse(&"x".repeat(40)).unwrap();
}

#[tokio::test]
async fn ai7152c_data_fork_refuses_a_name_or_colour_another_app_has_and_writes_nothing() {
    let live = live();
    let first = live.fork_dir("first");
    let made = fork(&live, &first, json!({"name":"main","colour":"red"})).await;
    assert!(made.get("error").is_none(), "{made}");
    let before = checksums(&live.data);
    let refused = |reply: &Value, text: &str| {
        assert_eq!(reply["error"]["code"], rpc::code::INVALID_PARAMS, "{reply}");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(message.contains(text), "{message}");
    };
    let second = live.fork_dir("second");
    let reply = fork(&live, &second, json!({"name":"MAIN ","colour":"green"})).await;
    refused(
        &reply,
        &format!("is held by the Fork at {}", first.display()),
    );
    let reply = fork(&live, &second, json!({"name":"Other","colour":"violet"})).await;
    refused(&reply, "colour violet is held by Dev");
    let reply = fork(&live, &second, json!({"name":"main","colour":"red"})).await;
    refused(&reply, "name \"main\" is held");
    refused(&reply, "colour red is held");
    assert!(!second.exists());
    assert_eq!(checksums(&live.data), before);
    let free = fork(&live, &second, json!({"name":"Other","colour":"green"})).await;
    assert!(free.get("error").is_none(), "{free}");
    // Dev's own first make takes `Dev` and `violet`; a second, elsewhere, is refused.
    let dev = live.fork_dir("dev");
    let made = fork(&live, &dev, json!({"name":"Dev","colour":"violet"})).await;
    assert!(made.get("error").is_none(), "{made}");
    let again = fork(
        &live,
        &live.fork_dir("dev-2"),
        json!({"name":"Dev","colour":"violet"}),
    )
    .await;
    assert_eq!(again["error"]["code"], rpc::code::INVALID_PARAMS, "{again}");
}

/// Make `key`'s `project.db` one `storage::connect` refuses: a newer `user_version` missing a table, or a column
/// the migrations do not build.
fn refuse(live: &Live, key: &str, newer: bool) {
    let db = Connection::open(live.project(key).join("project.db")).unwrap();
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
    if newer {
        // A newer build's database that lacks what this build needs.
        db.execute_batch("DROP TABLE touches").unwrap();
        db.pragma_update(None, "user_version", 9999).unwrap();
    } else {
        db.execute_batch("ALTER TABLE todos ADD COLUMN branch_only TEXT")
            .unwrap();
    }
}

fn folder_keys(root: &Path) -> Vec<String> {
    let mut keys: Vec<String> = std::fs::read_dir(root.join("projects"))
        .map(|dir| {
            dir.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    keys.sort();
    keys
}

#[tokio::test]
async fn fk7159a_a_refused_project_is_left_out_and_listed() {
    let live = live();
    let [open, other] = live.keys.clone();
    // Two more Projects, each refused for its own cause.
    let mut refused = Vec::new();
    for (n, newer) in [(0, true), (1, false)] {
        let key = format!("zz-refused-{n}");
        let dir = live.project(&key);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(
            live.project(&open).join("project.db"),
            dir.join("project.db"),
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("agents")).unwrap();
        std::fs::write(dir.join("agents/1.settings.json"), "{}").unwrap();
        refuse(&live, &key, newer);
        refused.push(key);
    }
    let folder = live.fork_dir("refusal");
    let reply = fork(&live, &folder, json!({})).await;
    let result = &reply["result"];
    assert!(result.is_object(), "{reply}");
    let listed: Vec<&str> = result["refused"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        listed,
        refused.iter().map(String::as_str).collect::<Vec<_>>()
    );
    for r in result["refused"].as_array().unwrap() {
        assert!(!r["cause"].as_str().unwrap().is_empty(), "{r}");
    }
    let mut want = vec![open.clone(), other];
    want.sort();
    assert_eq!(folder_keys(&folder), want);
    let record: Value =
        serde_json::from_str(&std::fs::read_to_string(folder.join("fork.json")).unwrap()).unwrap();
    assert!(record["projects"].is_null(), "{record}");
    assert_eq!(
        count(
            &folder.join("projects").join(&open).join("project.db"),
            "todos"
        ),
        1
    );
}

#[tokio::test]
async fn fk7159a_every_project_refused_still_succeeds_and_a_read_error_still_fails() {
    let live = live();
    for key in live.keys.clone() {
        refuse(&live, &key, true);
    }
    let folder = live.fork_dir("none");
    let reply = fork(&live, &folder, json!({})).await;
    assert_eq!(
        reply["result"]["refused"].as_array().unwrap().len(),
        2,
        "{reply}"
    );
    assert_eq!(reply["result"]["projects"].as_array().unwrap().len(), 0);
    assert!(folder_keys(&folder).is_empty());

    let live = live_with_broken();
    let folder = live.fork_dir("fails");
    let reply = fork(&live, &folder, json!({})).await;
    assert_eq!(reply["error"]["code"], code::INTERNAL, "{reply}");
    assert!(!folder.exists());
}

fn live_with_broken() -> Live {
    let live = live();
    std::fs::write(live.project(&live.keys[1]).join("broken.db"), "not sqlite").unwrap();
    live
}

#[tokio::test]
async fn fk7159b_a_picked_refused_project_fails_the_call() {
    let live = live();
    let [open, bad] = live.keys.clone();
    refuse(&live, &bad, true);
    let folder = live.fork_dir("picked");
    let reply = fork(&live, &folder, json!({"projects":[{"key":bad}]})).await;
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(message.contains(&bad), "{reply}");
    assert!(!folder.exists());
    let reply = fork(&live, &folder, json!({"projects":[{"key":open}]})).await;
    assert_eq!(
        reply["result"]["refused"].as_array().unwrap().len(),
        0,
        "{reply}"
    );
}

/// Four Projects in the live folder, with a `projects.json` over them and two paths the Fork lacks.
fn with_projects_json(live: &Live) -> (Vec<String>, Vec<Daemon>) {
    let mut paths: Vec<String> = ["alpha", "beta"]
        .iter()
        .map(|t| live._tmp.path().join(t).to_string_lossy().into_owned())
        .collect();
    let mut daemons = Vec::new();
    for tag in ["gamma", "delta"] {
        let project = live._tmp.path().join(tag);
        std::fs::create_dir_all(&project).unwrap();
        daemons.push(Daemon::open_project(&project, &live.data).unwrap().0);
        paths.push(project.to_string_lossy().into_owned());
    }
    let gone = live._tmp.path().join("gone").to_string_lossy().into_owned();
    let open = [&paths[2], &paths[0], &paths[3], &paths[1]];
    let recent = [&paths[1], &gone, &paths[3], &paths[0], &paths[2]];
    let file = json!({
        "open": open, "recent": recent,
        "names": {paths[0].clone(): "Roundup", paths[3].clone(): "Last"},
        "extra": 7,
    });
    std::fs::write(live.data.join("projects.json"), file.to_string()).unwrap();
    (paths, daemons)
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[tokio::test]
async fn fk5977g_the_fork_keeps_the_open_projects_in_live_order_with_their_names() {
    let live = live();
    let (paths, _daemons) = with_projects_json(&live);
    let before = std::fs::read(live.data.join("projects.json")).unwrap();
    let full = live.fork_dir("full");
    assert!(fork(&live, &full, json!({})).await["result"].is_object());
    let got = read_json(&full.join("projects.json"));
    // Only the Project the Fork lacks (`gone`) drops out; every other entry keeps its place.
    assert_eq!(got["open"], json!([paths[2], paths[0], paths[3], paths[1]]));
    assert_eq!(
        got["recent"],
        json!([paths[1], paths[3], paths[0], paths[2]])
    );
    assert_eq!(
        got["names"],
        json!({paths[0].clone(): "Roundup", paths[3].clone(): "Last"})
    );
    assert_eq!(got["extra"], 7);

    let picked = live.fork_dir("picked");
    let pick = json!({"name":"Two","colour":"pink","projects":[{"key":live.keys[1]},{"key":live.keys[0]}]});
    assert!(fork(&live, &picked, pick).await["result"].is_object());
    let got = read_json(&picked.join("projects.json"));
    assert_eq!(got["open"], json!([paths[0], paths[1]]));
    assert_eq!(got["recent"], json!([paths[1], paths[0]]));
    assert_eq!(got["names"], json!({paths[0].clone(): "Roundup"}));
    assert_eq!(
        std::fs::read(live.data.join("projects.json")).unwrap(),
        before
    );
}

#[tokio::test]
async fn fk5977g_no_live_file_gives_no_fork_file_and_an_unparsable_one_is_refused() {
    let live = live();
    let none = live.fork_dir("none");
    assert!(fork(&live, &none, json!({})).await["result"].is_object());
    assert!(!none.join("projects.json").exists());

    std::fs::write(live.data.join("projects.json"), "{not json").unwrap();
    let bad = live.fork_dir("bad");
    let reply = fork(&live, &bad, json!({})).await;
    assert_eq!(reply["error"]["code"], rpc::code::INVALID_PARAMS);
    assert!(!bad.exists());
}
