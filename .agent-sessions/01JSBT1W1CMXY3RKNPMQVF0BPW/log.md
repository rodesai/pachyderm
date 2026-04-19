# Log

## 2026-04-19T19:23:20Z

post-rename smoke: init + manual rename to pinned ULID worked; metadata validates

## 2026-04-19T19:23:27Z

Read PLAN.md §3.7, EXECUTION.md §0, and all four cli/src/commands/*.rs to ground the doc in what the CLI actually does.

## 2026-04-19T19:24:47Z

Tested `recall log --file /dev/null --session <ulid>` as a re-validation trick (per my draft): it works (metadata validates) but leaves an empty log block — bad UX. Replaced the draft's suggestion with `recall link-commits --append` (no new SHAs since started_at = no-op union).

## 2026-04-19T19:25:02Z

Drafted ## Session artifacts (dogfood) section in CLAUDE.md: Why + init/log/summarize/link-commits commands + dogfood rules + schema reference + M5-2 placeholder for recall query.
