use std::ptr::NonNull;

use crate::function::Function;
use crate::object::ObjectHeader;
use crate::string::JsString;

const CANONICAL_NAN: u64 = 0x7FF8_0000_0000_0000;
const TAG_SHIFT: u32 = 48;
const PAYLOAD_MASK: u64 = (1 << TAG_SHIFT) - 1;

const TAG_INT32: u64 = 0xFFF9;
const TAG_BOOLEAN: u64 = 0xFFFA;
const TAG_UNDEFINED: u64 = 0xFFFB;
const TAG_NULL: u64 = 0xFFFC;
const TAG_HEAP: u64 = 0xFFFD;
const TAG_STRING: u64 = 0xFFFE;

/// A JavaScript value in 64 bits.
///
/// A double is stored as its IEEE 754 bits, with every NaN canonicalised to one quiet NaN. That leaves the
/// bit patterns whose top 16 bits are `0xFFF9` or above unused by doubles; they carry a tag in the top 16 bits
/// and a 48-bit payload. Bit patterns that no constructor produces read as NaN.
///
/// `==` on `Value` compares the bits, not the JavaScript values: NaN equals NaN, `0.0` differs from `-0.0` and
/// the int32 `1` differs from the double `1.0`. Use `strict_equals` or `loose_equals` for JavaScript equality.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Value(u64);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Undefined,
    Null,
    Boolean(bool),
    Int32(i32),
    Double(f64),
    HeapPointer(NonNull<u8>),
    String(JsString),
}

impl Value {
    pub const UNDEFINED: Value = Value(TAG_UNDEFINED << TAG_SHIFT);
    pub const NULL: Value = Value(TAG_NULL << TAG_SHIFT);
    pub const TRUE: Value = Value(TAG_BOOLEAN << TAG_SHIFT | 1);
    pub const FALSE: Value = Value(TAG_BOOLEAN << TAG_SHIFT);
    /// The content of a `let` or `const` that compiled code checks at run time, before its declaration ran. No
    /// JavaScript value has these bits; they read as `undefined`.
    pub const UNINITIALIZED: Value = Value(TAG_UNDEFINED << TAG_SHIFT | 1);
    /// An array element that does not exist, a hole. No JavaScript value has these bits; they read as `undefined`.
    pub const HOLE: Value = Value(TAG_UNDEFINED << TAG_SHIFT | 2);
    /// What a runtime function or a compiled function returns when it throws; the thrown value waits as the pending
    /// exception. No JavaScript value has these bits; they read as `undefined`.
    pub const EXCEPTION: Value = Value(TAG_UNDEFINED << TAG_SHIFT | 3);

    pub const fn from_bool(value: bool) -> Value {
        if value { Value::TRUE } else { Value::FALSE }
    }

    pub const fn from_i32(value: i32) -> Value {
        Value(TAG_INT32 << TAG_SHIFT | value as u32 as u64)
    }

    pub fn from_f64(value: f64) -> Value {
        if value.is_nan() {
            Value(CANONICAL_NAN)
        } else {
            Value(value.to_bits())
        }
    }

    /// Returns `None` when the address does not fit the 48-bit payload.
    ///
    /// # Safety
    ///
    /// `pointer` points to an [`ObjectHeader`] that lives for the rest of the program: the operations on values
    /// read it.
    pub unsafe fn from_heap_ptr(pointer: NonNull<u8>) -> Option<Value> {
        let address = pointer.as_ptr().expose_provenance() as u64;
        (address <= PAYLOAD_MASK).then_some(Value(TAG_HEAP << TAG_SHIFT | address))
    }

    /// The bits a string value adds to the address of its header. Code that builds a string value from an address
    /// must make sure that the address fits 48 bits.
    pub const STRING_TAG: u64 = TAG_STRING << TAG_SHIFT;

    /// Panics when the address does not fit the 48-bit payload; heap addresses do on Linux and macOS.
    pub fn from_string(string: JsString) -> Value {
        let address = string.as_ptr().as_ptr().expose_provenance() as u64;
        assert!(
            address <= PAYLOAD_MASK,
            "string address {address:#x} beyond 48 bits"
        );
        Value(Value::STRING_TAG | address)
    }

    /// Panics when the address does not fit the 48-bit payload; heap addresses do on Linux and macOS.
    pub fn from_object(object: &'static ObjectHeader) -> Value {
        unsafe { Value::from_heap_ptr(object.as_ptr()) }
            .unwrap_or_else(|| panic!("object address {:p} beyond 48 bits", object.as_ptr()))
    }

