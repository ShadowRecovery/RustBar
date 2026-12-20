use crate::config::{current_unix_secs, FrecencyEntry};
use crate::math;
use crate::model::{EntryKind, IndexEntry, SearchResult};
use std::collections::HashMap;
use std::path::Path;

const FRECENCY_HALF_LIFE_SECS: f64 = 7.0 * 86_400.0;

/// In-memory index and fast ranker with time-decayed frecency, acronym matching, and highlight spans.
#[derive(Debug, Default)]
pub struct SearchIndex {
    entries: Vec<IndexEntry>,
    mru: HashMap<String, FrecencyEntry>,
}

impl SearchIndex {
    pub fn new(entries: Vec<IndexEntry>, mru: HashMap<String, FrecencyEntry>) -> Self {
        Self { entries, mru }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries_slice(&self) -> &[IndexEntry] {
        &self.entries
    }

    pub fn replace_entries(&mut self, entries: Vec<IndexEntry>) {
        self.entries = entries;
    }

    /// Inserts or updates a single file/directory entry incrementally (used by directory watchers).
    pub fn upsert_entry(&mut self, entry: IndexEntry) {
        let target_lower = entry.launch_target.to_ascii_lowercase();
        if let Some(existing) = self.entries.iter_mut().find(|e| {
            matches!(e.kind, EntryKind::File | EntryKind::Dir)
                && e.launch_target.to_ascii_lowercase() == target_lower
        }) {
            *existing = entry;
        } else {
            self.entries.push(entry);
        }
    }

    /// Removes indexed `File`/`Dir` entries matching `path` or living underneath directory `path`.
    pub fn remove_path(&mut self, path: &str) -> usize {
        let norm = path.trim_end_matches(['\\', '/']).to_ascii_lowercase();
        if norm.is_empty() {
            return 0;
        }
        let before = self.entries.len();
        self.entries.retain(|e| {
            if !matches!(e.kind, EntryKind::File | EntryKind::Dir) {
                return true;
            }
            let target = e.launch_target.trim_end_matches(['\\', '/']).to_ascii_lowercase();
            if target == norm {
                return false;
            }
            if target.starts_with(&norm) {
                if let Some(&b) = target.as_bytes().get(norm.len()) {
                    if b == b'\\' || b == b'/' {
                        return false;
                    }
                }
            }
            true
        });
        before - self.entries.len()
    }

    pub fn record_launch(&mut self, mru_key: &str) {
        self.record_launch_at(mru_key, current_unix_secs());
    }

    pub fn record_launch_at(&mut self, mru_key: &str, now_unix: u64) {
        if mru_key.is_empty() {
            return;
        }
        let entry = self.mru.entry(mru_key.to_string()).or_insert(FrecencyEntry {
            count: 0,
            last_used: now_unix,
        });
        entry.count = entry.count.saturating_add(1);
        entry.last_used = now_unix;
    }

    pub fn mru_snapshot(&self) -> HashMap<String, FrecencyEntry> {
        self.mru.clone()
    }

    /// Queries the index with instant calculator, command, URL, path, and web fallbacks.
    pub fn query(
        &self,
        raw_query: &str,
        max_results: usize,
        enable_web_fallback: bool,
    ) -> Vec<SearchResult> {
        self.query_scoped(raw_query, max_results, enable_web_fallback, None)
    }

    /// Queries the index, optionally scoped to entries under `scope_dir`.
    pub fn query_scoped(
        &self,
        raw_query: &str,
        max_results: usize,
        enable_web_fallback: bool,
        scope_dir: Option<&str>,
    ) -> Vec<SearchResult> {
        self.query_scoped_at(
            raw_query,
            max_results,
            enable_web_fallback,
            scope_dir,
            current_unix_secs(),
        )
    }

    /// Deterministic version of `query_scoped` using an explicit `now_unix` timestamp.
    pub fn query_scoped_at(
        &self,
        raw_query: &str,
        max_results: usize,
        enable_web_fallback: bool,
        scope_dir: Option<&str>,
        now_unix: u64,
    ) -> Vec<SearchResult> {
        let max_results = max_results.max(1);
        let trimmed = raw_query.trim();
        let scope_lower = scope_dir
            .map(|s| s.trim_end_matches(['\\', '/']).to_lowercase())
            .filter(|s| !s.is_empty());

        if trimmed.is_empty() {
            return self.empty_query_results_at(max_results, scope_lower.as_deref(), now_unix);
        }

        let mut results: Vec<SearchResult> = Vec::with_capacity(max_results + 2);

        // Live calculator & unit/base converter evaluation
        if let Some(answer) = math::try_eval(trimmed) {
            results.push(SearchResult {
                entry: IndexEntry::new(
                    format!("= {answer}"),
                    format!("Calculator ({trimmed}) - Enter or Tab to copy"),
                    answer,
                    EntryKind::Calc,
                ),
                score: 10_000,
                match_indices: Vec::new(),
            });
        }

        // Direct command prefix: `>ipconfig /all`
        if let Some(cmd) = trimmed.strip_prefix('>').map(str::trim) {
            if !cmd.is_empty() {
                results.push(SearchResult {
                    entry: IndexEntry::new(
                        format!("Run: {cmd}"),
                        "Execute command in Windows shell (CMD)",
                        cmd.to_string(),
                        EntryKind::Command,
                    ),
                    score: 9_000,
                    match_indices: Vec::new(),
                });
            }
        }

        // Direct URL
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            results.push(SearchResult {
                entry: IndexEntry::new(
                    trimmed.to_string(),
                    "Open URL in default browser",
                    trimmed.to_string(),
                    EntryKind::Url,
                ),
                score: 8_500,
                match_indices: Vec::new(),
            });
        }

        // Explicit web search prefix: `? query`
        if let Some(web_q) = trimmed.strip_prefix('?').map(str::trim) {
            if !web_q.is_empty() {
                results.push(web_search_result(web_q, 9_500));
                results.truncate(max_results);
                return results;
            }
        }

        // Direct filesystem path check (e.g. C:\Projects or \\server\share)
        if looks_like_windows_path(trimmed) {
            let p = Path::new(trimmed);
            let kind = if p.is_dir() {
                EntryKind::Dir
            } else {
                EntryKind::File
            };
            results.push(SearchResult {
                entry: IndexEntry::new(
                    trimmed.to_string(),
                    "Open local path",
                    trimmed.to_string(),
                    kind,
                ),
                score: 8_000,
                match_indices: Vec::new(),
            });
        }

        let query_lower = trimmed.to_lowercase();
        let mut matched: Vec<(i32, usize, Vec<usize>)> = Vec::new();

        for (idx, entry) in self.entries.iter().enumerate() {
            if let Some(scope) = scope_lower.as_deref() {
                if !entry_in_scope(entry, scope) {
                    continue;
                }
            }
            if let Some((base_score, spans)) =
                score_match_with_spans(&query_lower, &entry.name, &entry.path_lower)
            {
                let frecency = self
                    .mru
                    .get(&entry.mru_key)
                    .map(|f| frecency_boost(f, now_unix))
                    .unwrap_or(0);
                let total = base_score + entry.kind.rank_boost() + frecency;
                matched.push((total, idx, spans));
            }
        }

        matched.sort_unstable_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| self.entries[a.1].name.len().cmp(&self.entries[b.1].name.len()))
                .then_with(|| self.entries[a.1].name_lower.cmp(&self.entries[b.1].name_lower))
        });

        let remaining = max_results.saturating_sub(results.len());
        for (score, idx, match_indices) in matched.into_iter().take(remaining) {
            results.push(SearchResult {
                entry: self.entries[idx].clone(),
                score,
                match_indices,
            });
        }

        if enable_web_fallback && results.len() < 3 && results.len() < max_results {
            results.push(web_search_result(trimmed, -100));
        }

        results.truncate(max_results);
        results
    }

    fn empty_query_results_at(
        &self,
        max_results: usize,
        scope_lower: Option<&str>,
        now_unix: u64,
    ) -> Vec<SearchResult> {
        let mut ranked: Vec<(i32, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(idx, entry)| {
                if let Some(scope) = scope_lower {
                    if !entry_in_scope(entry, scope) {
                        return None;
                    }
                    return Some((entry.kind.rank_boost(), idx));
                }
                let boost = self
                    .mru
                    .get(&entry.mru_key)
                    .filter(|f| f.count > 0)
                    .map(|f| frecency_boost(f, now_unix))
                    .unwrap_or(0);
                if boost > 0 {
                    Some((1_000 + boost * 2 + entry.kind.rank_boost(), idx))
                } else if matches!(
                    entry.kind,
                    EntryKind::App | EntryKind::UwpApp | EntryKind::Action
                ) {
                    Some((entry.kind.rank_boost(), idx))
                } else {
                    None
                }
            })
            .collect();

        ranked.sort_unstable_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| self.entries[a.1].name_lower.cmp(&self.entries[b.1].name_lower))
        });

        ranked
            .into_iter()
            .take(max_results)
            .map(|(score, idx)| SearchResult {
                entry: self.entries[idx].clone(),
                score,
                match_indices: Vec::new(),
            })
            .collect()
    }
}

