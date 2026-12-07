use std::fmt::Write;

use crate::array::{Array, array_prototype};
use crate::convert::{to_number, to_string};
use crate::error::error_summary;
use crate::function::Function;
use crate::object::{ObjectHeader, PropertyKey, function_prototype, object_prototype};
use crate::ops::ordinary_has_instance;
use crate::parse::{parse_float, parse_int};
use crate::string::JsString;
use crate::value::{Kind, Value};

/// ECMAScript Number::toString with radix 10.
pub fn number_to_string(number: f64) -> String {
    if number.is_nan() {
        return "NaN".to_owned();
    }
    if number == 0.0 {
        return "0".to_owned();
    }
    if number.is_infinite() {
        return if number > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        }
        .to_owned();
    }
    let mut text = String::new();
    if number < 0.0 {
        text.push('-');
    }
    // `{:e}` prints the shortest digits that round-trip, as Number::toString requires.
    let scientific = format!("{:e}", number.abs());
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("`{:e}` always prints an exponent");
    let digits = mantissa.replace('.', "");
    let exponent: i32 = exponent.parse().expect("`{:e}` prints an integer exponent");
    let count = digits.len() as i32;
    let point = exponent + 1;
    if count <= point && point <= 21 {
        text.push_str(&digits);
        text.extend(std::iter::repeat_n('0', (point - count) as usize));
    } else if 0 < point && point <= 21 {
        let (whole, fraction) = digits.split_at(point as usize);
        let _ = write!(text, "{whole}.{fraction}");
    } else if -6 < point && point <= 0 {
        text.push_str("0.");
        text.extend(std::iter::repeat_n('0', point.unsigned_abs() as usize));
        text.push_str(&digits);
    } else {
        let (first, rest) = digits.split_at(1);
        text.push_str(first);
        if !rest.is_empty() {
            let _ = write!(text, ".{rest}");
        }
        let sign = if exponent < 0 { '-' } else { '+' };
        let _ = write!(text, "e{sign}{}", exponent.unsigned_abs());
    }
    text
}

const PERCENT: u16 = b'%' as u16;

/// The depth to which `console.log` prints nested objects, as Node's `util.inspect` does by default.
const DEFAULT_DEPTH: isize = 2;
/// The depth of `%o`.
const DEPTH_OF_O: isize = 4;
/// The width within which `util.inspect` keeps an object on one line.
const BREAK_LENGTH: usize = 80;
/// `util.inspect` puts an object on one line only when it nests objects less than this many levels deep.
const COMPACT: usize = 3;
/// A string longer than this, and too long for the line, prints as one quoted part per line.
const MIN_LINE_WIDTH: usize = 16;
/// The number of array elements `util.inspect` prints before `... n more items`.
const MAX_ARRAY_LENGTH: usize = 100;

/// The text Node's `util.inspect` gives for a value. Unlike ToString, negative zero prints as `-0`, strings are
/// quoted, and objects list their properties.
pub fn inspect(value: Value) -> String {
    String::from_utf16_lossy(&inspect_units(value, DEFAULT_DEPTH))
}

fn inspect_units(value: Value, depth: isize) -> Vec<u16> {
    Inspector::new(depth).value(value, 0)
}

/// `util.inspect` with `showHidden`, as `%o` prints: an array also lists its `length`.
fn inspect_hidden(value: Value, depth: isize) -> Vec<u16> {
    let mut inspector = Inspector::new(depth);
    inspector.show_hidden = true;
    inspector.value(value, 0)
}

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// Node's `util.inspect` with `compact: 3` and `breakLength: 80`: it prints nested objects down to `depth`, numbers
/// the objects that contain themselves and breaks an object over several lines when it does not fit on one.
struct Inspector {
    depth: isize,
    indentation: usize,
    /// The depth of the object printed last, to see how deeply an object nests others.
    current_depth: usize,
    /// The objects being printed, outermost first.
    seen: Vec<&'static ObjectHeader>,
    /// The objects found inside themselves; `[Circular *n]` names the one at `n - 1`.
    circular: Vec<&'static ObjectHeader>,
    /// Whether an array lists its `length`, which is not enumerable.
    show_hidden: bool,
}

impl Inspector {
    fn new(depth: isize) -> Inspector {
        Inspector {
            depth,
            indentation: 0,
            current_depth: 0,
            seen: Vec::new(),
            circular: Vec::new(),
            show_hidden: false,
        }
    }

    fn value(&mut self, value: Value, recurse: usize) -> Vec<u16> {
        let Some(object) = value.as_object() else {
            return self.primitive(value);
        };
        if self.seen.iter().any(|&seen| std::ptr::eq(seen, object)) {
            let index = self.circular_index(object);
            return utf16(&format!("[Circular *{index}]"));
        }
        self.object(object, recurse)
    }

    fn circular_index(&mut self, object: &'static ObjectHeader) -> usize {
        match self
            .circular
            .iter()
            .position(|&found| std::ptr::eq(found, object))
        {
            Some(position) => position + 1,
            None => {
                self.circular.push(object);
                self.circular.len()
            }
        }
    }

    fn primitive(&self, value: Value) -> Vec<u16> {
        let text = match value.kind() {
            Kind::Undefined => "undefined".to_owned(),
            Kind::Null => "null".to_owned(),
            Kind::Boolean(value) => value.to_string(),
            Kind::Int32(value) => value.to_string(),
            Kind::Double(value) => format_number(value),
            Kind::String(string) => return self.string(string),
            Kind::HeapPointer(_) => unreachable!("objects are printed by `object`"),
        };
        utf16(&text)
    }

    /// A long string with line breaks prints as one quoted part per line, joined with `+`.
    fn string(&self, string: JsString) -> Vec<u16> {
        let units: Vec<u16> = string.code_units().collect();
        if units.len() <= MIN_LINE_WIDTH || units.len() + self.indentation + 4 <= BREAK_LENGTH {
            return quote(&units);
        }
        let mut lines: Vec<&[u16]> = Vec::new();
        let mut rest = units.as_slice();
        while let Some(end) = rest.iter().position(|&unit| unit == u16::from(b'\n')) {
            if end + 1 == rest.len() {
                break;
            }
            let (line, after) = rest.split_at(end + 1);
            lines.push(line);
            rest = after;
        }
        lines.push(rest);
        let separator = utf16(&format!(" +\n{}", " ".repeat(self.indentation + 2)));
        lines
            .into_iter()
            .map(quote)
            .collect::<Vec<_>>()
            .join(separator.as_slice())
    }

