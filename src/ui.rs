//! Shared UI: the tool shell, the text editor pane, and small helpers.
//!
//! These are the pieces every editor tool reuses so that the "text on the left,
//! syntax-checked, live visual on the right" experience is identical everywhere.

use crate::dsl::{ParseIssue, Severity};
use crate::plans::{PlanPicker, Plans};
use crate::registry::ToolMeta;
use gloo_storage::{LocalStorage, Storage};
use js_sys::{Array, Function, Reflect};
use leptos::prelude::*;
use wasm_bindgen::{JsCast, JsValue};

/// HTML-escape text destined for `inner_html`.
fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            _ => o.push(c),
        }
    }
    o
}

/// True for an 8D discipline token like `d1` … `d8` (also `d0`).
fn is_discipline(tok: &str) -> bool {
    let b = tok.as_bytes();
    b.len() == 2 && (b[0] == b'd' || b[0] == b'D') && b[1].is_ascii_digit() && b[1] <= b'8'
}

/// Highlight one line of a tool's text format into HTML spans: `#` comments, a
/// leading keyword (from `keywords` or a `dN` discipline), and the `:` after it.
fn highlight_line(line: &str, keywords: &[&str]) -> String {
    let indent_len = line.len() - line.trim_start().len();
    let (indent, rest) = line.split_at(indent_len);
    let mut s = esc(indent);
    if rest.is_empty() {
        return s;
    }
    if rest.starts_with('#') {
        s.push_str("<span class=\"hl-comment\">");
        s.push_str(&esc(rest));
        s.push_str("</span>");
        return s;
    }
    // The keyword token runs up to the first whitespace or colon.
    let end = rest
        .char_indices()
        .find(|(_, c)| c.is_whitespace() || *c == ':')
        .map(|(i, _)| i)
        .unwrap_or(rest.len());
    let (token, after) = rest.split_at(end);
    if !token.is_empty() && (keywords.contains(&token) || is_discipline(token)) {
        s.push_str("<span class=\"hl-keyword\">");
        s.push_str(&esc(token));
        s.push_str("</span>");
    } else {
        s.push_str(&esc(token));
    }
    if let Some(value) = after.strip_prefix(':') {
        s.push_str("<span class=\"hl-punct\">:</span>");
        s.push_str(&esc(value));
    } else {
        s.push_str(&esc(after));
    }
    s
}

