# 0041. The sim world keeps the kernel off its programs' memory

The order of the threads in a sim world is fixed only while a thread leaves its CPU at its own waits and nowhere else. The kernel broke that rule in three ways, and each moved the hash of a run (SIM12):

| What made a thread wait | What stops it |
| --- | --- |
| `kcompactd` moved a page of a program while a thread touched it (`migration_entry_wait`) | `isolate::outside` writes `0` to `vm.compaction_proactiveness` and `vm.compact_unevictable_allowed`; the shim locks each program's memory with `mlockall` |
| A program that crashed waited for the helper that reads its core dump, an ordinary process, so the world took all as asleep and moved its clock | `RLIMIT_CORE` is 1, at which Linux starts no helper; at 0 it still does |
| Two worlds on two CPUs read one page of the same program file at once, and one waited for the other's lock on that page (`filemap_fault`) | SIM12 runs with no other test beside it (`.config/nextest.toml`) |

Both parts of the first row are needed. `mlockall` alone left pages of large folios that `kcompactd` still moved. The setting alone does not stop compaction that another program asks for.

The two `vm` settings are the machine's, like the one of ADR 0040, and are left as they were set. The third wait can still reach two worlds that run side by side outside SIM12.

On a server with 6 busy loops on the two CPUs of the test, SIM12 failed 17 of 25 times before and 0 of 50 after.