    fn object(&mut self, object: &'static ObjectHeader, recurse: usize) -> Vec<u16> {
        if let Some(array) = object.as_array() {
            return self.array(object, array, recurse);
        }
        let entries = object.own_properties();
        let constructor = constructor_name(object);
        let mut base = Vec::new();
        let open = match object.as_function() {
            Some(function) => {
                base = function_base(function, constructor.as_deref());
                if entries.is_empty() {
                    return base;
                }
                utf16("{")
            }
            None if object.is_error() => {
                base = utf16(&format!("[{}]", error_summary(object)));
                if entries.is_empty() {
                    return base;
                }
                utf16("{")
            }
            None => {
                let mut open = match &constructor {
                    Some(name) if name == &utf16("Object") => Vec::new(),
                    Some(name) => [name.as_slice(), &utf16(" ")].concat(),
                    None => utf16("[Object: null prototype] "),
                };
                open.push(u16::from(b'{'));
                if entries.is_empty() {
                    open.push(u16::from(b'}'));
                    return open;
                }
                open
            }
        };
        if recurse as isize > self.depth {
            return match constructor {
                Some(name) => [utf16("["), name, utf16("]")].concat(),
                None => utf16("[Object: null prototype]"),
            };
        }
        let recurse = recurse + 1;
        self.seen.push(object);
        self.current_depth = recurse;
        let output: Vec<Vec<u16>> = entries
            .into_iter()
            .map(|(key, value)| self.property(key, value, recurse))
            .collect();
        self.seen.pop();
        let base = self.reference(object, base);
        self.reduce(output, &base, &open, "}", None, recurse)
    }

    /// Node's `formatList` for an array: the elements with `<n empty items>` for holes, at most 100 of them, then
    /// its other own properties. The prefix names a prototype other than `Array.prototype`.
    fn array(
        &mut self,
        object: &'static ObjectHeader,
        array: &'static Array,
        recurse: usize,
    ) -> Vec<u16> {
        let length = array.length();
        let named = object.own_named_properties();
        let constructor = constructor_name(object);
        let mut open = match &constructor {
            Some(name) if name == &utf16("Array") => Vec::new(),
            Some(name) => [name.as_slice(), &utf16(&format!("({length}) "))].concat(),
            None => utf16(&format!("[Array({length}): null prototype] ")),
        };
        open.push(u16::from(b'['));
        if length == 0 && named.is_empty() && !self.show_hidden {
            open.push(u16::from(b']'));
            return open;
        }
        if recurse as isize > self.depth {
            return match constructor {
                Some(name) => [utf16("["), name, utf16("]")].concat(),
                None => utf16("[Array: null prototype]"),
            };
        }
        let recurse = recurse + 1;
        self.seen.push(object);
        self.current_depth = recurse;
        let mut output: Vec<Vec<u16>> = Vec::new();
        let max = (length as usize).min(MAX_ARRAY_LENGTH);
        let mut index: u64 = 0;
        for (element, value) in array.elements() {
            if output.len() >= max {
                break;
            }
            let element = u64::from(element);
            if element != index {
                output.push(count_text("<", element - index, " empty item", ">"));
                index = element;
                if output.len() == max {
                    break;
                }
            }
            self.indentation += 2;
            output.push(self.value(value, recurse));
            self.indentation -= 2;
            index += 1;
        }
        let remaining = u64::from(length) - index;
        if remaining > 0 {
            output.push(if output.len() == max {
                count_text("... ", remaining, " more item", "")
            } else {
                count_text("<", remaining, " empty item", ">")
            });
        }
        if self.show_hidden {
            output.push(utf16(&format!("[length]: {length}")));
        }
        for (key, value) in named {
            output.push(self.property(key, value, recurse));
        }
        self.seen.pop();
        let base = self.reference(object, Vec::new());
        self.reduce(output, &base, &open, "]", Some(array), recurse)
    }

    /// Puts `<ref *n>` in front of `base` when the object was found inside itself.
    fn reference(&self, object: &'static ObjectHeader, base: Vec<u16>) -> Vec<u16> {
        let Some(position) = self
            .circular
            .iter()
            .position(|&found| std::ptr::eq(found, object))
        else {
            return base;
        };
        let reference = utf16(&format!("<ref *{}>", position + 1));
        if base.is_empty() {
            reference
        } else {
            [reference, utf16(" "), base].concat()
        }
    }

    fn property(&mut self, key: PropertyKey, value: Value, recurse: usize) -> Vec<u16> {
        self.indentation += 2;
        let text = self.value(value, recurse);
        self.indentation -= 2;
        let key = key.string();
        let name = if key.eq_ascii("__proto__") {
            utf16("['__proto__']")
        } else if is_identifier(key) {
            key.code_units().collect()
        } else {
            quote(&key.code_units().collect::<Vec<_>>())
        };
        [name, utf16(": "), text].concat()
    }

    /// Node's `reduceToSingleString`: one line when the object nests few levels and the entries fit, otherwise one
    /// entry per line. The entries of an array with more than six of them are grouped into columns first; grouped
    /// entries never share one line.
    fn reduce(
        &self,
        output: Vec<Vec<u16>>,
        base: &[u16],
        open: &[u16],
        close: &str,
        array: Option<&'static Array>,
        recurse: usize,
    ) -> Vec<u16> {
        let entries = output.len();
        let output = match array {
            Some(array) if entries > 6 => self.group(output, array),
            _ => output,
        };
        let mut text = base.to_vec();
        if !base.is_empty() {
            text.push(u16::from(b' '));
        }
        text.extend_from_slice(open);
        if self.current_depth.saturating_sub(recurse) < COMPACT && entries == output.len() {
            let start = output.len() + self.indentation + open.len() + base.len() + 10;
            if is_below_break_length(&output, start, base) {
                let joined = output.join(utf16(", ").as_slice());
                if !joined.contains(&u16::from(b'\n')) {
                    text.push(u16::from(b' '));
                    text.extend(joined);
                    text.extend(utf16(&format!(" {close}")));
                    return text;
                }
            }
        }
        let indentation = format!("\n{}", " ".repeat(self.indentation));
        text.extend(utf16(&format!("{indentation}  ")));
        text.extend(output.join(utf16(&format!(",{indentation}  ")).as_slice()));
        text.extend(utf16(&format!("{indentation}{close}")));
        text
    }

