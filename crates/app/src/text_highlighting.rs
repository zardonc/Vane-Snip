//! One syntax collection shared by rich text and the read-only source editor.
use gpui::{App, Context, Global, HighlightStyle, SharedString, Window, rgb};
use gpui_kit::base::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter,
    InputHighlighterFactory, SyntaxContext,
};
use gpui_kit::base::text::CodeBlock;
use gpui_kit::component::ActiveTheme;
use ropey::Rope;
use std::{
    ops::Range,
    rc::Rc,
    sync::{Arc, LazyLock},
};
use syntect::{
    parsing::{ParseState, Scope, ScopeStack, SyntaxSet},
    util::LinesWithEndings,
};

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(|| {
    #[cfg(test)]
    SYNTAX_LOADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    two_face::syntax::extra_newlines()
});
#[cfg(test)]
static SYNTAX_LOADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(test)]
static PARSES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

type NamedSpans = Vec<(Range<usize>, &'static str)>;
pub(crate) type CodeHighlighter =
    dyn Fn(&CodeBlock) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync;

fn syntax(language: &str) -> Option<&'static syntect::parsing::SyntaxReference> {
    let language = match language {
        "js" => "javascript",
        "ts" => "typescript",
        "py" => "python",
        "cs" | "csharp" => "cs",
        "sh" | "shell" => "bash",
        other => other,
    };
    SYNTAXES
        .find_syntax_by_token(language)
        .or_else(|| SYNTAXES.find_syntax_by_extension(language))
        .or_else(|| SYNTAXES.find_syntax_by_name(language))
}

fn scope_name(stack: &ScopeStack) -> Option<&'static str> {
    // Scope prefixes are interned once; matching does not construct strings.
    static NAMES: LazyLock<Vec<(Scope, &'static str)>> = LazyLock::new(|| {
        [
            ("comment", "comment"),
            ("string", "string"),
            ("keyword.operator", "operator"),
            ("keyword", "keyword"),
            ("storage", "keyword"),
            ("constant.numeric", "number"),
            ("constant.language", "boolean"),
            ("constant", "constant"),
            ("support.constant", "constant"),
            ("entity.name.function", "function"),
            ("support.function", "function"),
            ("entity.name.type", "type"),
            ("entity.name.class", "type"),
            ("entity.name.struct", "type"),
            ("entity.name.enum", "type"),
            ("entity.name.trait", "type"),
            ("entity.name.interface", "type"),
            ("support.type", "type"),
            ("support.class", "type"),
            ("entity.name.tag", "tag"),
            ("entity.other.attribute-name", "attribute"),
            ("variable.parameter", "variable"),
            ("variable", "variable"),
            ("punctuation", "punctuation"),
        ]
        .into_iter()
        .map(|(prefix, name)| (Scope::new(prefix).expect("valid semantic scope"), name))
        .collect()
    });
    stack.as_slice().iter().rev().find_map(|scope| {
        NAMES
            .iter()
            .find_map(|(prefix, name)| prefix.is_prefix_of(*scope).then_some(*name))
    })
}

fn parse(language: &str, source: &str) -> NamedSpans {
    let Some(syntax) = syntax(language) else {
        return Vec::new();
    };
    #[cfg(test)]
    PARSES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut parser = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let mut spans = Vec::new();
    let mut offset = 0;
    for line in LinesWithEndings::from(source) {
        if line.len() > 10_000 {
            offset += line.len();
            continue;
        }
        let mut cursor = 0;
        let mut push = |range: Range<usize>, stack: &ScopeStack| {
            if !range.is_empty()
                && let Some(name) = scope_name(stack)
            {
                spans.push(((offset + range.start)..(offset + range.end), name));
            }
        };
        if let Ok(operations) = parser.parse_line(line, &SYNTAXES) {
            for (at, operation) in operations {
                let at = at.min(line.len());
                push(cursor..at, &stack);
                let _ = stack.apply(&operation);
                cursor = at;
            }
        }
        push(cursor..line.len(), &stack);
        offset += line.len();
    }
    spans
}

fn highlight(
    block: &CodeBlock,
    resolver: &dyn HighlightStyleResolver,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let Some(language) = block.lang() else {
        return Vec::new();
    };
    parse(language.as_ref(), block.code().as_ref())
        .into_iter()
        .filter_map(|(range, name)| resolver.style(name).map(|style| (range, style)))
        .collect()
}

