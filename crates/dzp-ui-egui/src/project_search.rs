//! Shared name filtering for open documents and saved projects.

pub(crate) struct ProjectSearch {
    terms: Vec<String>,
}

impl ProjectSearch {
    pub(crate) fn new(query: &str) -> Self {
        Self {
            terms: query.split_whitespace().map(str::to_lowercase).collect(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    pub(crate) fn matches(&self, name: &str) -> bool {
        if self.is_empty() {
            return true;
        }
        let name = name.to_lowercase();
        self.terms.iter().all(|term| name.contains(term.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::ProjectSearch;

    #[test]
    fn an_empty_or_whitespace_query_does_not_filter() {
        for query in ["", " \t\u{2003}"] {
            let search = ProjectSearch::new(query);
            assert!(search.is_empty());
            assert!(search.matches("Untitled"));
        }
    }

    #[test]
    fn cyrillic_and_latin_substrings_ignore_case() {
        let search = ProjectSearch::new(" ВОЛК   night ");
        assert!(search.matches("Night sketch — Чёрный волк"));
        assert!(!search.matches("Night sketch"));
        assert!(!search.matches("Волк на рассвете"));
    }

    #[test]
    fn filtering_keeps_original_project_indices() {
        let names = ["Лес", "Sketch 2", "Эскиз волка", "Sketch 4"];
        let search = ProjectSearch::new("skEtCh");
        let indices: Vec<_> = names
            .iter()
            .enumerate()
            .filter_map(|(index, name)| search.matches(name).then_some(index))
            .collect();
        assert_eq!(indices, [1, 3]);
    }
}
