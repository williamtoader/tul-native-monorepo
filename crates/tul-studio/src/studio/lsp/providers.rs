use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use gpui_kit::component::input::{
    highlight_characters, CompletionProvider, DefinitionProvider, EditorState, HoverProvider, Rope,
    RopeExt as _,
};
use gpui_kit::{px, App, Entity, Task, Window};

use crate::studio::state::StudioState;

use super::{uri_to_path, LspKind, LspManager};

#[derive(Clone)]
pub struct StudioLspProvider {
    manager: Arc<LspManager>,
    studio: Entity<StudioState>,
    path: PathBuf,
    lang: &'static str,
    lsp_kind: Option<LspKind>,
}

impl StudioLspProvider {
    pub fn new(
        manager: Arc<LspManager>,
        studio: Entity<StudioState>,
        path: PathBuf,
        lang: &'static str,
        lsp_kind: Option<LspKind>,
    ) -> Self {
        Self {
            manager,
            studio,
            path,
            lang,
            lsp_kind,
        }
    }
}

impl CompletionProvider for StudioLspProvider {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        trigger: lsp_types::CompletionContext,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<lsp_types::CompletionResponse>> {
        let pos = text.offset_to_position(offset);
        let source_text = text.to_string();
        let manager = Arc::clone(&self.manager);
        let path = self.path.clone();
        let lang = self.lang;
        let (use_lsp, include_buffer_words) = {
            let s = self.studio.read(cx);
            (
                s.settings.lsp_enabled && self.lsp_kind.is_some(),
                s.settings.buffer_word_completions,
            )
        };
        let invoked = trigger.trigger_kind == lsp_types::CompletionTriggerKind::INVOKED;
        cx.background_executor().spawn(async move {
            manager.complete(
                &path,
                lang,
                &source_text,
                offset,
                pos,
                use_lsp,
                include_buffer_words,
                invoked,
            )
        })
    }

    fn is_completion_trigger(&self, _offset: usize, new_text: &str, cx: &mut App) -> bool {
        if !self.studio.read(cx).settings.auto_completions {
            return false;
        }
        if new_text.is_empty() || new_text.chars().count() > 4 {
            return false;
        }
        let Some(last) = new_text.chars().last() else {
            return false;
        };
        last.is_ascii_alphanumeric() || matches!(last, '.' | ':' | '"' | '/' | '_')
    }
}

impl HoverProvider for StudioLspProvider {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Option<lsp_types::Hover>>> {
        if self.lsp_kind.is_none() || !self.studio.read(cx).settings.lsp_enabled {
            return Task::ready(Ok(None));
        }
        let pos = text.offset_to_position(offset);
        let word = text.word_at(offset);
        let manager = Arc::clone(&self.manager);
        let path = self.path.clone();
        cx.background_executor()
            .spawn(async move { manager.hover(&path, pos, &word) })
    }
}

impl DefinitionProvider for StudioLspProvider {
    fn definitions(
        &self,
        text: &Rope,
        offset: usize,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Vec<lsp_types::LocationLink>>> {
        if self.lsp_kind.is_none() || !self.studio.read(cx).settings.lsp_enabled {
            return Task::ready(Ok(Vec::new()));
        }
        let pos = text.offset_to_position(offset);
        let manager = Arc::clone(&self.manager);
        let path = self.path.clone();
        cx.background_executor()
            .spawn(async move { manager.definition(&path, pos) })
    }
}

pub fn attach_editor_intelligence(
    editor: &mut EditorState,
    manager: Arc<LspManager>,
    studio: Entity<StudioState>,
    path: PathBuf,
    lang: &'static str,
    lsp_kind: Option<LspKind>,
) {
    let has_lsp = lsp_kind.is_some();
    let provider = Rc::new(StudioLspProvider::new(
        manager,
        studio.clone(),
        path,
        lang,
        lsp_kind,
    ));
    let lsp = editor.lsp_mut();
    lsp.completion_provider = Some(provider.clone());
    lsp.completion_menu.max_width = px(440.0);
    lsp.set_completion_highlighter(Rc::new(highlight_characters));
    if has_lsp {
        lsp.hover_provider = Some(provider.clone());
        lsp.definition_provider = Some(provider);
        lsp.show_document = Some(Rc::new(move |params, _window, cx| {
            if params.external == Some(true) {
                return false;
            }
            let Some(target) = uri_to_path(&params.uri) else {
                return false;
            };
            let pos = params
                .selection
                .map(|r| (r.start.line, r.start.character));
            studio.update(cx, |s, cx| {
                s.open_file_in_workspace(target, pos, cx);
            });
            true
        }));
    }
}

pub fn attach_lsp_to_editor(
    editor: &mut EditorState,
    manager: Arc<LspManager>,
    studio: Entity<StudioState>,
    path: PathBuf,
    kind: LspKind,
) {
    let lang = super::language_for_path(&path);
    attach_editor_intelligence(editor, manager, studio, path, lang, Some(kind));
}
