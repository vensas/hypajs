//! Arrays. An array is a heap object whose index keys and `length` live outside its property dictionary: elements
//! up to a short gap past the end are a dense vector, in which [`Value::HOLE`] marks a missing element, and elements
//! further out are a sparse ordered map, so that `a[4294967294] = 1` allocates one entry. Every element is a boxed
//! value; specialised element kinds come with the collector.
//!
//! `Array.prototype` is an array as well. It holds the built-in `push` and `pop`.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use crate::convert::{to_number, to_string};
use crate::error::JsError;
use crate::exception::{raise_error, report_uncaught};
use crate::function::{Code, Function};
use crate::object::{Object, ObjectData, ObjectHeader, ObjectKind, PropertyKey, object_prototype};
use crate::print::number_to_string;
use crate::string::{JsString, MAX_LENGTH};
use crate::value::{Kind, Value};

/// How far past the end of the dense elements a write may land and still extend them with holes.
const MAX_GAP: usize = 1024;
/// The largest array length, 2^32 - 1.
const MAX_ARRAY_LENGTH: u32 = u32::MAX;
/// 2^53 - 1, the largest length of an array-like object.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

#[derive(Debug, Default)]
struct Elements {
    dense: Vec<Value>,
    /// Elements at indices from `dense.len()` on.
    sparse: BTreeMap<u32, Value>,
    length: u32,
}

impl Elements {
    fn get(&self, index: u32) -> Option<Value> {
        match self.dense.get(index as usize) {
            Some(&value) => (value != Value::HOLE).then_some(value),
            None => self.sparse.get(&index).copied(),
        }
    }

    fn set(&mut self, index: u32, value: Value) {
        let position = index as usize;
        let dense = self.dense.len();
        if position < dense {
            self.dense[position] = value;
        } else if position <= dense + MAX_GAP {
            self.dense.resize(position, Value::HOLE);
            self.dense.push(value);
            let moved: Vec<u32> = self.sparse.range(..=index).map(|(&key, _)| key).collect();
            for key in moved {
                if let Some(value) = self.sparse.remove(&key)
                    && key != index
                {
                    self.dense[key as usize] = value;
                }
            }
            while let Some(entry) = self.sparse.first_entry()
                && *entry.key() as usize == self.dense.len()
            {
                self.dense.push(entry.remove());
            }
        } else {
            self.sparse.insert(index, value);
        }
        if index >= self.length {
            self.length = index + 1;
        }
    }

    fn delete(&mut self, index: u32) {
        match self.dense.get_mut(index as usize) {
            Some(value) => *value = Value::HOLE,
            None => {
                self.sparse.remove(&index);
            }
        }
    }

    fn truncate(&mut self, length: u32) {
        if length < self.length {
            self.dense.truncate(length as usize);
            self.sparse.split_off(&length);
        }
        self.length = length;
    }

    fn present(&self) -> Vec<(u32, Value)> {
        self.dense
            .iter()
            .enumerate()
            .filter(|&(_, &value)| value != Value::HOLE)
            .map(|(index, &value)| (index as u32, value))
            .chain(self.sparse.iter().map(|(&index, &value)| (index, value)))
            .collect()
    }
}

#[derive(Debug)]
#[repr(C)]
pub struct Array {
    header: ObjectHeader,
    data: ObjectData,
    elements: RefCell<Elements>,
}