/// Computes time-decayed frecency boost in `[0, 280]` from a `FrecencyEntry` and current timestamp.
pub fn frecency_boost(entry: &FrecencyEntry, now_unix: u64) -> i32 {
    if entry.count == 0 {
        return 0;
    }
    if entry.last_used == 0 {
        // Legacy MRU entry without timestamp: gentle baseline boost until next launch upgrades it.
        return (entry.count as i32 * 8).clamp(4, 60);
    }
    let age_secs = now_unix.saturating_sub(entry.last_used) as f64;
    let decay = 0.5_f64.powf(age_secs / FRECENCY_HALF_LIFE_SECS);
    let freq_part = (entry.count.min(100) as f64) * 24.0 * decay;
    let recency_bonus = if age_secs < 3_600.0 {
        80.0
    } else if age_secs < 86_400.0 {
        50.0
    } else if age_secs < FRECENCY_HALF_LIFE_SECS {
        25.0 * decay
    } else {
        0.0
    };
    (freq_part + recency_bonus).round().clamp(0.0, 280.0) as i32
}

fn entry_in_scope(entry: &IndexEntry, scope_lower: &str) -> bool {
    if !matches!(entry.kind, EntryKind::File | EntryKind::Dir | EntryKind::Recent) {
        return false;
    }
    if entry.path_lower == scope_lower {
        return false;
    }
    entry.path_lower.starts_with(scope_lower)
        && entry
            .path_lower
            .as_bytes()
            .get(scope_lower.len())
            .map(|&b| b == b'\\' || b == b'/')
            .unwrap_or(false)
}

