//! Heap objects. Every heap value points at an [`ObjectHeader`] that names the kind of object behind it. Every kind
//! has a prototype and a property dictionary ([`ObjectData`]). An array also has elements, which its index keys and
//! `length` read and write. Objects are never freed: the collector does not exist yet.
//!
//! `Object.prototype` holds no built-in methods yet, only the `__proto__` accessor, which the property operations
//! handle by name.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ptr::NonNull;

use crate::array::{Array, ArrayIterator};
use crate::convert::to_string;
use crate::error::JsError;
use crate::function::Function;
use crate::string::JsString;
use crate::value::{Kind, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ObjectKind {
    /// An ordinary object without call behaviour.
    Object = 0,
    Function = 1,
    Array = 2,
    /// The iterator a `for`-`of` loop keeps internally; programs never see it.
    Iterator = 3,
    /// An object made by an error constructor or thrown by the runtime. It has the layout of [`Object`].
    Error = 4,
}

/// The start of every heap object. The rest of the object is reached through `&ObjectHeader` and changes, so the
/// header holds a `Cell`: a shared reference to a type without one tells the compiler that nothing behind it changes.
#[derive(Debug)]
#[repr(C, align(8))]
pub struct ObjectHeader {
    kind: ObjectKind,
    reserved: Cell<u32>,
}

impl ObjectHeader {
    /// The header of a heap object; only [`Object`], [`Function`], [`Array`] and [`ArrayIterator`] put one in front
    /// of their data.
    pub(crate) const fn new(kind: ObjectKind) -> ObjectHeader {
        ObjectHeader {
            kind,
            reserved: Cell::new(0),
        }
    }

    pub fn kind(&self) -> ObjectKind {
        self.kind
    }

    pub fn as_ptr(&'static self) -> NonNull<u8> {
        NonNull::from(self).cast()
    }

    pub fn as_function(&'static self) -> Option<&'static Function> {
        (self.kind == ObjectKind::Function).then(|| unsafe { self.as_ptr().cast().as_ref() })
    }

    pub fn as_object(&'static self) -> Option<&'static Object> {
        (self.kind == ObjectKind::Object).then(|| unsafe { self.as_ptr().cast().as_ref() })
    }

    pub fn as_array(&'static self) -> Option<&'static Array> {
        (self.kind == ObjectKind::Array).then(|| unsafe { self.as_ptr().cast().as_ref() })
    }

    pub fn is_error(&self) -> bool {
        self.kind == ObjectKind::Error
    }

    pub(crate) fn as_iterator(&'static self) -> Option<&'static ArrayIterator> {
        (self.kind == ObjectKind::Iterator).then(|| unsafe { self.as_ptr().cast().as_ref() })
    }

    pub(crate) fn data(&'static self) -> &'static ObjectData {
        match self.kind {
            ObjectKind::Object | ObjectKind::Error => {
                &unsafe { self.as_ptr().cast::<Object>().as_ref() }.data
            }
            ObjectKind::Function => unsafe { self.as_ptr().cast::<Function>().as_ref() }.data(),
            ObjectKind::Array => unsafe { self.as_ptr().cast::<Array>().as_ref() }.data(),
            ObjectKind::Iterator => {
                unsafe { self.as_ptr().cast::<ArrayIterator>().as_ref() }.data()
            }
        }
    }

    pub fn as_value(&'static self) -> Value {
        Value::from_object(self)
    }

    /// The prototype, `None` for `null`.
    pub fn prototype(&'static self) -> Option<&'static ObjectHeader> {
        self.data().prototype.get()
    }

    /// The own enumerable properties, keys that are array indices first and ascending, then the others in the order
    /// they were added. A function's `length` and `name` and an array's `length` are not enumerable and not listed.
    pub fn own_properties(&'static self) -> Vec<(PropertyKey, Value)> {
        let properties = self.data().properties.borrow().ordered();
        match self.as_array() {
            Some(array) => array
                .elements()
                .into_iter()
                .map(|(index, value)| (PropertyKey::from_index(index), value))
                .chain(properties)
                .collect(),
            None => properties,
        }
    }

    /// The keys `for`-`in` visits: the own enumerable keys in [`ObjectHeader::own_properties`] order, then those of
    /// each prototype in turn, without a key that an object earlier in the chain has, enumerable or not.
    pub fn for_in_keys(&'static self) -> Vec<PropertyKey> {
        let mut keys = Vec::new();
        let mut chain: Vec<&'static ObjectHeader> = Vec::new();
        let mut current = Some(self);
        while let Some(object) = current {
            for (key, _) in object.own_properties() {
                let shadowed = chain
                    .iter()
                    .any(|earlier| earlier.own_property(key).is_some());
                if !shadowed {
                    keys.push(key);
                }
            }
            chain.push(object);
            current = object.prototype();
        }
        keys
    }

    /// The own enumerable properties whose keys are no array indices, in the order they were added.
    pub fn own_named_properties(&'static self) -> Vec<(PropertyKey, Value)> {
        self.data().properties.borrow().named()
    }

    fn own_property(&'static self, key: PropertyKey) -> Option<Value> {
        if let Some(function) = self.as_function() {
            if let Some(value) = function.builtin_property(key.string()) {
                return Some(value);
            }
            function.prepare_property(key);
        }
        if let Some(array) = self.as_array() {
            if let Some(index) = key.array_index() {
                return array.element(index);
            }
            if key.string().eq_ascii("length") {
                return Some(array.length_value());
            }
        }
        self.data().properties.borrow().get(key)
    }

    /// The value of an own property in the dictionary, without the built-in properties of functions and arrays.
    pub(crate) fn own_data_property(&'static self, key: PropertyKey) -> Option<Value> {
        self.data().properties.borrow().get(key)
    }

    /// A function's `length` and `name` are read-only.
    fn is_read_only(&'static self, key: PropertyKey) -> bool {
        self.as_function()
            .is_some_and(|function| function.builtin_property(key.string()).is_some())
    }

    /// Reads `key` along the prototype chain; `receiver` is the value the read started from.
    pub fn get(&'static self, key: PropertyKey, receiver: Value) -> Value {
        let mut current = Some(self);
        while let Some(object) = current {
            if let Some(value) = object.own_property(key) {
                return value;
            }
            if is_proto_accessor(object, key) {
                return receiver.as_object().map_or(Value::UNDEFINED, |receiver| {
                    prototype_value(receiver.prototype())
                });
            }
            current = object.prototype();
        }
        Value::UNDEFINED
    }

    /// Writes `key` as an ordinary assignment does: an own property changes; an inherited read-only one stays and
    /// the write is ignored, as in sloppy mode; the inherited `__proto__` accessor sets the prototype; otherwise the
    /// object gets a new own property.
    pub fn set(&'static self, key: PropertyKey, value: Value) -> Result<(), JsError> {
        let mut current = Some(self);
        while let Some(object) = current {
            if object.is_read_only(key) {
                return Ok(());
            }
            if object.own_property(key).is_some() {
                break;
            }
            if is_proto_accessor(object, key) {
                return match value.kind() {
                    Kind::Null => self.set_prototype(None),
                    Kind::HeapPointer(_) => self.set_prototype(value.as_object()),
                    _ => Ok(()),
                };
            }
            current = object.prototype();
        }
        if let Some(array) = self.as_array() {
            if let Some(index) = key.array_index() {
                array.set_element(index, value);
                return Ok(());
            }
            if key.string().eq_ascii("length") {
                return array.set_length(value);
            }
        }
        self.data().properties.borrow_mut().assign(key, value);
        Ok(())
    }

    /// Creates or changes an own enumerable property without looking at the prototype chain, as an object literal
    /// does. Arrays get their elements through [`Array`] instead.
    pub fn define(&'static self, key: PropertyKey, value: Value) {
        debug_assert!(self.as_array().is_none(), "arrays define elements");
        self.data().properties.borrow_mut().insert(key, value, true);
    }

    /// Creates an own property that is not enumerable, like the built-in methods of a prototype.
    pub(crate) fn define_hidden(&'static self, key: PropertyKey, value: Value) {
        self.data()
            .properties
            .borrow_mut()
            .insert(key, value, false);
    }

    /// Removes an own property. A function's `length` and `name` cannot be removed yet, and an array's `length` and
    /// a constructor's `prototype` cannot be removed at all.
    pub fn delete(&'static self, key: PropertyKey) -> bool {
        if self.is_read_only(key)
            || self
                .as_function()
                .is_some_and(|function| function.is_permanent(key))
        {
            return false;
        }
        if let Some(array) = self.as_array() {
            if let Some(index) = key.array_index() {
                array.delete_element(index);
                return true;
            }
            if key.string().eq_ascii("length") {
                return false;
            }
        }
        self.data().properties.borrow_mut().remove(key);
        true
    }

    /// Whether `key` is an own or inherited property.
    pub fn has(&'static self, key: PropertyKey) -> bool {
        let mut current = Some(self);
        while let Some(object) = current {
            if object.own_property(key).is_some() || is_proto_accessor(object, key) {
                return true;
            }
            current = object.prototype();
        }
        false
    }

    /// Sets the prototype as the `__proto__` setter does: `Object.prototype` keeps `null`, and a chain that would
    /// lead back to the object is refused.
    pub fn set_prototype(
        &'static self,
        prototype: Option<&'static ObjectHeader>,
    ) -> Result<(), JsError> {
        if std::ptr::eq(self, object_prototype()) {
            return match prototype {
                None => Ok(()),
                Some(_) => Err(JsError::TypeError(
                    "Immutable prototype object 'Object.prototype' cannot have their prototype set"
                        .to_owned(),
                )),
            };
        }
        let mut current = prototype;
        while let Some(object) = current {
            if std::ptr::eq(object, self) {
                return Err(JsError::TypeError("Cyclic __proto__ value".to_owned()));
            }
            current = object.prototype();
        }
        self.data().prototype.set(prototype);
        Ok(())
    }
}

/// `Object.prototype.__proto__`, an accessor that reads and writes the prototype of the value it is used on.
fn is_proto_accessor(object: &'static ObjectHeader, key: PropertyKey) -> bool {
    std::ptr::eq(object, object_prototype()) && key.string().eq_ascii("__proto__")
}

fn prototype_value(prototype: Option<&'static ObjectHeader>) -> Value {
    prototype.map_or(Value::NULL, ObjectHeader::as_value)
}

/// The prototype and the properties that every kind of heap object has after its header.
#[derive(Debug)]
pub(crate) struct ObjectData {
    prototype: Cell<Option<&'static ObjectHeader>>,
    properties: RefCell<Properties>,
}

impl ObjectData {
    pub(crate) fn new(prototype: Option<&'static ObjectHeader>) -> ObjectData {
        ObjectData {
            prototype: Cell::new(prototype),
            properties: RefCell::new(Properties::default()),
        }
    }
}

/// An ordinary object.
#[derive(Debug)]
#[repr(C)]
pub struct Object {
    header: ObjectHeader,
    data: ObjectData,
}

impl Object {
    /// Allocates an object whose prototype is `Object.prototype`. It is never freed.
    pub fn new() -> &'static Object {
        Object::with_prototype(Some(object_prototype()))
    }

    /// Allocates an object with the prototype, `None` for `null`. It is never freed.
    pub fn with_prototype(prototype: Option<&'static ObjectHeader>) -> &'static Object {
        Object::of_kind(ObjectKind::Object, prototype)
    }

    /// Allocates an error object with the prototype of its constructor. It is never freed.
    pub(crate) fn error(prototype: &'static ObjectHeader) -> &'static Object {
        Object::of_kind(ObjectKind::Error, Some(prototype))
    }

    fn of_kind(kind: ObjectKind, prototype: Option<&'static ObjectHeader>) -> &'static Object {
        Box::leak(Box::new(Object {
            header: ObjectHeader::new(kind),
            data: ObjectData::new(prototype),
        }))
    }

    pub fn header(&'static self) -> &'static ObjectHeader {
        &self.header
    }

    pub fn as_value(&'static self) -> Value {
        self.header.as_value()
    }
}

thread_local! {
    static OBJECT_PROTOTYPE: &'static ObjectHeader = Object::with_prototype(None).header();
    static FUNCTION_PROTOTYPE: &'static ObjectHeader = {
        let prototype = Object::with_prototype(Some(object_prototype())).header();
        crate::function::install_methods(prototype);
        prototype
    };
    static MODULE_THIS: &'static ObjectHeader = Object::new().header();
    static GLOBAL_THIS: &'static ObjectHeader = Object::new().header();
}

/// The `this` of the program's top level, an empty object like the `module.exports` that Node passes a CommonJS
/// module.
pub fn module_this() -> &'static ObjectHeader {
    MODULE_THIS.with(|object| *object)
}

/// What `this` is in a sloppy function called with `undefined` or `null`: an empty object that stands in for the
/// global object, which hypajs does not have.
pub fn global_this() -> &'static ObjectHeader {
    GLOBAL_THIS.with(|object| *object)
}

/// `Object.prototype`, the end of every prototype chain that a program does not change.
pub fn object_prototype() -> &'static ObjectHeader {
    OBJECT_PROTOTYPE.with(|prototype| *prototype)
}

/// `Function.prototype`, the prototype of every function: an ordinary object with the methods `call`, `apply` and
/// `bind`.
pub fn function_prototype() -> &'static ObjectHeader {
    FUNCTION_PROTOTYPE.with(|prototype| *prototype)
}

/// A property name: the text of a string. Two keys are equal when their code units are.
#[derive(Clone, Copy, Debug)]
pub struct PropertyKey(JsString);

impl PropertyKey {
    pub fn new(string: JsString) -> PropertyKey {
        PropertyKey(string)
    }

    /// ECMAScript ToPropertyKey: the ToString of the value.
    pub fn from_value(value: Value) -> PropertyKey {
        PropertyKey(to_string(value))
    }

    pub fn string(self) -> JsString {
        self.0
    }

    /// The array index the key names: a canonical decimal integer below 2^32 - 1.
    pub fn array_index(self) -> Option<u32> {
        array_index(self.0)
    }

    pub fn from_index(index: u32) -> PropertyKey {
        PropertyKey(JsString::new(&index.to_string()))
    }
}

impl PartialEq for PropertyKey {
    fn eq(&self, other: &PropertyKey) -> bool {
        self.0.text_eq(other.0)
    }
}

impl Eq for PropertyKey {}

impl Hash for PropertyKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_usize(self.0.len());
        for unit in self.0.code_units() {
            state.write_u16(unit);
        }
    }
}

/// The index a canonical numeric key names: decimal digits without a leading zero, as `String(index)` prints, up to
/// 2^32 - 2.
pub(crate) fn array_index(key: JsString) -> Option<u32> {
    let mut digits = key.code_units();
    let first = digits.next()?;
    if first == u16::from(b'0') {
        return (key.len() == 1).then_some(0);
    }
    let mut index: u32 = 0;
    for unit in std::iter::once(first).chain(digits) {
        let digit = char::from_u32(u32::from(unit))?.to_digit(10)?;
        index = index.checked_mul(10)?.checked_add(digit)?;
    }
    (index != u32::MAX).then_some(index)
}

/// One own property.
#[derive(Clone, Copy, Debug)]
struct Entry {
    key: PropertyKey,
    value: Value,
    enumerable: bool,
}

/// The own properties of an object in the order they were added. A removed property leaves a hole that the next
/// compaction closes.
#[derive(Debug, Default)]
pub(crate) struct Properties {
    entries: Vec<Option<Entry>>,
    positions: HashMap<PropertyKey, usize>,
    holes: usize,
}

impl Properties {
    pub(crate) fn get(&self, key: PropertyKey) -> Option<Value> {
        let &position = self.positions.get(&key)?;
        self.entries[position].map(|entry| entry.value)
    }

    /// Creates the property, or replaces its value and whether it is enumerable.
    fn insert(&mut self, key: PropertyKey, value: Value, enumerable: bool) {
        let entry = Some(Entry {
            key,
            value,
            enumerable,
        });
        match self.positions.get(&key) {
            Some(&position) => self.entries[position] = entry,
            None => {
                self.positions.insert(key, self.entries.len());
                self.entries.push(entry);
            }
        }
    }

    /// Changes the value of an existing property and keeps whether it is enumerable, as an assignment does; a new
    /// property is enumerable.
    fn assign(&mut self, key: PropertyKey, value: Value) {
        match self.positions.get(&key) {
            Some(&position) => {
                if let Some(entry) = &mut self.entries[position] {
                    entry.value = value;
                }
            }
            None => self.insert(key, value, true),
        }
    }

    fn remove(&mut self, key: PropertyKey) {
        if let Some(position) = self.positions.remove(&key) {
            self.entries[position] = None;
            self.holes += 1;
            if self.holes * 2 > self.entries.len() {
                self.compact();
            }
        }
    }

    fn compact(&mut self) {
        self.entries.retain(Option::is_some);
        self.holes = 0;
        for (position, entry) in self.entries.iter().enumerate() {
            if let Some(entry) = entry {
                self.positions.insert(entry.key, position);
            }
        }
    }

    fn enumerable(&self) -> impl Iterator<Item = (PropertyKey, Value)> {
        self.entries
            .iter()
            .flatten()
            .filter(|entry| entry.enumerable)
            .map(|entry| (entry.key, entry.value))
    }

    /// The enumerable properties whose keys are no array indices, in the order they were added.
    pub(crate) fn named(&self) -> Vec<(PropertyKey, Value)> {
        self.enumerable()
            .filter(|(key, _)| key.array_index().is_none())
            .collect()
    }

    pub(crate) fn ordered(&self) -> Vec<(PropertyKey, Value)> {
        let mut indexed: Vec<(u32, PropertyKey, Value)> = Vec::new();
        let mut named: Vec<(PropertyKey, Value)> = Vec::new();
        for (key, value) in self.enumerable() {
            match key.array_index() {
                Some(index) => indexed.push((index, key, value)),
                None => named.push((key, value)),
            }
        }
        indexed.sort_by_key(|&(index, _, _)| index);
        indexed
            .into_iter()
            .map(|(_, key, value)| (key, value))
            .chain(named)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> PropertyKey {
        PropertyKey::new(JsString::new(text))
    }

    fn names(object: &'static Object) -> Vec<String> {
        object
            .header()
            .own_properties()
            .into_iter()
            .map(|(key, _)| key.string().to_string_lossy())
            .collect()
    }

    #[test]
    fn header_is_eight_bytes() {
        assert_eq!(size_of::<ObjectHeader>(), 8);
        assert_eq!(align_of::<ObjectHeader>(), 8);
    }

    #[test]
    fn an_ordinary_object_is_no_function() {
        let object = Object::new().header();

        assert_eq!(object.kind(), ObjectKind::Object);
        assert!(object.as_function().is_none());
        assert!(object.as_object().is_some());
    }

    #[test]
    fn keys_equal_by_text_whatever_their_encoding() {
        let latin1 = key("caf\u{e9}");
        let utf16 = PropertyKey::new(JsString::from_utf16(&[0x63, 0x61, 0x66, 0xE9]));
        let object = Object::new().header();

        object.define(latin1, Value::from_i32(1));
        assert_eq!(object.get(utf16, object.as_value()), Value::from_i32(1));
        assert_eq!(latin1, utf16);
    }

    #[test]
    fn a_missing_property_reads_as_undefined() {
        let object = Object::new().header();

        assert_eq!(object.get(key("x"), object.as_value()), Value::UNDEFINED);
        assert!(!object.has(key("x")));
    }

    #[test]
    fn set_get_and_delete_an_own_property() {
        let object = Object::new().header();

        object.set(key("x"), Value::from_i32(1)).unwrap();
        object.set(key("x"), Value::from_i32(2)).unwrap();
        assert_eq!(object.get(key("x"), object.as_value()), Value::from_i32(2));
        assert!(object.has(key("x")));
        assert!(object.delete(key("x")));
        assert!(object.delete(key("x")));
        assert_eq!(object.get(key("x"), object.as_value()), Value::UNDEFINED);
    }

    #[test]
    fn array_indices_come_first_and_ascending_then_names_in_insertion_order() {
        let object = Object::new();
        for name in [
            "b",
            "2",
            "a",
            "1",
            "4294967294",
            "4294967295",
            "01",
            "-1",
            "0",
        ] {
            object.header().define(key(name), Value::NULL);
        }

        assert_eq!(
            names(object),
            [
                "0",
                "1",
                "2",
                "4294967294",
                "b",
                "a",
                "4294967295",
                "01",
                "-1"
            ]
        );
    }

    #[test]
    fn a_name_added_again_after_deletion_moves_to_the_end() {
        let object = Object::new();
        for name in ["a", "b", "c"] {
            object.header().define(key(name), Value::NULL);
        }
        object.header().delete(key("a"));
        object.header().delete(key("b"));
        object.header().define(key("a"), Value::TRUE);

        assert_eq!(names(object), ["c", "a"]);
        assert_eq!(
            object.header().get(key("a"), object.as_value()),
            Value::TRUE
        );
    }

    #[test]
    fn reads_follow_the_prototype_chain_and_writes_shadow() {
        let parent = Object::new().header();
        let child = Object::with_prototype(Some(parent)).header();
        parent.define(key("x"), Value::from_i32(1));

        assert_eq!(child.get(key("x"), child.as_value()), Value::from_i32(1));
        assert!(child.has(key("x")));
        child.set(key("x"), Value::from_i32(2)).unwrap();
        assert_eq!(parent.get(key("x"), parent.as_value()), Value::from_i32(1));
        assert_eq!(child.get(key("x"), child.as_value()), Value::from_i32(2));
        assert!(child.delete(key("x")));
        assert_eq!(child.get(key("x"), child.as_value()), Value::from_i32(1));
    }

    #[test]
    fn object_prototype_ends_the_chain_of_every_object() {
        let object = Object::new().header();
        object_prototype().define(key("inherited"), Value::TRUE);

        assert_eq!(object.get(key("inherited"), object.as_value()), Value::TRUE);
        assert!(object_prototype().prototype().is_none());
        assert!(std::ptr::eq(
            function_prototype().prototype().unwrap(),
            object_prototype()
        ));
        object_prototype().delete(key("inherited"));
    }

    #[test]
    fn the_proto_accessor_reads_and_writes_the_prototype() {
        let parent = Object::new().header();
        let object = Object::new().header();
        let proto = key("__proto__");

        assert_eq!(
            object.get(proto, object.as_value()),
            object_prototype().as_value()
        );
        assert!(object.has(proto));
        object.set(proto, parent.as_value()).unwrap();
        assert!(std::ptr::eq(object.prototype().unwrap(), parent));
        object.set(proto, Value::from_i32(1)).unwrap();
        assert!(std::ptr::eq(object.prototype().unwrap(), parent));
        object.set(proto, Value::NULL).unwrap();
        assert!(object.prototype().is_none());
        assert_eq!(object.get(proto, object.as_value()), Value::UNDEFINED);
        assert!(names(object.as_object().unwrap()).is_empty());
    }

    #[test]
    fn a_literal_defines_proto_as_an_own_property() {
        let object = Object::new().header();
        object.define(key("__proto__"), Value::from_i32(1));

        assert_eq!(
            object.get(key("__proto__"), object.as_value()),
            Value::from_i32(1)
        );
        assert!(std::ptr::eq(
            object.prototype().unwrap(),
            object_prototype()
        ));
    }

    #[test]
    fn a_hidden_property_is_not_listed_and_stays_hidden_when_assigned() {
        let object = Object::new().header();
        object.define_hidden(key("hidden"), Value::TRUE);
        object.set(key("hidden"), Value::FALSE).unwrap();
        object.set(key("shown"), Value::TRUE).unwrap();

        assert_eq!(names(object.as_object().unwrap()), ["shown"]);
        assert_eq!(object.get(key("hidden"), object.as_value()), Value::FALSE);
        assert!(object.has(key("hidden")));
    }

    #[test]
    fn a_cyclic_or_immutable_prototype_is_refused() {
        let first = Object::new().header();
        let second = Object::with_prototype(Some(first)).header();

        assert_eq!(
            first.set_prototype(Some(second)),
            Err(JsError::TypeError("Cyclic __proto__ value".to_owned()))
        );
        assert_eq!(
            first.set_prototype(Some(first)),
            Err(JsError::TypeError("Cyclic __proto__ value".to_owned()))
        );
        assert!(matches!(
            object_prototype().set_prototype(Some(first)),
            Err(JsError::TypeError(message)) if message.starts_with("Immutable prototype object")
        ));
        assert_eq!(object_prototype().set_prototype(None), Ok(()));
    }
}