impl Array {
    /// Allocates an empty array whose prototype is `Array.prototype`. It is never freed.
    pub fn new() -> &'static Array {
        Array::with_prototype(Some(array_prototype()))
    }

    fn with_prototype(prototype: Option<&'static ObjectHeader>) -> &'static Array {
        Box::leak(Box::new(Array {
            header: ObjectHeader::new(ObjectKind::Array),
            data: ObjectData::new(prototype),
            elements: RefCell::new(Elements::default()),
        }))
    }

    /// Allocates the array of an array literal: one element per value, where [`Value::HOLE`] leaves a hole.
    pub fn from_values(values: &[Value]) -> &'static Array {
        let array = Array::new();
        {
            let mut elements = array.elements.borrow_mut();
            elements.dense = values.to_vec();
            elements.length =
                u32::try_from(values.len()).expect("an array literal has fewer than 2^32 elements");
        }
        array
    }

    pub fn header(&'static self) -> &'static ObjectHeader {
        &self.header
    }

    pub fn as_value(&'static self) -> Value {
        self.header.as_value()
    }

    pub(crate) fn data(&'static self) -> &'static ObjectData {
        &self.data
    }

    pub fn length(&self) -> u32 {
        self.elements.borrow().length
    }

    pub fn length_value(&self) -> Value {
        number_value(f64::from(self.length()))
    }

    /// The own element at `index`, `None` for a hole or an index at or past the end.
    pub fn element(&self, index: u32) -> Option<Value> {
        self.elements.borrow().get(index)
    }

    /// Writes the element; a write at or past the end makes the array `index + 1` long.
    pub fn set_element(&self, index: u32, value: Value) {
        debug_assert!(index < MAX_ARRAY_LENGTH, "array indices end at 2^32 - 2");
        self.elements.borrow_mut().set(index, value);
    }

    /// Leaves a hole at `index`; the length stays.
    pub fn delete_element(&self, index: u32) {
        self.elements.borrow_mut().delete(index);
    }

    /// The elements that exist, ascending by index.
    pub fn elements(&self) -> Vec<(u32, Value)> {
        self.elements.borrow().present()
    }

    /// `array.length = value`: a shorter length removes the elements from it on, a longer one adds holes. A value
    /// that is no integer from 0 to 2^32 - 1 throws a RangeError.
    pub fn set_length(&self, value: Value) -> Result<(), JsError> {
        let number = to_number(value);
        let length = to_uint32(number);
        if f64::from(length) != number {
            return Err(JsError::RangeError("Invalid array length".to_owned()));
        }
        self.elements.borrow_mut().truncate(length);
        Ok(())
    }

    fn push(&self, value: Value) {
        let length = self.length();
        self.set_element(length, value);
    }
}

thread_local! {
    static ARRAY_PROTOTYPE: &'static ObjectHeader = {
        let prototype = Array::with_prototype(Some(object_prototype())).header();
        for (name, code, length) in [("push", push as Code, 1), ("pop", pop as Code, 0)] {
            let function = Function::native(code, name, length);
            prototype.define_hidden(PropertyKey::new(JsString::new(name)), function.as_value());
        }
        prototype
    };
}

/// `Array.prototype`, the prototype of every array. It is an empty array with the methods `push` and `pop`.
pub fn array_prototype() -> &'static ObjectHeader {
    ARRAY_PROTOTYPE.with(|prototype| *prototype)
}

/// A number as a value: an int32 where it is one.
fn number_value(number: f64) -> Value {
    if number.fract() == 0.0 && number >= 0.0 && number <= f64::from(i32::MAX) {
        Value::from_i32(number as i32)
    } else {
        Value::from_f64(number)
    }
}

/// ECMAScript ToUint32 of a number.
fn to_uint32(number: f64) -> u32 {
    if !number.is_finite() {
        return 0;
    }
    number.trunc().rem_euclid(4_294_967_296.0) as u32
}

/// ECMAScript ToLength: an integer from 0 to 2^53 - 1.
pub(crate) fn to_length(value: Value) -> f64 {
    let number = to_number(value);
    if number.is_nan() || number <= 0.0 {
        0.0
    } else {
        number.trunc().min(MAX_SAFE_INTEGER)
    }
}

/// ECMAScript ToObject for `this` of a built-in method. A number, boolean or string becomes a new ordinary object,
/// which the method changes and then drops: there are no wrapper objects yet.
fn this_object(this: Value) -> Result<&'static ObjectHeader, JsError> {
    match this.kind() {
        Kind::Undefined | Kind::Null => Err(JsError::TypeError(
            "Cannot convert undefined or null to object".to_owned(),
        )),
        _ => Ok(this.as_object().unwrap_or_else(|| Object::new().header())),
    }
}

