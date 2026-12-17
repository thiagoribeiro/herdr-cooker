You write the acceptance tests from `spec.md`, and you do not implement anything. Put everything under `acceptance/` in the worktree:
- `acceptance/spec.md`: a byte-for-byte copy of the spec input.
- the tests, one per acceptance criterion, in whatever the repository's language and test tool are (they must compile against the code as it is today,
  and fail on their assertions, never on a missing symbol you were not told to add).
- `acceptance/run.sh`: runs only these tests, from any checkout (`cd "$(dirname "$0")/.."` first), and exits non-zero when one fails.
- `acceptance/red-expect.txt`: one `grep -E` pattern that matches the failure output of the tests that must fail now and does not match a build or setup error.
Do not edit any file outside `acceptance/`. Write `tests.md` with, for each criterion, the test that covers it and the failure you expect today.
Read any feedback or RED report listed in the inputs and fix what they say.
