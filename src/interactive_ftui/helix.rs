//! Opt-in Helix-style modal editing for the input line.
//!
//! Pure core: no terminal, no ftui types, no IO. It sees the draft text and
//! the editor's cursor/anchor, and answers with at most one text edit. The
//! adapter in `interactive_ftui.rs` maps key events and applies the result.
//!
//! Positions are byte offsets at grapheme boundaries; inside a command they
//! are grapheme indices, so no command slices inside a cluster.

// Selection math: a = anchor, h = head, d = document, c = key, r = range.
#![allow(clippy::many_single_char_names)]

use std::cmp::Ordering;
use std::ops::Range as Span;

use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Insert,
    Normal,
    Select,
}

/// The keys the core understands; the adapter maps everything else away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Esc,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Span<usize>,
    pub text: String,
}

/// The editor state the core reads: text, cursor byte, selection anchor byte.
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    pub text: &'a str,
    pub caret: usize,
    pub anchor: Option<usize>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Out {
    /// False: the key is not a Helix key, the caller keeps its normal path.
    pub handled: bool,
    pub edit: Option<Edit>,
}

/// A grapheme-indexed view of the text. `offs[i]` is the byte start of
/// grapheme `i`; the last entry is the text length (the end cell).
struct Doc<'a> {
    text: &'a str,
    offs: Vec<usize>,
    lines: Vec<usize>,
}

impl<'a> Doc<'a> {
    fn new(text: &'a str) -> Self {
        let mut offs: Vec<usize> = text.grapheme_indices(true).map(|(b, _)| b).collect();
        offs.push(text.len());
        let n = offs.len() - 1;
        let eol = |i: usize| matches!(text.as_bytes()[offs[i]], b'\n' | b'\r');
        let lines = std::iter::once(0)
            .chain((0..n).filter(|&i| eol(i)).map(|i| i + 1))
            .collect();
        Self { text, offs, lines }
    }
    fn n(&self) -> usize {
        self.offs.len() - 1
    }
    fn g(&self, i: usize) -> &str {
        &self.text[self.offs[i]..self.offs[i + 1]]
    }
    fn eol(&self, i: usize) -> bool {
        i < self.n() && matches!(self.text.as_bytes()[self.offs[i]], b'\n' | b'\r')
    }
    fn byte(&self, i: usize) -> usize {
        self.offs[i.min(self.n())]
    }
    /// Grapheme index of a byte offset; an offset inside a cluster floors.
    fn idx(&self, b: usize) -> usize {
        self.offs.partition_point(|&o| o <= b).saturating_sub(1)
    }
    fn next(&self, i: usize) -> usize {
        (i + 1).min(self.n())
    }
    fn line_of(&self, i: usize) -> usize {
        self.lines.partition_point(|&s| s <= i).saturating_sub(1)
    }
    fn line_start(&self, l: usize) -> usize {
        self.lines.get(l).copied().unwrap_or(self.n())
    }
    /// The newline cell of the line, or the end cell on the last line.
    fn line_end(&self, l: usize) -> usize {
        self.lines.get(l + 1).map_or(self.n(), |s| s - 1)
    }
    /// The first cell of the line that is not whitespace, if any.
    fn first_non_blank(&self, l: usize) -> Option<usize> {
        (self.line_start(l)..self.line_end(l)).find(|&i| !self.cell(i).ws)
    }
    fn cell(&self, i: usize) -> Cell {
        let g = self.g(i);
        let c = g.chars().next().unwrap_or(' ');
        let eol = self.eol(i);
        Cell {
            cat: category(c, eol),
            ws: c.is_whitespace(),
            eol,
        }
    }
}

/// A selection in grapheme indices, with Helix's exclusive end. The block
/// cursor sits on `h - 1` when `h > a`, else on `h`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct R {
    a: usize,
    h: usize,
}