/// Highlight the whole text, one line at a time (line count is preserved so the
/// layer stays aligned with the textarea).
fn highlight_html(text: &str, keywords: &[&str]) -> String {
    text.split('\n')
        .map(|l| highlight_line(l, keywords))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Call `window.MentorExport.<method>(...args)` (defined in `public/export.js`).
/// Resolved at call time so load order with the wasm module doesn't matter; a
/// no-op if the helper isn't present.
fn call_export(method: &str, args: &[JsValue]) {
    let win: JsValue = match web_sys::window() {
        Some(w) => w.into(),
        None => return,
    };
    let Ok(obj) = Reflect::get(&win, &JsValue::from_str("MentorExport")) else {
        return;
    };
    if obj.is_undefined() || obj.is_null() {
        return;
    }
    let Ok(func) = Reflect::get(&obj, &JsValue::from_str(method)) else {
        return;
    };
    let Ok(func) = func.dyn_into::<Function>() else {
        return;
    };
    let arr = Array::new();
    for a in args {
        arr.push(a);
    }
    let _ = func.apply(&obj, &arr);
}

/// Copy the element matched by `selector` to the clipboard as a PNG.
pub fn copy_png(selector: &str) {
    call_export("copyPng", &[JsValue::from_str(selector)]);
}

/// Download the element matched by `selector` as a PNG called `filename`.
pub fn download_png(selector: &str, filename: &str) {
    call_export(
        "downloadPng",
        &[JsValue::from_str(selector), JsValue::from_str(filename)],
    );
}

/// A `String` signal that loads from and saves to `localStorage` under `key`.
///
/// Used so a user's work in each tool survives a page reload. The initial value
/// is whatever was stored, falling back to `default`.
pub fn use_persisted(key: &'static str, default: &str) -> RwSignal<String> {
    let storage_key = format!("mentor:{key}");
    let initial: String = LocalStorage::get(&storage_key).unwrap_or_else(|_| default.to_string());
    let sig = RwSignal::new(initial);
    Effect::new(move |_| {
        let value = sig.get();
        let _ = LocalStorage::set(&storage_key, value);
    });
    sig
}

/// Header + two-pane frame shared by every editor tool. Pass the editor pane and
/// the visual pane as children via the `left` and `right` slots.
#[component]
pub fn ToolShell(
    meta: &'static ToolMeta,
    #[prop(optional)] method_reference: Option<&'static str>,
    plans: Plans,
    /// The editor / left side.
    left: AnyView,
    /// The visual / right side.
    right: AnyView,
) -> impl IntoView {
    // The visual is the artifact we rasterise; `.canvas` excludes the toolbar.
    let text = plans.text;
    let sel = ".pane-visual .canvas";
    let on_copy_png = move |_| copy_png(sel);
    let on_save_png = move |_| download_png(sel, &plans.filename("png"));
    let copy_txt = move |_| call_export("copyText", &[JsValue::from_str(&text.get_untracked())]);
    let save_txt = move |_| {
        call_export(
            "downloadText",
            &[
                JsValue::from_str(&text.get_untracked()),
                JsValue::from_str(&plans.filename("txt")),
            ],
        )
    };

    let show_preview = RwSignal::new(false);

    view! {
        <main class="tool" class:preview-open=move || show_preview.get()>
            <header class="tool-head">
                <a class="back" href="#/">"← Tool library"</a>
                <crate::quick_open::OpenButton />
                <nav class="method-links" aria-label="Further reading">
                    <a class="reference" href=meta.wikipedia_url() target="_blank" rel="noreferrer">"Wikipedia ↗"</a>
                    {method_reference.map(|url| view! {
                        <a class="reference" href=url target="_blank" rel="noreferrer">"Method reference ↗"</a>
                    })}
                </nav>
            </header>
            <div class="workspace-title">
                <span class="technique">{meta.greek}" / "{meta.category.title()}</span>
                <h1>{meta.title}</h1>
                <p class="tool-tagline">{meta.tagline}</p>
            </div>
            <PlanPicker plans=plans />
            <div class="workspace-switch" role="group" aria-label="Workspace view">
                <button aria-pressed=move || (!show_preview.get()).to_string() on:click=move |_| show_preview.set(false)>"Edit source"</button>
                <button aria-pressed=move || show_preview.get().to_string() on:click=move |_| show_preview.set(true)>"View diagram"</button>
            </div>
            <div class="split">
                <section class="pane pane-text" aria-label="Source editor">{left}</section>
                <section class="pane pane-visual" aria-label="Live diagram">
                    <div class="export-bar">
                        <h2>"Live diagram"</h2>
                        <button class="exp" on:click=on_copy_png title="Copy the diagram to the clipboard as a PNG image">"Copy PNG"</button>
                        <button class="exp" on:click=on_save_png title="Download the diagram as a PNG image">"Save PNG"</button>
                        <span class="exp-sep"></span>
                        <button class="exp" on:click=copy_txt title="Copy the source text to the clipboard">"Copy text"</button>
                        <button class="exp" on:click=save_txt title="Download the source text">"Save text"</button>
                    </div>
                    {right}
                </section>
            </div>
        </main>
    }
}

/// A monospace textarea with a live issue list underneath. `text` is the source
/// of truth for the whole tool; `issues` is derived from parsing it.
#[component]
pub fn EditorPane(
    text: RwSignal<String>,
    #[prop(into)] issues: Signal<Vec<ParseIssue>>,
    /// Short syntax reminder shown above the editor.
    #[prop(into)]
    syntax_hint: String,
    /// Keywords to highlight for this tool's format (e.g. `["problem", "why"]`).
    #[prop(optional)]
    keywords: &'static [&'static str],
) -> impl IntoView {
    let ta_ref = NodeRef::<leptos::html::Textarea>::new();
    let gutter_ref = NodeRef::<leptos::html::Div>::new();
    let hl_ref = NodeRef::<leptos::html::Pre>::new();
    let line_count = Memo::new(move |_| text.get().matches('\n').count() + 1);
    let highlighted = move || highlight_html(&text.get(), keywords);

    let leave_editor = RwSignal::new(false);
    let on_keydown = move |ev: web_sys::KeyboardEvent| {
        let tab_moves_focus = leave_editor.get_untracked();
        leave_editor.set(ev.key() == "Escape");
        if ev.key() == "Tab" && !ev.shift_key() && !tab_moves_focus {
            ev.prevent_default();
            if let Some(ta) = ta_ref.get() {
                let start = ta.selection_start().ok().flatten().unwrap_or(0);
                let _ = ta.set_range_text("  ");
                let _ = ta.set_selection_range(start + 2, start + 2);
                text.set(ta.value());
            }
        }
    };
    // Keep the gutter and the highlight layer aligned with the textarea's scroll.
    let on_scroll = move |_| {
        if let Some(ta) = ta_ref.get() {
            let (top, left) = (ta.scroll_top(), ta.scroll_left());
            if let Some(g) = gutter_ref.get() {
                g.set_scroll_top(top);
            }
            if let Some(h) = hl_ref.get() {
                h.set_scroll_top(top);
                h.set_scroll_left(left);
            }
        }
    };

    view! {
        <div class="editor">
            <h2 class="pane-heading">"Source editor"</h2>
            <div class="editor-hint">{syntax_hint}</div>
            <div class="editor-main">
                <div class="gutter" aria-hidden="true" node_ref=gutter_ref>
                    {move || {
                        (1..=line_count.get())
                            .map(|n| view! { <div class="ln">{n}</div> })
                            .collect_view()
                    }}
                </div>
                <div class="code">
                    // Highlighted text sits behind a transparent-text textarea.
                    <pre class="highlight" node_ref=hl_ref aria-hidden="true" inner_html=highlighted></pre>
                    <textarea
                        class="editor-area"
                        aria-label="Diagram source"
                        aria-describedby="editor-keys"
                        node_ref=ta_ref
                        spellcheck="false"
                        wrap="off"
                        autocomplete="off"
                        autocapitalize="off"
                        prop:value=move || text.get()
                        on:input=move |ev| text.set(event_target_value(&ev))
                        on:blur=move |_| leave_editor.set(false)
                        on:keydown=on_keydown
                        on:scroll=on_scroll
                    ></textarea>
                </div>
            </div>
            <span id="editor-keys" class="editor-keys">"Tab to indent · Esc then Tab to move focus"</span>
            <IssueList issues=issues editor=ta_ref gutter=gutter_ref />
        </div>
    }
}

