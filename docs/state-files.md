# State files: writes, corrupt files and JSON Lines

What the board keeps on disk is read as one of three things: **missing** (a first run), **valid**, or **corrupt**. A
corrupt task, counter, batch receipt or budget ledger is an error that names the file; it is never taken for "none",
so a number is not given twice, a receipt is not run again and the ledger is not replaced by a fresh allowance.

## Writes
- Every write goes to a temporary file of its own (`.<name>.<pid>.<n>.tmp`, made with `create_new`) and is renamed over
  the file: it is whole or the old file stays. A failed write removes its temporary file.
- **Critical state** (`task.json`, the `seq` counters, batch receipts, the budget ledger, `inbox.offset`) is also synced:
  the file before the rename, its folder after it (macOS: `F_FULLFSYNC`, with a plain sync only where the file system
  says it has none; any other error is returned). The rename is the commit. A failure before it leaves the old file
  untouched. A failure of the folder's sync leaves the new file in place and returns "written, but not confirmed on
  disk": what it records happened, so nothing repeats it. A batch receipt marks the item `inFlight` first, so a retry
  of the same request id refuses to guess instead of running it again.

## Evidence
What cannot be read is kept as `<file>.corrupt-<hash>` beside it: a read-only copy of its own (for a JSON Lines file,
only the bad line), made once. Nothing reads or writes it again. The corrupt file itself is not changed.

## JSON Lines
`read_lines` returns the valid rows and passes over a bad line. A **position** is the index of a physical line (a piece
between `\n`s; blank and bad lines count). A last line without its newline is at `end`, the position after the last whole
line: it is neither delivered nor passed until it is whole, and a line added after it starts on its own line. The inbox
cursor (`inbox.offset`) is a position, so a bad line neither hides a message nor repeats one. A cursor that cannot be
read stops `take_text` (and counts everything as waiting for `pending_text`).