struct CodeStageColors;
impl HighlightStyleResolver for CodeStageColors {
    fn style(&self, name: &str) -> Option<HighlightStyle> {
        use vane_core::theme::*;
        let color = match name {
            "comment" => CODE_COMMENT,
            "string" => CODE_STRING,
            "keyword" | "operator" => CODE_KEYWORD,
            "number" | "boolean" | "constant" => CODE_CONSTANT,
            "function" => CODE_FUNCTION,
            "type" => CODE_TYPE,
            _ => return None,
        };
        Some(HighlightStyle {
            color: Some(rgb(color).into()),
            ..Default::default()
        })
    }
}

#[cfg(test)]
pub(crate) fn dark_code_highlights(block: &CodeBlock) -> Vec<(Range<usize>, HighlightStyle)> {
    highlight(block, &CodeStageColors)
}

pub(crate) fn dark_code_highlighter() -> Arc<CodeHighlighter> {
    static HIGHLIGHTER: LazyLock<Arc<CodeHighlighter>> =
        LazyLock::new(|| Arc::new(|block| highlight(block, &CodeStageColors)));
    HIGHLIGHTER.clone()
}

struct Installed;
impl Global for Installed {}

/// Preserve Kit's rich-text style while replacing only its parser callback.
fn install_defaults(cx: &mut App) {
    let theme = cx.theme().highlight_theme.clone();
    gpui_kit::base::TextViewDefaults::global(cx)
        .with_code_block_highlighter(move |block| highlight(block, theme.as_ref()))
        .install(cx);
}

pub(crate) fn init(cx: &mut App) {
    if cx.has_global::<Installed>() {
        return;
    }
    install_defaults(cx);
    cx.observe_global::<gpui_kit::base::TextViewDefaults>(|cx| {
        // Theme::sync_base replaces the defaults even without replacing Theme.
        // Our own install already has a highlighter, so its notification stops here.
        if !gpui_kit::base::TextViewDefaults::global(cx).has_code_block_highlighter() {
            install_defaults(cx);
        }
    })
    .detach();
    cx.set_global(Installed);
}

struct SourceHighlighter {
    language: SharedString,
    spans: NamedSpans,
}
impl InputHighlighter for SourceHighlighter {
    fn language(&self) -> SharedString {
        self.language.clone()
    }
    fn update(
        &mut self,
        _: Option<InputEdit>,
        text: &Rope,
        _: bool,
        _: &mut Window,
        _: &mut Context<EditorState>,
    ) {
        self.spans = parse(self.language.as_ref(), &text.to_string());
    }
    fn styles(
        &self,
        range: &Range<usize>,
        resolver: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut result = Vec::new();
        let mut cursor = range.start;
        for (span, name) in &self.spans {
            let start = span.start.max(range.start);
            let end = span.end.min(range.end);
            if start >= end {
                continue;
            }
            if cursor < start {
                result.push((cursor..start, HighlightStyle::default()));
            }
            result.push((start..end, resolver.style(name).unwrap_or_default()));
            cursor = end;
        }
        if cursor < range.end {
            result.push((cursor..range.end, HighlightStyle::default()));
        }
        result
    }
    fn fold_ranges(&self, text: &Rope) -> Vec<FoldRange> {
        let source = text.to_string();
        let mut starts = Vec::new();
        let mut folds = Vec::new();
        let mut line: usize = 0;
        let mut spans = self.spans.iter().peekable();
        for (offset, ch) in source.char_indices() {
            if ch == '\n' {
                line += 1;
            }
            while spans.peek().is_some_and(|(range, _)| range.end <= offset) {
                spans.next();
            }
            if spans.peek().is_some_and(|(range, name)| {
                range.contains(&offset) && matches!(*name, "string" | "comment")
            }) {
                continue;
            }
            match ch {
                '{' => starts.push(line),
                '}' => {
                    if let Some(start) = starts.pop()
                        && line.saturating_sub(start) >= 2
                    {
                        folds.push(FoldRange::new(start, line));
                    }
                }
                _ => {}
            }
        }
        folds.sort_by_key(|range| range.start_line);
        folds.dedup_by_key(|range| range.start_line);
        folds
    }
    fn syntax_contexts(&self, range: &Range<usize>) -> Option<Vec<(Range<usize>, SyntaxContext)>> {
        Some(
            self.spans
                .iter()
                .filter_map(|(span, name)| {
                    let context = match *name {
                        "string" => SyntaxContext::String,
                        "comment" => SyntaxContext::Comment,
                        _ => return None,
                    };
                    let clipped = span.start.max(range.start)..span.end.min(range.end);
                    (!clipped.is_empty()).then_some((clipped, context))
                })
                .collect(),
        )
    }
}