    /// Node's `groupArrayElements`: short entries of similar width go into as many aligned columns as fit a rough
    /// square, numbers aligned right and anything else left.
    fn group(&self, output: Vec<Vec<u16>>, array: &'static Array) -> Vec<Vec<u16>> {
        const SEPARATOR_SPACE: usize = 2;
        let mut output_length = output.len();
        if MAX_ARRAY_LENGTH < output.len() {
            output_length -= 1;
        }
        let lengths: Vec<usize> = output.iter().map(Vec::len).collect();
        let total_length: usize = lengths[..output_length]
            .iter()
            .map(|length| length + SEPARATOR_SPACE)
            .sum();
        let max_length = lengths[..output_length].iter().copied().max().unwrap_or(0);
        let actual_max = max_length + SEPARATOR_SPACE;
        if actual_max * 3 + self.indentation >= BREAK_LENGTH
            || (total_length as f64 / actual_max as f64 <= 5.0 && max_length > 6)
        {
            return output;
        }
        let average_bias = (actual_max as f64 - total_length as f64 / output.len() as f64).sqrt();
        let biased_max = (actual_max as f64 - 3.0 - average_bias).max(1.0);
        let columns = [
            ((2.5 * biased_max * output_length as f64).sqrt() / biased_max).round() as usize,
            (BREAK_LENGTH - self.indentation) / actual_max,
            COMPACT * 4,
            15,
        ]
        .into_iter()
        .min()
        .expect("four bounds");
        if columns <= 1 {
            return output;
        }
        let line_lengths: Vec<usize> = (0..columns)
            .map(|column| {
                lengths[..output_length]
                    .iter()
                    .skip(column)
                    .step_by(columns)
                    .copied()
                    .max()
                    .unwrap_or(0)
                    + SEPARATOR_SPACE
            })
            .collect();
        let numbers = (0..output.len()).all(|index| {
            u32::try_from(index)
                .ok()
                .and_then(|index| array.element(index))
                .is_some_and(|value| matches!(value.kind(), Kind::Int32(_) | Kind::Double(_)))
        });
        let mut grouped = Vec::new();
        for start in (0..output_length).step_by(columns) {
            let end = (start + columns).min(output_length);
            let mut line = Vec::new();
            for index in start..end - 1 {
                let cell = [output[index].as_slice(), &utf16(", ")].concat();
                line.extend(pad(cell, line_lengths[index - start], numbers));
            }
            let last = end - 1;
            if numbers {
                let width = line_lengths[last - start] - SEPARATOR_SPACE;
                line.extend(pad(output[last].clone(), width, true));
            } else {
                line.extend_from_slice(&output[last]);
            }
            grouped.push(line);
        }
        if MAX_ARRAY_LENGTH < output.len() {
            grouped.push(output[output_length].clone());
        }
        grouped
    }
}

/// Pads `text` with spaces to `width` units, in front when `start` is set and behind otherwise.
fn pad(text: Vec<u16>, width: usize, start: bool) -> Vec<u16> {
    let padding = vec![u16::from(b' '); width.saturating_sub(text.len())];
    if start {
        [padding, text].concat()
    } else {
        [text, padding].concat()
    }
}

/// `<n empty items>` or `... n more items`, singular for one.
fn count_text(before: &str, count: u64, noun: &str, after: &str) -> Vec<u16> {
    let plural = if count > 1 { "s" } else { "" };
    utf16(&format!("{before}{count}{noun}{plural}{after}"))
}

fn is_below_break_length(output: &[Vec<u16>], start: usize, base: &[u16]) -> bool {
    let mut total = output.len() + start;
    if total + output.len() > BREAK_LENGTH {
        return false;
    }
    for entry in output {
        total += entry.len();
        if total > BREAK_LENGTH {
            return false;
        }
    }
    !base.contains(&u16::from(b'\n'))
}

/// A key `util.inspect` prints without quotes.
fn is_identifier(key: JsString) -> bool {
    let is_start =
        |unit: u16| unit == u16::from(b'_') || (unit < 0x80 && (unit as u8).is_ascii_alphabetic());
    let mut units = key.code_units();
    units.next().is_some_and(is_start)
        && units.all(|unit| is_start(unit) || (unit < 0x80 && (unit as u8).is_ascii_digit()))
}

/// `[Function: name]`, marked when the prototype is `null` and followed by the constructor name when the chain does
/// not reach `Function.prototype`, as Node prints it.
fn function_base(function: &Function, constructor: Option<&[u16]>) -> Vec<u16> {
    let mut base = utf16("[Function");
    if constructor.is_none() {
        base.extend(utf16(" (null prototype)"));
    }
    if function.name().is_empty() {
        base.extend(utf16(" (anonymous)]"));
    } else {
        base.extend(utf16(": "));
        base.extend(function.name().code_units());
        base.push(u16::from(b']'));
    }
    if let Some(name) = constructor.filter(|&name| name != utf16("Function").as_slice()) {
        base.push(u16::from(b' '));
        base.extend_from_slice(name);
    }
    base
}

/// The name of the constructor `util.inspect` shows in front of an object. Along the object's prototype chain, the
/// object included, the first object decides that has an own `constructor`, a function with a name that the object
/// is an instance of, or that is `Object.prototype`, `Function.prototype` or `Array.prototype`, which name `Object`,
/// `Function` and `Array`. `None` for an object whose prototype is `null`. A chain that ends in `null` further up
/// shows its first prototype as Node does.
fn constructor_name(object: &'static ObjectHeader) -> Option<Vec<u16>> {
    let mut current = Some(object);
    let mut first_prototype = None;
    while let Some(link) = current {
        if let Some(name) = own_constructor_name(object, link) {
            return Some(name);
        }
        if !std::ptr::eq(link, object) {
            if std::ptr::eq(link, object_prototype()) {
                return Some(utf16("Object"));
            }
            if std::ptr::eq(link, function_prototype()) {
                return Some(utf16("Function"));
            }
            if std::ptr::eq(link, array_prototype()) {
                return Some(utf16("Array"));
            }
        }
        current = link.prototype();
        first_prototype.get_or_insert(current);
    }
    let first = first_prototype.flatten()?;
    let mut name = utf16("Object <");
    name.extend(Inspector::new(-1).value(first.as_value(), 0));
    name.push(u16::from(b'>'));
    Some(name)
}

