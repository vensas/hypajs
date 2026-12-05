//! Heap strings. A string is an 8-byte [`Header`] followed by its UTF-16 code units, stored as one byte each when
//! every unit fits Latin-1 and as two bytes each otherwise. Strings are immutable and never freed: the collector
//! does not exist yet.

use std::alloc::{Layout, alloc, handle_alloc_error};
use std::cmp::Ordering;
use std::ptr::NonNull;

use crate::error::JsError;

/// The longest string, in code units: Node's `buffer.constants.MAX_STRING_LENGTH` on 64-bit targets.
pub const MAX_LENGTH: usize = 536_870_888;

pub const HEADER_SIZE: usize = size_of::<Header>();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Encoding {
    Latin1 = 0,
    Utf16 = 1,
}

/// The layout the code generator also emits for string literals.
#[derive(Debug)]
#[repr(C, align(8))]
pub struct Header {
    length: u32,
    encoding: Encoding,
    reserved: [u8; 3],
}

impl Header {
    const fn new(length: usize, encoding: Encoding) -> Header {
        assert!(length <= MAX_LENGTH);
        Header {
            length: length as u32,
            encoding,
            reserved: [0; 3],
        }
    }
}

/// A Latin-1 string in static memory, for strings the runtime returns without allocating.
#[repr(C)]
pub struct StaticString<const N: usize> {
    header: Header,
    data: [u8; N],
}

impl<const N: usize> StaticString<N> {
    pub const fn new(text: &[u8; N]) -> StaticString<N> {
        StaticString {
            header: Header::new(N, Encoding::Latin1),
            data: *text,
        }
    }

    pub fn get(&'static self) -> JsString {
        JsString(NonNull::from(self).cast())
    }
}

/// A reference to a heap string. `==` compares identity; use [`JsString::text_eq`] to compare the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JsString(NonNull<Header>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Units<'a> {
    Latin1(&'a [u8]),
    Utf16(&'a [u16]),
}

impl Units<'_> {
    pub fn iter(self) -> impl Iterator<Item = u16> {
        let (latin1, utf16): (&[u8], &[u16]) = match self {
            Units::Latin1(units) => (units, &[]),
            Units::Utf16(units) => (&[], units),
        };
        latin1
            .iter()
            .map(|&unit| u16::from(unit))
            .chain(utf16.iter().copied())
    }
}

impl JsString {
    /// # Safety
    ///
    /// `pointer` points to a string header followed by its code units, alive for the rest of the program.
    pub(crate) unsafe fn from_raw(pointer: NonNull<u8>) -> JsString {
        JsString(pointer.cast())
    }

    pub fn as_ptr(self) -> NonNull<u8> {
        self.0.cast()
    }

