use std::{cell::RefCell, cmp::Ordering};

use nucleo_matcher::{
    Config, Matcher, Utf32String,
    pattern::{AtomKind, CaseMatching, Normalization, Pattern},
};

/// Search-ready data owned by a provider, separate from its display and activation state.
pub struct Candidate {
    id: String,
    sort_key: String,
    search_text: Utf32String,
}

impl Candidate {
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        search_text: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            sort_key: title.into().to_lowercase(),
            search_text: Utf32String::from(search_text.into()),
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }
}

/// Reusable fuzzy matcher for provider-owned candidate collections.
pub struct Search {
    matcher: RefCell<Matcher>,
}

impl Search {
    pub fn new() -> Self {
        Self {
            matcher: RefCell::new(Matcher::new(Config::DEFAULT)),
        }
    }

    /// Return every candidate index ordered by descending match quality.
    pub fn search<'a>(
        &self,
        query: &str,
        candidates: impl IntoIterator<Item = &'a Candidate>,
    ) -> Vec<usize> {
        self.search_top(query, candidates, usize::MAX)
    }

    /// Return at most `limit` candidate indices ordered by descending match quality.
    ///
    /// Every whitespace-separated term must match. Ties are resolved by the
    /// candidate's lowercase title and then its stable ID. Selection and detailed
    /// sorting are limited to the requested number of results.
    pub fn search_top<'a>(
        &self,
        query: &str,
        candidates: impl IntoIterator<Item = &'a Candidate>,
        limit: usize,
    ) -> Vec<usize> {
        if limit == 0 {
            return Vec::new();
        }

        let pattern = Pattern::new(
            query,
            CaseMatching::Ignore,
            Normalization::Smart,
            AtomKind::Fuzzy,
        );
        let mut matcher = self.matcher.borrow_mut();
        let mut matches: Vec<_> = candidates
            .into_iter()
            .enumerate()
            .filter_map(|(index, candidate)| {
                pattern
                    .score(candidate.search_text.slice(..), &mut matcher)
                    .map(|score| (score, index, candidate))
            })
            .collect();
        drop(matcher);

        if matches.len() > limit {
            matches.select_nth_unstable_by(limit, compare_matches);
            matches.truncate(limit);
        }
        matches.sort_unstable_by(compare_matches);
        matches.into_iter().map(|(_, index, _)| index).collect()
    }
}

impl Default for Search {
    fn default() -> Self {
        Self::new()
    }
}

fn compare_matches(
    (score_a, _, candidate_a): &(u32, usize, &Candidate),
    (score_b, _, candidate_b): &(u32, usize, &Candidate),
) -> Ordering {
    score_b
        .cmp(score_a)
        .then_with(|| candidate_a.sort_key.cmp(&candidate_b.sort_key))
        .then_with(|| candidate_a.id.cmp(&candidate_b.id))
}

#[cfg(test)]
mod tests {
    use super::{Candidate, Search};

    fn candidates(entries: &[(&str, &str, &str)]) -> Vec<Candidate> {
        entries
            .iter()
            .map(|(id, title, search_text)| Candidate::new(*id, *title, *search_text))
            .collect()
    }

    fn matching_ids<'a>(search: &Search, candidates: &'a [Candidate], query: &str) -> Vec<&'a str> {
        search
            .search(query, candidates)
            .into_iter()
            .map(|index| candidates[index].id())
            .collect()
    }

    #[test]
    fn ranks_contiguous_match_first() {
        let candidates = candidates(&[
            (
                "fuzzy",
                "File Index Remote Executor",
                "File Index Remote Executor Tools",
            ),
            ("firefox", "Firefox", "Firefox Web Browser"),
        ]);

        assert_eq!(
            matching_ids(&Search::new(), &candidates, "fire"),
            ["firefox", "fuzzy"]
        );
    }

    #[test]
    fn ignores_case_and_requires_every_term() {
        let candidates = candidates(&[
            (
                "fuzzy",
                "File Index Remote Executor",
                "File Index Remote Executor Tools",
            ),
            ("firefox", "Firefox", "Firefox Web Browser"),
        ]);
        let search = Search::new();

        assert_eq!(matching_ids(&search, &candidates, "FiReFoX"), ["firefox"]);
        assert_eq!(
            matching_ids(&search, &candidates, "fire browser"),
            ["firefox"]
        );
        assert!(matching_ids(&search, &candidates, "fire terminal").is_empty());
    }

    #[test]
    fn matches_chinese_in_order() {
        let candidates = candidates(&[
            ("firefox", "火狐浏览器", "火狐浏览器 网络浏览器"),
            ("files", "文件管理器", "文件管理器 文件"),
        ]);
        let search = Search::new();

        assert_eq!(matching_ids(&search, &candidates, "火浏"), ["firefox"]);
        assert_eq!(matching_ids(&search, &candidates, "火狐 浏览"), ["firefox"]);
        assert!(matching_ids(&search, &candidates, "览火").is_empty());
        assert!(matching_ids(&search, &candidates, "huohu").is_empty());
    }

    #[test]
    fn equal_scores_use_id_as_deterministic_tiebreak() {
        let candidates = candidates(&[
            ("b.desktop", "Terminal", "Terminal"),
            ("a.desktop", "Terminal", "Terminal"),
        ]);

        assert_eq!(
            matching_ids(&Search::new(), &candidates, "term"),
            ["a.desktop", "b.desktop"]
        );
    }

    #[test]
    fn ranks_before_the_caller_truncates() {
        let mut candidates: Vec<_> = (0..60)
            .map(|index| {
                Candidate::new(
                    format!("app-{index:02}"),
                    format!("Application {index:02}"),
                    "f-i-r-e",
                )
            })
            .collect();
        candidates.push(Candidate::new("firefox", "Firefox", "Firefox"));

        let search = Search::new();
        let expected = search.search("fire", &candidates);
        let indices = search.search_top("fire", &candidates, 50);
        assert_eq!(indices, expected.into_iter().take(50).collect::<Vec<_>>());
        assert_eq!(indices.len(), 50);
        assert_eq!(candidates[indices[0]].id(), "firefox");
        assert!(indices.contains(&60));
    }
}
