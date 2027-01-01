//! Scene transactions are grouped at gesture boundaries using GPUI Kit's real UndoHistory.
use gpui_kit::component::history::UndoHistory;
use vane_core::editor::EditorScene;
#[derive(Clone)]
struct Change {
    before: EditorScene,
    after: EditorScene,
}
pub struct EditorDocument {
    pub scene: EditorScene,
    history: UndoHistory<Change>,
}
impl Default for EditorDocument {
    fn default() -> Self {
        Self {
            scene: EditorScene::default(),
            history: UndoHistory::new().max_undos(200),
        }
    }
}
impl EditorDocument {
    pub fn edit(&mut self, operation: impl FnOnce(&mut EditorScene)) {
        let before = self.scene.clone();
        operation(&mut self.scene);
        self.commit(before);
    }
    pub fn commit(&mut self, before: EditorScene) {
        if before != self.scene {
            self.history.push(Change {
                before,
                after: self.scene.clone(),
            });
        }
    }
    pub fn undo(&mut self) {
        if let Some(changes) = self.history.undo() {
            for change in changes.into_iter().rev() {
                self.scene = change.before;
            }
        }
    }
    pub fn redo(&mut self) {
        if let Some(changes) = self.history.redo() {
            for change in changes {
                self.scene = change.after;
            }
        }
    }
    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use vane_core::editor::{Point, Style, Tool};
    #[test]
    fn create_move_resize_style_delete_and_clear_are_reversible() {
        let mut doc = EditorDocument::default();
        doc.edit(|s| {
            s.insert(
                Tool::Rectangle,
                vec![Point { x: 10., y: 10. }, Point { x: 30., y: 30. }],
                Style::default(),
                String::new(),
            );
        });
        let created = doc.scene.clone();
        let id = created.nodes[0].id;
        doc.edit(|s| s.translate(id, Point { x: 15., y: 5. }));
        assert_eq!(doc.scene.node(id).unwrap().bounds().x, 25.);
        doc.undo();
        assert_eq!(doc.scene, created);
        doc.redo();
        assert_eq!(doc.scene.node(id).unwrap().bounds().x, 25.);
        doc.edit(|s| s.resize(id, 2, Point { x: 65., y: 55. }));
        assert_eq!(doc.scene.node(id).unwrap().bounds().width, 40.);
        let resized = doc.scene.clone();
        doc.edit(|s| {
            s.set_style(
                id,
                Style {
                    color: [0, 0, 255, 255],
                    width: 8.,
                    ..Style::default()
                },
            )
        });
        doc.undo();
        assert_eq!(doc.scene, resized);
        doc.redo();
        doc.edit(|s| s.delete(id));
        assert!(doc.scene.nodes.is_empty());
        doc.undo();
        assert_eq!(doc.scene.nodes.len(), 1);
        doc.edit(EditorScene::clear);
        assert!(doc.scene.nodes.is_empty());
        doc.undo();
        assert_eq!(doc.scene.nodes.len(), 1);
        doc.edit(|s| s.translate(id, Point { x: 1., y: 1. }));
        assert!(!doc.can_redo());
    }
    #[test]
    fn every_tool_has_independent_reversible_geometry_and_style() {
        let mut doc = EditorDocument::default();
        for tool in Tool::ALL {
            let before = doc.scene.clone();
            doc.edit(|s| {
                s.insert(
                    tool,
                    vec![Point { x: 10., y: 20. }, Point { x: 30., y: 40. }],
                    Style::for_tool(tool),
                    if tool == Tool::Text {
                        "你好 😀".into()
                    } else {
                        String::new()
                    },
                );
            });
            let created = doc.scene.clone();
            let id = doc.scene.nodes.last().unwrap().id;
            doc.undo();
            assert_eq!(doc.scene, before);
            doc.redo();
            assert_eq!(doc.scene, created);
            doc.edit(|s| s.translate(id, Point { x: 20., y: 10. }));
            assert_eq!(doc.scene.node(id).unwrap().bounds().x, 30.);
            doc.undo();
            assert_eq!(doc.scene, created);
            doc.redo();
            let moved = doc.scene.clone();
            let handle = if tool == Tool::Arrow { 1 } else { 2 };
            doc.edit(|s| s.resize(id, handle, Point { x: 70., y: 80. }));
            assert_eq!(doc.scene.node(id).unwrap().bounds().width, 40.);
            doc.undo();
            assert_eq!(doc.scene, moved);
            doc.redo();
            let resized = doc.scene.clone();
            doc.edit(|s| {
                s.set_style(
                    id,
                    Style {
                        color: [20, 40, 60, 255],
                        width: 9.,
                        font_size: 36.,
                        ..Style::default()
                    },
                )
            });
            doc.undo();
            assert_eq!(doc.scene, resized);
            doc.redo();
            let styled = doc.scene.clone();
            doc.edit(|s| s.delete(id));
            assert!(doc.scene.node(id).is_none());
            doc.undo();
            assert_eq!(doc.scene, styled);
        }
        let all = doc.scene.clone();
        assert_eq!(all.nodes.len(), 6);
        doc.edit(EditorScene::clear);
        assert!(doc.scene.nodes.is_empty());
        doc.undo();
        assert_eq!(doc.scene, all);
        doc.redo();
        assert!(doc.scene.nodes.is_empty());
    }
}
