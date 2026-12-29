//! Drag on the visible transcript. Coordinates are terminal cells, not UTF-8 offsets.
use ftui::core::event::{MouseButton::Left, MouseEvent};
use ftui::text::{Line, display_width};
use ftui::{Frame, MouseEventKind, layout::Rect};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub(super) struct Selection {
    /// Last painted transcript area and scroll offset.
    view: (Rect, usize),
    /// Row text of the last paint; kept only while a drag is active.
    rows: Vec<String>,
    drag: Option<Drag>,
}

#[derive(Clone, Copy)]
struct Drag {
    anchor: (u16, u16),
    head: (u16, u16),
    /// The view the anchor belongs to; any change cancels the drag.
    view: (Rect, usize),
}

impl Drag {
    // Compare (row, column) pairs so backwards and forwards drags agree.
    fn range(self, y: u16, width: u16) -> Option<std::ops::Range<u16>> {
        let (top, left) = self.anchor.min(self.head);
        let (bottom, right) = self.anchor.max(self.head);
        if self.anchor == self.head || !(top..=bottom).contains(&y) {
            return None;
        }
        let start = if y == top { left } else { 0 };
        let end = if y == bottom {
            right.saturating_add(1)
        } else {
            width
        };
        Some(start..end)
    }
}

impl Selection {
    pub(super) fn clear(&mut self) {
        self.drag = None;
        self.rows.clear();
    }

