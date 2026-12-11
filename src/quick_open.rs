use crate::home::method_mark;
use crate::plans::{self, SavedPlan};
use crate::registry::{self, ToolMeta};
use fuzzy_matcher::skim::SkimMatcherV2;
use fuzzy_matcher::FuzzyMatcher;
use leptos::prelude::*;
use std::cmp::Reverse;

#[derive(Clone, PartialEq, Eq)]
enum Destination {
    Tool(&'static ToolMeta),
    Plan(SavedPlan),
}

impl Destination {
    fn tool(&self) -> &'static ToolMeta {
        match self {
            Self::Tool(tool) => tool,
            Self::Plan(plan) => plan.tool,
        }
    }

    fn title(&self) -> &str {
        match self {
            Self::Tool(tool) => tool.title,
            Self::Plan(plan) => plan.title(),
        }
    }

    fn detail(&self) -> String {
        match self {
            Self::Tool(tool) => format!("{} · {}", tool.greek, tool.category.title()),
            Self::Plan(plan) => format!("Plan · {}", plan.tool.title),
        }
    }
}

fn destinations() -> Vec<Destination> {
    let recent = plans::recent();
    let others = plans::saved()
        .into_iter()
        .filter(|plan| !recent.contains(plan));
    recent
        .iter()
        .cloned()
        .map(Destination::Plan)
        .chain(registry::tools().iter().map(Destination::Tool))
        .chain(others.map(Destination::Plan))
        .collect()
}

fn search(entries: &[Destination], query: &str) -> Vec<Destination> {
    let query = query.trim();
    if query.is_empty() {
        return entries.to_vec();
    }
    let matcher = SkimMatcherV2::default().ignore_case();
    let mut matches: Vec<_> = entries
        .iter()
        .filter_map(|entry| {
            let title = entry.title();
            let direct = matcher.fuzzy_match(title, query);
            let score = direct.or_else(|| {
                let terms = match entry {
                    Destination::Tool(tool) => tool.haystack(),
                    Destination::Plan(plan) => {
                        format!("{} {} {}", title, plan.tool.title, plan.tool.greek)
                    }
                };
                matcher.fuzzy_match(&terms, query)
            })?;
            Some((
                (title.eq_ignore_ascii_case(query), direct.is_some(), score),
                entry,
            ))
        })
        .collect();
    matches.sort_by_key(|(rank, _)| Reverse(*rank));
    matches
        .into_iter()
        .map(|(_, entry)| entry.clone())
        .collect()
}

#[derive(Clone, Copy)]
pub struct QuickOpen {
    slug: RwSignal<String>,
    dialog: NodeRef<leptos::html::Dialog>,
    entries: RwSignal<Vec<Destination>>,
    query: RwSignal<String>,
    selected: RwSignal<usize>,
    error: RwSignal<&'static str>,
}

impl QuickOpen {
    pub fn new(slug: RwSignal<String>) -> Self {
        Self {
            slug,
            dialog: NodeRef::new(),
            entries: RwSignal::new(Vec::new()),
            query: RwSignal::new(String::new()),
            selected: RwSignal::new(0),
            error: RwSignal::new(""),
        }
    }

    fn show(self) {
        self.entries.set(destinations());
        self.filter(String::new());
        if let Some(dialog) = self.dialog.get_untracked() {
            let _ = dialog.show_modal();
        }
    }

    fn filter(self, query: String) {
        self.query.set(query);
        self.selected.set(0);
        self.error.set("");
    }

    fn close(self) {
        if let Some(dialog) = self.dialog.get_untracked() {
            dialog.close();
        }
    }

    pub fn resume(self, plan: &SavedPlan) {
        if !plan.activate() {
            self.show();
            self.error
                .set("Could not open this plan. Check your browser storage.");
            return;
        }
        self.close();
        if self.slug.with_untracked(|slug| slug == plan.tool.slug) {
            self.slug.set(plan.tool.slug.to_owned());
        } else {
            let _ = window().location().set_hash(&plan.tool.href());
        }
    }

    fn open(self, entry: &Destination) {
        match entry {
            Destination::Plan(plan) => self.resume(plan),
            Destination::Tool(tool) => {
                self.close();
                let _ = window().location().set_hash(&tool.href());
            }
        }
    }
}

