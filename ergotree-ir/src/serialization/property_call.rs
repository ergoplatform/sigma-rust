use alloc::vec::Vec;

use crate::mir::expr::Expr;
use crate::mir::property_call::PropertyCall;
use crate::soft_fork::SoftForkError;
use crate::types::smethod::MethodId;
use crate::types::smethod::SMethod;

use super::sigma_byte_reader::SigmaByteRead;
use super::sigma_byte_writer::SigmaByteWrite;
use super::types::TypeCode;
use super::SigmaParsingError;
use super::SigmaSerializable;
use super::SigmaSerializeResult;

impl SigmaSerializable for PropertyCall {
    fn sigma_serialize<W: SigmaByteWrite>(&self, w: &mut W) -> SigmaSerializeResult {
        self.method.obj_type.type_code().sigma_serialize(w)?;
        self.method.method_id().sigma_serialize(w)?;
        self.obj.sigma_serialize(w)?;
        Ok(())
    }

    fn sigma_parse<R: SigmaByteRead>(r: &mut R) -> Result<Self, SigmaParsingError> {
        let type_id_byte = r.get_u8()?;
        let method_id = MethodId::sigma_parse(r)?;
        let obj = Expr::sigma_parse(r)?;
        let type_id = TypeCode::parse(type_id_byte)?;
        let method = SMethod::from_ids(type_id, method_id)?;
        if r.tree_version() < method.method_raw.min_version {
            return Err(SoftForkError::UnknownMethodId(method_id, type_id.value()).into());
        }
        let method = method.specialize_for(obj.tpe(), Vec::new())?;
        Ok(PropertyCall::new(obj, method)?)
    }
}

#[cfg(test)]
#[cfg(feature = "arbitrary")]
#[allow(clippy::unwrap_used)]
mod tests {
    use crate::mir::expr::Expr;
    use crate::mir::property_call::PropertyCall;
    use crate::serialization::sigma_serialize_roundtrip;
    use crate::types::scontext;

    #[test]
    fn ser_roundtrip_property() {
        let mc = PropertyCall::new(Expr::Context, scontext::DATA_INPUTS_PROPERTY.clone()).unwrap();
        let expr = Expr::PropertyCall(mc.into());
        assert_eq![sigma_serialize_roundtrip(&expr), expr];
    }

    #[test]
    fn truncated_unknown_type_hits_eof_not_soft_fork() {
        use crate::serialization::sigma_byte_reader;
        use crate::serialization::{SigmaParsingError, SigmaSerializable};
        use crate::soft_fork::IsSoftForkable;

        let mut r = sigma_byte_reader::from_bytes(&[0xff]);
        let err = PropertyCall::sigma_parse(&mut r).unwrap_err();
        assert!(matches!(err, SigmaParsingError::Io(_)));
        assert!(!err.is_soft_fork());
    }

    #[test]
    fn min_version_checked_before_specialize() {
        use crate::ergo_tree::ErgoTreeVersion;
        use crate::serialization::sigma_byte_reader::{self, SigmaByteRead};
        use crate::serialization::{SigmaParsingError, SigmaSerializable};
        use crate::soft_fork::SoftForkError;
        use crate::types::sheader;

        // Wire bytes for Header.checkPow (min_version V3) with mismatched receiver (Bool true)
        let mut bytes = alloc::vec![
            sheader::CHECK_POW_METHOD.obj_type.type_code().value(),
            sheader::CHECK_POW_METHOD.method_id().0,
        ];
        bytes.extend(Expr::Const(true.into()).sigma_serialize_bytes().unwrap());

        let mut r = sigma_byte_reader::from_bytes(&bytes);
        let err = r
            .with_tree_version(ErgoTreeVersion::V1, PropertyCall::sigma_parse)
            .unwrap_err();
        assert!(matches!(
            err,
            SigmaParsingError::SoftForkError(SoftForkError::UnknownMethodId(_, _))
        ));
    }
}