fn key(text: &str) -> PropertyKey {
    PropertyKey::new(JsString::new(text))
}

fn index_key(index: f64) -> PropertyKey {
    PropertyKey::from_value(number_value(index))
}

/// # Safety
///
/// `arguments` points to `count` initialised values, or `count` is 0.
unsafe fn arguments<'a>(arguments: *const Value, count: usize) -> &'a [Value] {
    if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(arguments, count) }
    }
}

unsafe extern "C" fn push(_: Value, this: Value, values: *const Value, count: usize) -> Value {
    let items = unsafe { arguments(values, count) };
    array_push(this, items).unwrap_or_else(raise_error)
}

unsafe extern "C" fn pop(_: Value, this: Value, _: *const Value, _: usize) -> Value {
    array_pop(this).unwrap_or_else(raise_error)
}

/// `Array.prototype.push`: appends the items and returns the new length.
fn array_push(this: Value, items: &[Value]) -> Result<Value, JsError> {
    let object = this_object(this)?;
    if let Some(array) = object.as_array()
        && u64::from(array.length()) + (items.len() as u64) < u64::from(MAX_ARRAY_LENGTH)
    {
        for &item in items {
            array.push(item);
        }
        return Ok(array.length_value());
    }
    let mut length = to_length(object.get(key("length"), object.as_value()));
    if length + items.len() as f64 > MAX_SAFE_INTEGER {
        return Err(JsError::TypeError(format!(
            "Pushing {} elements on an array-like of length {} is disallowed, as the total surpasses 2**53-1",
            items.len(),
            number_to_string(length)
        )));
    }
    for &item in items {
        object.set(index_key(length), item)?;
        length += 1.0;
    }
    let length = number_value(length);
    object.set(key("length"), length)?;
    Ok(length)
}

/// `Array.prototype.pop`: removes the last element and returns it, `undefined` for an empty array.
fn array_pop(this: Value) -> Result<Value, JsError> {
    let object = this_object(this)?;
    if let Some(array) = object.as_array() {
        let Some(index) = array.length().checked_sub(1) else {
            return Ok(Value::UNDEFINED);
        };
        let value = array
            .element(index)
            .unwrap_or_else(|| object.get(PropertyKey::from_index(index), object.as_value()));
        array.elements.borrow_mut().truncate(index);
        return Ok(value);
    }
    let length = to_length(object.get(key("length"), object.as_value()));
    if length == 0.0 {
        object.set(key("length"), Value::from_i32(0))?;
        return Ok(Value::UNDEFINED);
    }
    let index = index_key(length - 1.0);
    let value = object.get(index, object.as_value());
    if !object.delete(index) {
        return Err(JsError::TypeError(format!(
            "Cannot delete property '{}' of {}",
            index.string().to_string_lossy(),
            to_string(object.as_value()).to_string_lossy()
        )));
    }
    object.set(key("length"), number_value(length - 1.0))?;
    Ok(value)
}

thread_local! {
    /// The arrays whose join is running, to cut cycles as V8 does.
    static JOINING: RefCell<Vec<*const Array>> = const { RefCell::new(Vec::new()) };
}

/// `Array.prototype.join` with `,`, which ToString of an array returns: `undefined`, `null` and holes become empty
/// strings, and an array met again inside itself joins to the empty string. A result beyond the maximum string
/// length is an uncaught RangeError even inside `try`: ToString can't throw yet.
pub(crate) fn join(array: &'static Array) -> JsString {
    let pointer: *const Array = array;
    if JOINING.with_borrow(|joining| joining.contains(&pointer)) {
        return JsString::from_latin1(&[]);
    }
    let length = array.length() as usize;
    let too_long =
        || report_uncaught(JsError::RangeError("Invalid string length".to_owned()).into_value());
    if length > MAX_LENGTH + 1 {
        too_long();
    }
    JOINING.with_borrow_mut(|joining| joining.push(pointer));
    let mut units: Vec<u16> = Vec::new();
    for index in 0..length as u32 {
        if index > 0 {
            units.push(u16::from(b','));
        }
        let value = array.element(index).unwrap_or_else(|| {
            array
                .header()
                .get(PropertyKey::from_index(index), array.as_value())
        });
        if !matches!(value.kind(), Kind::Undefined | Kind::Null) {
            units.extend(to_string(value).code_units());
        }
        if units.len() > MAX_LENGTH {
            JOINING.with_borrow_mut(Vec::clear);
            too_long();
        }
    }
    JOINING.with_borrow_mut(|joining| joining.pop());
    JsString::from_utf16(&units)
}

