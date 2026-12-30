//! The two fixed color schemes of the FTUI stack: the dark one is what the
//! stack always drew, the light one has the same hues, darkened until the
//! contrast against white is at least 5.5, except the soft low-usage green.
//! No color is computed at run time.
//! A theme picks one with `Theme::is_light`; the colors a theme defines itself
//! (accent, muted, error, warning, foreground) come from the theme.

use ftui::PackedRgba;

const fn rgb(r: u8, g: u8, b: u8) -> PackedRgba {
    PackedRgba::rgb(r, g, b)
}

/// The colors that are fixed in the code, not in a theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Scheme {
    /// Text that has no color of its own.
    pub text: PackedRgba,
    pub h1: PackedRgba,
    pub h2: PackedRgba,
    pub h3: PackedRgba,
    pub h4: PackedRgba,
    pub h5: PackedRgba,
    pub h6: PackedRgba,
    pub code_inline: PackedRgba,
    pub code_block: PackedRgba,
    pub blockquote: PackedRgba,
    pub link: PackedRgba,
    pub list_bullet: PackedRgba,
    pub rule: PackedRgba,
    pub task_done: PackedRgba,
    pub task_todo: PackedRgba,
    pub math_inline: PackedRgba,
    pub math_block: PackedRgba,
    pub footnote_ref: PackedRgba,
    pub footnote_def: PackedRgba,
    pub note: PackedRgba,
    pub tip: PackedRgba,
    pub important: PackedRgba,
    pub warning: PackedRgba,
    pub caution: PackedRgba,
    /// Usage meters and the usage board: high, middle and low use.
    pub usage_high: PackedRgba,
    pub usage_mid: PackedRgba,
    pub usage_low: PackedRgba,
    /// Green in shell output.
    pub shell_green: PackedRgba,
    /// Markdown tables: the backgrounds of the body, of every second row
    /// and of the header, and the text and line colors drawn on them.
    pub table_base_bg: PackedRgba,
    pub table_alt_bg: PackedRgba,
    pub table_header_bg: PackedRgba,
    pub table_header_text: PackedRgba,
    pub table_row_text: PackedRgba,
    pub table_border: PackedRgba,
    pub table_divider: PackedRgba,
    /// Whether dim text is used. Terminals blend dim text into a light ground.
    pub dim: bool,
}

/// What the stack drew before schemes existed.
pub(super) const DARK: Scheme = Scheme {
    text: PackedRgba::WHITE,
    h1: rgb(255, 255, 255),
    h2: rgb(200, 200, 255),
    h3: rgb(180, 180, 230),
    h4: rgb(160, 160, 210),
    h5: rgb(140, 140, 190),
    h6: rgb(120, 120, 170),
    code_inline: rgb(230, 180, 80),
    code_block: rgb(200, 200, 200),
    blockquote: rgb(150, 150, 150),
    link: rgb(100, 150, 255),
    list_bullet: rgb(180, 180, 100),
    rule: rgb(100, 100, 100),
    task_done: rgb(120, 220, 120),
    task_todo: rgb(150, 200, 220),
    math_inline: rgb(220, 150, 255),
    math_block: rgb(200, 140, 240),
    footnote_ref: rgb(100, 180, 180),
    footnote_def: rgb(120, 160, 160),
    note: rgb(100, 150, 255),
    tip: rgb(100, 200, 100),
    important: rgb(180, 130, 255),
    warning: rgb(255, 200, 80),
    caution: rgb(255, 100, 100),
    usage_high: rgb(215, 95, 95),
    usage_mid: rgb(215, 175, 95),
    usage_low: rgb(135, 175, 135),
    shell_green: rgb(40, 170, 100),
    // The values of the markdown library's own table theme.
    table_base_bg: rgb(34, 40, 56),
    table_alt_bg: rgb(40, 47, 65),
    table_header_bg: rgb(55, 75, 115),
    table_header_text: rgb(250, 250, 255),
    table_row_text: rgb(225, 230, 240),
    table_border: rgb(145, 160, 190),
    table_divider: rgb(120, 135, 165),
    dim: true,
};

