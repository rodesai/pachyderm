//! Merge / rerank step for `POST /v1/context`.
//!
//! Per PLAN §3.6 "Merge":
//! > Score = max(semantic_score, normalized_commit_score) + 0.1 bonus if both
//! > branches contributed.
//! > Truncate to k.
//! > Decorate with excerpts from S3 (pre-fetched summaries are small enough
//! > to fetch synchronously).
//!
//! This module owns the merge math (max + bonus, dedupe by `source_id`,
//! sort, truncate). The S3 excerpt decoration step is intentionally NOT
//! here — it lives in [`crate::routes::post_context`] so the merge function
//! stays pure / sync and trivially testable. Routes calls
//! [`merge_branches`] then fans out the excerpt fetches in parallel via
//! `futures::future::join_all`.
//!
//! ## Dedup key choice
//!
//! Both the semantic branch (see `crate::semantic::hit_to_context_result`)
//! and the commit branch (see `crate::commit_branch::run_commit_branch`)
//! populate `ContextResult.source_id` with the session ULID (or, for
//! issues, the issue dedupe-key). Dedup-by-`source_id` is therefore the
//! exact key PLAN §3.6 calls out for — it identifies the underlying
//! ingested document, NOT the per-chunk vector id.
//!
//! Two semantic hits for the same `source_id` (e.g. the summary chunk and
//! the prompt chunk of the same session) collapse to a single result; we
//! keep the one with the highest score and propagate its `source_type`.
//! The commit branch never emits more than one result per `source_id` by
//! construction.

use crate::types::ContextResult;

/// Merge the semantic + commit branch outputs into a single ranked list.
///
/// Behavior per PLAN §3.6:
/// 1. Union by `source_id` — two results sharing a `source_id` collapse
///    into one, taking the higher-scored result's `source_type` /
///    `started_at` / `commits` / placeholder excerpt fields. Commit-side
///    fields (`commits`, `s3_url`) are merged across branches so a
///    semantic-only hit picks up its commit-branch sibling's commit list.
/// 2. Score = `max(semantic_score, commit_score) + 0.1` bonus if BOTH
///    branches contributed an entry for the same `source_id`.
/// 3. `reason` = `"both"` when both branches contributed, otherwise
///    propagated from the surviving branch (`"vector"` or `"commit"`).
/// 4. Sort by `score` descending.
/// 5. Truncate to `k` entries.
///
/// `semantic` and `commit` are taken by value because we move fields out
/// of the entries; copies would burn allocations the caller doesn't need
/// to keep.
#[must_use]
pub fn merge_branches(
    semantic: Vec<ContextResult>,
    commit: Vec<ContextResult>,
    k: usize,
) -> Vec<ContextResult> {
    use std::collections::HashMap;

    // `ordered_keys` keeps a stable iteration order before we sort by
    // score — useful for tests/debug; the sort below is the canonical
    // ordering, this just keeps inserts deterministic so an `assert_eq!`
    // on a tied-score case is reproducible.
    let mut ordered_keys: Vec<String> = Vec::new();
    let mut by_source_id: HashMap<String, Merged> = HashMap::new();

    for r in semantic {
        let key = r.source_id.clone();
        if !by_source_id.contains_key(&key) {
            ordered_keys.push(key.clone());
        }
        by_source_id.entry(key).or_default().observe_semantic(r);
    }
    for r in commit {
        let key = r.source_id.clone();
        if !by_source_id.contains_key(&key) {
            ordered_keys.push(key.clone());
        }
        by_source_id.entry(key).or_default().observe_commit(r);
    }

    let mut out: Vec<ContextResult> = ordered_keys
        .into_iter()
        .filter_map(|k| by_source_id.remove(&k))
        .map(Merged::into_context_result)
        .collect();

    // Sort by score descending. `partial_cmp` on f32 returns None only for
    // NaN; merge scores are finite by construction so we treat NaN as
    // equal defensively rather than unwrap. Stable sort preserves the
    // insertion-order tiebreak.
    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    out.truncate(k);
    out
}

/// One under-construction merged entry. Tracks per-branch contribution so
/// the final reason / bonus can be computed once both branches have been
/// observed.
#[derive(Default)]
struct Merged {
    semantic: Option<ContextResult>,
    commit: Option<ContextResult>,
}

impl Merged {
    fn observe_semantic(&mut self, r: ContextResult) {
        // Multiple semantic hits for the same source_id (e.g. summary +
        // prompt chunk of the same session) collapse to the highest-scored
        // entry. The lower-scored hit's commits/excerpt are dropped — they
        // would duplicate the higher one's anyway.
        match self.semantic.take() {
            None => self.semantic = Some(r),
            Some(prev) => {
                self.semantic = Some(if r.score > prev.score { r } else { prev });
            }
        }
    }

