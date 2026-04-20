# Review queue

## Awaiting review

- branch `recall/cli-query` @ `ff939a8` (M3-6, worker-1). 382 tests (+17). New `recall query` subcommand: clap-validated prompt/commits/repo/k/include-issues/endpoint/auth-secret/timeout/json flags; POSTs `ContextRequest` to `/v1/context`, parses `ContextResponse`, pretty-prints ranked results block with score/reason/source_type/commits/excerpt/s3, OR raw JSON under `--json`. `--repo` auto-derived from `git remote get-url origin` when omitted. Types redefined locally in cli/ rather than path-depping query-service (CLI is upstream of services per the repo's layering). 9 wiremock integration tests + 8 unit tests; one `#[ignore]`d for the cwd-race origin_repo_slug seam. Wire format locked in by wiremock roundtrip + `serde_json::from_slice`.

## Approved (ready to merge)

(none)

## Needs changes

(none)