#[component]
pub fn OpenButton() -> impl IntoView {
    let launcher = expect_context::<QuickOpen>();
    view! {
        <button class="quick-open" type="button" aria-haspopup="dialog"
            aria-keyshortcuts="Control+k Meta+k" on:click=move |_| launcher.show()>
            <svg viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2">
                <circle cx="10" cy="10" r="6.5" /><path d="m15 15 5 5" />
            </svg>
            "Quick open" <kbd>"⌘ / Ctrl K"</kbd>
        </button>
    }
}

#[component]
pub fn QuickOpenDialog(launcher: QuickOpen) -> impl IntoView {
    let shortcut = window_event_listener(leptos::ev::keydown, move |ev| {
        if (ev.meta_key() || ev.ctrl_key())
            && !ev.alt_key()
            && !ev.shift_key()
            && ev.key().eq_ignore_ascii_case("k")
            && !ev.is_composing()
        {
            ev.prevent_default();
            if !ev.repeat() {
                launcher.show();
            }
        }
    });
    on_cleanup(move || shortcut.remove());

    let results = Memo::new(move |_| {
        launcher
            .entries
            .with(|entries| launcher.query.with(|query| search(entries, query)))
    });
    let selected = launcher.selected;
    let on_keydown = move |ev: web_sys::KeyboardEvent| {
        let count = results.with_untracked(Vec::len);
        if count == 0 || ev.is_composing() {
            return;
        }
        let index = selected.get_untracked();
        match ev.key().as_str() {
            "ArrowDown" => selected.set((index + 1) % count),
            "ArrowUp" => selected.set((index + count - 1) % count),
            "Enter" => results.with_untracked(|items| launcher.open(&items[index])),
            _ => return,
        }
        ev.prevent_default();
    };
    let active_id = move || {
        let index = selected.get();
        results.with(|items| (index < items.len()).then(|| format!("result-{index}")))
    };
    Effect::new(move |_| {
        if let Some(row) = active_id().and_then(|id| document().get_element_by_id(&id)) {
            let options = web_sys::ScrollIntoViewOptions::new();
            options.set_block(web_sys::ScrollLogicalPosition::Nearest);
            row.scroll_into_view_with_scroll_into_view_options(&options);
        }
    });

    view! {
        <dialog class="launcher" node_ref=launcher.dialog aria-label="Quick open" closedby="any">
            <div class="launcher-head">
                <input type="text" role="combobox" autofocus autocomplete="off" spellcheck="false"
                    aria-label="Find a tool or plan" aria-controls="quick-results" aria-expanded="true"
                    aria-activedescendant=active_id placeholder="Find a tool or plan…"
                    prop:value=move || launcher.query.get()
                    on:input=move |ev| launcher.filter(event_target_value(&ev))
                    on:keydown=on_keydown />
                <button type="button" aria-label="Close" on:click=move |_| launcher.close()>"Esc"</button>
            </div>
            <div id="quick-results" role="listbox" aria-label="Tools and plans">
                {move || results.get().into_iter().enumerate().map(|(index, entry)| {
                    let title = entry.title().to_owned();
                    let detail = entry.detail();
                    let icon = method_mark(entry.tool().slug);
                    view! {
                        <div class="destination" id=format!("result-{index}") role="option"
                            aria-selected=move || (index == selected.get()).to_string()
                            on:mousedown=|ev| ev.prevent_default()
                            on:click=move |_| launcher.open(&entry)>
                            <span class="method-icon">{icon}</span>
                            <span class="destination-label"><strong>{title}</strong><small>{detail}</small></span>
                            <span class="card-arrow" aria-hidden="true">"↵"</span>
                        </div>
                    }
                }).collect_view()}
            </div>
            <div role="status">{move || if results.with(Vec::is_empty) {
                "No tools or plans found."
            } else { launcher.error.get() }}</div>
            <footer>"↑ ↓  Navigate · Enter  Open · Esc  Close"</footer>
        </dialog>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_prefers_exact_plan_titles_and_finds_tool_aliases() {
        let tool = registry::find("hermes").unwrap();
        let plan = Destination::Plan(SavedPlan {
            tool,
            name: "Launch".into(),
        });
        let entries = [
            Destination::Plan(SavedPlan {
                tool,
                name: "Launch checklist".into(),
            }),
            Destination::Tool(tool),
            plan.clone(),
        ];
        assert!(search(&entries, " LAUNCH ")[0] == plan);
        assert!(search(&entries, "WIP")[0] == Destination::Tool(tool));
        assert_eq!(search(&entries, "lnch").len(), 2);
        assert!(search(&entries, "xyzxyz").is_empty());
        assert!(search(&entries, "") == entries);
    }
}
