use core::fmt::Formatter;
use core::hash::Hash;

use alloc::format;
use alloc::string::String;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use crate::mir::expr::InvalidArgumentError;
use crate::serialization::jvm_string::jvm_string;
use crate::serialization::sigma_byte_reader::SigmaByteRead;
use crate::serialization::sigma_byte_writer::SigmaByteWrite;
use crate::serialization::SigmaParsingError;
use crate::serialization::SigmaSerializable;
use crate::serialization::SigmaSerializationError;
use crate::serialization::SigmaSerializeResult;

/// Type variable for generic signatures
#[derive(PartialEq, Eq, Clone, Hash)]
pub struct STypeVar {
    /// Type variable name (e.g. "T")
    name_bytes: Vec<u8>,
}

impl core::fmt::Debug for STypeVar {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        self.as_string().fmt(f)
    }
}

impl STypeVar {
    /// Creates a type variable from a UTF8 text string. A name of any length is taken, as
    /// sigmastate's `STypeVar(name)` takes it; one longer than 255 bytes cannot be written
    pub fn new_from_str(name: &'static str) -> Result<Self, InvalidArgumentError> {
        Ok(Self {
            name_bytes: name.to_string().into_bytes(),
        })
    }

    /// Creates a type variable from bytes of a UTF8 text string. A name of any length is
    /// taken; one whose text is longer than 255 bytes cannot be written.
    ///
    /// Mirrors the JVM `TypeSerializer` (`new String(bytes, UTF_8)`): a non-UTF8 name is
    /// decoded as the JVM decodes it -- malformed bytes become U+FFFD by the JDK's rule
    /// (`jvm_string`) -- and stored as that text's bytes, rather than rejected. (`Result`
    /// is kept for API stability; this no longer errors.)
    pub fn new_from_bytes(bytes: Vec<u8>) -> Result<Self, InvalidArgumentError> {
        Ok(Self {
            name_bytes: jvm_string(&bytes).into_bytes(),
        })
    }

    /// Returns text representation (e.g "T", etc.)
    pub fn as_string(&self) -> String {
        #[allow(clippy::unwrap_used)]
        String::from_utf8(self.name_bytes.clone()).unwrap()
    }

    /// "T" type variable
    pub fn t() -> Self {
        #[allow(clippy::unwrap_used)]
        STypeVar::new_from_str("T").unwrap()
    }

    /// "IV"(Input Value) type variable
    pub fn iv() -> STypeVar {
        #[allow(clippy::unwrap_used)]
        STypeVar::new_from_str("IV").unwrap()
    }
    /// "OV"(Output Value) type variable
    pub fn ov() -> STypeVar {
        #[allow(clippy::unwrap_used)]
        STypeVar::new_from_str("OV").unwrap()
    }
}

impl SigmaSerializable for STypeVar {
    fn sigma_serialize<W: SigmaByteWrite>(&self, w: &mut W) -> SigmaSerializeResult {
        // sigmastate writes the length with `putUByte`, which refuses one above 255 (v6.0.6
        // `TypeSerializer.scala:122-126`)
        let len = u8::try_from(self.name_bytes.len()).map_err(|_| {
            SigmaSerializationError::NotSupported(format!(
                "a type variable name of {} bytes is out of unsigned byte range",
                self.name_bytes.len()
            ))
        })?;
        w.put_u8(len)?;
        w.write_all(self.name_bytes.as_slice())?;
        Ok(())
    }

    fn sigma_parse<R: SigmaByteRead>(r: &mut R) -> Result<Self, SigmaParsingError> {
        let name_len = r.get_u8()?;
        let mut bytes = vec![0; name_len as usize];
        r.get_bytes_into(&mut bytes)?;
        Ok(STypeVar::new_from_bytes(bytes)?)
    }
}

/// Type parameter
#[derive(PartialEq, Eq, Debug, Clone)]
pub struct STypeParam {
    pub(crate) ident: STypeVar,
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    // The JVM `TypeSerializer.deserialize` reads the type-var name length via
    // `getUByte()` (0..=255, no bound) then `new String(getBytes(len))`, so an
    // empty name (len 0) and a 255-byte name both deserialize. The previous
    // `BoundedVec<u8, 1, 254>` over-rejected both -- a divergence from sigma-state.
    // See sigma-state core/.../serialization/TypeSerializer.scala:202-206.