    #[cfg(test)]
    pub(super) fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(super) fn paint(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        lines: &[Line<'_>],
        offset: usize,
    ) {
        let view = (area, offset);
        if self.drag.is_some_and(|drag| drag.view != view) {
            self.drag = None;
        }
        self.view = view;
        self.rows.clear();
        if let Some(drag) = self.drag {
            // Refreshed every frame of a drag so a copy matches what is shown.
            self.rows.extend(lines.iter().map(Line::to_plain_text));
            for y in 0..area.height {
                let Some(range) = drag.range(y, area.width) else {
                    continue;
                };
                if let Some(cells) = frame.buffer.row_cells_mut_span(
                    area.y.saturating_add(y),
                    area.x.saturating_add(range.start),
                    area.x.saturating_add(range.end),
                ) {
                    for cell in cells {
                        cell.attrs = cell.attrs.with_flags(
                            cell.attrs.flags() ^ ftui::render::cell::StyleFlags::REVERSE,
                        );
                    }
                }
            }
        }
    }

    fn selected_text(&self, drag: Drag) -> Option<String> {
        let mut lines = Vec::new();
        for (y, row) in (0..self.view.0.height).zip(&self.rows) {
            let Some(range) = drag.range(y, self.view.0.width) else {
                continue;
            };
            let mut line = String::new();
            let mut column = 0;
            for grapheme in row.graphemes(true) {
                if column >= usize::from(range.end) {
                    break;
                }
                column += display_width(grapheme);
                if column > usize::from(range.start) {
                    line.push_str(grapheme);
                }
            }
            lines.push(line.trim_end().to_owned());
        }
        let text = lines.join("\n");
        (!text.trim().is_empty()).then_some(text)
    }

    /// None forwards to the editor. A handled event may yield text on release.
    pub(super) fn mouse(&mut self, mouse: &MouseEvent) -> Option<Option<String>> {
        let area = self.view.0;
        let position = (
            mouse
                .y
                .saturating_sub(area.y)
                .min(area.height.saturating_sub(1)),
            mouse
                .x
                .saturating_sub(area.x)
                .min(area.width.saturating_sub(1)),
        );
        match mouse.kind {
            MouseEventKind::Down(Left) => {
                self.drag = None;
                self.rows.clear();
                if !area.contains(mouse.x, mouse.y) {
                    return None;
                }
                self.drag = Some(Drag {
                    anchor: position,
                    head: position,
                    view: self.view,
                });
                Some(None)
            }
            MouseEventKind::Drag(Left) => {
                self.drag.as_mut()?.head = position;
                Some(None)
            }
            MouseEventKind::Up(Left) => {
                let mut drag = self.drag.take()?;
                drag.head = position;
                Some(self.selected_text(drag))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ftui::{
        GraphemePool,
        MouseEventKind::{Down, Drag as Move, Up},
        text::Text,
    };

    const AREA: Rect = Rect::new(0, 1, 20, 4);

    fn paint(sel: &mut Selection, text: &str, offset: usize) {
        let mut pool = GraphemePool::new();
        let mut frame = Frame::new(20, 8, &mut pool);
        sel.paint(&mut frame, AREA, Text::raw(text).lines(), offset);
    }

    fn mouse(sel: &mut Selection, kind: MouseEventKind, at: (u16, u16)) -> Option<Option<String>> {
        sel.mouse(&MouseEvent::new(kind, at.0, at.1 + AREA.y))
    }

    /// Press, drag and release on the transcript, painting after each step.
    fn drag(text: &str, from: (u16, u16), to: (u16, u16)) -> Option<String> {
        let mut sel = Selection::default();
        paint(&mut sel, text, 0);
        mouse(&mut sel, Down(Left), from);
        paint(&mut sel, text, 0);
        mouse(&mut sel, Move(Left), to);
        paint(&mut sel, text, 0);
        mouse(&mut sel, Up(Left), to).expect("handled")
    }

    #[test]
    fn click_without_drag_copies_nothing() {
        assert_eq!(drag("hello world", (3, 0), (3, 0)), None);
    }

    #[test]
    fn forward_drag_on_one_row_returns_the_dragged_cells() {
        assert_eq!(drag("hello world", (2, 0), (4, 0)), Some("llo".into()));
    }

    #[test]
    fn backwards_drag_returns_the_same_text() {
        assert_eq!(drag("hello world", (4, 0), (2, 0)), Some("llo".into()));
        let text = "alpha\nbeta\ngamma";
        assert_eq!(drag(text, (2, 2), (3, 0)), drag(text, (3, 0), (2, 2)));
    }

    #[test]
    fn drag_over_rows_joins_with_newlines_and_trims_trailing_spaces() {
        let text = "alpha   \n\nbeta   \ngamma";
        assert_eq!(drag(text, (3, 0), (2, 2)), Some("ha\n\nbet".into()));
    }

    #[test]
    fn wide_characters_are_never_split() {
        let text = "漢字ab😀";
        // Either cell of a wide character selects the whole character.
        assert_eq!(drag(text, (1, 0), (2, 0)), Some("漢字".into()));
        assert_eq!(drag(text, (3, 0), (4, 0)), Some("字a".into()));
        assert_eq!(drag(text, (0, 0), (1, 0)), Some("漢".into()));
        assert_eq!(drag(text, (5, 0), (7, 0)), Some("b😀".into()));
    }

    #[test]
    fn offset_change_cancels_the_drag() {
        let mut sel = Selection::default();
        paint(&mut sel, "hello world", 0);
        mouse(&mut sel, Down(Left), (2, 0));
        paint(&mut sel, "hello world", 0);
        mouse(&mut sel, Move(Left), (4, 0));
        paint(&mut sel, "hello world", 1);
        assert_eq!(mouse(&mut sel, Up(Left), (4, 0)), None);
    }

    #[test]
    fn rows_are_kept_only_while_dragging() {
        let mut sel = Selection::default();
        paint(&mut sel, "hello world", 0);
        assert!(sel.rows.is_empty());
        mouse(&mut sel, Down(Left), (2, 0));
        paint(&mut sel, "hello world", 0);
        assert_eq!(sel.rows, ["hello world"]);
        mouse(&mut sel, Up(Left), (4, 0));
        paint(&mut sel, "hello world", 0);
        assert!(sel.rows.is_empty());
    }

    #[test]
    fn zero_size_area_never_panics() {
        let mut sel = Selection::default();
        let mut pool = GraphemePool::new();
        let mut frame = Frame::new(20, 8, &mut pool);
        sel.paint(&mut frame, Rect::new(u16::MAX, u16::MAX, 0, 0), &[], 0);
        let event = |kind| MouseEvent::new(kind, u16::MAX, u16::MAX);
        assert_eq!(sel.mouse(&event(Down(Left))), None);
        assert_eq!(sel.mouse(&event(Move(Left))), None);
        assert_eq!(sel.mouse(&event(Up(Left))), None);
    }
}