    fn observe_commit(&mut self, r: ContextResult) {
        // Commit branch is dedup'd-by-session by construction (see
        // `commit_branch::run_commit_branch`), so the second-call case is
        // pathological — keep highest defensively.
        match self.commit.take() {
            None => self.commit = Some(r),
            Some(prev) => {
                self.commit = Some(if r.score > prev.score { r } else { prev });
            }
        }
    }

    fn into_context_result(self) -> ContextResult {
        match (self.semantic, self.commit) {
            (Some(s), Some(c)) => merge_both(s, c),
            (Some(s), None) => s,
            (None, Some(c)) => c,
            // Unreachable: an entry is only inserted when at least one
            // branch contributes. Build an empty result as a fallback so
            // we never panic on an unexpected state.
            (None, None) => ContextResult {
                source_type: String::new(),
                source_id: String::new(),
                score: 0.0,
                reason: String::new(),
                commits: Vec::new(),
                summary_excerpt: String::new(),
                s3_url: String::new(),
                started_at: String::new(),
            },
        }
    }
}

/// Combine a semantic and a commit hit for the same `source_id` per
/// PLAN §3.6: max-of-scores + 0.1 bonus, `reason = "both"`. Pick the
/// semantic hit's `source_type` / `started_at` (semantic carries the
/// chunk's `source_type` which is more informative than the commit branch's
/// uniform `session_summary`); merge `commits` (semantic may have one
/// commit attribute, commit branch carries the full matched list — union
/// preserves both); prefer the commit branch's `s3_url` since the commit
/// branch already populates it from the DDB `s3_prefix`.
fn merge_both(semantic: ContextResult, commit: ContextResult) -> ContextResult {
    let max_score = if semantic.score >= commit.score {
        semantic.score
    } else {
        commit.score
    };
    let mut commits = semantic.commits;
    for c in commit.commits {
        if !commits.contains(&c) {
            commits.push(c);
        }
    }
    let s3_url = if commit.s3_url.is_empty() {
        semantic.s3_url
    } else {
        commit.s3_url
    };
    let started_at = if semantic.started_at.is_empty() {
        commit.started_at
    } else {
        semantic.started_at
    };
    let source_type = if semantic.source_type.is_empty() {
        commit.source_type
    } else {
        semantic.source_type
    };
    ContextResult {
        source_type,
        source_id: semantic.source_id,
        score: max_score + BOTH_BRANCHES_BONUS,
        reason: "both".to_string(),
        commits,
        summary_excerpt: String::new(), // M3-4 routes-step decorates from S3.
        s3_url,
        started_at,
    }
}

/// Bonus added to the merged score when both branches contributed an entry
/// for the same `source_id`. PLAN §3.6 specifies "+ 0.1 bonus".
pub const BOTH_BRANCHES_BONUS: f32 = 0.1;

#[cfg(test)]
mod tests {
    use super::*;

    fn result(reason: &str, source_id: &str, score: f32) -> ContextResult {
        ContextResult {
            source_type: "session_summary".into(),
            source_id: source_id.into(),
            score,
            reason: reason.into(),
            commits: vec![],
            summary_excerpt: String::new(),
            s3_url: String::new(),
            started_at: String::new(),
        }
    }

    #[test]
    fn should_union_by_source_id_across_branches() {
        // given — semantic and commit branches both hit `01JS_X`. They
        // must collapse to ONE entry, not two.
        let semantic = vec![
            result("vector", "01JS_X", 0.5),
            result("vector", "01JS_Y", 0.4),
        ];
        let commit = vec![
            result("commit", "01JS_X", 0.7),
            result("commit", "01JS_Z", 0.3),
        ];

        // when
        let out = merge_branches(semantic, commit, 100);

        // then — three unique source_ids: X (in both), Y (semantic only), Z (commit only).
        assert_eq!(out.len(), 3);
        let ids: Vec<&str> = out.iter().map(|r| r.source_id.as_str()).collect();
        assert!(ids.contains(&"01JS_X"));
        assert!(ids.contains(&"01JS_Y"));
        assert!(ids.contains(&"01JS_Z"));
    }

