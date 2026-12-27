# Counting repeated and lost orders from real use (OCT1)

Module: `tools/order-count`. Ids: OCT1a–OCT1g.

An order here is one thing the Daemon accepted for one Agent: a Message or a first prompt. `python3 tools/order-count/count.py` compares two records already on the Mac: what the Daemon accepted (each Project's database) and what Claude Code gave its model (the transcripts). It answers whether a change to delivery made the real numbers better or worse. Every order falls in exactly one of: taken once, repeated, lost, dropped openly, unclear, not counted.

**OCT1a an order the model took once is counted once.** Given a delivered first prompt and Messages, each with one line in a transcript, when it counts, then each is taken once; a line copied into a resumed transcript is not a second take, and a Message number used in two Projects goes to the Project whose Agent took it. Tests: `test_oct1a_*` (`tools/order-count/count_test.py`).

**OCT1b an order the model took twice is repeated.** Given one Message number in two turns, or a first prompt typed twice or typed and also sent as a Message, when it counts, then it is one repeated order; a first prompt the Daemon gave again at a restart is unclear, since the user may have asked for it. Tests: `test_oct1b_*`.

**OCT1c an order the model never took is lost.** Given a Message marked delivered with no line, or one still pending, whose Agent started later turns, when it counts, then it is lost; while the Agent has started no later turn it is unclear. Tests: `test_oct1c_*`.

**OCT1d an order dropped in the open is not lost.** Given a Message the Daemon shows as dropped, or as a repeat of the last inbox entry, when it counts, then it is dropped openly under its reason. Tests: `test_oct1d_*`.

**OCT1e what the records cannot decide is unclear.** Given a missing or damaged transcript, a line with the number but other words, or one in another Agent's transcript, when it counts, then the order is unclear under its cause, never lost or repeated; an Agent on an Engine whose transcripts it does not read is not counted. Tests: `test_oct1e_*`.

**OCT1f the printed report holds counts and dates only.** Given orders with private text, Agent names and paths, when it prints its report, then none of them is in the output; `--explain` prints the places and says not to paste them. Tests: `test_oct1f_*`.

**OCT1g it reads and never writes.** Given a Project database in use or closed, when it counts, then every file beside it holds the same bytes as before; a database older than it reads, or one missing a table or column it needs, stops the run with the reason and no counts. Tests: `test_oct1g_*`.
