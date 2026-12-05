use alloc::vec::Vec;

use crate::mir::expr::Expr;
use crate::mir::property_call::PropertyCall;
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
        let type_id = TypeCode::sigma_parse(r)?;
        let method_id = MethodId::sigma_parse(r)?;
        let obj = Expr::sigma_parse(r)?;
        let method = SMethod::from_ids(type_id, method_id)?;
        if r.tree_version() < method.method_raw.min_version {
            return Err(SigmaParsingError::UnknownMethodId(
                method_id,
                type_id.value(),
            ));
        }
        let method = method.specialize_for(obj.tpe(), Vec::new())?;
        Ok(PropertyCall::new(obj, method)?)
    }
}

#[cfg(test)]
#[cfg(feature = "arbitrary")]
#[allow(clippy::unwrap_used)]
mod tests {
    use crate::ergo_tree::ErgoTreeVersion;
    use crate::mir::constant::Constant;
    use crate::mir::expr::Expr;
    use crate::mir::property_call::PropertyCall;
    use crate::serialization::{roundtrip_new_feature, sigma_serialize_roundtrip};
    use crate::types::scontext;
    use crate::types::snumeric::{sint, BITWISE_INVERSE_METHOD_ID, TO_BYTES_METHOD_ID};

    #[test]
    fn ser_roundtrip_property() {
        let mc = PropertyCall::new(Expr::Context, scontext::DATA_INPUTS_PROPERTY.clone()).unwrap();
        let expr = Expr::PropertyCall(mc.into());
        assert_eq![sigma_serialize_roundtrip(&expr), expr];
    }

    #[test]
    fn ser_roundtrip_property_enforces_min_version() {
        let v3_method = sint::METHODS
            .iter()
            .find(|m| m.method_id() == BITWISE_INVERSE_METHOD_ID)
            .unwrap()
            .clone();
        let v3_prop = PropertyCall::new(Constant::from(1i32).into(), v3_method).unwrap();
        let v3_expr = Expr::PropertyCall(v3_prop.into());
        roundtrip_new_feature(&v3_expr, ErgoTreeVersion::V3);

        let v0_method = sint::METHODS
            .iter()
            .find(|m| m.method_id() == TO_BYTES_METHOD_ID)
            .unwrap()
            .clone();
        let v0_prop = PropertyCall::new(Constant::from(1i32).into(), v0_method).unwrap();
        let v0_expr = Expr::PropertyCall(v0_prop.into());
        roundtrip_new_feature(&v0_expr, ErgoTreeVersion::V0);
    }
}