    #[test]
    fn parse_name_length_0() {
        // u8 length 0x00, zero name bytes -> STypeVar("")
        let tv = STypeVar::sigma_parse_bytes(&[0x00u8]).unwrap();
        assert_eq!(tv.as_string(), "");
        assert_eq!(tv.sigma_serialize_bytes().unwrap(), vec![0x00u8]);
    }

    #[test]
    fn parse_name_length_255() {
        // u8 length 0xff (255), then 255 'a' bytes -> STypeVar("a" * 255)
        let mut bytes = vec![0xffu8];
        bytes.extend_from_slice(&[b'a'; 255]);
        let tv = STypeVar::sigma_parse_bytes(&bytes).unwrap();
        assert_eq!(tv.as_string(), "a".repeat(255));
        assert_eq!(tv.sigma_serialize_bytes().unwrap(), bytes);
    }

    #[test]
    fn name_jvm_lossy_substitution() {
        // A non-UTF8 name must canonicalize exactly as the JVM `new String(bytes, UTF_8)`
        // does, so the re-serialized name (-> tree bytes -> script hash) matches. Oracle of
        // the first five rows: sigma-state 6.0.3 / Java 17 (SANTA byte-exactness table).
        // `from_utf8_lossy` would differ on the surrogate `ed a0 80` (3 U+FFFD vs the JVM's 1).
        // (input bytes, JVM canonical name bytes)
        let cases: &[(&[u8], &[u8])] = &[
            (&[0xff], &[0xef, 0xbf, 0xbd]),
            (&[0xe2, 0x82], &[0xef, 0xbf, 0xbd]),
            (&[0xc0, 0x80], &[0xef, 0xbf, 0xbd, 0xef, 0xbf, 0xbd]),
            (&[0xed, 0xa0, 0x80], &[0xef, 0xbf, 0xbd]),
            (&[0x61, 0xff, 0x62], &[0x61, 0xef, 0xbf, 0xbd, 0x62]),
            // an overlong form and a value above U+10FFFF: each byte is replaced (OpenJDK 8, 17
            // and 21, and sigma-state 6.0.7 writing the name back)
            (&[0xe0, 0x80], &[0xef, 0xbf, 0xbd, 0xef, 0xbf, 0xbd]),
            (
                &[0xe0, 0x80, 0x80],
                &[0xef, 0xbf, 0xbd, 0xef, 0xbf, 0xbd, 0xef, 0xbf, 0xbd],
            ),
            (
                &[0xf0, 0x80, 0x80, 0x80],
                &[
                    0xef, 0xbf, 0xbd, 0xef, 0xbf, 0xbd, 0xef, 0xbf, 0xbd, 0xef, 0xbf, 0xbd,
                ],
            ),
            (
                &[0xf4, 0x90, 0x80, 0x80],
                &[
                    0xef, 0xbf, 0xbd, 0xef, 0xbf, 0xbd, 0xef, 0xbf, 0xbd, 0xef, 0xbf, 0xbd,
                ],
            ),
        ];
        for (input, expected_name) in cases {
            let tv = STypeVar::new_from_bytes(input.to_vec()).unwrap();
            let mut expected_wire = vec![expected_name.len() as u8];
            expected_wire.extend_from_slice(expected_name);
            assert_eq!(
                tv.sigma_serialize_bytes().unwrap(),
                expected_wire,
                "input {:02x?}",
                input
            );
        }
    }

