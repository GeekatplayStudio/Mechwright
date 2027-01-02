//! Large things of a project, its meshes, held once however many copies of
//! the project there are, and a quick number for anything a project holds.
//!
//! The project is copied for every step that can be undone and compared with
//! its last copy in every frame that is drawn. With the meshes shared, both
//! take no longer for a scanned figure than for a box.

use std::hash::{DefaultHasher, Hasher};
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, OnceLock};

use serde::de::value::Error;
use serde::ser::{self, Serialize, Serializer};

/// A value that many have together. Whoever changes it gets a copy of their
/// own first.
pub struct Shared<T>(Arc<Inner<T>>);

struct Inner<T> {
    value: T,
    /// The number of the value, worked out when first asked for.
    key: OnceLock<u64>,
}

impl<T: Clone> Clone for Inner<T> {
    /// A copy is made to be changed, so its number is not known yet.
    fn clone(&self) -> Self {
        Inner { value: self.value.clone(), key: OnceLock::new() }
    }
}

impl<T: Serialize> Shared<T> {
    /// Another number for every other value.
    pub fn key(&self) -> u64 {
        *self.0.key.get_or_init(|| key_of(&self.0.value))
    }
}

impl<T> From<T> for Shared<T> {
    fn from(value: T) -> Self {
        Shared(Arc::new(Inner { value, key: OnceLock::new() }))
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Shared(self.0.clone())
    }
}

impl<T> Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0.value
    }
}

impl<T: Clone> DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut T {
        let inner = Arc::make_mut(&mut self.0);
        inner.key = OnceLock::new();
        &mut inner.value
    }
}

impl<T: PartialEq> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0.value == other.0.value
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Shared<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.value.fmt(f)
    }
}

impl<T: Serialize> Serialize for Shared<T> {
    /// In a file it stands in full. Only `key_of` takes the number instead,
    /// so a mesh is gone through once and not in every frame.
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() { self.0.value.serialize(to) } else { to.serialize_u64(self.key()) }
    }
}

impl<'de, T: serde::Deserialize<'de>> serde::Deserialize<'de> for Shared<T> {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        T::deserialize(from).map(Shared::from)
    }
}

/// A number for all that would be written to a file, another one for every
/// other content. It holds while the program runs, not longer.
pub fn key_of(value: &(impl Serialize + ?Sized)) -> u64 {
    let mut key = Key(DefaultHasher::new());
    // Nothing here can fail; a type that refuses to be written counts as far as it came.
    let _ = value.serialize(&mut key);
    key.0.finish()
}

/// Takes what would be written, without making text of it.
struct Key(DefaultHasher);

impl Key {
    /// What comes next, so that neighbours cannot be taken for each other.
    fn mark(&mut self, kind: u8, n: usize) {
        self.0.write_u64((n as u64) << 8 | u64::from(kind));
    }

    fn text(&mut self, v: &str) {
        self.mark(1, v.len());
        self.0.write(v.as_bytes());
    }
}

macro_rules! numbers {
    ($($name:ident: $t:ty => $write:ident($v:ident => $e:expr)),* $(,)?) => {
        $(fn $name(self, $v: $t) -> Result<(), Error> { self.0.$write($e); Ok(()) })*
    };
}

impl Serializer for &mut Key {
    type Ok = ();
    type Error = Error;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    numbers! {
        serialize_bool: bool => write_u8(v => u8::from(v)),
        serialize_i8: i8 => write_i8(v => v),
        serialize_i16: i16 => write_i16(v => v),
        serialize_i32: i32 => write_i32(v => v),
        serialize_i64: i64 => write_i64(v => v),
        serialize_u8: u8 => write_u8(v => v),
        serialize_u16: u16 => write_u16(v => v),
        serialize_u32: u32 => write_u32(v => v),
        serialize_u64: u64 => write_u64(v => v),
        serialize_f32: f32 => write_u32(v => v.to_bits()),
        serialize_f64: f64 => write_u64(v => v.to_bits()),
        serialize_char: char => write_u32(v => u32::from(v)),
    }

    fn is_human_readable(&self) -> bool {
        false
    }

    fn serialize_str(self, v: &str) -> Result<(), Error> {
        self.text(v);
        Ok(())
    }

    fn serialize_bytes(self, v: &[u8]) -> Result<(), Error> {
        self.mark(2, v.len());
        self.0.write(v);
        Ok(())
    }

    fn serialize_none(self) -> Result<(), Error> {
        self.0.write_u8(0);
        Ok(())
    }

    fn serialize_some<T: Serialize + ?Sized>(self, v: &T) -> Result<(), Error> {
        self.0.write_u8(1);
        v.serialize(self)
    }

    fn serialize_unit(self) -> Result<(), Error> {
        self.0.write_u8(2);
        Ok(())
    }

    fn serialize_unit_struct(self, _: &'static str) -> Result<(), Error> {
        self.serialize_unit()
    }