/// The name of the own `constructor` of `link` when it is a function with a name and `object` is an instance of it.
fn own_constructor_name(
    object: &'static ObjectHeader,
    link: &'static ObjectHeader,
) -> Option<Vec<u16>> {
    let constructor = link.own_data_property(PropertyKey::new(JsString::new("constructor")))?;
    let function = constructor.as_function()?;
    if function.name().is_empty()
        || !ordinary_has_instance(object.as_value(), function).unwrap_or(false)
    {
        return None;
    }
    Some(function.name().code_units().collect())
}

/// The name of the class of an object, as V8 shows it in `#<Name>`; `None` for an object whose prototype is `null`.
pub(crate) fn class_name(object: &'static ObjectHeader) -> Option<String> {
    constructor_name(object).map(|name| String::from_utf16_lossy(&name))
}

fn format_number(number: f64) -> String {
    if number == 0.0 && number.is_sign_negative() {
        "-0".to_owned()
    } else {
        number_to_string(number)
    }
}

fn contains(units: &[u16], needle: &str) -> bool {
    let needle: Vec<u16> = needle.encode_utf16().collect();
    units.windows(needle.len()).any(|window| window == needle)
}

/// Appends `units` to `quoted`, replacing each unit `escape` returns text for. A surrogate pair is never escaped;
/// a lone surrogate is passed to `escape`.
fn push_escaped(quoted: &mut Vec<u16>, units: &[u16], escape: impl Fn(u16) -> Option<String>) {
    let mut index = 0;
    while let Some(&unit) = units.get(index) {
        let is_pair = (0xD800..0xDC00).contains(&unit)
            && units
                .get(index + 1)
                .is_some_and(|next| (0xDC00..0xE000).contains(next));
        if is_pair {
            quoted.extend_from_slice(&units[index..index + 2]);
            index += 2;
            continue;
        }
        match escape(unit) {
            Some(text) => quoted.extend(text.encode_utf16()),
            None => quoted.push(unit),
        }
        index += 1;
    }
}

/// A string quoted as `util.inspect` quotes it: in single quotes, unless the text contains one and lacks double
/// quotes (then double quotes) or lacks backticks and `${` (then backticks).
fn quote(units: &[u16]) -> Vec<u16> {
    let quote = if !contains(units, "'") {
        b'\''
    } else if !contains(units, "\"") {
        b'"'
    } else if !contains(units, "`") && !contains(units, "${") {
        b'`'
    } else {
        b'\''
    };
    let mut quoted = vec![u16::from(quote)];
    push_escaped(&mut quoted, units, |unit| match unit {
        0x08 => Some("\\b".to_owned()),
        0x09 => Some("\\t".to_owned()),
        0x0A => Some("\\n".to_owned()),
        0x0C => Some("\\f".to_owned()),
        0x0D => Some("\\r".to_owned()),
        0x27 if quote == b'\'' => Some("\\'".to_owned()),
        0x5C => Some("\\\\".to_owned()),
        0x00..0x20 | 0x7F..0xA0 => Some(format!("\\x{unit:02X}")),
        0xD800..0xE000 => Some(format!("\\u{unit:x}")),
        _ => None,
    });
    quoted.push(u16::from(quote));
    quoted
}

/// `JSON.stringify` as `%j` prints it: `undefined` for `undefined` and a function, and `[Circular]` for an object
/// that contains itself.
fn json(value: Value) -> Vec<u16> {
    match json_value(value, &mut Vec::new()) {
        Ok(Some(text)) => text,
        Ok(None) => utf16("undefined"),
        Err(Circular) => utf16("[Circular]"),
    }
}

struct Circular;

/// The JSON text of a value, `None` for a value JSON leaves out.
fn json_value(
    value: Value,
    stack: &mut Vec<&'static ObjectHeader>,
) -> Result<Option<Vec<u16>>, Circular> {
    if let Some(object) = value.as_object() {
        if object.as_function().is_some() {
            return Ok(None);
        }
        if stack.iter().any(|&outer| std::ptr::eq(outer, object)) {
            return Err(Circular);
        }
        stack.push(object);
        if let Some(array) = object.as_array() {
            let mut elements = Vec::new();
            for index in 0..array.length() {
                let element = array.element(index).unwrap_or(Value::UNDEFINED);
                elements.push(json_value(element, stack)?.unwrap_or_else(|| utf16("null")));
            }
            stack.pop();
            return Ok(Some(
                [utf16("["), elements.join(utf16(",").as_slice()), utf16("]")].concat(),
            ));
        }
        let mut members = Vec::new();
        for (key, value) in object.own_properties() {
            if let Some(text) = json_value(value, stack)? {
                members.push([json_string(key.string()), utf16(":"), text].concat());
            }
        }
        stack.pop();
        return Ok(Some(
            [utf16("{"), members.join(utf16(",").as_slice()), utf16("}")].concat(),
        ));
    }
    Ok(Some(match value.kind() {
        Kind::Undefined => return Ok(None),
        Kind::String(string) => json_string(string),
        Kind::Int32(_) | Kind::Double(_) => {
            let number = to_number(value);
            if number.is_finite() {
                utf16(&number_to_string(number))
            } else {
                utf16("null")
            }
        }
        Kind::Null => utf16("null"),
        Kind::Boolean(value) => utf16(&value.to_string()),
        Kind::HeapPointer(_) => unreachable!("objects are handled above"),
    }))
}

fn json_string(string: JsString) -> Vec<u16> {
    let units: Vec<u16> = string.code_units().collect();
    let mut quoted = vec![u16::from(b'"')];
    push_escaped(&mut quoted, &units, |unit| match unit {
        0x08 => Some("\\b".to_owned()),
        0x09 => Some("\\t".to_owned()),
        0x0A => Some("\\n".to_owned()),
        0x0C => Some("\\f".to_owned()),
        0x0D => Some("\\r".to_owned()),
        0x22 => Some("\\\"".to_owned()),
        0x5C => Some("\\\\".to_owned()),
        0x00..0x20 | 0xD800..0xE000 => Some(format!("\\u{unit:04x}")),
        _ => None,
    });
    quoted.push(u16::from(b'"'));
    quoted
}

