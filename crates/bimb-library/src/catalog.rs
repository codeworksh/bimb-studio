use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// A reusable 9:16 HyperFrames block, overlay, SFX, or music bed in the Bimb catalog.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CatalogItem {
    pub id: String,
    pub name: String,
    pub category: String,
    pub mood: String,
    pub tags: Vec<String>,
    pub layout: String,
    pub duration_s: f64,
    pub file_path: String,
    pub description: String,
}

/// Filter criteria for querying `ComponentCatalog`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogFilter {
    pub category: Option<String>,
    pub mood: Option<String>,
    pub query: Option<String>,
    pub layout: Option<String>,
}

/// Loads and filters curated 9:16 HyperFrames components, SFX, and music beds.
#[derive(Debug, Clone)]
pub struct ComponentCatalog {
    items: Vec<CatalogItem>,
}

impl ComponentCatalog {
    /// Loads `library/catalog.json` relative to the working directory or workspace root,
    /// falling back to built-in items if no file is present.
    pub fn load_default() -> Self {
        let candidates = [
            PathBuf::from("library/catalog.json"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../library/catalog.json"),
        ];
        for path in candidates {
            if path.is_file() {
                if let Ok(catalog) = Self::load_from_file(&path) {
                    if !catalog.items.is_empty() {
                        return catalog;
                    }
                }
            }
        }
        Self {
            items: builtin_catalog_items(),
        }
    }

    pub fn load_from_file(path: &Path) -> Result<Self> {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read catalog file {}", path.display()))?;
        let items: Vec<CatalogItem> = serde_json::from_str(&raw)
            .with_context(|| format!("invalid catalog JSON at {}", path.display()))?;
        Ok(Self { items })
    }

    pub fn from_items(items: Vec<CatalogItem>) -> Self {
        Self { items }
    }

    pub fn items(&self) -> &[CatalogItem] {
        &self.items
    }

    pub fn get(&self, id: &str) -> Option<&CatalogItem> {
        let target = id.trim().to_lowercase();
        self.items.iter().find(|item| item.id.to_lowercase() == target)
    }

    pub fn categories(&self) -> Vec<String> {
        let set: BTreeSet<String> = self.items.iter().map(|i| i.category.clone()).collect();
        set.into_iter().collect()
    }

    pub fn filter(&self, filter: &CatalogFilter) -> Vec<&CatalogItem> {
        let cat = filter
            .category
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase);
        let mood = filter
            .mood
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase);
        let layout = filter
            .layout
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase);
        let query = filter
            .query
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase);

        self.items
            .iter()
            .filter(|item| {
                if let Some(ref c) = cat {
                    if item.category.to_lowercase() != *c {
                        return false;
                    }
                }
                if let Some(ref m) = mood {
                    if item.mood.to_lowercase() != *m {
                        return false;
                    }
                }
                if let Some(ref l) = layout {
                    if item.layout.to_lowercase() != *l {
                        return false;
                    }
                }
                if let Some(ref q) = query {
                    let matches = item.id.to_lowercase().contains(q)
                        || item.name.to_lowercase().contains(q)
                        || item.category.to_lowercase().contains(q)
                        || item.mood.to_lowercase().contains(q)
                        || item.description.to_lowercase().contains(q)
                        || item.tags.iter().any(|t| t.to_lowercase().contains(q));
                    if !matches {
                        return false;
                    }
                }
                true
            })
            .collect()
    }
}

/// A creator's working shortlist of selected 9:16 components & audio assets
/// that can be injected directly into an AI editing prompt.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Shortlist {
    items: Vec<CatalogItem>,
}

impl Shortlist {
    pub fn new() -> Self {
        Self { items: Vec::new() }
    }

    /// Adds an item if its `id` is not already shortlisted. Returns `true` if inserted.
    pub fn add(&mut self, item: CatalogItem) -> bool {
        if self.items.iter().any(|existing| existing.id == item.id) {
            return false;
        }
        self.items.push(item);
        true
    }

