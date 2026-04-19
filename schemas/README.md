# Recall schemas

Canonical JSON Schemas (draft 2020-12) for Recall's on-disk and on-wire
artifacts. See `PLAN.md` §3.1 for the session-detail format this directory
formalizes.

## Contents

| File | Purpose |
|---|---|
| `session.v1.json` | Schema for `.agent-sessions/<ulid>/metadata.json`. |
| `fixtures/session_minimal.json` | Minimal valid example — required fields only. |
| `fixtures/session_full.json` | All fields populated (multi-commit, multi-tag, `parent_session_id` set). |
| `fixtures/session_invalid_bad_ulid.json` | Invalid: `session_id` starts with `O` (excluded by Crockford Base32). |
| `fixtures/session_invalid_missing_required.json` | Invalid: `commit_shas` omitted. |
| `fixtures/session_invalid_extra_prop.json` | Invalid: extra top-level property (rejected by `additionalProperties: false`). |

## What the schema covers

`session.v1.json` constrains the structured `metadata.json` file that every
agent writes into `.agent-sessions/<session-ulid>/` alongside `prompt.md`,
`summary.md`, and `log.md`. It is the primary join key between the session
corpus and the git history, via `commit_shas[]`.

Fields and constraints are documented inline in the schema's
`description` properties; the highlights:

- `session_id` / `parent_session_id`: ULID — 26-char Crockford Base32.
- `schema_version`: `const 1`. Bump the filename to `session.v2.json` and
  the const to `2` for any breaking change.
- `agent` / `model`: intentionally free-form non-empty strings (not enums)
  because the agent/model ecosystem grows quickly; an enum would force a
  schema bump for every new tool.
- `commit_shas[]`: 7-40 lowercase hex; short and full SHAs both accepted.
- `repo`: GitHub-style `owner/name`.
- `tags[]`: lowercase `[a-z0-9][a-z0-9-_]{0,63}`, deduped.
- Top-level is `additionalProperties: false` — unknown fields hard-fail.

## Validating

### With `ajv` (Node)

```bash
npx ajv-cli validate \
    --spec=draft2020 \
    -s schemas/session.v1.json \
    -d schemas/fixtures/session_minimal.json
```

(`ajv-cli` needs `ajv-formats` for `format: date-time` to be enforced;
omit it and the format check becomes an annotation rather than an error,
which matches draft 2020-12's default.)

### With `jsonschema` (Python)

```bash
jsonschema -i schemas/fixtures/session_minimal.json schemas/session.v1.json
```

A proper Rust validator crate (built on `jsonschema` or `valico`) lands
in **M0-2** and will be the authoritative check in CI. Until then, the
fixtures above serve as the golden test vectors — every validator
implementation must accept the two valid fixtures and reject the three
invalid ones.

## Version policy

- **No breaking changes to v1.** Additive, optional fields only.
- Any field removal, type change, or tightened required-set is a
  breaking change. Breaking changes produce `session.v2.json` with
  `schema_version: 2` and a clear migration note in `state/decisions.md`.
- Consumers must handle mixed `schema_version` values during rollouts
  (see `PLAN.md` §7 risk 4).
