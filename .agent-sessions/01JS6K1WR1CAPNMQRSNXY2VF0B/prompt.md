# Initial prompt

Worker-1, task M0-3 on branch `recall/cli-init`. Scaffold the `cli/` crate and
implement `recall init`:

- New binary crate `recall` (crate `recall-cli`, bin `recall`) under `cli/`.
- Promote `clap` and `time` to workspace deps; add `"cli"` to workspace members.
- Module layout: `cli::{Cli, Command, run}`, `commands::init`, `git`, `session`.
- `recall init --dir/--agent/--model/--tag/--parent` → creates
  `.agent-sessions/<ulid>/{metadata.json,prompt.md,log.md,summary.md}`.
- Validate the generated `metadata.json` via `recall_schema` before writing.
- Given/when/then tests (`should_*`), both unit and a `tempfile`-backed
  integration test that drives the real binary.

Do NOT implement `log`/`summarize`/`link-commits`. One concern per PR.