pub(crate) fn source_highlighter_factory() -> InputHighlighterFactory {
    Rc::new(|language| {
        syntax(language).map(|_| {
            Box::new(SourceHighlighter {
                language: language.to_owned().into(),
                spans: Vec::new(),
            }) as Box<dyn InputHighlighter>
        })
    })
}

pub(crate) fn source_state(
    language: &str,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) -> EditorState {
    let mut state = EditorState::new(window, cx).language(language);
    state.set_highlighter_factory(source_highlighter_factory(), cx);
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{IntoElement, Render, prelude::*};
    use gpui_kit::component::Theme;
    use gpui_kit::test::TestWindowExt;

    struct SourceFixture(gpui::Entity<EditorState>);
    impl Render for SourceFixture {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            gpui_kit::component::input::Editor::new(&self.0)
        }
    }
    struct MarkdownFixture;
    impl Render for MarkdownFixture {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            gpui_kit::component::text::TextView::markdown(
                "shared-syntax-fixture",
                "```rust\nfn main() { let n = 42; }\n```",
            )
        }
    }

    #[gpui::test]
    fn one_syntax_set_serves_stage_theme_and_source(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_kit::init);
        let code = "// comment\nfn main() {\nlet answer = 42; let s = \"hello }\";\n}\n";
        let block = CodeBlock::from_code(code, Some("rust"));
        assert!(!dark_code_highlighter()(&block).is_empty());
        for theme in [
            gpui_kit::component::highlighter::HighlightTheme::default_light(),
            gpui_kit::component::highlighter::HighlightTheme::default_dark(),
        ] {
            assert!(!highlight(&block, theme.as_ref()).is_empty());
        }
        let (_, visual) = cx.add_window_view(|window, cx| {
            let state = cx.new(|cx| source_state("rust", window, cx));
            let mut highlighter = source_highlighter_factory()("rust").unwrap();
            state.update(cx, |_, cx| {
                highlighter.update(None, &Rope::from_str(code), false, window, cx)
            });
            let ranges = highlighter.styles(&(0..code.len()), &CodeStageColors);
            assert_eq!(ranges.first().unwrap().0.start, 0);
            assert_eq!(ranges.last().unwrap().0.end, code.len());
            assert!(ranges.windows(2).all(|p| p[0].0.end == p[1].0.start));
            assert!(ranges.iter().any(|(_, style)| style.color.is_some()));
            assert_eq!(highlighter.fold_ranges(&Rope::from_str(code)).len(), 1);
            assert!(
                !highlighter
                    .syntax_contexts(&(0..code.len()))
                    .unwrap()
                    .is_empty()
            );
            state.update(cx, |state, cx| state.set_value(code, window, cx));
            SourceFixture(state)
        });
        visual.run_until_parked();
        assert_eq!(SYNTAX_LOADS.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert!(source_highlighter_factory()("unknown-language").is_none());
    }

    #[gpui::test]
    fn default_markdown_keeps_highlighting_after_theme_change_and_reuses_cache(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            init(cx);
        });
        let (view, visual) = cx.add_window_view(|_, _| MarkdownFixture);
        visual.run_until_parked();
        for mode in [
            gpui_kit::component::ThemeMode::Light,
            gpui_kit::component::ThemeMode::Dark,
        ] {
            visual.update(|_, cx| Theme::change(mode, None, cx));
            visual.run_until_parked();
            visual.update(|window, cx| {
                assert!(gpui_kit::base::TextViewDefaults::global(cx).has_code_block_highlighter());
                window.render_frame(cx);
            });
            let before = PARSES.load(std::sync::atomic::Ordering::Relaxed);
            assert!(
                before > 0,
                "normal Markdown must use the application parser"
            );
            visual.update(|window, cx| {
                view.update(cx, |_, cx| cx.notify());
                window.render_frame(cx);
            });
            assert_eq!(
                PARSES.load(std::sync::atomic::Ordering::Relaxed),
                before,
                "unchanged repaint reparsed code"
            );
            visual.update(|_, cx| Theme::sync_base(cx));
            visual.run_until_parked();
            visual.update(|_, cx| {
                assert!(gpui_kit::base::TextViewDefaults::global(cx).has_code_block_highlighter())
            });
        }
    }
}