    #[test]
    fn should_score_by_max_of_both_branches_plus_0_1_bonus_when_both_contributed() {
        // given — `01JS_X` in both branches; semantic 0.5, commit 0.7.
        // Expected: max(0.5, 0.7) + 0.1 = 0.8.
        let semantic = vec![result("vector", "01JS_X", 0.5)];
        let commit = vec![result("commit", "01JS_X", 0.7)];

        // when
        let out = merge_branches(semantic, commit, 100);

        // then
        assert_eq!(out.len(), 1);
        assert!(
            (out[0].score - 0.8).abs() < 1e-6,
            "expected 0.7 + 0.1 = 0.8, got {}",
            out[0].score
        );
    }

    #[test]
    fn should_keep_reason_vector_when_only_semantic_hit() {
        // given
        let semantic = vec![result("vector", "01JS_S", 0.6)];
        let commit: Vec<ContextResult> = vec![];

        // when
        let out = merge_branches(semantic, commit, 100);

        // then
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].reason, "vector");
        assert!((out[0].score - 0.6).abs() < 1e-6, "no bonus on solo branch");
    }

    #[test]
    fn should_keep_reason_commit_when_only_commit_hit() {
        // given
        let semantic: Vec<ContextResult> = vec![];
        let commit = vec![result("commit", "01JS_C", 0.4)];

        // when
        let out = merge_branches(semantic, commit, 100);

        // then
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].reason, "commit");
        assert!((out[0].score - 0.4).abs() < 1e-6);
    }

    #[test]
    fn should_set_reason_both_when_both_branches_contributed() {
        // given
        let semantic = vec![result("vector", "01JS_BOTH", 0.5)];
        let commit = vec![result("commit", "01JS_BOTH", 0.6)];

        // when
        let out = merge_branches(semantic, commit, 100);

        // then
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].reason, "both");
    }

    #[test]
    fn should_sort_by_score_desc_before_truncation() {
        // given — three entries with scores 0.3, 0.9, 0.6.
        let semantic = vec![
            result("vector", "low", 0.3),
            result("vector", "high", 0.9),
            result("vector", "mid", 0.6),
        ];
        let commit: Vec<ContextResult> = vec![];

        // when — k=100 keeps everything; ordering is what we're testing.
        let out = merge_branches(semantic, commit, 100);

        // then
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].source_id, "high");
        assert_eq!(out[1].source_id, "mid");
        assert_eq!(out[2].source_id, "low");
    }

    #[test]
    fn should_truncate_to_k_after_merging() {
        // given — 3 unique semantic + 2 unique commit = 5 total; k=2 must
        // truncate to the top 2.
        let semantic = vec![
            result("vector", "v1", 0.9),
            result("vector", "v2", 0.5),
            result("vector", "v3", 0.4),
        ];
        let commit = vec![result("commit", "c1", 0.85), result("commit", "c2", 0.6)];

        // when
        let out = merge_branches(semantic, commit, 2);

        // then — top 2 by score: v1 (0.9), c1 (0.85).
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].source_id, "v1");
        assert_eq!(out[1].source_id, "c1");
    }

    #[test]
    fn should_collapse_duplicate_semantic_hits_for_same_source_id() {
        // given — two semantic hits on the same source_id (e.g. summary +
        // prompt chunks of the same session). The merge should keep the
        // higher-scored one.
        let semantic = vec![
            result("vector", "01JS_X", 0.4),
            result("vector", "01JS_X", 0.8),
        ];
        let commit: Vec<ContextResult> = vec![];

        // when
        let out = merge_branches(semantic, commit, 100);

        // then
        assert_eq!(out.len(), 1);
        assert!((out[0].score - 0.8).abs() < 1e-6);
    }

    #[test]
    fn should_apply_bonus_with_max_when_semantic_higher() {
        // given — semantic 0.9, commit 0.2 → max=0.9, +0.1 = 1.0.
        let semantic = vec![result("vector", "01JS_X", 0.9)];
        let commit = vec![result("commit", "01JS_X", 0.2)];

        // when
        let out = merge_branches(semantic, commit, 100);

        // then
        assert_eq!(out.len(), 1);
        assert!((out[0].score - 1.0).abs() < 1e-6, "got {}", out[0].score);
    }

    #[test]
    fn should_merge_commits_from_both_branches_when_dedup_hit() {
        // given — semantic carries commit "abc", commit branch carries
        // ["def", "ghi"] for the same source_id. After merge: union.
        let semantic_hit = ContextResult {
            commits: vec!["abc".into()],
            ..result("vector", "01JS_X", 0.5)
        };
        let commit_hit = ContextResult {
            commits: vec!["def".into(), "ghi".into()],
            ..result("commit", "01JS_X", 0.6)
        };

        // when
        let out = merge_branches(vec![semantic_hit], vec![commit_hit], 100);

        // then
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].commits, vec!["abc", "def", "ghi"]);
    }
}