    /// Bits with the heap or string tag must come from a value of that kind: the operations on values read the
    /// object or string the payload points to.
    pub const fn from_bits(bits: u64) -> Value {
        Value(bits)
    }

    pub const fn to_bits(self) -> u64 {
        self.0
    }

    pub fn kind(self) -> Kind {
        let payload = self.0 & PAYLOAD_MASK;
        match self.0 >> TAG_SHIFT {
            TAG_INT32 => Kind::Int32(payload as u32 as i32),
            TAG_BOOLEAN => Kind::Boolean(payload != 0),
            TAG_UNDEFINED => Kind::Undefined,
            TAG_NULL => Kind::Null,
            TAG_HEAP => NonNull::new(std::ptr::with_exposed_provenance_mut(payload as usize))
                .map_or(Kind::Double(f64::NAN), Kind::HeapPointer),
            TAG_STRING => NonNull::new(std::ptr::with_exposed_provenance_mut(payload as usize))
                .map_or(Kind::Double(f64::NAN), |pointer| {
                    Kind::String(unsafe { JsString::from_raw(pointer) })
                }),
            _ => Kind::Double(f64::from_bits(self.0)),
        }
    }

    pub fn is_undefined(self) -> bool {
        self == Value::UNDEFINED
    }

    pub fn is_null(self) -> bool {
        self == Value::NULL
    }