fn line_selection(text: &str, number: usize) -> Option<(u32, u32)> {
    let mut start = 0;
    for (index, line) in text.split('\n').enumerate() {
        let end = start + line.encode_utf16().count() as u32;
        if index + 1 == number {
            return Some((start, end));
        }
        start = end + 1;
    }
    None
}

#[component]
fn IssueList(
    issues: Signal<Vec<ParseIssue>>,
    editor: NodeRef<leptos::html::Textarea>,
    gutter: NodeRef<leptos::html::Div>,
) -> impl IntoView {
    let jump = move |number| {
        let Some(area) = editor.get_untracked() else {
            return;
        };
        let Some((start, end)) = line_selection(&area.value(), number) else {
            return;
        };
        let _ = area.focus();
        let _ = area.set_selection_range(start, end);
        area.set_scroll_left(0);
        if let Some(line) = gutter
            .get_untracked()
            .and_then(|g| {
                g.query_selector(&format!(".ln:nth-child({number})"))
                    .ok()
                    .flatten()
            })
            .and_then(|node| node.dyn_into::<web_sys::HtmlElement>().ok())
        {
            area.set_scroll_top(line.offset_top() - area.client_height() / 2);
        }
    };
    view! {
        <div class="issues">
            {move || {
                let items = issues.get();
                if items.is_empty() {
                    view! { <div class="issue ok">"✓ no problems"</div> }.into_any()
                } else {
                    items
                        .into_iter()
                        .map(|i| {
                            let cls = match i.severity {
                                Severity::Error => "issue err",
                                Severity::Warning => "issue warn",
                            };
                            let badge = match i.severity {
                                Severity::Error => "error",
                                Severity::Warning => "warn",
                            };
                            view! {
                                <button type="button" class=cls title="Select this line in the source editor"
                                    on:click=move |_| jump(i.line)>
                                    <span class="issue-badge">{badge}</span>
                                    <span class="issue-line">"line " {i.line}</span>
                                    <span class="issue-msg">{i.message}</span>
                                </button>
                            }
                        })
                        .collect_view()
                        .into_any()
                }
            }}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::line_selection;

    #[test]
    fn selects_the_whole_line_in_browser_utf16_offsets() {
        let text = "🦉\n\n  café 🚀\n";
        assert_eq!(line_selection(text, 1), Some((0, 2)));
        assert_eq!(line_selection(text, 3), Some((4, 13)));
        assert_eq!(line_selection(text, 4), Some((14, 14)));
        assert_eq!(line_selection(text, 5), None);
    }
}
