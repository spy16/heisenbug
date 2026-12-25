//! Text input and wrapping. Wrapping is done here rather than by the widget
//! so scrolling always knows the exact number of rows.

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[derive(Debug, Clone, Default)]
pub struct Input {
    chars: Vec<char>,
    cursor: usize,
}

impl Input {
    pub fn new(text: &str) -> Self {
        let mut input = Self::default();
        input.set(text);
        input
    }

    pub fn set(&mut self, text: &str) {
        self.chars.clear();
        self.cursor = 0;
        self.insert(text);
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    pub fn take(&mut self) -> String {
        self.cursor = 0;
        std::mem::take(&mut self.chars).into_iter().collect()
    }

    /// Pasted line breaks and tabs become spaces.
    pub fn insert(&mut self, text: &str) {
        for c in text.chars() {
            let c = if matches!(c, '\n' | '\r' | '\t') {
                ' '
            } else {
                c
            };
            if !c.is_control() {
                self.chars.insert(self.cursor, c);
                self.cursor += 1;
            }
        }
    }

    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.chars.remove(self.cursor);
        }
    }

    pub fn delete(&mut self) {
        if self.cursor < self.chars.len() {
            self.chars.remove(self.cursor);
        }
    }

    pub fn delete_word(&mut self) {
        while self.cursor > 0 && self.chars[self.cursor - 1] == ' ' {
            self.backspace();
        }
        while self.cursor > 0 && self.chars[self.cursor - 1] != ' ' {
            self.backspace();
        }
    }

    pub fn delete_to_start(&mut self) {
        self.chars.drain(..self.cursor);
        self.cursor = 0;
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.chars.len());
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.chars.len();
    }

    /// Rows at `width`, and the cursor as (column, row).
    pub fn layout(&self, width: usize) -> (Vec<String>, (u16, u16)) {
        let width = width.max(2);
        let mut rows = vec![String::new()];
        let mut used = 0;
        let mut cursor = (0, 0);
        for (i, c) in self.chars.iter().enumerate() {
            let w = c.width().unwrap_or(0);
            if used + w > width {
                rows.push(String::new());
                used = 0;
            }
            if i == self.cursor {
                cursor = (used as u16, rows.len() as u16 - 1);
            }
            if let Some(row) = rows.last_mut() {
                row.push(*c);
            }
            used += w;
        }
        if self.cursor == self.chars.len() {
            if used >= width {
                rows.push(String::new());
                used = 0;
            }
            cursor = (used as u16, rows.len() as u16 - 1);
        }
        (rows, cursor)
    }
}

/// Word wrap for prose. Keeps blank lines.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    for line in text.trim_end().lines() {
        let mut row = String::new();
        for word in line.split_whitespace() {
            let gap = usize::from(!row.is_empty());
            if row.width() + gap + word.width() <= width {
                if gap == 1 {
                    row.push(' ');
                }
                row.push_str(word);
                continue;
            }
            if !row.is_empty() {
                out.push(std::mem::take(&mut row));
            }
            let mut pieces = chop(word, width);
            row = pieces.pop().unwrap_or_default();
            out.append(&mut pieces);
        }
        out.push(row);
    }
    out
}

/// Hard wrap for command output, which must keep its spacing.
pub fn chop(line: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = vec![String::new()];
    let mut used = 0;
    for c in line.chars() {
        let c = if c == '\t' { ' ' } else { c };
        let w = c.width().unwrap_or(0);
        if used + w > width && used > 0 {
            out.push(String::new());
            used = 0;
        }
        if let Some(row) = out.last_mut() {
            row.push(c);
        }
        used += w;
    }
    out
}

pub fn ellipsis(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if used + w + 1 > width {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_words_and_breaks_long_ones() {
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
        assert_eq!(wrap("a abcdefgh", 4), ["a", "abcd", "efgh"]);
        assert_eq!(wrap("a\n\nb", 9), ["a", "", "b"]);
    }

    #[test]
    fn output_keeps_its_spacing() {
        assert_eq!(chop("a   b", 80), ["a   b"]);
        assert_eq!(chop("abcdef", 4), ["abcd", "ef"]);
        assert_eq!(chop("", 4), [""]);
    }

    #[test]
    fn editing_handles_unicode() {
        let mut i = Input::new("héllo wörld");
        i.delete_word();
        assert_eq!(i.text(), "héllo ");
        i.home();
        i.right();
        i.delete();
        assert_eq!(i.text(), "hllo ");
        i.insert("a\nb");
        assert_eq!(i.text(), "ha bllo ");
    }

    #[test]
    fn cursor_moves_to_a_new_row_when_full() {
        let (rows, cursor) = Input::new("abcd").layout(4);
        assert_eq!((rows.len(), cursor), (2, (0, 1)));
    }
}