/// The same hues, each darkened until its contrast against white is at least
/// 5.5. The text color is the one of the built-in light theme.
pub(super) const LIGHT: Scheme = Scheme {
    text: rgb(0x2d, 0x2d, 0x2d),
    h1: rgb(0x2d, 0x2d, 0x2d),
    h2: rgb(102, 102, 129),
    h3: rgb(101, 101, 130),
    h4: rgb(101, 101, 133),
    h5: rgb(101, 101, 138),
    h6: rgb(100, 100, 142),
    code_inline: rgb(128, 100, 45),
    code_block: rgb(104, 104, 104),
    blockquote: rgb(104, 104, 104),
    link: rgb(68, 102, 174),
    list_bullet: rgb(106, 106, 59),
    rule: rgb(100, 100, 100),
    task_done: rgb(63, 116, 63),
    task_todo: rgb(81, 108, 119),
    math_inline: rgb(129, 88, 150),
    math_block: rgb(126, 89, 152),
    footnote_ref: rgb(62, 112, 112),
    footnote_def: rgb(82, 109, 109),
    note: rgb(68, 102, 174),
    tip: rgb(58, 116, 58),
    important: rgb(121, 87, 172),
    warning: rgb(128, 100, 40),
    caution: rgb(176, 69, 69),
    usage_high: rgb(169, 74, 74),
    usage_mid: rgb(124, 101, 55),
    // A bar, not body text: the soft green of the dark theme, under 5.5 on purpose.
    usage_low: rgb(135, 175, 135),
    shell_green: rgb(28, 119, 70),
    // Light backgrounds in the same cool blue tone as the dark table.
    table_base_bg: rgb(0xf3, 0xf5, 0xfa),
    table_alt_bg: rgb(0xe8, 0xec, 0xf5),
    table_header_bg: rgb(0xd3, 0xdc, 0xef),
    table_header_text: rgb(0x2d, 0x2d, 0x2d),
    table_row_text: rgb(0x2d, 0x2d, 0x2d),
    table_border: rgb(100, 110, 135),
    table_divider: rgb(115, 125, 150),
    dim: false,
};

impl Scheme {
    /// Text and line colors of a table with the background each is drawn on,
    /// and the least contrast each needs (text 5.5, lines 3).
    #[cfg(test)]
    pub(super) fn table_pairs(&self) -> Vec<(&'static str, PackedRgba, PackedRgba, f64)> {
        vec![
            (
                "header text",
                self.table_header_text,
                self.table_header_bg,
                5.5,
            ),
            ("row text", self.table_row_text, self.table_base_bg, 5.5),
            (
                "alternate row text",
                self.table_row_text,
                self.table_alt_bg,
                5.5,
            ),
            ("border", self.table_border, self.table_base_bg, 3.0),
            ("divider", self.table_divider, self.table_base_bg, 3.0),
        ]
    }

    /// Every color that is drawn as text, for the readability test.
    #[cfg(test)]
    pub(super) fn text_colors(&self) -> Vec<(&'static str, PackedRgba)> {
        vec![
            ("text", self.text),
            ("h1", self.h1),
            ("h2", self.h2),
            ("h3", self.h3),
            ("h4", self.h4),
            ("h5", self.h5),
            ("h6", self.h6),
            ("code_inline", self.code_inline),
            ("code_block", self.code_block),
            ("blockquote", self.blockquote),
            ("link", self.link),
            ("list_bullet", self.list_bullet),
            ("rule", self.rule),
            ("task_done", self.task_done),
            ("task_todo", self.task_todo),
            ("math_inline", self.math_inline),
            ("math_block", self.math_block),
            ("footnote_ref", self.footnote_ref),
            ("footnote_def", self.footnote_def),
            ("note", self.note),
            ("tip", self.tip),
            ("important", self.important),
            ("warning", self.warning),
            ("caution", self.caution),
            ("usage_high", self.usage_high),
            ("usage_mid", self.usage_mid),
            ("usage_low", self.usage_low),
            ("shell_green", self.shell_green),
        ]
    }
}