    fn serialize_unit_variant(self, _: &'static str, index: u32, _: &'static str) -> Result<(), Error> {
        self.mark(3, index as usize);
        Ok(())
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _: &'static str, v: &T) -> Result<(), Error> {
        v.serialize(self)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(self, _: &'static str, index: u32, _: &'static str, v: &T) -> Result<(), Error> {
        self.mark(4, index as usize);
        v.serialize(self)
    }

    fn serialize_seq(self, len: Option<usize>) -> Result<Self, Error> {
        self.mark(5, len.unwrap_or(0));
        Ok(self)
    }

    fn serialize_tuple(self, len: usize) -> Result<Self, Error> {
        self.mark(6, len);
        Ok(self)
    }

    fn serialize_tuple_struct(self, _: &'static str, len: usize) -> Result<Self, Error> {
        self.mark(6, len);
        Ok(self)
    }

    fn serialize_tuple_variant(self, _: &'static str, index: u32, _: &'static str, _: usize) -> Result<Self, Error> {
        self.mark(7, index as usize);
        Ok(self)
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Self, Error> {
        self.mark(8, 0);
        Ok(self)
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self, Error> {
        self.mark(9, 0);
        Ok(self)
    }

    fn serialize_struct_variant(self, _: &'static str, index: u32, _: &'static str, _: usize) -> Result<Self, Error> {
        self.mark(10, index as usize);
        Ok(self)
    }
}

/// The end of a list is marked too: a list need not say its length before.
macro_rules! lists {
    ($($kind:ident::$add:ident),* $(,)?) => {
        $(impl ser::$kind for &mut Key {
            type Ok = ();
            type Error = Error;
            fn $add<T: Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Error> {
                v.serialize(&mut **self)
            }
            fn end(self) -> Result<(), Error> {
                self.mark(11, 0);
                Ok(())
            }
        })*
    };
}

lists!(SerializeSeq::serialize_element, SerializeTuple::serialize_element, SerializeTupleStruct::serialize_field, SerializeTupleVariant::serialize_field);

/// Fields go by their names, because one that holds nothing is left out.
macro_rules! fields {
    ($($kind:ident),*) => {
        $(impl ser::$kind for &mut Key {
            type Ok = ();
            type Error = Error;
            fn serialize_field<T: Serialize + ?Sized>(&mut self, name: &'static str, v: &T) -> Result<(), Error> {
                self.text(name);
                v.serialize(&mut **self)
            }
            fn end(self) -> Result<(), Error> {
                self.mark(11, 0);
                Ok(())
            }
        })*
    };
}

fields!(SerializeStruct, SerializeStructVariant);

impl ser::SerializeMap for &mut Key {
    type Ok = ();
    type Error = Error;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Error> {
        v.serialize(&mut **self)
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Error> {
        v.serialize(&mut **self)
    }
    fn end(self) -> Result<(), Error> {
        self.mark(11, 0);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TriMesh;
    use crate::scene::Document;
    use crate::shape::{Fill, Shape};

    fn mesh(top: f64) -> TriMesh {
        TriMesh { positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, top]], tris: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]] }
    }

    #[test]
    fn a_changed_copy_leaves_the_others_alone_and_has_a_number_of_its_own() {
        let one = Shared::from(mesh(1.0));
        let mut two = one.clone();
        assert_eq!(one.key(), two.key());
        two.positions[3][2] = 2.0;
        assert!(one.positions[3][2] == 1.0 && one != two && one.key() != two.key());
        two.positions[3][2] = 1.0;
        assert!(one == two && one.key() == two.key(), "what counts is what is in it");
    }

    #[test]
    fn a_shared_mesh_stands_in_a_file_as_any_other() {
        let shape = Shape::Fixed(mesh(1.0).into());
        let text = serde_json::to_string(&shape).unwrap();
        assert_eq!(text, format!("{{\"Fixed\":{}}}", serde_json::to_string(&mesh(1.0)).unwrap()));
        assert_eq!(serde_json::from_str::<Shape>(&text).unwrap(), shape);
    }

    #[test]
    fn every_change_of_a_project_changes_its_number() {
        let mut doc = Document::default();
        let id = doc.add(Shape::Box { size: [1.0, 2.0, 3.0] }, Fill::Solid, Default::default());
        doc.add(Shape::Fixed(mesh(1.0).into()), Fill::Solid, Default::default());
        let mut seen = vec![key_of(&doc)];
        assert_eq!(seen[0], key_of(&doc.clone()));
        let mut look = |doc: &Document, what: &str| {
            let key = key_of(doc);
            assert!(!seen.contains(&key), "{what}");
            seen.push(key);
        };
        doc.part_mut(id).unwrap().shape = Shape::Box { size: [1.0, 3.0, 2.0] };
        look(&doc, "two sizes changed places");
        doc.part_mut(id).unwrap().transform.pos[0] = 1e-9;
        look(&doc, "a place");
        doc.part_mut(id).unwrap().name = "other".into();
        look(&doc, "a name");
        doc.part_mut(id).unwrap().locked = true;
        look(&doc, "a field that is left out when it is off");
        if let Shape::Fixed(m) = &mut doc.parts[1].shape {
            m.positions[3][2] += 1e-12;
        }
        look(&doc, "one corner of a mesh");
        doc.parts.swap(0, 1);
        look(&doc, "the order");
    }
}