    /// Removes an item by `id`. Returns `true` if an item was removed.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.id != id);
        self.items.len() < before
    }

    pub fn items(&self) -> &[CatalogItem] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Renders the shortlisted components into a structured context block for the AI agent.
    pub fn to_agent_prompt(&self) -> String {
        if self.items.is_empty() {
            return "Shortlisted 9:16 Components: (none selected)".to_string();
        }

        let mut out = String::from("Shortlisted 9:16 Components & Audio:\n");
        for (idx, item) in self.items.iter().enumerate() {
            let _ = writeln!(
                out,
                "{}. [{}] {} (`{}`) — mood: {}, layout: {}, duration: {:.2}s, file: `{}`\n   {}",
                idx + 1,
                item.category,
                item.name,
                item.id,
                item.mood,
                item.layout,
                item.duration_s,
                item.file_path,
                item.description
            );
        }
        out
    }
}

fn builtin_catalog_items() -> Vec<CatalogItem> {
    vec![
        CatalogItem {
            id: "hook-bold-pop".into(),
            name: "Bold Pop Hook Card".into(),
            category: "Hooks".into(),
            mood: "punchy".into(),
            tags: vec!["hook".into(), "intro".into(), "headline".into()],
            layout: "9:16".into(),
            duration_s: 2.0,
            file_path: "library/components/hook-bold-pop.html".into(),
            description: "Full-width 9:16 opening hook card with spring-scaled headline.".into(),
        },
        CatalogItem {
            id: "callout-stat-card".into(),
            name: "Floating Stat Callout".into(),
            category: "Callouts".into(),
            mood: "editorial".into(),
            tags: vec!["callout".into(), "metric".into(), "stat".into()],
            layout: "9:16-overlay".into(),
            duration_s: 2.5,
            file_path: "library/components/stat-callout.html".into(),
            description: "Frosted-glass metric card displaying a hero number and caption.".into(),
        },
        CatalogItem {
            id: "transition-whip-flash".into(),
            name: "Whip Flash Transition".into(),
            category: "Transitions".into(),
            mood: "punchy".into(),
            tags: vec!["transition".into(), "whip".into(), "flash".into()],
            layout: "9:16-overlay".into(),
            duration_s: 0.35,
            file_path: "library/components/whip-flash.html".into(),
            description: "0.35s directional light-sweep flash overlay between cuts.".into(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_default_catalog_with_all_categories() {
        let catalog = ComponentCatalog::load_default();
        assert!(catalog.items().len() >= 15);
        let cats = catalog.categories();
        for expected in [
            "Backgrounds",
            "Callouts",
            "Captions",
            "Hooks",
            "Music",
            "SFX",
            "Transitions",
        ] {
            assert!(
                cats.iter().any(|c| c == expected),
                "missing category {expected} in {cats:?}"
            );
        }
    }

    #[test]
    fn filters_by_category_mood_layout_and_query() {
        let catalog = ComponentCatalog::load_default();

        let sfx = catalog.filter(&CatalogFilter {
            category: Some("sfx".into()),
            ..Default::default()
        });
        assert_eq!(sfx.len(), 2);

        let punchy_overlays = catalog.filter(&CatalogFilter {
            mood: Some("punchy".into()),
            layout: Some("9:16-overlay".into()),
            ..Default::default()
        });
        assert_eq!(punchy_overlays.len(), 1);
        assert_eq!(punchy_overlays[0].id, "transition-whip-flash");

        let query_hits = catalog.filter(&CatalogFilter {
            query: Some("retention".into()),
            ..Default::default()
        });
        assert!(query_hits.iter().any(|i| i.id == "hook-bold-pop"));
    }

    #[test]
    fn shortlist_deduplicates_removes_and_formats_agent_prompt() {
        let catalog = ComponentCatalog::load_default();
        let hook = catalog.get("hook-bold-pop").unwrap().clone();
        let sfx = catalog.get("sfx-whoosh-pop").unwrap().clone();

        let mut list = Shortlist::new();
        assert!(list.is_empty());
        assert!(list.to_agent_prompt().contains("none selected"));

        assert!(list.add(hook.clone()));
        assert!(!list.add(hook.clone())); // duplicate ignored
        assert!(list.add(sfx));
        assert_eq!(list.len(), 2);

        let prompt = list.to_agent_prompt();
        assert!(prompt.contains("Bold Pop Hook Card"));
        assert!(prompt.contains("library/components/hook-bold-pop.html"));
        assert!(prompt.contains("Crisp Whoosh Pop"));

        assert!(list.remove("hook-bold-pop"));
        assert!(!list.remove("hook-bold-pop"));
        assert_eq!(list.len(), 1);
    }
}