fn web_search_result(query: &str, score: i32) -> SearchResult {
    let encoded = url_encode(query);
    SearchResult {
        entry: IndexEntry::new(
            format!("Search web for \"{query}\""),
            "Open default browser search",
            format!("https://duckduckgo.com/?q={encoded}"),
            EntryKind::WebSearch,
        ),
        score,
        match_indices: Vec::new(),
    }
}

fn looks_like_windows_path(s: &str) -> bool {
    let b = s.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
        || s.starts_with("\\\\")
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for byte in s.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Scores a lowercase query against lowercase name and path (backwards-compatible wrapper).
pub fn score_match(query_lower: &str, name_lower: &str, path_lower: &str) -> Option<i32> {
    score_match_with_spans(query_lower, name_lower, path_lower).map(|(s, _)| s)
}

#[inline]
fn is_separator(c: char) -> bool {
    matches!(c, ' ' | '-' | '_' | '.' | '(' | '[' | '/' | '\\' | ':')
}

/// Computes `(score, matched_char_indices_in_name)` for `query_lower` against `name` and `path_lower`.
pub fn score_match_with_spans(
    query_lower: &str,
    name: &str,
    path_lower: &str,
) -> Option<(i32, Vec<usize>)> {
    if query_lower.is_empty() {
        return Some((0, Vec::new()));
    }

    let q_chars: Vec<char> = query_lower
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    let t_orig: Vec<char> = name.chars().collect();
    let t_low: Vec<char> = t_orig
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();

    let n_len = t_low.len();
    let q_len = q_chars.len();
    let len_penalty = (n_len as i32).min(60);

    // 1. Exact name match
    if t_low == q_chars {
        return Some((1000 - len_penalty, (0..n_len).collect()));
    }

    // 2. Prefix match
    if n_len >= q_len && t_low[..q_len] == q_chars[..] {
        return Some((760 - len_penalty, (0..q_len).collect()));
    }

    // Precompute word-boundary / camelCase boundary flags for each char in `name`
    let boundaries: Vec<bool> = (0..n_len)
        .map(|i| {
            if i == 0 {
                !is_separator(t_orig[0])
            } else {
                let prev = t_orig[i - 1];
                let curr = t_orig[i];
                (is_separator(prev) && !is_separator(curr))
                    || (prev.is_lowercase() && curr.is_uppercase())
            }
        })
        .collect();

    // 3. Acronym match (word initials + camelCase initials, e.g. `vsc` -> Visual Studio Code, `tm` -> Task Manager)
    if q_len >= 2 {
        let acronym_indices: Vec<usize> = boundaries
            .iter()
            .enumerate()
            .filter_map(|(i, &is_b)| if is_b { Some(i) } else { None })
            .collect();
        if acronym_indices.len() >= q_len {
            let acronym_chars: Vec<char> = acronym_indices.iter().map(|&i| t_low[i]).collect();
            if acronym_chars[..q_len] == q_chars[..] {
                return Some((700 - len_penalty, acronym_indices[..q_len].to_vec()));
            }
            if let Some(sub_pos) = subsequence_in_chars(&q_chars, &acronym_chars) {
                let indices = sub_pos.into_iter().map(|ai| acronym_indices[ai]).collect();
                return Some((560 - len_penalty, indices));
            }
        }
    }

    // 4. Contiguous substring match in name (preferring word boundary)
    if n_len >= q_len {
        let mut first_mid: Option<usize> = None;
        for pos in 0..=(n_len - q_len) {
            if t_low[pos..pos + q_len] == q_chars[..] {
                if boundaries[pos] {
                    return Some((620 - len_penalty, (pos..pos + q_len).collect()));
                }
                if first_mid.is_none() {
                    first_mid = Some(pos);
                }
            }
        }
        if let Some(pos) = first_mid {
            return Some((
                480 - (pos as i32).min(40) - len_penalty,
                (pos..pos + q_len).collect(),
            ));
        }
    }

    // 5. Optimal fuzzy subsequence match in name (with boundary + consecutive bonuses)
    if let Some((fuzzy, spans)) = optimal_fuzzy_score(&q_chars, &t_low, &boundaries) {
        return Some((fuzzy - len_penalty, spans));
    }

    // 6. Fallback substring match in path/subtitle
    if !path_lower.is_empty() && path_lower.contains(query_lower) {
        return Some((140 - len_penalty / 2, Vec::new()));
    }

    None
}

fn subsequence_in_chars(query: &[char], target: &[char]) -> Option<Vec<usize>> {
    let mut out = Vec::with_capacity(query.len());
    let mut ti = 0;
    for &qc in query {
        let mut found = None;
        while ti < target.len() {
            if target[ti] == qc {
                found = Some(ti);
                ti += 1;
                break;
            }
            ti += 1;
        }
        out.push(found?);
    }
    Some(out)
}

fn optimal_fuzzy_score(
    q: &[char],
    t: &[char],
    boundaries: &[bool],
) -> Option<(i32, Vec<usize>)> {
    if q.is_empty() || t.len() < q.len() {
        return None;
    }
    // Use greedy fallback for unusually long strings to bound allocation
    if q.len() > 24 || t.len() > 160 {
        return greedy_fuzzy_score(q, t, boundaries);
    }

    let ql = q.len();
    let tl = t.len();
    const NEG_INF: i32 = i32::MIN / 4;

    // dp[qi][ti] = best score matching q[0..=qi] ending at t[ti]
    let mut dp = vec![vec![NEG_INF; tl]; ql];
    let mut prev = vec![vec![usize::MAX; tl]; ql];

    for ti in 0..tl {
        if t[ti] == q[0] {
            let mut s = 220;
            if boundaries[ti] {
                s += 28;
            }
            if ti == 0 {
                s += 12;
            } else {
                s -= (ti as i32).min(24);
            }
            dp[0][ti] = s;
        }
    }

    for qi in 1..ql {
        // Track best predecessor from row qi-1
        let mut best_non_adj_score = NEG_INF;
        let mut best_non_adj_idx = usize::MAX;

        for ti in qi..tl {
            // Update non-adjacent best using ti - 2 (when ti >= 2)
            if ti >= 2 && dp[qi - 1][ti - 2] > best_non_adj_score {
                best_non_adj_score = dp[qi - 1][ti - 2];
                best_non_adj_idx = ti - 2;
            }
            // Decay non-adjacent slightly for distance? Actually small constant gap penalty
            if t[ti] != q[qi] {
                continue;
            }
            let boundary_bonus = if boundaries[ti] { 28 } else { 0 };

            // Candidate 1: adjacent match (ti - 1)
            let adj_prev = dp[qi - 1][ti - 1];
            let adj_cand = if adj_prev > NEG_INF {
                adj_prev + 22 + boundary_bonus
            } else {
                NEG_INF
            };

            // Candidate 2: non-adjacent match (best <= ti - 2)
            let non_adj_cand = if best_non_adj_score > NEG_INF {
                let gap = (ti - 1 - best_non_adj_idx) as i32;
                best_non_adj_score + boundary_bonus - gap.min(12)
            } else {
                NEG_INF
            };

            if adj_cand >= non_adj_cand && adj_cand > NEG_INF {
                dp[qi][ti] = adj_cand;
                prev[qi][ti] = ti - 1;
            } else if non_adj_cand > NEG_INF {
                dp[qi][ti] = non_adj_cand;
                prev[qi][ti] = best_non_adj_idx;
            }
        }
    }

    let mut best_end = usize::MAX;
    let mut best_score = NEG_INF;
    for ti in (ql - 1)..tl {
        if dp[ql - 1][ti] > best_score {
            best_score = dp[ql - 1][ti];
            best_end = ti;
        }
    }
    if best_score <= NEG_INF || best_end == usize::MAX {
        return None;
    }

    let mut indices = vec![0usize; ql];
    let mut cur = best_end;
    for qi in (0..ql).rev() {
        indices[qi] = cur;
        if qi > 0 {
            cur = prev[qi][cur];
            if cur == usize::MAX {
                return None;
            }
        }
    }

    Some((best_score.clamp(160, 440), indices))
}

fn greedy_fuzzy_score(
    q: &[char],
    t: &[char],
    boundaries: &[bool],
) -> Option<(i32, Vec<usize>)> {
    let mut qi = 0;
    let mut score: i32 = 220;
    let mut prev_matched = false;
    let mut indices = Vec::with_capacity(q.len());

    for (ti, &tc) in t.iter().enumerate() {
        if tc == q[qi] {
            if prev_matched {
                score += 18;
            }
            if boundaries[ti] {
                score += 22;
            }
            indices.push(ti);
            prev_matched = true;
            qi += 1;
            if qi == q.len() {
                return Some((score.min(420), indices));
            }
        } else {
            prev_matched = false;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_index() -> SearchIndex {
        let entries = vec![
            IndexEntry::new("Notepad", "C:\\Windows\\notepad.exe", "notepad.exe", EntryKind::App),
            IndexEntry::new(
                "Notepad++",
                "C:\\Program Files\\Notepad++\\notepad++.exe",
                "C:\\Program Files\\Notepad++\\notepad++.exe",
                EntryKind::App,
            ),
            IndexEntry::new(
                "notes.txt",
                "C:\\Users\\user\\Documents\\notes.txt",
                "C:\\Users\\user\\Documents\\notes.txt",
                EntryKind::File,
            ),
            IndexEntry::new(
                "Windows Settings",
                "System Settings",
                "ms-settings:",
                EntryKind::Action,
            ),
            IndexEntry::new(
                "Visual Studio Code",
                "C:\\Users\\user\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe",
                "Code.exe",
                EntryKind::App,
            ),
            IndexEntry::new(
                "Task Manager",
                "View processes & performance",
                "taskmgr.exe",
                EntryKind::Action,
            ),
        ];
        SearchIndex::new(entries, HashMap::new())
    }

    #[test]
    fn ranks_exact_and_app_over_file() {
        let index = sample_index();
        let res = index.query("notepad", 8, false);
        assert_eq!(res[0].entry.name, "Notepad");
        assert_eq!(res[0].match_indices, vec![0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(res[1].entry.name, "Notepad++");
    }

    #[test]
    fn fuzzy_matches_word_initials_and_highlights_acronyms() {
        let index = sample_index();
        let res = index.query("vsc", 8, false);
        assert_eq!(res[0].entry.name, "Visual Studio Code");
        // V(0), S(7), C(14) — exact acronym positions, not 's' in 'Visual'
        assert_eq!(res[0].match_indices, vec![0, 7, 14]);

        let tm = index.query("tm", 8, false);
        assert_eq!(tm[0].entry.name, "Task Manager");
        assert_eq!(tm[0].match_indices, vec![0, 5]);
    }

    #[test]
    fn mru_boosts_frequently_launched_item() {
        let mut index = sample_index();
        let target_key = index.entries[1].mru_key.clone();
        for _ in 0..10 {
            index.record_launch(&target_key);
        }
        let res = index.query("note", 8, false);
        assert_eq!(res[0].entry.name, "Notepad++");
    }

    #[test]
    fn frecency_decays_stale_items_below_recent_launches() {
        let now = 1_750_000_000u64;
        let stale = FrecencyEntry {
            count: 20,
            last_used: now - 45 * 86_400, // 45 days ago (~6.4 half-lives)
        };
        let recent = FrecencyEntry {
            count: 2,
            last_used: now - 120, // 2 minutes ago
        };
        let legacy = FrecencyEntry {
            count: 5,
            last_used: 0,
        };

        assert!(frecency_boost(&recent, now) > frecency_boost(&stale, now));
        assert!(frecency_boost(&legacy, now) > 0);
        assert!(frecency_boost(&recent, now) > frecency_boost(&legacy, now));

        let mut index = sample_index();
        let notepad_key = index.entries[0].mru_key.clone();
        let notepadpp_key = index.entries[1].mru_key.clone();
        index.mru.insert(notepad_key, stale);
        index.record_launch_at(&notepadpp_key, now - 60);
        index.record_launch_at(&notepadpp_key, now - 30);

        let res = index.query_scoped_at("note", 8, false, None, now);
        assert_eq!(res[0].entry.name, "Notepad++");
    }

    #[test]
    fn calc_and_command_queries_work() {
        let index = sample_index();
        let calc = index.query("2+2*10", 8, false);
        assert_eq!(calc[0].entry.kind, EntryKind::Calc);
        assert_eq!(calc[0].entry.launch_target, "22");

        let cmd = index.query(">ipconfig /flushdns", 8, false);
        assert_eq!(cmd[0].entry.kind, EntryKind::Command);
        assert_eq!(cmd[0].entry.launch_target, "ipconfig /flushdns");
    }

    #[test]
    fn empty_query_returns_apps_and_actions() {
        let index = sample_index();
        let res = index.query("", 8, true);
        assert!(!res.is_empty());
        assert!(res.iter().all(|r| r.entry.kind != EntryKind::File));
    }

    #[test]
    fn scoped_query_filters_to_subtree() {
        let index = sample_index();
        let res = index.query_scoped("notes", 8, false, Some("C:\\Users\\user\\Documents"));
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].entry.name, "notes.txt");

        let empty_scope = index.query_scoped("notepad", 8, false, Some("C:\\Users\\user\\Documents"));
        assert!(empty_scope.is_empty());
    }

    #[test]
    fn incremental_upsert_and_remove_work() {
        let mut index = sample_index();
        let before = index.len();
        index.upsert_entry(IndexEntry::new(
            "report.pdf",
            "C:\\Users\\user\\Documents\\report.pdf",
            "C:\\Users\\user\\Documents\\report.pdf",
            EntryKind::File,
        ));
        assert_eq!(index.len(), before + 1);
        assert_eq!(index.remove_path("C:\\Users\\user\\Documents"), 2);
        assert_eq!(index.len(), before - 1);
    }
}