    pub fn from_latin1(bytes: &[u8]) -> JsString {
        let (string, data) = allocate(Encoding::Latin1, bytes.len());
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), data.as_ptr(), bytes.len()) };
        string
    }

    /// Stores the units as Latin-1 when every unit fits, otherwise as UTF-16. Lone surrogates are kept.
    pub fn from_utf16(units: &[u16]) -> JsString {
        if units.iter().all(|&unit| unit <= 0xFF) {
            let (string, data) = allocate(Encoding::Latin1, units.len());
            for (index, &unit) in units.iter().enumerate() {
                unsafe { data.add(index).write(unit as u8) };
            }
            return string;
        }
        let (string, data) = allocate(Encoding::Utf16, units.len());
        unsafe {
            std::ptr::copy_nonoverlapping(units.as_ptr(), data.cast::<u16>().as_ptr(), units.len())
        };
        string
    }

    pub fn new(text: &str) -> JsString {
        if text.chars().all(|c| u32::from(c) <= 0xFF) {
            let bytes: Vec<u8> = text.chars().map(|c| u32::from(c) as u8).collect();
            return JsString::from_latin1(&bytes);
        }
        JsString::from_utf16(&text.encode_utf16().collect::<Vec<_>>())
    }

    fn header(&self) -> &'static Header {
        unsafe { self.0.as_ref() }
    }

    /// The length in UTF-16 code units.
    pub fn len(self) -> usize {
        self.header().length as usize
    }

    pub fn is_empty(self) -> bool {
        self.len() == 0
    }

    pub fn encoding(self) -> Encoding {
        self.header().encoding
    }

    /// The bytes the string occupies, header included.
    pub fn allocation_size(self) -> usize {
        HEADER_SIZE + self.len() * unit_size(self.encoding())
    }

    pub fn units(self) -> Units<'static> {
        let data = unsafe { self.0.cast::<u8>().add(HEADER_SIZE) };
        let length = self.len();
        match self.encoding() {
            Encoding::Latin1 => {
                Units::Latin1(unsafe { std::slice::from_raw_parts(data.as_ptr(), length) })
            }
            Encoding::Utf16 => Units::Utf16(unsafe {
                std::slice::from_raw_parts(data.cast::<u16>().as_ptr(), length)
            }),
        }
    }

    pub fn code_units(self) -> impl Iterator<Item = u16> {
        self.units().iter()
    }

    pub fn code_unit(self, index: usize) -> Option<u16> {
        match self.units() {
            Units::Latin1(units) => units.get(index).map(|&unit| u16::from(unit)),
            Units::Utf16(units) => units.get(index).copied(),
        }
    }

    pub fn text_eq(self, other: JsString) -> bool {
        match (self.units(), other.units()) {
            (Units::Latin1(left), Units::Latin1(right)) => left == right,
            (Units::Utf16(left), Units::Utf16(right)) => left == right,
            (left, right) => self.len() == other.len() && left.iter().eq(right.iter()),
        }
    }

    pub fn eq_ascii(self, text: &str) -> bool {
        self.units() == Units::Latin1(text.as_bytes())
    }

    /// Orders by code units, as the ECMAScript relational operators do.
    pub fn compare(self, other: JsString) -> Ordering {
        self.code_units().cmp(other.code_units())
    }

    /// Lone surrogates become U+FFFD, as when Node writes a string to stdout.
    pub fn to_string_lossy(self) -> String {
        match self.units() {
            Units::Latin1(units) => units.iter().map(|&unit| char::from(unit)).collect(),
            Units::Utf16(units) => String::from_utf16_lossy(units),
        }
    }

    pub fn concat(self, other: JsString) -> Result<JsString, JsError> {
        let length = concat_length(self.len(), other.len())?;
        let encoding =
            if self.encoding() == Encoding::Latin1 && other.encoding() == Encoding::Latin1 {
                Encoding::Latin1
            } else {
                Encoding::Utf16
            };
        let (string, data) = allocate(encoding, length);
        for (index, unit) in self.code_units().chain(other.code_units()).enumerate() {
            unsafe {
                match encoding {
                    Encoding::Latin1 => data.add(index).write(unit as u8),
                    Encoding::Utf16 => data.cast::<u16>().add(index).write(unit),
                }
            }
        }
        Ok(string)
    }
}

fn concat_length(left: usize, right: usize) -> Result<usize, JsError> {
    left.checked_add(right)
        .filter(|&length| length <= MAX_LENGTH)
        .ok_or_else(|| JsError::RangeError("Invalid string length".to_owned()))
}

const fn unit_size(encoding: Encoding) -> usize {
    match encoding {
        Encoding::Latin1 => 1,
        Encoding::Utf16 => 2,
    }
}

