#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

const BYTE_ORDER_MARK: char = '\u{feff}';

pub(crate) struct LineIndex<'s> {
    source: &'s str,
    line_starts: Vec<usize>,
}

impl<'s> LineIndex<'s> {
    pub(crate) fn new(source: &'s str) -> Self {
        let mut line_starts = vec![
            source
                .strip_prefix(BYTE_ORDER_MARK)
                .map_or(0, |_| BYTE_ORDER_MARK.len_utf8()),
        ];
        let mut characters = source.char_indices().peekable();
        while let Some((offset, character)) = characters.next() {
            let ends_line = match character {
                '\r' => !matches!(characters.peek(), Some((_, '\n'))),
                '\n' | '\u{2028}' | '\u{2029}' => true,
                _ => false,
            };
            if ends_line {
                line_starts.push(offset + character.len_utf8());
            }
        }
        Self {
            source,
            line_starts,
        }
    }

    pub(crate) fn position(&self, offset: usize) -> Position {
        let mut offset = offset.clamp(self.line_starts[0], self.source.len());
        while !self.source.is_char_boundary(offset) {
            offset -= 1;
        }
        let line = self.line_starts.partition_point(|&start| start <= offset) - 1;
        let column = self.source[self.line_starts[line]..offset].chars().count();
        Position {
            line: line + 1,
            column: column + 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position(source: &str, offset: usize) -> (usize, usize) {
        let position = LineIndex::new(source).position(offset);
        (position.line, position.column)
    }

    #[test]
    fn first_character_is_line_one_column_one() {
        assert_eq!(position("let x;", 0), (1, 1));
        assert_eq!(position("", 0), (1, 1));
    }

    #[test]
    fn column_advances_within_a_line() {
        assert_eq!(position("let x;", 4), (1, 5));
    }

    #[test]
    fn line_feed_starts_a_new_line() {
        assert_eq!(position("a\nb\nc", 2), (2, 1));
        assert_eq!(position("a\nb\nc", 4), (3, 1));
    }

    #[test]
    fn carriage_return_line_feed_counts_as_one_line_break() {
        assert_eq!(position("a\r\nb", 3), (2, 1));
    }

    #[test]
    fn lone_carriage_return_starts_a_new_line() {
        assert_eq!(position("a\rb", 2), (2, 1));
    }

    #[test]
    fn unicode_line_and_paragraph_separators_start_a_new_line() {
        assert_eq!(position("a\u{2028}b", 4), (2, 1));
        assert_eq!(position("a\u{2029}b", 4), (2, 1));
    }

    #[test]
    fn column_counts_characters_not_bytes() {
        let source = "'äö€𝄞'; x";
        let offset = source.find('x').expect("source contains x");

        assert_eq!(position(source, offset), (1, 9));
    }

    #[test]
    fn byte_order_mark_is_not_counted_as_a_column() {
        assert_eq!(position("\u{feff}ab\ncd", 3), (1, 1));
        assert_eq!(position("\u{feff}ab\ncd", 4), (1, 2));
        assert_eq!(position("\u{feff}ab\ncd", 0), (1, 1));
        assert_eq!(position("\u{feff}ab\ncd", 7), (2, 2));
    }

    #[test]
    fn end_of_input_is_a_valid_offset() {
        assert_eq!(position("a\nbc", 4), (2, 3));
        assert_eq!(position("a\n", 2), (2, 1));
    }

    #[test]
    fn offset_past_the_end_is_clamped_to_the_end() {
        assert_eq!(position("ab", 99), (1, 3));
    }

    #[test]
    fn offset_inside_a_character_points_at_that_character() {
        assert_eq!(position("a€b", 2), (1, 2));
    }
}