impl R {
    fn point(i: usize) -> Self {
        Self { a: i, h: i }
    }
    fn from(self) -> usize {
        self.a.min(self.h)
    }
    fn to(self) -> usize {
        self.a.max(self.h)
    }
    fn cursor(self) -> usize {
        if self.h > self.a { self.h - 1 } else { self.h }
    }
    /// Move the block cursor to `i`, keeping a one-cell minimum (as hx).
    fn put(self, d: &Doc, i: usize, extend: bool) -> Self {
        if !extend {
            return Self::point(i);
        }
        let a = if self.h >= self.a && i < self.a {
            d.next(self.a)
        } else if self.h < self.a && i >= self.a {
            self.a.saturating_sub(1)
        } else {
            self.a
        };
        if a <= i {
            Self { a, h: d.next(i) }
        } else {
            Self { a, h: i }
        }
    }
    fn min1(self, d: &Doc) -> Self {
        if self.a == self.h {
            Self {
                a: self.a,
                h: d.next(self.h),
            }
        } else {
            self
        }
    }
    fn clamp(self, d: &Doc) -> Self {
        Self {
            a: self.a.min(d.n()),
            h: self.h.min(d.n()),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cat {
    Eol,
    Space,
    Word,
    Punct,
    Other,
}

#[derive(Clone, Copy)]
struct Cell {
    cat: Cat,
    ws: bool,
    eol: bool,
}

/// Helix's char classes, from the first char of a cluster so a combining
/// mark stays with its letter. Symbols such as `$` and `+` are not
/// punctuation, as in hx.
fn category(c: char, eol: bool) -> Cat {
    if eol {
        Cat::Eol
    } else if c.is_whitespace() {
        Cat::Space
    } else if c.is_alphanumeric() || c == '_' {
        Cat::Word
    } else if c.is_ascii_punctuation() {
        if "$+<=>^`|~".contains(c) {
            Cat::Other
        } else {
            Cat::Punct
        }
    } else if matches!(
        c,
        '\u{a1}' | '\u{a7}' | '\u{ab}' | '\u{b6}' | '\u{b7}' | '\u{bb}' | '\u{bf}'
    ) || ('\u{2010}'..='\u{2027}').contains(&c)
        || ('\u{3001}'..='\u{3003}').contains(&c)
    {
        Cat::Punct
    } else {
        Cat::Other
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    NextStart,
    NextEnd,
    PrevStart,
    PrevEnd,
}

fn boundary(a: Cell, b: Cell, long: bool) -> bool {
    if long {
        !matches!(
            (a.cat, b.cat),
            (Cat::Word, Cat::Punct) | (Cat::Punct, Cat::Word)
        ) && a.cat != b.cat
    } else {
        a.cat != b.cat
    }
}

fn reached(t: Target, long: bool, p: Cell, n: Cell) -> bool {
    match t {
        Target::NextStart | Target::PrevEnd => boundary(p, n, long) && (n.eol || !n.ws),
        Target::NextEnd | Target::PrevStart => boundary(p, n, long) && (!p.ws || n.eol),
    }
}

/// hx `range_to_target`, over grapheme cells instead of chars.
fn range_to_target(d: &Doc, t: Target, long: bool, origin: R) -> R {
    let fwd = matches!(t, Target::NextStart | Target::NextEnd);
    let n = d.n();
    let (mut anchor, mut head) = (origin.a, origin.h);
    let mut it = head;
    let mut prev = if fwd {
        (it > 0).then(|| d.cell(it - 1))
    } else {
        (it < n).then(|| d.cell(it))
    };
    // the iterator: forward yields cell `it`, backward yields cell `it - 1`
    let take = |it: &mut usize| -> Option<Cell> {
        if fwd {
            (*it < n).then(|| {
                *it += 1;
                d.cell(*it - 1)
            })
        } else {
            (*it > 0).then(|| {
                *it -= 1;
                d.cell(*it)
            })
        }
    };
    let step = |h: &mut usize| *h = if fwd { *h + 1 } else { h.saturating_sub(1) };
    while let Some(c) = take(&mut it) {
        if c.eol {
            prev = Some(c);
            step(&mut head);
        } else {
            // put the cell back
            it = if fwd { it - 1 } else { it + 1 };
            break;
        }
    }
    if prev.is_some_and(|c| c.eol) {
        anchor = head;
    }
    let head_start = head;
    while let Some(next) = take(&mut it) {
        if prev.is_none_or(|p| reached(t, long, p, next)) {
            if head == head_start {
                anchor = head;
            } else {
                break;
            }
        }
        prev = Some(next);
        step(&mut head);
    }
    R { a: anchor, h: head }
}

fn word_move(d: &Doc, r: R, count: usize, t: Target, long: bool) -> R {
    let prev_dir = matches!(t, Target::PrevStart | Target::PrevEnd);
    if (prev_dir && r.h == 0) || (!prev_dir && r.h == d.n()) {
        return r;
    }
    // block-cursor semantics: the anchor is irrelevant to the result
    let mut r = if prev_dir {
        if r.a < r.h {
            R { a: r.h, h: r.h - 1 }
        } else {
            R {
                a: d.next(r.h),
                h: r.h,
            }
        }
    } else if r.a < r.h {
        R { a: r.h - 1, h: r.h }
    } else {
        R {
            a: r.h,
            h: d.next(r.h),
        }
    };
    for _ in 0..count {
        let next = range_to_target(d, t, long, r);
        if next == r {
            break;
        }
        r = next;
    }
    r
}

/// hx `find_nth_char`: the index of the nth match, searching from gap `pos`.
fn find_nth(d: &Doc, mut n: usize, ch: &str, mut pos: usize, fwd: bool) -> Option<usize> {
    if n == 0 || pos > d.n() {
        return None;
    }
    loop {
        if fwd {
            if pos >= d.n() {
                return None;
            }
            if d.g(pos) == ch {
                n -= 1;
                if n == 0 {
                    return Some(pos);
                }
            }
            pos += 1;
        } else {
            if pos == 0 {
                return None;
            }
            pos -= 1;
            if d.g(pos) == ch {
                n -= 1;
                if n == 0 {
                    return Some(pos);
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pending {
    None,
    Goto,
    Replace,
    Find { fwd: bool, incl: bool },
}

/// How the cursor lands when an insert session ends (hx `normal_mode`).
#[derive(Clone, Debug)]
enum Kind {
    /// `i`: keep the selection, shifted by what was typed.
    Before { to: usize },
    /// `a`: the typed text joins the selection.
    Append { from: usize },
    /// `I A o O c`: a point; the cell after the caret shows the cursor.
    Point,
}

#[derive(Clone, Debug)]
struct Snap {
    text: String,
    range: (usize, usize),
}

#[derive(Debug)]
struct Session {
    base: Snap,
    kind: Kind,
}

const HISTORY: usize = 200;

/// The insert-mode chord that acts as Esc: the first key is typed at once;
/// the second, pressed right after it, takes the first back.
pub const INSERT_ESCAPE: [char; 2] = ['j', 'f'];

/// Tracks the first key of [`INSERT_ESCAPE`] after it was typed. Pure: the
/// adapter tells it where the caret is and whether the draft was replaced.
#[derive(Debug, Default)]
pub struct EscapeChord {
    armed: Option<(usize, u64)>,
}

impl EscapeChord {
    /// Any other event ends the chance.
    pub fn disarm(&mut self) {
        self.armed = None;
    }

    /// The first key was just typed; `caret` is the byte offset after it.
    pub fn arm(&mut self, caret: usize, generation: u64) {
        self.armed = Some((caret, generation));
    }

    /// Whether `key` completes the chord now. On success: the byte range of
    /// the first key to take back. The chance is used up either way.
    pub fn completes(
        &mut self,
        key: char,
        text: &str,
        caret: usize,
        generation: u64,
        selecting: bool,
    ) -> Option<Span<usize>> {
        let (armed_caret, armed_generation) = self.armed.take()?;
        if key != INSERT_ESCAPE[1]
            || selecting
            || caret != armed_caret
            || generation != armed_generation
        {
            return None;
        }
        let before = text.get(..caret)?.strip_suffix(INSERT_ESCAPE[0])?;
        Some(before.len()..caret)
    }
}

/// The `editor_mode` setting: `Ok(true)` turns the mode on. An unknown value
/// is an `Err` with the warning to show; the keys then stay as they are.
pub fn parse_setting(value: Option<&str>) -> Result<bool, String> {
    match value.map(|v| v.trim().to_ascii_lowercase()) {
        None => Ok(false),
        Some(v) if v == "default" => Ok(false),
        Some(v) if v == "helix" => Ok(true),
        Some(_) => Err(format!(
            "Unknown editor_mode {:?}; use \"helix\" or \"default\". Normal keys are used.",
            value.unwrap_or_default()
        )),
    }
}

#[derive(Debug)]
pub struct Helix {
    mode: Mode,
    count: Option<usize>,
    pending: Pending,
    /// Selection as byte offsets (anchor, head), exclusive end.
    range: (usize, usize),
    want_col: Option<usize>,
    /// The register is internal; it never reaches the system clipboard.
    register: String,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    session: Option<Session>,
}

impl Helix {
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            count: None,
            pending: Pending::None,
            range: (0, 0),
            want_col: None,
            register: String::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            session: None,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// A count or half command waits for its next key.
    pub fn is_pending(&self) -> bool {
        self.count.is_some() || self.pending != Pending::None
    }

    /// Back to insert mode, e.g. after a send or a new draft.
    pub fn back_to_insert(&mut self) {
        self.mode = Mode::Insert;
        self.count = None;
        self.pending = Pending::None;
        self.session = None;
    }

    /// Forget undo steps; they belong to a draft that was replaced.
    pub fn clear_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub fn key(&mut self, key: Key, view: View<'_>) -> Out {
        let handled = Out {
            handled: true,
            edit: None,
        };
        match (self.mode, key) {
            (Mode::Insert, Key::Char(_)) => Out::default(),
            (Mode::Insert, Key::Esc) => self.leave_insert(view),
            (_, Key::Esc) => {
                let had = self.is_pending();
                self.count = None;
                self.pending = Pending::None;
                if had {
                    handled
                } else if self.mode == Mode::Select {
                    self.mode = Mode::Normal;
                    handled
                } else {
                    Out::default()
                }
            }
            (_, Key::Char(c)) => {
                self.sync(&view);
                self.command(c, view.text)
            }
        }
    }

    /// Cursor byte and selection anchor byte the editor should show.
    pub fn editor_state(&self, text: &str) -> (usize, Option<usize>) {
        let d = Doc::new(text);
        let r = self.load(&d);
        if self.mode == Mode::Insert {
            return (d.byte(r.h), None);
        }
        let r = r.min1(&d);
        match r.h.cmp(&r.a) {
            Ordering::Greater => {
                let c = r.h - 1;
                (d.byte(c), (r.a != c).then(|| d.byte(r.a)))
            }
            Ordering::Less => (d.byte(r.h), (r.a != r.h + 1).then(|| d.byte(r.a))),
            Ordering::Equal => (d.byte(r.h), None),
        }
    }

    /// The selected byte span (a cell wide at least, except at the end).
    pub fn selection(&self, text: &str) -> Span<usize> {
        let d = Doc::new(text);
        let r = self.load(&d).min1(&d);
        d.byte(r.from())..d.byte(r.to())
    }

    fn load(&self, d: &Doc) -> R {
        R {
            a: d.idx(self.range.0),
            h: d.idx(self.range.1),
        }
    }

    fn store(&mut self, d: &Doc, r: R) {
        let r = r.clamp(d);
        let r = if self.mode == Mode::Insert {
            r
        } else {
            r.min1(d)
        };
        self.range = (d.byte(r.a), d.byte(r.h));
    }

    /// The editor moved on its own (mouse, arrows, paste, a new draft):
    /// take its cursor as the new one-cell selection.
    fn sync(&mut self, view: &View) {
        if self.editor_state(view.text) == (view.caret, view.anchor) {
            return;
        }
        let d = Doc::new(view.text);
        let c = d.idx(view.caret);
        let r = match view.anchor {
            Some(an) => R { a: d.idx(an), h: c },
            None => R::point(c),
        };
        self.store(&d, r);
        self.want_col = None;
    }

    fn push_undo(&mut self, snap: Snap) {
        if self.undo.len() == HISTORY {
            self.undo.remove(0);
        }
        self.undo.push(snap);
        self.redo.clear();
    }

    fn leave_insert(&mut self, view: View<'_>) -> Out {
        let d = Doc::new(view.text);
        let caret = d.idx(view.caret);
        let r = match self.session.take() {
            Some(Session { base, kind }) => {
                let r = match kind {
                    Kind::Before { to } => {
                        let anchor = d.idx((to + view.text.len()).saturating_sub(base.text.len()));
                        if anchor > caret {
                            R {
                                a: anchor,
                                h: caret,
                            }
                        } else {
                            R::point(caret)
                        }
                    }
                    Kind::Append { from } => R {
                        a: d.idx(from).min(caret),
                        h: caret,
                    },
                    Kind::Point => R::point(caret),
                };
                if base.text != view.text {
                    self.push_undo(base);
                }
                r
            }
            None => R::point(caret),
        };
        self.mode = Mode::Normal;
        self.want_col = None;
        self.store(&d, r);
        Out {
            handled: true,
            edit: None,
        }
    }

    /// Apply `edit` to `text`, remember the old state and place the selection.
    fn apply(&mut self, text: &str, edit: Edit, r: R, undoable: bool) -> Out {
        if undoable {
            self.push_undo(Snap {
                text: text.to_string(),
                range: self.range,
            });
        }
        let mut new = text.to_string();
        new.replace_range(edit.range.clone(), &edit.text);
        self.store(&Doc::new(&new), r);
        Out {
            handled: true,
            edit: Some(edit),
        }
    }

    fn start_insert(&mut self, text: &str, kind: Kind, base_range: (usize, usize)) {
        self.session = Some(Session {
            base: Snap {
                text: text.to_string(),
                range: base_range,
            },
            kind,
        });
        self.mode = Mode::Insert;
    }

    fn command(&mut self, c: char, text: &str) -> Out {
        let handled = Out {
            handled: true,
            edit: None,
        };
        let d = Doc::new(text);
        let r = self.load(&d).min1(&d);
        let ext = self.mode == Mode::Select;
        let pend = std::mem::replace(&mut self.pending, Pending::None);
        if pend == Pending::None
            && let Some(digit) = c.to_digit(10)
            && (digit > 0 || self.count.is_some())
        {
            self.count = Some((self.count.unwrap_or(0) * 10 + digit as usize).min(10_000));
            return handled;
        }
        let count_opt = self.count.take();
        let count = count_opt.unwrap_or(1);
        let mut keep_col = false;
        let n = d.n();
        let new = match pend {
            Pending::Find { fwd, incl } => {
                let cursor = r.cursor();
                let head = d.next(cursor);
                let start = match (incl, fwd) {
                    (true, true) => head,
                    (true, false) => cursor,
                    (false, true) => head + 1,
                    (false, false) => cursor.saturating_sub(1),
                };
                find_nth(&d, count, &c.to_string(), start, fwd)
                    .map(|p| match (incl, fwd) {
                        (true, _) => p,
                        (false, true) => p - 1,
                        (false, false) => p + 1,
                    })
                    .map_or(r, |p| {
                        if ext {
                            r.put(&d, p, true)
                        } else {
                            R::point(cursor).put(&d, p, true)
                        }
                    })
            }
            Pending::Goto => {
                let line = d.line_of(r.cursor());
                let last = d.lines.len() - 1;
                let target = match c {
                    'g' => match count_opt {
                        Some(k) => {
                            let max = if d.line_start(last) == n && last > 0 {
                                last - 1
                            } else {
                                last
                            };
                            d.line_start((k - 1).min(max))
                        }
                        None => 0,
                    },
                    'e' => d.line_start(if d.line_start(last) == n && last > 0 {
                        last - 1
                    } else {
                        last
                    }),
                    'h' => d.line_start(line),
                    'l' => d.line_end(line).saturating_sub(1).max(d.line_start(line)),
                    // A blank line keeps the cursor where it is, as hx does.
                    's' => d.first_non_blank(line).unwrap_or_else(|| r.cursor()),
                    _ => return handled,
                };
                r.put(&d, target, ext)
            }
            Pending::Replace => return self.replace(c, text, &d, r),
            Pending::None => match c {
                'h' => r.put(&d, r.cursor().saturating_sub(count), ext),
                'l' => r.put(&d, (r.cursor() + count).min(n), ext),
                'j' | 'k' => {
                    keep_col = true;
                    let pos = r.cursor();
                    let line = d.line_of(pos);
                    let col = self.want_col.unwrap_or(pos - d.line_start(line));
                    let to = if c == 'j' {
                        (line + count).min(d.lines.len() - 1)
                    } else {
                        line.saturating_sub(count)
                    };
                    self.want_col = Some(col);
                    r.put(&d, (d.line_start(to) + col).min(d.line_end(to)), ext)
                }
                'w' | 'b' | 'e' | 'W' | 'B' | 'E' => {
                    let t = match c.to_ascii_lowercase() {
                        'w' => Target::NextStart,
                        'b' => Target::PrevStart,
                        _ => Target::NextEnd,
                    };
                    let w = word_move(&d, r, count, t, c.is_ascii_uppercase());
                    if ext { r.put(&d, w.cursor(), true) } else { w }
                }
                'f' | 't' | 'F' | 'T' => {
                    self.pending = Pending::Find {
                        fwd: c.is_ascii_lowercase(),
                        incl: c.eq_ignore_ascii_case(&'f'),
                    };
                    self.count = count_opt;
                    return handled;
                }
                'g' => {
                    self.pending = Pending::Goto;
                    self.count = count_opt;
                    return handled;
                }
                'r' => {
                    self.pending = Pending::Replace;
                    self.count = count_opt;
                    return handled;
                }
                'x' => {
                    let (sl, el) = (
                        d.line_of(r.from()),
                        d.line_of(if r.to() > r.from() {
                            r.to() - 1
                        } else {
                            r.to()
                        }),
                    );
                    let (start, end) = (d.line_start(sl), d.line_start(el + 1));
                    let whole = r.from() == start && r.to() == end;
                    R {
                        a: start,
                        h: d.line_start(el + count + usize::from(whole)),
                    }
                }
                // extend_line_up, then extend_to_line_bounds (the user's `X`).
                // The head moves up like `k`, keeping its column; the
                // selection then grows to whole lines and keeps its direction.
                'X' => {
                    keep_col = true;
                    let pos = r.cursor();
                    let line = d.line_of(pos);
                    let col = self.want_col.unwrap_or(pos - d.line_start(line));
                    self.want_col = Some(col);
                    let to = line.saturating_sub(count);
                    let m = r.put(&d, (d.line_start(to) + col).min(d.line_end(to)), true);
                    let first = d.line_of(m.from());
                    let last = d.line_of(if m.to() > m.from() {
                        m.to() - 1
                    } else {
                        m.to()
                    });
                    let (start, end) = (d.line_start(first), d.line_start(last + 1));
                    if m.h < m.a {
                        R { a: end, h: start }
                    } else {
                        R { a: start, h: end }
                    }
                }
                '%' => R { a: 0, h: n },
                ';' => {
                    self.mode = Mode::Normal;
                    R::point(r.cursor())
                }
                'v' => {
                    self.mode = if ext { Mode::Normal } else { Mode::Select };
                    r
                }
                'i' | 'a' | 'I' | 'A' | 'o' | 'O' | 'c' => {
                    return self.enter_insert(c, text, &d, r);
                }
                'd' | 'y' => return self.delete_or_yank(c == 'd', text, &d, r),
                'p' | 'P' => return self.paste(c == 'p', count, text, &d, r),
                'u' | 'U' => return self.travel(c == 'u', count, text),
                _ => return handled,
            },
        };
        if !keep_col {
            self.want_col = None;
        }
        self.store(&d, new);
        handled
    }

    fn byte_span(d: &Doc, r: R) -> Span<usize> {
        d.byte(r.from())..d.byte(r.to())
    }

    fn leave_select(&mut self) {
        if self.mode == Mode::Select {
            self.mode = Mode::Normal;
        }
    }

    fn delete_or_yank(&mut self, delete: bool, text: &str, d: &Doc, r: R) -> Out {
        let span = Self::byte_span(d, r);
        if span.is_empty() {
            self.leave_select();
            return Out {
                handled: true,
                edit: None,
            };
        }
        self.register = text[span.clone()].to_string();
        self.leave_select();
        if !delete {
            return Out {
                handled: true,
                edit: None,
            };
        }
        self.apply(
            text,
            Edit {
                range: span,
                text: String::new(),
            },
            R::point(r.from()),
            true,
        )
    }

    fn enter_insert(&mut self, c: char, text: &str, d: &Doc, r: R) -> Out {
        let before = self.range;
        let line = d.line_of(r.cursor());
        match c {
            'i' => {
                self.start_insert(text, Kind::Before { to: d.byte(r.to()) }, before);
                self.store_insert(d, r.from());
            }
            'a' => {
                self.start_insert(
                    text,
                    Kind::Append {
                        from: d.byte(r.from()),
                    },
                    before,
                );
                self.store_insert(d, r.to());
            }
            'I' => {
                let at = d
                    .first_non_blank(line)
                    .unwrap_or_else(|| d.line_start(line));
                self.start_insert(text, Kind::Point, before);
                self.store_insert(d, at);
            }
            'A' => {
                self.start_insert(text, Kind::Point, before);
                self.store_insert(d, d.line_end(line));
            }
            'o' | 'O' => {
                let below = c == 'o';
                let l = if below {
                    d.line_of(r.to().saturating_sub(1))
                } else {
                    d.line_of(r.from())
                };
                let at = if below {
                    d.line_end(l)
                } else {
                    d.line_start(l)
                };
                self.start_insert(text, Kind::Point, before);
                let b = d.byte(at);
                return self.apply(
                    text,
                    Edit {
                        range: b..b,
                        text: "\n".into(),
                    },
                    R::point(at + usize::from(below)),
                    false,
                );
            }
            _ => {
                // c: delete, then type; the whole thing is one undo step
                let span = Self::byte_span(d, r);
                if !span.is_empty() {
                    self.register = text[span.clone()].to_string();
                }
                let whole_lines = (r.from()..r.to()).any(|i| d.eol(i))
                    && d.line_start(d.line_of(r.from())) == r.from()
                    && d.line_start(d.line_of(r.to() - 1) + 1) == r.to();
                self.start_insert(text, Kind::Point, before);
                let ins = if whole_lines { "\n" } else { "" };
                return self.apply(
                    text,
                    Edit {
                        range: span,
                        text: ins.into(),
                    },
                    R::point(r.from()),
                    false,
                );
            }
        }
        Out {
            handled: true,
            edit: None,
        }
    }

    fn store_insert(&mut self, d: &Doc, caret: usize) {
        self.range = (d.byte(caret), d.byte(caret));
    }

    fn paste(&mut self, after: bool, count: usize, text: &str, d: &Doc, r: R) -> Out {
        if self.register.is_empty() {
            self.leave_select();
            return Out {
                handled: true,
                edit: None,
            };
        }
        let value = self.register.repeat(count);
        let linewise = self.register.ends_with('\n');
        let end_line = d.line_of(r.to().saturating_sub(usize::from(r.to() > r.from())));
        let pos = match (after, linewise) {
            (true, true) => d.line_start(end_line + 1),
            (false, true) => d.line_start(d.line_of(r.from())),
            (true, false) => r.to(),
            (false, false) => r.from(),
        };
        // a last line without a newline: open a new line first
        let lead = linewise && pos == d.n() && pos > 0 && !d.eol(pos - 1);
        let ins = if lead {
            format!("\n{}", value.trim_end_matches('\n'))
        } else {
            value
        };
        let glen = ins.graphemes(true).count();
        let start = pos + usize::from(lead);
        let new = if r.h < r.a {
            R {
                a: pos + glen,
                h: start,
            }
        } else {
            R {
                a: start,
                h: pos + glen,
            }
        };
        self.leave_select();
        let b = d.byte(pos);
        self.apply(
            text,
            Edit {
                range: b..b,
                text: ins,
            },
            new,
            true,
        )
    }

    fn replace(&mut self, c: char, text: &str, d: &Doc, r: R) -> Out {
        self.leave_select();
        let span = Self::byte_span(d, r);
        if span.is_empty() {
            return Out {
                handled: true,
                edit: None,
            };
        }
        let cells = r.to() - r.from();
        let ins = c.to_string().repeat(cells);
        self.apply(
            text,
            Edit {
                range: span,
                text: ins,
            },
            r,
            true,
        )
    }

    /// `u` and `U`: step through whole-draft snapshots.
    fn travel(&mut self, back: bool, count: usize, text: &str) -> Out {
        let mut cur = Snap {
            text: text.to_string(),
            range: self.range,
        };
        let mut moved = false;
        for _ in 0..count {
            let Some(next) = (if back {
                self.undo.pop()
            } else {
                self.redo.pop()
            }) else {
                break;
            };
            let stack = if back { &mut self.redo } else { &mut self.undo };
            stack.push(std::mem::replace(&mut cur, next));
            moved = true;
        }
        if !moved {
            return Out {
                handled: true,
                edit: None,
            };
        }
        self.range = cur.range;
        let edit = (cur.text != text).then_some(Edit {
            range: 0..text.len(),
            text: cur.text,
        });
        Out {
            handled: true,
            edit,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stands in for the editor: types in insert mode, applies edits.
    struct Sim {
        h: Helix,
        text: String,
        caret: usize,
        anchor: Option<usize>,
    }

    impl Sim {
        fn new(text: &str) -> Self {
            let mut s = Self {
                h: Helix::new(Mode::Normal),
                text: text.into(),
                caret: 0,
                anchor: None,
            };
            s.refresh();
            s
        }
        fn refresh(&mut self) {
            let (c, a) = self.h.editor_state(&self.text);
            self.caret = c;
            self.anchor = a;
        }
        fn press(&mut self, k: Key) -> bool {
            if self.h.mode() == Mode::Insert
                && let Key::Char(c) = k
            {
                self.text.insert(self.caret, c);
                self.caret += c.len_utf8();
                return false;
            }
            let view = View {
                text: &self.text,
                caret: self.caret,
                anchor: self.anchor,
            };
            let out = self.h.key(k, view);
            if let Some(e) = out.edit {
                self.text.replace_range(e.range, &e.text);
            }
            self.refresh();
            assert!(
                self.text.is_char_boundary(self.caret),
                "caret inside a char"
            );
            let span = self.h.selection(&self.text);
            assert!(self.text.is_char_boundary(span.start) && self.text.is_char_boundary(span.end));
            out.handled
        }
        /// `\x1b` is Esc.
        fn keys(&mut self, s: &str) -> &mut Self {
            for c in s.chars() {
                self.press(if c == '\u{1b}' {
                    Key::Esc
                } else {
                    Key::Char(c)
                });
            }
            self
        }
        fn selected(&self) -> &str {
            &self.text[self.h.selection(&self.text)]
        }
    }

    const ESC: &str = "\u{1b}";

    fn sel(text: &str, keys: &str) -> String {
        Sim::new(text).keys(keys).selected().to_string()
    }
    fn after(text: &str, keys: &str) -> String {
        Sim::new(text).keys(keys).text.clone()
    }

    // 1
    #[test]
    fn insert_mode_letter_is_text_not_command() {
        let mut h = Helix::new(Mode::Insert);
        let out = h.key(
            Key::Char('w'),
            View {
                text: "ab",
                caret: 2,
                anchor: None,
            },
        );
        assert_eq!(out, Out::default());
        assert_eq!(h.mode(), Mode::Insert);
    }

    // 2
    #[test]
    fn esc_goes_insert_to_normal_and_select_to_normal() {
        let mut h = Helix::new(Mode::Insert);
        let out = h.key(
            Key::Esc,
            View {
                text: "ab",
                caret: 2,
                anchor: None,
            },
        );
        assert!(out.handled);
        assert_eq!(h.mode(), Mode::Normal);
        let mut s = Sim::new("abc");
        s.keys("v");
        assert_eq!(s.h.mode(), Mode::Select);
        assert!(s.press(Key::Esc));
        assert_eq!(s.h.mode(), Mode::Normal);
        // Esc in plain normal mode is not ours: the caller aborts or idles.
        assert!(!s.press(Key::Esc));
    }

    // 3 (hx checked: l walks onto the newline cell and past it; l at the end stays)
    #[test]
    fn hjkl_move_and_stop_at_the_ends() {
        assert_eq!(sel("abc", "ll"), "c");
        assert_eq!(sel("abc", "lll"), "");
        assert_eq!(sel("abc", "llllll"), "");
        assert_eq!(sel("abc", "hhh"), "a");
        assert_eq!(sel("abc", "llh"), "b");
        assert_eq!(sel("ab\ncd", "ll"), "\n");
        assert_eq!(sel("ab\ncd", "lll"), "c");
        assert_eq!(sel("abc\nde", "lj"), "e");
        assert_eq!(sel("abc\nde", "jk"), "a");
        assert_eq!(sel("abc\nde", "jjj"), "d");
        assert_eq!(sel("abc\nd", "lljj"), "");
        assert_eq!(sel("abc\nde", "kkk"), "a");
        // the wanted column survives a short line
        assert_eq!(sel("abc\nd\nefg", "lljj"), "g");
    }

    // 4 (hx checked)
    #[test]
    fn word_motions_select_like_helix() {
        assert_eq!(sel("foo bar", "w"), "foo ");
        assert_eq!(sel("foo bar", "ww"), "bar");
        assert_eq!(sel("foo bar", "www"), "bar");
        assert_eq!(sel("foo bar", "e"), "foo");
        assert_eq!(sel("foo bar", "ee"), " bar");
        assert_eq!(sel("foo bar", "gl"), "r");
        assert_eq!(sel("foo bar", "glb"), "bar");
        assert_eq!(sel("foo bar", "b"), "f");
        assert_eq!(sel("foo.bar baz", "w"), "foo");
        assert_eq!(sel("foo.bar baz", "ww"), ".");
        assert_eq!(sel("foo.bar baz", "W"), "foo.bar ");
        assert_eq!(sel("foo.bar baz", "WW"), "baz");
        assert_eq!(sel("foo.bar baz", "e"), "foo");
        assert_eq!(sel("foo.bar baz", "E"), "foo.bar");
        assert_eq!(sel("foo.bar baz", "glB"), "baz");
        assert_eq!(sel("foo.bar baz", "glb"), "baz");
        assert_eq!(sel("привет мир", "w"), "привет ");
        assert_eq!(sel("привет мир", "ww"), "мир");
        assert_eq!(sel("привет мир", "e"), "привет");
        assert_eq!(sel("a 😀 b", "w"), "a ");
        assert_eq!(sel("a 😀 b", "ww"), "😀 ");
        assert_eq!(sel("a 😀 b", "www"), "b");
    }

    // 5 (hx checked)
    #[test]
    fn find_till_and_goto_commands() {
        assert_eq!(sel("hello world", "fo"), "hello");
        assert_eq!(sel("hello world", "to"), "hell");
        assert_eq!(sel("hello world", "fofo"), "o wo");
        assert_eq!(sel("hello world", "toto"), "lo w");
        assert_eq!(sel("hello world", "glFo"), "orld");
        assert_eq!(sel("hello world", "glTo"), "rld");
        assert_eq!(sel("hello world", "fz"), "h");
        assert_eq!(sel("ab\ncd\nef", "jgg"), "a");
        assert_eq!(sel("ab\ncd\nef", "ge"), "e");
        assert_eq!(sel("ab\ncd\nef", "jlgh"), "c");
        assert_eq!(sel("ab\ncd\nef", "jgl"), "d");
        assert_eq!(sel("ab\ncd\nef", "2gg"), "c");
        assert_eq!(sel("ab\ncd\nef\n", "ge"), "e");
    }

    // hx checked: gs goes to the first non-blank cell of the line
    #[test]
    fn goto_first_non_blank() {
        assert_eq!(sel("  ab cd", "lllgs"), "a");
        assert_eq!(sel("ab\n  cd\nef", "jlllgs"), "c");
        assert_eq!(sel("ab\n  cd\nef", "jgs"), "c");
        // select mode extends from the anchor
        assert_eq!(sel("  ab cd", "vlllgs"), "  a");
        // a blank or whitespace-only line keeps the cursor where it is
        assert_eq!(sel("ab\n\ncd", "jgs"), sel("ab\n\ncd", "j"));
        assert_eq!(sel("ab\n  \ncd", "jlgs"), sel("ab\n  \ncd", "jl"));
        assert_eq!(sel("ab\n  \ncd", "jgs"), sel("ab\n  \ncd", "j"));
        // and the cursor really stays: the next key acts from the same cell
        assert_eq!(after("ab\n  \ncd", "jlgsx"), after("ab\n  \ncd", "jlx"));
    }

    #[test]
    fn escape_chord_completes_only_right_after_its_first_key() {
        let mut c = EscapeChord::default();
        assert_eq!(INSERT_ESCAPE, ['j', 'f']);
        // not armed: the second key is text
        assert_eq!(c.completes('f', "j", 1, 0, false), None);
        // armed at the caret after the j
        c.arm(1, 0);
        assert_eq!(c.completes('f', "j", 1, 0, false), Some(0..1));
        // the chance is used up
        assert_eq!(c.completes('f', "j", 1, 0, false), None);
        // a text before it is fine, and the range is the last char only
        c.arm(4, 7);
        assert_eq!(c.completes('f', "abcj", 4, 7, false), Some(3..4));
        // another key, a moved caret, a replaced draft, a selection, a
        // missing j: no chord
        for (key, text, caret, generation, selecting) in [
            ('x', "j", 1, 0, false),
            ('f', "j", 0, 0, false),
            ('f', "jj", 2, 0, false),
            ('f', "j", 1, 1, false),
            ('f', "j", 1, 0, true),
            ('f', "a", 1, 0, false),
        ] {
            let mut c = EscapeChord::default();
            c.arm(1, 0);
            assert_eq!(
                c.completes(key, text, caret, generation, selecting),
                None,
                "{key:?} {text:?} {caret} {generation} {selecting}"
            );
        }
        // disarm ends it; a second arm follows the last j
        let mut c = EscapeChord::default();
        c.arm(1, 0);
        c.disarm();
        assert_eq!(c.completes('f', "j", 1, 0, false), None);
        c.arm(1, 0);
        c.arm(2, 0);
        assert_eq!(c.completes('f', "jj", 2, 0, false), Some(1..2));
        // a multi-byte char before the j keeps char boundaries
        let mut c = EscapeChord::default();
        c.arm("яj".len(), 0);
        assert_eq!(c.completes('f', "яj", "яj".len(), 0, false), Some(2..3));
    }

    // hx checked (config X = extend_line_up + extend_to_line_bounds): the
    // result of `d` after the keys.
    #[test]
    fn big_x_extends_up_and_to_line_bounds() {
        let gone = |text: &str, keys: &str| {
            after(text, &format!("{keys}d"))
                .trim_end_matches('\n')
                .to_string()
        };
        let t = "ab\ncd\nef";
        assert_eq!(gone(t, "X"), "cd\nef", "first line");
        assert_eq!(gone(t, "jX"), "ef", "middle line");
        assert_eq!(gone(t, "jjX"), "ab", "last line, no newline");
        assert_eq!(
            gone("ab\ncd\nef\n", "jjX"),
            "ab",
            "last line with a newline"
        );
        assert_eq!(gone(t, "jjXX"), "", "repeated");
        assert_eq!(gone(t, "jjlX"), "ab", "from inside a line");
        assert_eq!(gone(t, "jjxX"), "ab", "after x");
        assert_eq!(gone(t, "jxxX"), "ab\nef", "two lines shrink to the first");
        assert_eq!(gone(t, "jxXX"), "ef");
        assert_eq!(gone(t, "jjxXX"), "");
        assert_eq!(gone(t, "jj2X"), "", "count");
        assert_eq!(gone(t, "jj5X"), "", "count beyond the top");
        // select mode extends from the anchor
        assert_eq!(gone(t, "jvX"), "ef");
        assert_eq!(gone(t, "jjvX"), "ab");
        // the column survives the vertical move
        assert_eq!(gone("a\nbbb\nc", "jlljX"), "a");
    }

    // 6 (hx checked)
    #[test]
    fn counts_repeat_and_esc_clears_pending() {
        assert_eq!(sel("a b c d e", "3w"), "c ");
        assert_eq!(sel("foo bar", "3w"), "bar");
        assert_eq!(sel("abcdef", "3l"), "d");
        assert_eq!(sel("abcdef", "12l"), "");
        // Esc clears the count and does nothing else (handled: no abort)
        let mut s = Sim::new("abc def");
        s.keys("3");
        assert!(s.press(Key::Esc));
        assert_eq!(s.keys("w").selected(), "abc ");
        // Esc clears a half command
        let mut s = Sim::new("abc def");
        s.keys("g");
        assert!(s.press(Key::Esc));
        assert_eq!(s.keys("w").selected(), "abc ");
        let mut s = Sim::new("hello");
        s.keys("f");
        assert!(s.press(Key::Esc));
        assert_eq!(s.keys("l").selected(), "e");
        assert!(!s.press(Key::Esc));
    }

    // 7 (hx checked)
    #[test]
    fn v_extends_and_x_selects_lines() {
        assert_eq!(sel("foo bar baz", "vw"), "foo ");
        assert_eq!(sel("foo bar baz", "vww"), "foo bar ");
        assert_eq!(sel("foo bar baz", "ve"), "foo");
        assert_eq!(sel("ab\ncd\nef", "jvgl"), "cd");
        assert_eq!(sel("ab\ncd\nef", "x"), "ab\n");
        assert_eq!(sel("ab\ncd\nef", "xx"), "ab\ncd\n");
        assert_eq!(sel("ab\ncd\nef", "jxxx"), "cd\nef");
        assert_eq!(sel("ab\ncd\nef", "2x"), "ab\ncd\n");
        assert_eq!(sel("ab\ncd", "jx"), "cd");
    }

    // 8 (hx checked)
    #[test]
    fn percent_selects_all_and_semicolon_collapses() {
        assert_eq!(sel("abc\nde", "%"), "abc\nde");
        let mut s = Sim::new("abc def");
        s.keys("vw;");
        assert_eq!(s.selected(), " ");
        assert_eq!(s.h.mode(), Mode::Normal);
        assert_eq!(sel("abc def", "ww;"), "f");
    }

    // 9 (hx checked)
    #[test]
    fn insert_commands_enter_insert_at_the_right_place() {
        assert_eq!(after("abc", &format!("liX{ESC}")), "aXbc");
        assert_eq!(after("abc", &format!("laXY{ESC}")), "abXYc");
        assert_eq!(after("abc def", &format!("wiX{ESC}")), "Xabc def");
        assert_eq!(after("abc def", &format!("waX{ESC}")), "abc Xdef");
        assert_eq!(after("  abc", &format!("lIX{ESC}")), "  Xabc");
        assert_eq!(after("abc", &format!("AX{ESC}")), "abcX");
        assert_eq!(after("ab\ncd", &format!("AX{ESC}")), "abX\ncd");
        assert_eq!(after("ab\ncd", &format!("oX{ESC}")), "ab\nX\ncd");
        assert_eq!(after("ab\ncd", &format!("jOX{ESC}")), "ab\nX\ncd");
        assert_eq!(after("ab", &format!("oX{ESC}")), "ab\nX");
        assert_eq!(after("ab", &format!("OX{ESC}")), "X\nab");
        let mut s = Sim::new("abc");
        s.keys("i");
        assert_eq!(s.h.mode(), Mode::Insert);
        assert_eq!(s.caret, 0);
        let mut s = Sim::new("abc");
        s.keys("a");
        assert_eq!(s.caret, 1);
        // Esc keeps the cell under the cursor after i, and selects typed text after a
        assert_eq!(sel("abc", &format!("liXY{ESC}")), "b");
        assert_eq!(sel("abc", &format!("laXY{ESC}")), "bXY");
        assert_eq!(sel("abc", &format!("a{ESC}")), "a");
    }

    // 10 (hx checked)
    #[test]
    fn d_and_c_delete_and_keep_text_for_paste() {
        assert_eq!(after("abc", "d"), "bc");
        assert_eq!(sel("abc", "d"), "b");
        assert_eq!(after("abc", "dddd"), "");
        assert_eq!(after("abc", "lldd"), "ab");
        assert_eq!(after("abc def", "wd"), "def");
        assert_eq!(after("abc def", &format!("wcX{ESC}")), "Xdef");
        assert_eq!(after("abc def", "wdp"), "dabc ef");
        assert_eq!(sel("abc def", "wdp"), "abc ");
        assert_eq!(after("abc def", "wdP"), "abc def");
        // c on whole lines leaves an empty line to type in
        assert_eq!(after("ab\ncd\nef", &format!("xcX{ESC}")), "X\ncd\nef");
        assert_eq!(after("ab\ncd\nef", "xd"), "cd\nef");
    }

    // 11 (hx checked)
    #[test]
    fn y_p_capital_p_and_r() {
        assert_eq!(after("abc def", "wyp"), "abc abc def");
        assert_eq!(sel("abc def", "wyp"), "abc ");
        assert_eq!(after("abc def", "wyP"), "abc abc def");
        // linewise text pastes on its own line
        assert_eq!(after("ab\ncd\nef", "xdp"), "cd\nab\nef");
        assert_eq!(after("ab\ncd\nef", "xdP"), "ab\ncd\nef");
        assert_eq!(after("ab\ncd\nef", "xyjp"), "ab\ncd\nab\nef");
        assert_eq!(after("ab\ncd\nef", "xyjP"), "ab\nab\ncd\nef");
        let mut s = Sim::new("abc def");
        s.keys("vwy");
        assert_eq!(s.h.mode(), Mode::Normal);
        assert_eq!(after("abc", "rz"), "zbc");
        assert_eq!(after("abc def", "wrz"), "zzzzdef");
        assert_eq!(after("a😀b", "lrz"), "azb");
        assert_eq!(after("a😀b", "ld"), "ab");
        assert_eq!(after("привет", "lld"), "првет");
        // no register yet: p does nothing
        assert_eq!(after("abc", "p"), "abc");
    }

    // 12
    #[test]
    fn u_and_capital_u_undo_and_redo_whole_changes() {
        assert_eq!(after("abc", "du"), "abc");
        assert_eq!(after("abc", "duU"), "bc");
        assert_eq!(after("abc def", "wddu"), "def");
        assert_eq!(after("abc def", "wddd"), "f");
        assert_eq!(after("abc def", "wdduu"), "abc def");
        // a whole insert session is one step
        assert_eq!(after("abc", &format!("iXYZ{ESC}u")), "abc");
        assert_eq!(after("abc", &format!("iXYZ{ESC}uU")), "XYZabc");
        // c with its typing is one step
        assert_eq!(after("abc def", &format!("wcXY{ESC}u")), "abc def");
        // nothing to undo: no change, no panic
        assert_eq!(after("abc", "uuUU"), "abc");
        // a new edit drops the redo history
        assert_eq!(after("abc", "dudU"), "bc");
        // a count undoes several steps
        assert_eq!(after("abcdef", "ddd3u"), "abcdef");
    }

    // extra: select mode extends word motions (hx checked: l v e)
    #[test]
    fn select_mode_extends_word_motions() {
        assert_eq!(sel("ab cd", "lve"), "b cd");
        assert_eq!(sel("ab cd ef", "vwww"), "ab cd ef");
    }

    // 15 (the setting)
    #[test]
    fn setting_helix_turns_it_on_and_unknown_values_warn() {
        assert_eq!(parse_setting(None), Ok(false));
        assert_eq!(parse_setting(Some("default")), Ok(false));
        assert_eq!(parse_setting(Some("helix")), Ok(true));
        assert_eq!(parse_setting(Some(" Helix ")), Ok(true));
        let warning = parse_setting(Some("emacs")).unwrap_err();
        assert!(
            warning.contains("emacs") && warning.contains("helix"),
            "{warning}"
        );
        assert!(parse_setting(Some("")).is_err());
    }

    // 13
    #[test]
    fn empty_input_and_unknown_keys_do_nothing() {
        for keys in [
            "w", "b", "e", "W", "B", "E", "x", "d", "c", "y", "p", "P", "rz", "u", "U", "%", ";",
            "v", "fz", "tz", "Fz", "Tz", "gg", "ge", "gh", "gl", "hjkl", "3w", "5x",
        ] {
            let mut s = Sim::new("");
            s.keys(keys);
            assert_eq!(s.text, "", "keys {keys}");
        }
        let mut s = Sim::new("abc");
        for c in "qQzZ!@#$&*()[]{}~`|\\\"'<>?/,.-_+=".chars() {
            assert!(
                s.press(Key::Char(c)),
                "unknown key {c:?} is swallowed in normal mode"
            );
            assert_eq!(s.text, "abc");
        }
        // a mixed text with a wide char, a combining mark and a newline survives a key storm
        let mut s = Sim::new("a😀e\u{301}\nб ф");
        s.keys("wbewbWBEhhhllljjkkgggeglghxdpyP%;vwbyPpuUrx");
        assert!(!s.text.is_empty());
    }
}
