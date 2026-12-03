use hashbrown::HashMap;

use alloc::vec::Vec;

use crate::mir::expr::Expr;
use crate::mir::method_call::MethodCall;
use crate::soft_fork::SoftForkError;
use crate::types::smethod::MethodId;
use crate::types::smethod::SMethod;
use crate::types::stype::SType;
use crate::types::stype_param::STypeVar;

use super::sigma_byte_reader::SigmaByteRead;
use super::sigma_byte_writer::SigmaByteWrite;
use super::types::TypeCode;
use super::SigmaParsingError;
use super::SigmaSerializable;
use super::SigmaSerializeResult;

impl SigmaSerializable for MethodCall {
    fn sigma_serialize<W: SigmaByteWrite>(&self, w: &mut W) -> SigmaSerializeResult {
        self.method.obj_type.type_code().sigma_serialize(w)?;
        self.method.method_id().sigma_serialize(w)?;
        self.obj.sigma_serialize(w)?;
        self.args.sigma_serialize(w)?;
        for type_arg in &self.method.method_raw.explicit_type_args {
            // Should not fail as existence of explicit type args is checked in constructor
            let tpe = &self.explicit_type_args[type_arg];
            tpe.sigma_serialize(w)?;
        }
        Ok(())
    }

    fn sigma_parse<R: SigmaByteRead>(r: &mut R) -> Result<Self, SigmaParsingError> {
        let type_id_byte = r.get_u8()?;
        let method_id = MethodId::sigma_parse(r)?;
        let obj = Expr::sigma_parse(r)?;
        let args = Vec::<Expr>::sigma_parse(r)?;
        let type_id = TypeCode::parse(type_id_byte)?;
        let method = SMethod::from_ids(type_id, method_id)?;
        if r.tree_version() < method.method_raw.min_version {
            return Err(SoftForkError::UnknownMethodId(method_id, type_id.value()).into());
        }
        let arg_types = args.iter().map(|arg| arg.tpe()).collect();
        let method = method.specialize_for(obj.tpe(), arg_types)?;
        let explicit_type_args = method
            .method_raw
            .explicit_type_args
            .iter()
            .cloned()
            .zip(core::iter::from_fn(|| Some(SType::sigma_parse(r))))
            .map(|(tpe, res)| -> Result<(STypeVar, SType), SigmaParsingError> { Ok((tpe, res?)) })
            .collect::<Result<HashMap<STypeVar, SType>, _>>()?;
        Ok(MethodCall::with_type_args(
            obj,
            method,
            args,
            explicit_type_args,
        )?)
    }
}

#[cfg(test)]
#[cfg(feature = "arbitrary")]
#[allow(clippy::unwrap_used)]
mod tests {
    use alloc::vec;

    use crate::ergo_tree::ErgoTreeVersion;
    use crate::mir::constant::Constant;
    use crate::mir::expr::Expr;
    use crate::mir::method_call::MethodCall;
    use crate::serialization::{roundtrip_new_feature, sigma_serialize_roundtrip};
    use crate::types::stype::SType;
    use crate::types::stype_param::STypeVar;
    use crate::types::{scoll, sglobal};

    #[test]
    fn ser_roundtrip() {
        let mc: Expr = MethodCall::new(
            vec![1i64, 2i64].into(),
            scoll::INDEX_OF_METHOD
                .clone()
                .with_concrete_types(&[(STypeVar::t(), SType::SLong)].iter().cloned().collect()),
            vec![2i64.into(), 0i32.into()],
        )
        .unwrap()
        .into();
        assert_eq![sigma_serialize_roundtrip(&mc), mc];
    }
    // test that methodcalls that are added in later versions via soft-fork can't be parsed with older version
    #[test]
    fn versioned_roundtrip() {
        let mc: Expr = MethodCall::new(
            Expr::Global,
            sglobal::SERIALIZE_METHOD
                .clone()
                .specialize_for(SType::SGlobal, vec![SType::SInt])
                .unwrap(),
            vec![Constant::from(1i32).into()],
        )
        .unwrap()
        .into();
        roundtrip_new_feature(&mc, ErgoTreeVersion::V3);
    }

    #[test]
    fn truncated_unknown_type_hits_eof_not_soft_fork() {
        use crate::serialization::sigma_byte_reader;
        use crate::serialization::{SigmaParsingError, SigmaSerializable};
        use crate::soft_fork::IsSoftForkable;

        let mut r = sigma_byte_reader::from_bytes(&[0xff]);
        let err = MethodCall::sigma_parse(&mut r).unwrap_err();
        assert!(matches!(err, SigmaParsingError::Io(_)));
        assert!(!err.is_soft_fork());
    }

    #[test]
    fn min_version_checked_before_specialize() {
        use crate::serialization::sigma_byte_reader::{self, SigmaByteRead};
        use crate::serialization::{SigmaParsingError, SigmaSerializable};
        use crate::soft_fork::SoftForkError;

        // Wire bytes for Global.serialize (type 106, method 3, min_version V3) with mismatched receiver (Bool true) and 0 args
        let mut bytes = vec![
            sglobal::SERIALIZE_METHOD.obj_type.type_code().value(),
            sglobal::SERIALIZE_METHOD.method_id().0,
        ];
        bytes.extend(Expr::Const(true.into()).sigma_serialize_bytes().unwrap());
        bytes.push(0); // 0 args

        let mut r = sigma_byte_reader::from_bytes(&bytes);
        let err = r
            .with_tree_version(ErgoTreeVersion::V1, MethodCall::sigma_parse)
            .unwrap_err();
        assert!(matches!(
            err,
            SigmaParsingError::SoftForkError(SoftForkError::UnknownMethodId(_, _))
        ));
    }
}
