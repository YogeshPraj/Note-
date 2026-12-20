//! Document List, Function List and Character Panel: commands, row building and row activation.
use super::side::{self, Kind, SidePane, SideRow};
use crate::application::{Application, Page};
use gpui_kit::{Context, Window};
use std::rc::Rc;

impl Application {
    /// Toggle a side panel: the same kind hides it, another kind switches to it.
    pub(super) fn toggle_side(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let Some(bench) = self.bench(cx) else {
            self.report("The side panel is not installed.", cx);
            return;
        };
        if bench.read(cx).side_kind() == Some(kind) {
            bench.update(cx, |bench, cx| bench.set_side(None, cx));
            return;
        }
        if kind == Kind::Functions && self.document().is_none() {
            self.report("Open a document to list its functions.", cx);
            return;
        }
        let pane = self.side_pane(kind, cx);
        bench.update(cx, |bench, cx| bench.set_side(Some(pane), cx));
    }

    pub(super) fn close_side(&mut self, cx: &mut Context<Self>) {
        if let Some(bench) = self.bench(cx) {
            bench.update(cx, |bench, cx| bench.set_side(None, cx));
        }
    }

    /// Rebuild the shown panel after a change of pages or text. Called from `workbench_show`.
    pub(super) fn refresh_side(&mut self, cx: &mut Context<Self>) {
        let Some(bench) = self.bench(cx) else { return };
        let Some(kind) = bench.read(cx).side_kind() else { return };
        if kind == Kind::Characters {
            return;
        }
        let pane = self.side_pane(kind, cx);
        bench.update(cx, |bench, cx| bench.set_side(Some(pane), cx));
    }

    fn side_pane(&mut self, kind: Kind, cx: &mut Context<Self>) -> SidePane {
        let (rows, current) = match kind {
            Kind::Documents => self.document_list(cx),
            Kind::Functions => (self.function_rows(cx), None),
            Kind::Characters => (Rc::new(side::character_rows()), None),
            Kind::Clipboard => {
                (Rc::new(self.clip_rows().into_iter().enumerate().map(|(row, label)| SideRow { label, hint: String::new(), target: row }).collect()), None)
            }
        };
        SidePane { kind, rows, current }
    }

    fn document_list(&self, cx: &Context<Self>) -> (Rc<Vec<SideRow>>, Option<usize>) {
        let mut current = None;
        let rows = self
            .pages
            .iter()
            .enumerate()
            .filter_map(|(index, page)| {
                let Page::Document(doc) = page else { return None };
                let name = doc
                    .path
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .map_or_else(|| format!("Untitled {}", doc.id), |name| name.to_string_lossy().into_owned());
                if index == self.active {
                    current = Some(index);
                }
                let dirty = doc.editor.read(cx).model.is_dirty();
                Some(SideRow { label: format!("{}{name}", if dirty { "* " } else { "" }), hint: String::new(), target: index })
            })
            .collect::<Vec<_>>();
        let current = current.and_then(|index| rows.iter().position(|row| row.target == index));
        (Rc::new(rows), current)
    }

    /// The active document's outline, recomputed only when its text changed.
    fn function_rows(&mut self, cx: &mut Context<Self>) -> Rc<Vec<SideRow>> {
        let Some(doc) = self.document() else { return Rc::new(Vec::new()) };
        let (id, editor) = (doc.id, doc.editor.clone());
        let revision = editor.read(cx).model.revision();
        let Some(bench) = self.bench(cx) else { return Rc::new(Vec::new()) };
        if let Some((cached_id, cached_revision, rows)) = &bench.read(cx).state.functions
            && (*cached_id, *cached_revision) == (id, revision)
        {
            return rows.clone();
        }
        let rows: Rc<Vec<SideRow>> = Rc::new(
            editor.read(cx).function_list().into_iter().map(|(line, name)| SideRow { label: name, hint: format!("{}", line + 1), target: line + 1 }).collect(),
        );
        bench.update(cx, |bench, _| bench.state.functions = Some((id, revision, rows.clone())));
        rows
    }

    /// Delete on a side-panel row: only the clipboard history has deletable rows.
    pub(super) fn side_deleted(&mut self, target: usize, cx: &mut Context<Self>) {
        if self.bench(cx).and_then(|bench| bench.read(cx).side_kind()) != Some(Kind::Clipboard) {
            return;
        }
        if !self.clip_remove(target, cx) {
            self.report("That clipboard entry is gone.", cx);
        }
        self.refresh_side(cx);
    }

    /// The clipboard history changed (call after `clip_poll`): redraw the panel when it is the one shown.
    pub(in crate::application) fn side_clip_changed(&mut self, cx: &mut Context<Self>) {
        let shown = self.bench(cx).is_some_and(|bench| bench.read(cx).side_kind() == Some(Kind::Clipboard));
        if shown {
            self.refresh_side(cx);
        }
    }

    /// A row was activated: select the document, go to the function's line or insert the character in the active document.
    pub(super) fn side_activated(&mut self, target: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.bench(cx).and_then(|bench| bench.read(cx).side_kind()) else { return };
        if kind == Kind::Documents {
            self.select(target, window, cx);
            return;
        }
        let Some(editor) = self.document().map(|doc| doc.editor.clone()) else {
            self.report("Open a document first.", cx);
            return;
        };
        if kind == Kind::Clipboard {
            if editor.read(cx).model.is_read_only() {
                self.report("The document is read-only.", cx);
            } else {
                self.clip_insert(target, window, cx);
                editor.update(cx, |editor, cx| editor.focus(window, cx));
            }
            return;
        }
        let result = match kind {
            Kind::Functions => editor.update(cx, |editor, cx| editor.goto_line(target, None, window, cx)),
            _ => match side::insertion(target) {
                Some(text) => editor.update(cx, |editor, cx| editor.insert_text(&text, window, cx)),
                None => return,
            },
        };
        match result {
            Ok(()) => editor.update(cx, |editor, cx| editor.focus(window, cx)),
            Err(error) => self.report(error, cx),
        }
    }
}