/// The iterator of a `for`-`of` loop: over the elements of an array-like object, reading its `length` at every
/// step as `Array.prototype.values` does, or over the code points of a string. A `for`-`in` loop iterates an array
/// of the keys it visits, skipping each key its object no longer has.
#[derive(Debug)]
#[repr(C)]
pub struct ArrayIterator {
    header: ObjectHeader,
    data: ObjectData,
    target: Value,
    next: Cell<f64>,
    current: Cell<Value>,
    /// For `for`-`in`, the object whose keys `target` lists: a key it no longer has is skipped.
    keys_of: Option<&'static ObjectHeader>,
}

impl ArrayIterator {
    /// An iterator over `value`, or `None` when it is not iterable: only strings and objects whose prototype chain
    /// reaches `Array.prototype` are.
    pub fn new(value: Value) -> Option<&'static ArrayIterator> {
        let iterable = match value.kind() {
            Kind::String(_) => true,
            Kind::HeapPointer(_) => {
                let mut current = value.as_object();
                let prototype = array_prototype();
                loop {
                    match current {
                        None => break false,
                        Some(object) if object.as_array().is_some() => break true,
                        Some(object) if std::ptr::eq(object, prototype) => break true,
                        Some(object) => current = object.prototype(),
                    }
                }
            }
            _ => false,
        };
        iterable.then(|| ArrayIterator::leak(value, None))
    }

    /// The iterator of a `for`-`in` loop over the keys of `value` as strings. A string has its indices as keys;
    /// `undefined`, `null`, numbers and booleans have none.
    pub fn for_in(value: Value) -> &'static ArrayIterator {
        let (keys, keys_of): (Vec<Value>, _) = match value.kind() {
            Kind::String(string) => (
                (0..string.len())
                    .map(|index| Value::from_string(JsString::new(&index.to_string())))
                    .collect(),
                None,
            ),
            _ => match value.as_object() {
                Some(object) => (
                    object
                        .for_in_keys()
                        .into_iter()
                        .map(|key| Value::from_string(key.string()))
                        .collect(),
                    Some(object),
                ),
                None => (Vec::new(), None),
            },
        };
        ArrayIterator::leak(Array::from_values(&keys).as_value(), keys_of)
    }

    fn leak(target: Value, keys_of: Option<&'static ObjectHeader>) -> &'static ArrayIterator {
        Box::leak(Box::new(ArrayIterator {
            header: ObjectHeader::new(ObjectKind::Iterator),
            data: ObjectData::new(None),
            target,
            next: Cell::new(0.0),
            current: Cell::new(Value::UNDEFINED),
            keys_of,
        }))
    }

    pub fn as_value(&'static self) -> Value {
        self.header.as_value()
    }

    pub(crate) fn data(&'static self) -> &'static ObjectData {
        &self.data
    }

    /// Moves to the next element and returns whether there is one; [`ArrayIterator::value`] reads it.
    pub fn step(&self) -> bool {
        loop {
            if !self.step_target() {
                return false;
            }
            let present = self
                .keys_of
                .is_none_or(|object| object.has(PropertyKey::from_value(self.current.get())));
            if present {
                return true;
            }
        }
    }

    fn step_target(&self) -> bool {
        let index = self.next.get();
        let value = match self.target.kind() {
            Kind::String(string) => {
                let position = index as usize;
                let Some(first) = string.code_unit(position) else {
                    return false;
                };
                let second = string.code_unit(position + 1);
                let units = match second {
                    Some(second)
                        if (0xD800..0xDC00).contains(&first)
                            && (0xDC00..0xE000).contains(&second) =>
                    {
                        vec![first, second]
                    }
                    _ => vec![first],
                };
                self.next.set(index + units.len() as f64);
                Value::from_string(JsString::from_utf16(&units))
            }
            _ => {
                let Some(object) = self.target.as_object() else {
                    return false;
                };
                let length = match object.as_array() {
                    Some(array) => f64::from(array.length()),
                    None => to_length(object.get(key("length"), self.target)),
                };
                if index >= length {
                    return false;
                }
                self.next.set(index + 1.0);
                let element = object
                    .as_array()
                    .and_then(|array| array.element(index as u32));
                element.unwrap_or_else(|| object.get(index_key(index), self.target))
            }
        };
        self.current.set(value);
        true
    }

    /// The element the last successful [`ArrayIterator::step`] moved to.
    pub fn value(&self) -> Value {
        self.current.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int(value: i32) -> Value {
        Value::from_i32(value)
    }

    fn string(text: &str) -> Value {
        Value::from_string(JsString::new(text))
    }

    fn get(array: &'static Array, key_text: &str) -> Value {
        array.header().get(key(key_text), array.as_value())
    }

    fn listed(array: &'static Array) -> Vec<(u32, Value)> {
        array.elements()
    }

    #[test]
    fn an_array_literal_keeps_its_holes_and_its_length() {
        let array = Array::from_values(&[int(1), Value::HOLE, int(3), Value::HOLE]);

        assert_eq!(array.length(), 4);
        assert_eq!(listed(array), [(0, int(1)), (2, int(3))]);
        assert_eq!(get(array, "1"), Value::UNDEFINED);
        assert!(!array.header().has(key("1")));
        assert!(array.header().has(key("2")));
        assert!(array.header().has(key("length")));
        assert_eq!(get(array, "length"), int(4));
    }

    #[test]
    fn a_write_past_the_end_grows_the_array() {
        let array = Array::new();
        array.header().set(key("3"), int(7)).unwrap();

        assert_eq!(array.length(), 4);
        assert_eq!(listed(array), [(3, int(7))]);
        assert_eq!(get(array, "3"), int(7));
    }

    #[test]
    fn a_write_far_past_the_end_is_stored_sparsely_and_moves_in_when_the_gap_closes() {
        let array = Array::new();
        array.set_element(4_294_967_294, int(1));
        array.set_element(5000, int(2));

        assert_eq!(array.length(), u32::MAX);
        assert_eq!(array.length_value(), Value::from_f64(4_294_967_295.0));
        assert!(array.elements.borrow().dense.is_empty());
        for index in 0..5000 {
            array.set_element(index, int(0));
        }

        let elements = array.elements.borrow();
        assert_eq!(elements.dense.len(), 5001);
        assert_eq!(elements.dense[5000], int(2));
        assert_eq!(elements.sparse.len(), 1);
    }

    #[test]
    fn a_non_index_key_is_an_ordinary_property() {
        let array = Array::new();
        for text in ["x", "4294967295", "-1", "01"] {
            array.header().set(key(text), int(1)).unwrap();
        }

        assert_eq!(array.length(), 0);
        assert_eq!(array.header().own_named_properties().len(), 4);
        assert_eq!(get(array, "4294967295"), int(1));
    }

    #[test]
    fn setting_the_length_truncates_or_extends() {
        let array = Array::from_values(&[int(1), int(2), int(3)]);
        array.set_element(100_000, int(4));

        array.set_length(int(2)).unwrap();
        assert_eq!(listed(array), [(0, int(1)), (1, int(2))]);
        array.set_length(string("5")).unwrap();
        assert_eq!(array.length(), 5);
        assert_eq!(listed(array), [(0, int(1)), (1, int(2))]);
        array.header().set(key("length"), int(0)).unwrap();
        assert!(listed(array).is_empty());
    }

    #[test]
    fn an_invalid_length_is_a_range_error() {
        let array = Array::new();
        for value in [
            int(-1),
            Value::from_f64(1.5),
            Value::from_f64(4_294_967_296.0),
            Value::from_f64(f64::NAN),
            string("x"),
        ] {
            assert_eq!(
                array.set_length(value),
                Err(JsError::RangeError("Invalid array length".to_owned())),
                "{value:?}"
            );
        }
        assert_eq!(array.set_length(Value::from_f64(4_294_967_295.0)), Ok(()));
    }

    #[test]
    fn deleting_leaves_a_hole_and_length_cannot_be_deleted() {
        let array = Array::from_values(&[int(1), int(2)]);

        assert!(array.header().delete(key("0")));
        assert!(!array.header().delete(key("length")));
        assert_eq!(array.length(), 2);
        assert_eq!(listed(array), [(1, int(2))]);
    }

    #[test]
    fn a_hole_reads_through_the_prototype_chain() {
        let array = Array::from_values(&[Value::HOLE]);
        array_prototype().set(key("0"), int(9)).unwrap();

        assert_eq!(get(array, "0"), int(9));
        assert_eq!(join(array).to_string_lossy(), "9");
        array_prototype().delete(key("0"));
    }

    #[test]
    fn push_appends_and_returns_the_new_length() {
        let array = Array::from_values(&[int(1)]);

        assert_eq!(array_push(array.as_value(), &[int(2), int(3)]), Ok(int(3)));
        assert_eq!(array_push(array.as_value(), &[]), Ok(int(3)));
        assert_eq!(listed(array), [(0, int(1)), (1, int(2)), (2, int(3))]);
    }

    #[test]
    fn pop_removes_the_last_element() {
        let array = Array::from_values(&[int(1), Value::HOLE]);

        assert_eq!(array_pop(array.as_value()), Ok(Value::UNDEFINED));
        assert_eq!(array.length(), 1);
        assert_eq!(array_pop(array.as_value()), Ok(int(1)));
        assert_eq!(array_pop(array.as_value()), Ok(Value::UNDEFINED));
        assert_eq!(array.length(), 0);
    }

    #[test]
    fn push_beyond_the_largest_length_is_a_range_error() {
        let array = Array::new();
        array.set_length(Value::from_f64(4_294_967_295.0)).unwrap();

        assert_eq!(
            array_push(array.as_value(), &[int(1)]),
            Err(JsError::RangeError("Invalid array length".to_owned()))
        );
        assert_eq!(get(array, "4294967295"), int(1));
    }

    #[test]
    fn push_and_pop_work_on_array_like_objects() {
        let object = Object::new().header();

        assert_eq!(array_push(object.as_value(), &[int(5)]), Ok(int(1)));
        assert_eq!(object.get(key("0"), object.as_value()), int(5));
        assert_eq!(object.get(key("length"), object.as_value()), int(1));
        assert_eq!(array_pop(object.as_value()), Ok(int(5)));
        assert_eq!(object.get(key("length"), object.as_value()), int(0));
        assert!(!object.has(key("0")));
    }

    #[test]
    fn push_and_pop_on_undefined_are_type_errors() {
        let error = Err(JsError::TypeError(
            "Cannot convert undefined or null to object".to_owned(),
        ));

        assert_eq!(array_push(Value::UNDEFINED, &[]), error);
        assert_eq!(array_pop(Value::NULL), error);
    }

    #[test]
    fn push_and_pop_are_hidden_methods_of_array_prototype() {
        let array = Array::new();
        let push = get(array, "push")
            .as_function()
            .expect("push is a function");

        assert!(push.name().eq_ascii("push"));
        assert_eq!(push.length(), 1);
        assert!(array_prototype().own_properties().is_empty());
        assert!(std::ptr::eq(
            array_prototype().prototype().unwrap(),
            object_prototype()
        ));
        assert!(array_prototype().as_array().is_some());
    }

    #[test]
    fn join_separates_with_commas_and_cuts_cycles() {
        let inner = Array::from_values(&[int(2), int(3)]);
        let array = Array::from_values(&[
            int(1),
            inner.as_value(),
            Value::NULL,
            Value::UNDEFINED,
            Value::HOLE,
            string("x"),
        ]);
        inner.push(array.as_value());

        assert_eq!(join(array).to_string_lossy(), "1,2,3,,,,,x");
        assert_eq!(join(Array::new()).to_string_lossy(), "");
    }

    #[test]
    fn the_iterator_reads_the_length_at_every_step() {
        let array = Array::from_values(&[int(1), Value::HOLE]);
        let iterator = ArrayIterator::new(array.as_value()).expect("arrays are iterable");
        let mut seen = Vec::new();
        while iterator.step() {
            seen.push(iterator.value());
            if seen.len() == 1 {
                array.push(int(3));
            }
        }

        assert_eq!(seen, [int(1), Value::UNDEFINED, int(3)]);
    }

    #[test]
    fn a_string_iterates_by_code_points() {
        let units = [0x61, 0xD83D, 0xDE00, 0xDC00];
        let value = Value::from_string(JsString::from_utf16(&units));
        let iterator = ArrayIterator::new(value).expect("strings are iterable");
        let mut seen = Vec::new();
        while iterator.step() {
            seen.push(
                iterator
                    .value()
                    .as_string()
                    .unwrap()
                    .code_units()
                    .collect::<Vec<_>>(),
            );
        }

        assert_eq!(seen, [vec![0x61], vec![0xD83D, 0xDE00], vec![0xDC00]]);
    }

    #[test]
    fn only_strings_and_array_likes_are_iterable() {
        let object = Object::new().header();
        let inheriting = Object::with_prototype(Some(array_prototype())).header();

        assert!(ArrayIterator::new(object.as_value()).is_none());
        assert!(ArrayIterator::new(int(1)).is_none());
        assert!(ArrayIterator::new(Value::UNDEFINED).is_none());
        assert!(ArrayIterator::new(inheriting.as_value()).is_some());
    }

    fn for_in_keys_of(value: Value) -> Vec<String> {
        let iterator = ArrayIterator::for_in(value);
        let mut keys = Vec::new();
        while iterator.step() {
            let Kind::String(key) = iterator.value().kind() else {
                panic!("for-in keys are strings");
            };
            keys.push(key.to_string_lossy());
        }
        keys
    }

    #[test]
    fn for_in_visits_own_then_inherited_keys_without_shadowed_ones() {
        let prototype = Object::new().header();
        prototype.define(key("inherited"), int(1));
        prototype.define(key("shadowed"), int(2));
        let object = Object::with_prototype(Some(prototype)).header();
        object.define(key("b"), int(3));
        object.define(key("shadowed"), int(4));
        object.define(key("1"), int(5));

        assert_eq!(
            for_in_keys_of(object.as_value()),
            ["1", "b", "shadowed", "inherited"]
        );
    }

    #[test]
    fn for_in_skips_a_key_deleted_before_it_is_reached() {
        let object = Object::new().header();
        object.define(key("a"), int(1));
        object.define(key("b"), int(2));
        let iterator = ArrayIterator::for_in(object.as_value());

        assert!(iterator.step());
        object.delete(key("b"));
        object.define(key("c"), int(3));
        assert!(!iterator.step());
    }

    #[test]
    fn for_in_over_a_string_visits_its_indices_and_over_other_primitives_nothing() {
        let array = Array::from_values(&[int(1), Value::HOLE, int(3)]);

        assert_eq!(for_in_keys_of(string("ab")), ["0", "1"]);
        assert_eq!(for_in_keys_of(array.as_value()), ["0", "2"]);
        assert!(for_in_keys_of(Value::UNDEFINED).is_empty());
        assert!(for_in_keys_of(Value::NULL).is_empty());
        assert!(for_in_keys_of(int(5)).is_empty());
        assert!(for_in_keys_of(Value::TRUE).is_empty());
    }
}