    pub fn as_bool(self) -> Option<bool> {
        match self.kind() {
            Kind::Boolean(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_i32(self) -> Option<i32> {
        match self.kind() {
            Kind::Int32(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_f64(self) -> Option<f64> {
        match self.kind() {
            Kind::Double(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_string(self) -> Option<JsString> {
        match self.kind() {
            Kind::String(string) => Some(string),
            _ => None,
        }
    }

    pub fn as_heap_ptr(self) -> Option<NonNull<u8>> {
        match self.kind() {
            Kind::HeapPointer(pointer) => Some(pointer),
            _ => None,
        }
    }

    /// The header of a heap value. Only values made by [`Value::from_object`] or by `from_heap_ptr` as its safety
    /// section requires are heap values.
    pub fn as_object(self) -> Option<&'static ObjectHeader> {
        self.as_heap_ptr()
            .map(|pointer| unsafe { pointer.cast::<ObjectHeader>().as_ref() })
    }

    pub fn as_function(self) -> Option<&'static Function> {
        self.as_object().and_then(ObjectHeader::as_function)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_is_eight_bytes() {
        assert_eq!(size_of::<Value>(), 8);
        assert_eq!(align_of::<Value>(), align_of::<u64>());
    }

    #[test]
    fn every_kind_round_trips() {
        assert_eq!(Value::UNDEFINED.kind(), Kind::Undefined);
        assert!(Value::UNDEFINED.is_undefined());
        assert_eq!(Value::NULL.kind(), Kind::Null);
        assert!(Value::NULL.is_null());

        for value in [true, false] {
            assert_eq!(Value::from_bool(value).as_bool(), Some(value));
        }
        for value in [0, 1, -1, 42, i32::MIN, i32::MAX] {
            assert_eq!(Value::from_i32(value).as_i32(), Some(value));
        }
        for value in [
            0.0,
            1.0,
            -1.5,
            f64::MIN_POSITIVE,
            f64::MAX,
            f64::MIN,
            f64::EPSILON,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert_eq!(Value::from_f64(value).as_f64(), Some(value));
        }

        let mut target = 7_u8;
        let pointer = NonNull::from(&mut target);
        // SAFETY: the value is only decoded, never read as an object.
        let value = unsafe { Value::from_heap_ptr(pointer) }.expect("stack address fits 48 bits");
        assert_eq!(value.as_heap_ptr(), Some(pointer));
        assert_eq!(unsafe { *value.as_heap_ptr().unwrap().as_ptr() }, 7);
    }

    #[test]
    fn negative_zero_keeps_its_sign() {
        let value = Value::from_f64(-0.0).as_f64().unwrap();
        assert_eq!(value, 0.0);
        assert!(value.is_sign_negative());
    }

    #[test]
    fn every_nan_is_stored_as_the_canonical_nan() {
        let negative_nan = f64::from_bits(0xFFF8_0000_0000_0000);
        let payload_nan = f64::from_bits(0xFFFD_0000_0000_1234);
        let signalling_nan = f64::from_bits(0x7FF0_0000_0000_0001);

        for nan in [f64::NAN, negative_nan, payload_nan, signalling_nan] {
            let value = Value::from_f64(nan);
            assert_eq!(value.to_bits(), CANONICAL_NAN);
            assert!(value.as_f64().unwrap().is_nan());
        }
    }

    #[test]
    fn kinds_do_not_alias() {
        let values = [
            Value::UNDEFINED,
            Value::NULL,
            Value::TRUE,
            Value::FALSE,
            Value::from_i32(0),
            Value::from_i32(1),
            Value::from_f64(0.0),
            Value::from_f64(1.0),
            Value::from_f64(f64::NAN),
            Value::from_f64(f64::NEG_INFINITY),
        ];
        for (index, left) in values.iter().enumerate() {
            for right in &values[index + 1..] {
                assert_ne!(left, right);
            }
        }
        assert_eq!(Value::from_i32(1).as_f64(), None);
        assert_eq!(Value::from_f64(1.0).as_i32(), None);
        assert_eq!(Value::NULL.as_bool(), None);
        assert_eq!(Value::TRUE.as_heap_ptr(), None);
    }

    #[test]
    fn encoding_uses_the_documented_tags() {
        assert_eq!(Value::from_i32(-1).to_bits(), 0xFFF9_0000_FFFF_FFFF);
        assert_eq!(Value::FALSE.to_bits(), 0xFFFA_0000_0000_0000);
        assert_eq!(Value::TRUE.to_bits(), 0xFFFA_0000_0000_0001);
        assert_eq!(Value::UNDEFINED.to_bits(), 0xFFFB_0000_0000_0000);
        assert_eq!(Value::NULL.to_bits(), 0xFFFC_0000_0000_0000);
        assert_eq!(Value::from_f64(1.5).to_bits(), 1.5_f64.to_bits());
        assert_eq!(Value::from_bits(0xFFF9_0000_0000_0007).as_i32(), Some(7));
    }

    #[test]
    fn bit_patterns_no_constructor_produces_read_as_nan() {
        for bits in [
            0xFFF8_0000_0000_0001,
            0xFFFD_0000_0000_0000,
            0xFFFE_0000_0000_0000,
            0xFFFF_FFFF_FFFF_FFFF,
        ] {
            let number = Value::from_bits(bits).as_f64();
            assert!(number.is_some_and(f64::is_nan), "{bits:#x}");
        }
    }

    #[test]
    fn a_string_round_trips_with_its_own_tag() {
        let string = JsString::new("text");
        let value = Value::from_string(string);

        assert_eq!(value.to_bits() >> TAG_SHIFT, TAG_STRING);
        assert_eq!(value.as_string(), Some(string));
        assert_eq!(value.as_heap_ptr(), None);
        // SAFETY: the value is only decoded, never read as an object.
        assert_eq!(
            unsafe { Value::from_heap_ptr(string.as_ptr()) }
                .unwrap()
                .as_string(),
            None
        );
    }

    #[test]
    fn the_uninitialized_marker_is_no_other_value() {
        assert_eq!(Value::UNINITIALIZED.kind(), Kind::Undefined);
        assert_ne!(Value::UNINITIALIZED, Value::UNDEFINED);
        assert_eq!(Value::HOLE.kind(), Kind::Undefined);
        assert_ne!(Value::HOLE, Value::UNDEFINED);
        assert_ne!(Value::HOLE, Value::UNINITIALIZED);
        assert_eq!(Value::EXCEPTION.kind(), Kind::Undefined);
        for marker in [Value::UNDEFINED, Value::UNINITIALIZED, Value::HOLE] {
            assert_ne!(Value::EXCEPTION, marker);
        }
    }

    #[test]
    fn an_object_round_trips_through_its_header() {
        let object = crate::object::Object::new().header();
        let value = Value::from_object(object);

        assert!(std::ptr::eq(value.as_object().unwrap(), object));
        assert!(value.as_function().is_none());
        assert!(Value::NULL.as_object().is_none());
    }

    #[test]
    fn heap_pointer_beyond_48_bits_is_refused() {
        let beyond = NonNull::new(std::ptr::without_provenance_mut::<u8>(1 << 48)).unwrap();
        // SAFETY: the values are only decoded, never read as objects.
        assert_eq!(unsafe { Value::from_heap_ptr(beyond) }, None);

        let largest = NonNull::new(std::ptr::without_provenance_mut::<u8>((1 << 48) - 1)).unwrap();
        let value = unsafe { Value::from_heap_ptr(largest) }.unwrap();
        assert_eq!(value.to_bits(), 0xFFFD_FFFF_FFFF_FFFF);
        assert_eq!(value.as_heap_ptr(), Some(largest));
    }
}
