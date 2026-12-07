//! Heap objects. Every heap value points at an [`ObjectHeader`] that names the kind of object behind it. Objects are
//! never freed: the collector does not exist yet.

use std::ptr::NonNull;

use crate::function::Function;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ObjectKind {
    /// An object without call behaviour. Object literals do not exist yet.
    Object = 0,
    Function = 1,
}

#[derive(Debug)]
#[repr(C, align(8))]
pub struct ObjectHeader {
    kind: ObjectKind,
    reserved: u32,
}

impl ObjectHeader {
    pub const fn new(kind: ObjectKind) -> ObjectHeader {
        ObjectHeader { kind, reserved: 0 }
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_is_eight_bytes() {
        assert_eq!(size_of::<ObjectHeader>(), 8);
        assert_eq!(align_of::<ObjectHeader>(), 8);
    }

    #[test]
    fn an_ordinary_object_is_no_function() {
        static OBJECT: ObjectHeader = ObjectHeader::new(ObjectKind::Object);

        assert_eq!(OBJECT.kind(), ObjectKind::Object);
        assert!(OBJECT.as_function().is_none());
    }
}
