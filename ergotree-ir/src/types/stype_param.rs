use core::fmt::Formatter;
use core::hash::Hash;

use alloc::format;
use alloc::string::String;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use crate::mir::expr::InvalidArgumentError;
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

    /// Creates a type variable from bytes of a UTF8 text string, or returns an error if not valid UTF8.
    /// A name of any length is taken; one longer than 255 bytes cannot be written
    pub fn new_from_bytes(bytes: Vec<u8>) -> Result<Self, InvalidArgumentError> {
        // test if its UTF8
        Ok(match String::from_utf8(bytes.clone()) {
            Ok(_) => Self { name_bytes: bytes },
            Err(_) => {
                return Err(InvalidArgumentError(format!(
                    "STypeVar: cannot decode {:?} from UTF8",
                    bytes
                )))
            }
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