    #[test]
    fn two_names_are_one_type_as_their_text_is() {
        // A name is its text: two names whose bytes decode to one text name one type, and are
        // written back as that text. sigma-state 6.0.7: `EQ` of two `Coll[T]()` of these names
        // parses and writes the names back as below. (It refuses `EQ` over two DIFFERENT names;
        // this crate's parser does not check `EQ`'s operand types, so those rows are not here)
        use crate::ergo_tree::ErgoTreeVersion;
        use crate::mir::expr::Expr;
        use crate::serialization::sigma_byte_reader::{from_bytes, SigmaByteRead};
        let coll = |name: &str| alloc::format!("830067{:02x}{name}", name.len() / 2);
        let (r1, r3, r4) = ("efbfbd", "efbfbdefbfbdefbfbd", "efbfbdefbfbdefbfbdefbfbd");
        let rows = [
            ("54", "54", ("54", "54")),
            ("e08080", "ffffff", (r3, r3)),
            ("f4908080", "ffffffff", (r4, r4)),
            ("eda080", "ff", (r1, r1)),
        ];
        for version in [ErgoTreeVersion::V0, ErgoTreeVersion::V3] {
            for (left, right, written) in &rows {
                let bytes =
                    base16::decode(alloc::format!("93{}{}", coll(left), coll(right)).as_bytes())
                        .unwrap();
                let parsed = from_bytes(&bytes).with_tree_version(version, Expr::sigma_parse);
                let (l, r) = written;
                assert_eq!(
                    base16::encode_lower(&parsed.unwrap().sigma_serialize_bytes().unwrap()),
                    alloc::format!("93{}{}", coll(l), coll(r)),
                    "{left} {right}"
                );
            }
        }
    }

    #[test]
    fn name_valid_utf8_unchanged() {
        // a valid multi-byte name round-trips byte-for-byte (euro sign U+20AC = e2 82 ac)
        let tv = STypeVar::new_from_bytes(vec![0xe2, 0x82, 0xac]).unwrap();
        assert_eq!(tv.as_string(), "\u{20ac}");
        assert_eq!(
            tv.sigma_serialize_bytes().unwrap(),
            vec![0x03, 0xe2, 0x82, 0xac]
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod name_length_tests {
    //! sigmastate writes a name as `putUByte(bytes.length)` and its bytes, and `putUByte` throws
    //! `N is out of unsigned byte range` above 255 (v6.0.6 `TypeSerializer.scala:122-126`)
    use super::*;

    fn refused(res: &Result<Vec<u8>, SigmaSerializationError>) -> bool {
        matches!(res, Err(SigmaSerializationError::NotSupported(_)))
    }

    #[test]
    fn a_name_of_255_bytes_is_written() {
        let tv = STypeVar::new_from_bytes(vec![b'a'; 255]).unwrap();
        let bytes = tv.sigma_serialize_bytes().unwrap();
        assert_eq!(bytes[0], 255);
        assert_eq!(&bytes[1..], &[b'a'; 255][..]);
    }

    /// A decoded name's text can be longer than its bytes: a malformed byte becomes the three of
    /// U+FFFD, so 86 bytes of `FF` are a text of 258. The reader takes it (sigma-state 6.0.7
    /// parses it) and the writer refuses it, as `putUByte` does
    #[test]
    fn a_decoded_text_of_255_bytes_is_written_and_a_longer_one_refused() {
        let with_ff = |a: usize| [vec![b'a'; a], vec![0xff]].concat();
        for (name, wire, text_len) in [
            ("ff85", vec![0xff; 85], 255),
            ("mix255", with_ff(252), 255),
            ("mix256", with_ff(253), 256),
            ("ff86", vec![0xff; 86], 258),
            ("ff255", vec![0xff; 255], 765),
        ] {
            let mut wire_with_len = vec![wire.len() as u8];
            wire_with_len.extend_from_slice(&wire);
            let tv = STypeVar::sigma_parse_bytes(&wire_with_len).unwrap();
            assert_eq!(tv.as_string().len(), text_len, "{name}");
            let written = tv.sigma_serialize_bytes();
            if text_len <= 255 {
                let bytes = written.unwrap();
                assert_eq!(bytes[0] as usize, text_len, "{name}");
                assert_eq!(&bytes[1..], tv.as_string().as_bytes(), "{name}");
            } else {
                assert!(refused(&written), "{name}: {written:?}");
            }
        }
    }

    #[test]
    fn a_constructor_takes_a_name_its_writer_refuses() {
        for len in [256, 300] {
            let tv = STypeVar::new_from_bytes(vec![b'a'; len]).unwrap();
            assert_eq!(tv.as_string().len(), len);
            assert!(refused(&tv.sigma_serialize_bytes()), "{len}");
        }
        // `new_from_str` takes a `&'static str`
        let long: &'static str = alloc::boxed::Box::leak("a".repeat(256).into_boxed_str());
        assert!(refused(
            &STypeVar::new_from_str(long)
                .unwrap()
                .sigma_serialize_bytes()
        ));
    }
}