/// The text of the format specifier `%<specifier>` for `value`, or `None` when it is not a specifier.
fn format_specifier(specifier: u16, value: Value) -> Option<Vec<u16>> {
    let number = |number: f64| format_number(number).encode_utf16().collect();
    let text = |value: Value| to_string(value).to_string_lossy();
    Some(match u8::try_from(specifier).ok()? {
        b's' => match value.kind() {
            Kind::String(_) | Kind::Undefined | Kind::Null | Kind::Boolean(_) => {
                to_string(value).code_units().collect()
            }
            Kind::HeapPointer(_) if value.as_function().is_some() => {
                to_string(value).code_units().collect()
            }
            Kind::HeapPointer(_) => inspect_units(value, 0),
            _ => inspect_units(value, DEFAULT_DEPTH),
        },
        b'd' => number(to_number(value)),
        b'i' => number(parse_int(&text(value))),
        b'f' => number(parse_float(&text(value))),
        b'j' => json(value),
        b'o' => inspect_hidden(value, DEPTH_OF_O),
        b'O' => inspect_units(value, DEFAULT_DEPTH),
        b'c' => Vec::new(),
        _ => return None,
    })
}

/// The line `console.log` prints for its arguments, including the line break. It follows Node's `util.format`:
/// when there is more than one argument, a first string argument is a format string; strings print unquoted.
pub fn console_log_line(values: &[Value]) -> String {
    let mut line: Vec<u16> = Vec::new();
    let mut next = 0;
    let mut separate = false;
    if let [first, _, ..] = values
        && let Kind::String(format) = first.kind()
    {
        let units: Vec<u16> = format.code_units().collect();
        let mut copied = 0;
        let mut index = 0;
        while index + 1 < units.len() {
            if units[index] == PERCENT {
                index += 1;
                if units[index] == PERCENT {
                    line.extend_from_slice(&units[copied..index]);
                    copied = index + 1;
                } else if let Some(&argument) = values.get(next + 1)
                    && let Some(text) = format_specifier(units[index], argument)
                {
                    next += 1;
                    line.extend_from_slice(&units[copied..index - 1]);
                    line.extend(text);
                    copied = index + 1;
                }
            }
            index += 1;
        }
        if copied != 0 {
            next += 1;
            separate = true;
            line.extend_from_slice(&units[copied..]);
        }
    }
    for &value in &values[next..] {
        if separate {
            line.push(u16::from(b' '));
        }
        match value.kind() {
            Kind::String(string) => line.extend(string.code_units()),
            _ => line.extend(inspect_units(value, DEFAULT_DEPTH)),
        }
        separate = true;
    }
    line.push(u16::from(b'\n'));
    String::from_utf16_lossy(&line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn assert_prints(number: f64, expected: &str) {
        assert_eq!(number_to_string(number), expected, "{number:?}");
    }

    #[test]
    fn integers_print_without_a_fraction() {
        assert_prints(0.0, "0");
        assert_prints(3.0, "3");
        assert_prints(-42.0, "-42");
        assert_prints(2_147_483_648.0, "2147483648");
        assert_prints(9_007_199_254_740_993.0, "9007199254740992");
        assert_prints(1e20, "100000000000000000000");
        assert_prints(123_456_789_012_345_680_000.0, "123456789012345680000");
    }

    #[test]
    fn large_numbers_switch_to_exponent_notation_at_1e21() {
        assert_prints(1e21, "1e+21");
        assert_prints(1.5e21, "1.5e+21");
        assert_prints(-1e21, "-1e+21");
        assert_prints(f64::MAX, "1.7976931348623157e+308");
    }

    #[test]
    fn fractions_print_the_shortest_round_trip_digits() {
        assert_prints(0.5, "0.5");
        assert_prints(-1.5, "-1.5");
        assert_prints(0.1 + 0.2, "0.30000000000000004");
        assert_prints(1.0 / 3.0, "0.3333333333333333");
        assert_prints(123.456, "123.456");
        assert_prints(0.000001, "0.000001");
        assert_prints(0.000_001_5, "0.0000015");
    }

    #[test]
    fn small_numbers_switch_to_exponent_notation_below_1e_minus_6() {
        assert_prints(1e-7, "1e-7");
        assert_prints(1.5e-7, "1.5e-7");
        assert_prints(-1.25e-10, "-1.25e-10");
        assert_prints(5e-324, "5e-324");
    }

    #[test]
    fn special_values_print_their_names() {
        assert_prints(f64::NAN, "NaN");
        assert_prints(f64::INFINITY, "Infinity");
        assert_prints(f64::NEG_INFINITY, "-Infinity");
        assert_prints(-0.0, "0");
    }

    #[test]
    fn console_log_prints_negative_zero_with_its_sign() {
        assert_eq!(inspect(Value::from_f64(-0.0)), "-0");
        assert_eq!(inspect(Value::from_f64(0.0)), "0");
        assert_eq!(inspect(Value::from_i32(0)), "0");
    }

    #[test]
    fn console_log_prints_every_value_kind() {
        assert_eq!(inspect(Value::UNDEFINED), "undefined");
        assert_eq!(inspect(Value::NULL), "null");
        assert_eq!(inspect(Value::TRUE), "true");
        assert_eq!(inspect(Value::FALSE), "false");
        assert_eq!(inspect(Value::from_i32(-7)), "-7");
        assert_eq!(inspect(Value::from_f64(2.5)), "2.5");
        assert_eq!(inspect(Value::from_f64(f64::NAN)), "NaN");
    }

    #[test]
    fn console_log_separates_arguments_with_a_space() {
        assert_eq!(console_log_line(&[]), "\n");
        assert_eq!(
            console_log_line(&[Value::from_i32(1), Value::NULL, Value::TRUE]),
            "1 null true\n"
        );
    }

    fn string(text: &str) -> Value {
        Value::from_string(JsString::new(text))
    }

    fn utf16(units: &[u16]) -> Value {
        Value::from_string(JsString::from_utf16(units))
    }

    #[test]
    fn console_log_prints_strings_without_quotes_in_any_position() {
        assert_eq!(console_log_line(&[string("a b")]), "a b\n");
        assert_eq!(
            console_log_line(&[Value::from_i32(1), string("%s"), Value::from_i32(2)]),
            "1 %s 2\n"
        );
        assert_eq!(
            console_log_line(&[string("\u{e9}"), string("\u{1F600}"), string("\u{100}")]),
            "\u{e9} \u{1F600} \u{100}\n"
        );
    }

    #[test]
    fn console_log_prints_lone_surrogates_as_replacement_characters() {
        assert_eq!(console_log_line(&[utf16(&[0xD800])]), "\u{FFFD}\n");
    }

    #[test]
    fn console_log_joins_surrogate_halves_from_a_format_string_and_its_argument() {
        assert_eq!(
            console_log_line(&[utf16(&[0xD83D, 0x25, 0x73]), utf16(&[0xDE00])]),
            "\u{1F600}\n"
        );
        assert_eq!(
            console_log_line(&[utf16(&[0x25, 0x73, 0xD83D]), utf16(&[0xD83D])]),
            "\u{FFFD}\u{FFFD}\n"
        );
    }

    #[test]
    fn a_single_format_string_prints_as_it_is() {
        assert_eq!(console_log_line(&[string("%%")]), "%%\n");
        assert_eq!(console_log_line(&[string("%s")]), "%s\n");
    }

    #[test]
    fn format_specifiers_follow_node() {
        assert_eq!(
            console_log_line(&[string("%%"), Value::from_i32(1)]),
            "% 1\n"
        );
        assert_eq!(
            console_log_line(&[
                string("%s|%d|%i|%f|%j|%o|%O|%c|x"),
                string("a"),
                string("12.5"),
                string("12.5"),
                string("1.5x"),
                string("s"),
                string("s"),
                string("s"),
                string("css"),
            ]),
            "a|12.5|12|1.5|\"s\"|'s'|'s'||x\n"
        );
        assert_eq!(
            console_log_line(&[string("%d"), Value::from_f64(-0.0), string("%s")]),
            "-0 %s\n"
        );
        assert_eq!(
            console_log_line(&[string("%s"), Value::from_f64(-0.0)]),
            "-0\n"
        );
        assert_eq!(
            console_log_line(&[string("%x"), Value::from_i32(1)]),
            "%x 1\n"
        );
        assert_eq!(
            console_log_line(&[string("a%"), Value::from_i32(1)]),
            "a% 1\n"
        );
        assert_eq!(
            console_log_line(&[string("%d %d"), Value::from_i32(1)]),
            "1 %d\n"
        );
        assert_eq!(
            console_log_line(&[
                string("%s %s %s %s"),
                Value::NULL,
                Value::UNDEFINED,
                Value::TRUE,
                Value::from_f64(1.5)
            ]),
            "null undefined true 1.5\n"
        );
        assert_eq!(
            console_log_line(&[
                string("%j %j %j"),
                Value::from_f64(f64::NAN),
                Value::from_f64(-0.0),
                Value::UNDEFINED
            ]),
            "null 0 undefined\n"
        );
        assert_eq!(
            console_log_line(&[
                string("%i|%f|%d"),
                string("  0x1F"),
                string("  -1.5e3xyz"),
                string(" 12 ")
            ]),
            "31|-1500|12\n"
        );
    }

    #[test]
    fn inspect_quotes_strings_like_node() {
        assert_eq!(inspect(string("s")), "'s'");
        assert_eq!(inspect(string("it's")), "\"it's\"");
        assert_eq!(inspect(string("a\"b'c")), "`a\"b'c`");
        assert_eq!(inspect(string("it's \"q\" `b`")), "'it\\'s \"q\" `b`'");
        assert_eq!(inspect(string("it's \"q\" ${b}")), "'it\\'s \"q\" ${b}'");
        assert_eq!(
            inspect(utf16(&[
                0x61, 0x0A, 0x09, 0x01, 0x7F, 0x85, 0xD800, 0x62, 0x5C, 0xD83D, 0xDE00
            ])),
            "'a\\n\\t\\x01\\x7F\\x85\\ud800b\\\\\u{1F600}'"
        );
    }

    #[test]
    fn json_quotes_strings_like_json_stringify() {
        assert_eq!(
            console_log_line(&[
                string("%j"),
                utf16(&[0x61, 0x01, 0x22, 0x5C, 0xD800, 0x2028])
            ]),
            "\"a\\u0001\\\"\\\\\\ud800\u{2028}\"\n"
        );
    }

    unsafe extern "C" fn no_code(_: Value, _: Value, _: *const Value, _: usize) -> Value {
        Value::UNDEFINED
    }

    fn function(name: &str, source: &str) -> Value {
        crate::function::Function::new(no_code, JsString::new(name), 0, JsString::new(source))
            .as_value()
    }

    #[test]
    fn functions_print_like_node() {
        let named = function("f\u{e9}", "function f\u{e9}() {}");
        let anonymous = function("", "() => 1");

        assert_eq!(inspect(named), "[Function: f\u{e9}]");
        assert_eq!(inspect(anonymous), "[Function (anonymous)]");
        assert_eq!(
            console_log_line(&[named, anonymous]),
            "[Function: f\u{e9}] [Function (anonymous)]\n"
        );
        assert_eq!(
            console_log_line(&[string("%s|%j|%d"), anonymous, anonymous, anonymous]),
            "() => 1|undefined|NaN\n"
        );
    }

    #[test]
    fn object_specifiers_print_a_function_without_its_properties() {
        let anonymous = function("", "() => 1");

        assert_eq!(
            console_log_line(&[string("%o %O"), anonymous, anonymous]),
            "[Function (anonymous)] [Function (anonymous)]\n"
        );
    }

    fn object(entries: &[(&str, Value)]) -> Value {
        let object = crate::object::Object::new().header();
        for &(key, value) in entries {
            object.define(PropertyKey::new(JsString::new(key)), value);
        }
        object.as_value()
    }

    fn set(target: Value, key: &str, value: Value) {
        crate::ops::set_property(target, string(key), value).unwrap();
    }

    #[test]
    fn an_object_prints_its_properties_on_one_line() {
        let inner = object(&[("b", string("x")), ("c", Value::from_f64(-0.0))]);
        let outer = object(&[("1", Value::TRUE), ("a", inner), ("e", object(&[]))]);

        assert_eq!(inspect(object(&[])), "{}");
        assert_eq!(inspect(outer), "{ '1': true, a: { b: 'x', c: -0 }, e: {} }");
    }

    #[test]
    fn keys_print_bare_only_when_they_are_simple_identifiers() {
        let value = object(&[
            ("_x9", Value::NULL),
            ("$y", Value::NULL),
            ("a-b", Value::NULL),
            ("\u{e9}", Value::NULL),
            ("it's", Value::NULL),
            ("", Value::NULL),
            ("__proto__", Value::NULL),
        ]);

        assert_eq!(
            inspect(value),
            "{\n  _x9: null,\n  '$y': null,\n  'a-b': null,\n  '\u{e9}': null,\n  \"it's\": null,\n  '': null,\n  \
             ['__proto__']: null\n}"
        );
    }

    #[test]
    fn objects_deeper_than_two_levels_print_as_their_kind() {
        let deep = object(&[("d", Value::from_i32(1))]);
        let value = object(&[(
            "a",
            object(&[("b", object(&[("c", deep), ("e", object(&[]))]))]),
        )]);

        assert_eq!(inspect(value), "{ a: { b: { c: [Object], e: {} } } }");
    }

    #[test]
    fn an_object_that_does_not_fit_breaks_into_one_entry_per_line() {
        let fits = object(&[
            ("aaaaaaaaaaaaaaaaaaaa", Value::from_i32(1)),
            ("bbbbbbbbbbbbbbbbbbbb", Value::from_i32(2)),
            ("cccccccccccccc", Value::from_i32(3)),
        ]);
        let too_long = object(&[
            ("aaaaaaaaaaaaaaaaaaaa", Value::from_i32(1)),
            ("bbbbbbbbbbbbbbbbbbbb", Value::from_i32(2)),
            ("ccccccccccccccc", Value::from_i32(3)),
        ]);

        assert_eq!(
            inspect(fits),
            "{ aaaaaaaaaaaaaaaaaaaa: 1, bbbbbbbbbbbbbbbbbbbb: 2, cccccccccccccc: 3 }"
        );
        assert_eq!(
            inspect(too_long),
            "{\n  aaaaaaaaaaaaaaaaaaaa: 1,\n  bbbbbbbbbbbbbbbbbbbb: 2,\n  ccccccccccccccc: 3\n}"
        );
        assert_eq!(
            inspect(object(&[("a", too_long)])),
            "{\n  a: {\n    aaaaaaaaaaaaaaaaaaaa: 1,\n    bbbbbbbbbbbbbbbbbbbb: 2,\n    ccccccccccccccc: 3\n  }\n}"
        );
    }

    #[test]
    fn a_long_string_with_line_breaks_prints_one_part_per_line() {
        let text = format!("{}\n{}\nc", "a".repeat(40), "b".repeat(40));
        let value = object(&[("s", string(&text))]);

        assert_eq!(
            inspect(value),
            format!(
                "{{\n  s: '{}\\n' +\n    '{}\\n' +\n    'c'\n}}",
                "a".repeat(40),
                "b".repeat(40)
            )
        );
    }

    #[test]
    fn an_object_inside_itself_prints_as_a_numbered_reference() {
        let first = object(&[("x", Value::from_i32(1))]);
        set(first, "self", first);
        let second = object(&[]);
        let third = object(&[("a", second)]);
        set(second, "b", third);

        assert_eq!(inspect(first), "<ref *1> { x: 1, self: [Circular *1] }");
        assert_eq!(inspect(third), "<ref *1> { a: { b: [Circular *1] } }");
    }

    #[test]
    fn the_prototype_decides_the_prefix() {
        let null_prototype = crate::object::Object::with_prototype(None).header();
        let inherited = object(&[("a", Value::from_i32(1))]);
        let child = object(&[("b", Value::from_i32(2))]);
        set(child, "__proto__", inherited);
        let orphan = object(&[]);
        set(orphan, "__proto__", null_prototype.as_value());

        assert_eq!(
            inspect(null_prototype.as_value()),
            "[Object: null prototype] {}"
        );
        null_prototype.define(PropertyKey::new(JsString::new("b")), Value::from_i32(2));
        assert_eq!(
            inspect(null_prototype.as_value()),
            "[Object: null prototype] { b: 2 }"
        );
        assert_eq!(inspect(child), "{ b: 2 }");
        assert_eq!(
            inspect(object_prototype().as_value()),
            "[Object: null prototype] {}"
        );
        assert_eq!(
            inspect(object(&[
                ("o", null_prototype.as_value()),
                (
                    "d",
                    object(&[("e", object(&[("f", null_prototype.as_value())]))])
                )
            ])),
            "{\n  o: [Object: null prototype] { b: 2 },\n  d: { e: { f: [Object: null prototype] } }\n}"
        );
        assert_eq!(inspect(orphan), "Object <[Object: null prototype]> {}");
        let empty_null = crate::object::Object::with_prototype(None).header();
        let orphan = object(&[]);
        set(orphan, "__proto__", empty_null.as_value());
        assert_eq!(inspect(orphan), "Object <[Object: null prototype] {}> {}");
    }

    #[test]
    fn a_function_with_properties_lists_them_after_its_name() {
        let named = function("f", "function f() {}");
        set(named, "x", Value::from_i32(1));

        assert_eq!(inspect(named), "[Function: f] { x: 1 }");
        assert_eq!(
            inspect(object(&[("f", named)])),
            "{ f: [Function: f] { x: 1 } }"
        );
        let prototype_is_function = object(&[]);
        set(prototype_is_function, "__proto__", named);
        assert_eq!(inspect(prototype_is_function), "Function {}");
    }

    #[test]
    fn an_error_prints_as_node_prints_an_error_without_a_stack() {
        let error = crate::error::JsError::TypeError("boom".to_owned()).into_value();
        let empty = crate::error::new_error(crate::error::ErrorKind::Error, JsString::new(""));

        assert_eq!(inspect(error), "[TypeError: boom]");
        assert_eq!(inspect(empty), "[Error]");
        assert_eq!(console_log_line(&[error]), "[TypeError: boom]\n");
        set(error, "code", Value::from_i32(1));
        assert_eq!(inspect(error), "[TypeError: boom] { code: 1 }");
        assert_eq!(inspect(object(&[("e", empty)])), "{ e: [Error] }");
    }

    #[test]
    fn a_function_shows_a_prototype_other_than_function_prototype() {
        let orphan = function("g", "function g() {}");
        set(orphan, "__proto__", Value::NULL);
        let anonymous = function("", "() => 1");
        set(anonymous, "__proto__", object(&[]));

        assert_eq!(inspect(orphan), "[Function (null prototype): g]");
        assert_eq!(inspect(anonymous), "[Function (anonymous)] Object");
    }

    fn constructor(name: &str) -> &'static Function {
        Function::closure(
            no_code,
            JsString::new(name),
            0,
            JsString::new(""),
            Vec::new(),
            true,
        )
    }

    #[test]
    fn an_instance_shows_the_name_of_its_constructor() {
        let point = constructor("Point");
        let instance = point.construct(&[]);
        set(instance, "x", Value::from_i32(1));
        let prototype = crate::ops::get_property(point.as_value(), string("prototype")).unwrap();
        let anonymous = constructor("").construct(&[]);
        let replaced = constructor("K");
        let replaced_instance = replaced.construct(&[]);
        let replaced_prototype =
            crate::ops::get_property(replaced.as_value(), string("prototype")).unwrap();
        set(replaced_prototype, "constructor", Value::from_i32(5));

        assert_eq!(inspect(instance), "Point { x: 1 }");
        assert_eq!(inspect(point.construct(&[])), "Point {}");
        assert_eq!(inspect(prototype), "{}");
        assert_eq!(inspect(anonymous), "{}");
        assert_eq!(inspect(replaced_instance), "{}");
        assert_eq!(class_name(instance.as_object().unwrap()).unwrap(), "Point");
    }

    #[test]
    fn format_specifiers_print_objects_like_node() {
        let value = object(&[
            ("a", Value::from_i32(1)),
            ("b", object(&[("c", string("x\""))])),
            ("u", Value::UNDEFINED),
            ("f", function("f", "function f() {}")),
        ]);
        let circular = object(&[]);
        set(circular, "self", circular);

        assert_eq!(
            console_log_line(&[string("%s|%j|%O|%d"), value, value, value, value]),
            "{ a: 1, b: [Object], u: undefined, f: [Function: f] }|{\"a\":1,\"b\":{\"c\":\"x\\\"\"}}|\
             { a: 1, b: { c: 'x\"' }, u: undefined, f: [Function: f] }|NaN\n"
        );
        assert_eq!(console_log_line(&[string("%j"), circular]), "[Circular]\n");
        let deep = object(&[(
            "a",
            object(&[("b", object(&[("c", object(&[("d", object(&[]))]))]))]),
        )]);
        assert_eq!(
            console_log_line(&[string("%o"), deep]),
            "{\n  a: { b: { c: { d: {} } } }\n}\n"
        );
    }

    fn array(values: &[Value]) -> Value {
        Array::from_values(values).as_value()
    }

    fn numbers(count: i32) -> Value {
        array(&(0..count).map(Value::from_i32).collect::<Vec<_>>())
    }

    #[test]
    fn an_array_prints_its_elements_holes_and_named_properties() {
        let named = array(&[Value::from_i32(1)]);
        set(named, "x", Value::TRUE);
        let sparse = array(&[]);
        set(sparse, "3", string("d"));

        assert_eq!(inspect(array(&[])), "[]");
        assert_eq!(
            inspect(array(&[Value::from_i32(1), string("a"), Value::NULL])),
            "[ 1, 'a', null ]"
        );
        assert_eq!(
            inspect(array(&[
                Value::HOLE,
                Value::from_i32(1),
                Value::HOLE,
                Value::HOLE
            ])),
            "[ <1 empty item>, 1, <2 empty items> ]"
        );
        assert_eq!(inspect(sparse), "[ <3 empty items>, 'd' ]");
        assert_eq!(inspect(named), "[ 1, x: true ]");
    }

    #[test]
    fn arrays_deeper_than_two_levels_print_as_their_kind() {
        let deep = array(&[array(&[array(&[array(&[Value::from_i32(1)])])])]);

        assert_eq!(inspect(deep), "[ [ [ [Array] ] ] ]");
    }

    #[test]
    fn an_array_inside_itself_prints_as_a_numbered_reference() {
        let value = array(&[Value::from_i32(1)]);
        set(value, "1", value);

        assert_eq!(inspect(value), "<ref *1> [ 1, [Circular *1] ]");
    }

    #[test]
    fn more_than_six_short_entries_are_grouped_into_columns() {
        assert_eq!(inspect(numbers(6)), "[ 0, 1, 2, 3, 4, 5 ]");
        assert_eq!(inspect(numbers(7)), "[\n  0, 1, 2, 3,\n  4, 5, 6\n]");
        let words = array(&[
            string("a"),
            string("bb"),
            string("c"),
            string("d"),
            string("e"),
            string("f"),
            string("g"),
        ]);
        assert_eq!(
            inspect(words),
            "[\n  'a', 'bb', 'c',\n  'd', 'e',  'f',\n  'g'\n]"
        );
    }

    #[test]
    fn at_most_one_hundred_elements_are_printed() {
        let text = inspect(numbers(101));

        assert!(
            text.ends_with("  96, 97, 98, 99,\n  ... 1 more item\n]"),
            "{text}"
        );
    }

    #[test]
    fn the_prototype_of_an_array_decides_its_prefix() {
        let orphan = array(&[Value::from_i32(1)]);
        set(orphan, "__proto__", Value::NULL);

        assert_eq!(inspect(orphan), "[Array(1): null prototype] [ 1 ]");
        assert_eq!(inspect(array_prototype().as_value()), "Object(0) []");
    }

    #[test]
    fn format_specifiers_print_arrays_like_node() {
        let value = array(&[
            Value::from_i32(1),
            Value::UNDEFINED,
            Value::HOLE,
            array(&[Value::from_i32(2)]),
        ]);

        assert_eq!(
            console_log_line(&[string("%j|%o|%s"), value, value, value]),
            "[1,null,null,[2]]|[ 1, undefined, <1 empty item>, [ 2, [length]: 1 ], [length]: 4 ]|\
             [ 1, undefined, <1 empty item>, [Array] ]\n"
        );
    }
}