/// Returns the string and a pointer to its uninitialised code units.
fn allocate(encoding: Encoding, length: usize) -> (JsString, NonNull<u8>) {
    let layout = Layout::from_size_align(
        HEADER_SIZE + length * unit_size(encoding),
        align_of::<Header>(),
    )
    .expect("a string of at most MAX_LENGTH units has a valid layout");
    let Some(memory) = NonNull::new(unsafe { alloc(layout) }) else {
        handle_alloc_error(layout)
    };
    unsafe {
        memory.cast::<Header>().write(Header::new(length, encoding));
        (JsString(memory.cast()), memory.add(HEADER_SIZE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static STATIC: StaticString<6> = StaticString::new(b"length");

    #[test]
    fn header_is_eight_bytes() {
        assert_eq!(HEADER_SIZE, 8);
        assert_eq!(align_of::<Header>(), 8);
    }

    #[test]
    fn a_latin1_string_uses_one_byte_per_character() {
        let string = JsString::new("caf\u{e9} \u{ff}");

        assert_eq!(string.encoding(), Encoding::Latin1);
        assert_eq!(string.len(), 6);
        assert_eq!(string.allocation_size(), HEADER_SIZE + 6);
        assert_eq!(string.units(), Units::Latin1(b"caf\xe9 \xff"));
    }

    #[test]
    fn a_string_beyond_latin1_uses_two_bytes_per_code_unit() {
        let string = JsString::new("a\u{100}\u{1F600}");

        assert_eq!(string.encoding(), Encoding::Utf16);
        assert_eq!(string.len(), 4);
        assert_eq!(string.allocation_size(), HEADER_SIZE + 8);
        assert_eq!(string.units(), Units::Utf16(&[0x61, 0x100, 0xD83D, 0xDE00]));
    }

    #[test]
    fn utf16_input_that_fits_latin1_is_stored_as_latin1() {
        let string = JsString::from_utf16(&[0x68, 0xE9]);

        assert_eq!(string.encoding(), Encoding::Latin1);
        assert_eq!(string.to_string_lossy(), "h\u{e9}");
    }

    #[test]
    fn length_and_code_units_count_utf16_units() {
        let string = JsString::new("\u{1F600}x");

        assert_eq!(string.len(), 3);
        assert_eq!(string.code_unit(0), Some(0xD83D));
        assert_eq!(string.code_unit(1), Some(0xDE00));
        assert_eq!(string.code_unit(2), Some(u16::from(b'x')));
        assert_eq!(string.code_unit(3), None);
    }

    #[test]
    fn the_empty_string_has_no_units() {
        let string = JsString::new("");

        assert!(string.is_empty());
        assert_eq!(string.allocation_size(), HEADER_SIZE);
        assert_eq!(string.code_units().count(), 0);
    }

    #[test]
    fn lone_surrogates_are_kept_and_print_as_replacement_characters() {
        let string = JsString::from_utf16(&[0xD800, 0x61]);

        assert_eq!(string.len(), 2);
        assert_eq!(string.code_unit(0), Some(0xD800));
        assert_eq!(string.to_string_lossy(), "\u{FFFD}a");
    }

    #[test]
    fn concatenation_keeps_latin1_when_both_parts_are_latin1() {
        let joined = JsString::new("ab").concat(JsString::new("\u{e9}")).unwrap();

        assert_eq!(joined.encoding(), Encoding::Latin1);
        assert_eq!(joined.to_string_lossy(), "ab\u{e9}");
    }

    #[test]
    fn concatenation_widens_to_utf16_and_joins_surrogate_halves() {
        let high = JsString::from_utf16(&[0xD83D]);
        let low = JsString::from_utf16(&[0xDE00]);
        let joined = JsString::new("a")
            .concat(high)
            .unwrap()
            .concat(low)
            .unwrap();

        assert_eq!(joined.encoding(), Encoding::Utf16);
        assert_eq!(joined.len(), 3);
        assert_eq!(joined.to_string_lossy(), "a\u{1F600}");
    }

    #[test]
    fn a_concatenation_beyond_the_maximum_length_is_a_range_error() {
        assert_eq!(concat_length(MAX_LENGTH - 1, 1), Ok(MAX_LENGTH));
        assert_eq!(
            concat_length(MAX_LENGTH, 1),
            Err(JsError::RangeError("Invalid string length".to_owned()))
        );
        assert!(concat_length(usize::MAX, 1).is_err());
    }

    #[test]
    fn text_equality_ignores_the_encoding() {
        let latin1 = JsString::new("abc");
        let wide = JsString::new("abc\u{100}");

        assert!(latin1.text_eq(JsString::new("abc")));
        assert!(!latin1.text_eq(wide));
        assert!(!latin1.text_eq(JsString::new("ab")));
        assert!(JsString::new("\u{100}").text_eq(JsString::from_utf16(&[0x100])));
        assert_ne!(latin1, JsString::new("abc"));
    }

    #[test]
    fn comparison_orders_by_code_units() {
        let compare = |left: &str, right: &str| JsString::new(left).compare(JsString::new(right));

        assert_eq!(compare("a", "b"), Ordering::Less);
        assert_eq!(compare("ab", "a"), Ordering::Greater);
        assert_eq!(compare("", ""), Ordering::Equal);
        assert_eq!(compare("Z", "a"), Ordering::Less);
        assert_eq!(compare("\u{ff}", "\u{100}"), Ordering::Less);
        // U+FF61 is one unit above the surrogate range, so it sorts after a surrogate pair.
        assert_eq!(compare("\u{FF61}", "\u{1F600}"), Ordering::Greater);
    }

    #[test]
    fn static_strings_read_like_heap_strings() {
        let string = STATIC.get();

        assert_eq!(string.len(), 6);
        assert!(string.eq_ascii("length"));
        assert!(string.text_eq(JsString::new("length")));
        assert!(!string.eq_ascii("lengths"));
    }
}
