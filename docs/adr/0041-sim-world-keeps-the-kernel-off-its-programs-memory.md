# 0041. The sim world keeps the kernel off its programs' memory

The order of the threads in a sim world is fixed only while a thread leaves its CPU at its own waits and nowhere else. The kernel broke that rule in four ways, and each moved the hash of a run (SIM12):

| What made a thread wait | What stops it |
| --- | --- |
| `kcompactd` moved a page of a program while a thread touched it (`migration_entry_wait`) | `isolate::set_machine` writes `0` to `vm.compaction_proactiveness` and `vm.compact_unevictable_allowed`; the shim locks each program's memory with `mlockall` |
| A program that crashed waited for the helper that reads its core dump, an ordinary process, so the world took all as asleep and moved its clock | `RLIMIT_CORE` is 1, at which Linux starts no helper; at 0 it still does |
| A program outside the world, on another CPU, read the same page of `git` or a system library at once, and the world's thread waited for the lock on that page (`filemap_fault`, `filemap_read`) | Each world gets its own copies of those files: `isolate::own_files` mounts them over the originals, in the world's mounts only. SIM12 runs with no other test beside it (`.config/nextest.toml`), since worlds still share `rupd` |
| The machine had dropped a page of `rupd` from memory, and a thread waited while the disk read it back (`filemap_fault`) | `World::start` locks the whole file of each program and of the shim in memory before the program runs; a world no longer finds the programs in `/usr/local/bin` |

Both parts of the first row are needed. `mlockall` alone left pages of large folios that `kcompactd` still moved. The setting alone does not stop compaction that another program asks for.

The two `vm` settings are the machine's, like the one of ADR 0040, and are left as they were set.

One wait is left. When a program outside the world moves a process to another cgroup, a `fork` in the world waits for the kernel's one lock on cgroup membership (`cgroup_css_set_fork`). It made 1 of 291 traced pairs differ on a server that also ran CI jobs. Only a change to how the whole machine mounts its cgroups would stop it, so it stays.

On that server, with 6 busy loops on the two CPUs of the test, SIM12 failed 17 of 25 times before and 0 of 525 after. For 332 of those, two more programs read files without a pause, one of them `git`.
