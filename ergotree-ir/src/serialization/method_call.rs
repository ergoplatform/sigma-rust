use hashbrown::HashMap;

use alloc::vec::Vec;

use crate::mir::expr::Expr;
use crate::mir::method_call::MethodCall;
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
        let type_id = TypeCode::sigma_parse(r)?;
        let method_id = MethodId::sigma_parse(r)?;
        let obj = Expr::sigma_parse(r)?;
        let args = Vec::<Expr>::sigma_parse(r)?;
        let arg_types: Vec<SType> = args.iter().map(|arg| arg.tpe()).collect();
        let method =
            SMethod::from_ids(type_id, method_id)?.specialize_for(obj.tpe(), arg_types.clone())?;
        if r.tree_version() < method.method_raw.min_version {
            return Err(SigmaParsingError::UnknownMethodId(
                method_id,
                type_id.value(),
            ));
        }
        let explicit_type_args = method
            .method_raw
            .explicit_type_args
            .iter()
            .cloned()
            .zip(core::iter::from_fn(|| Some(SType::sigma_parse(r))))
            .map(|(tpe, res)| -> Result<(STypeVar, SType), SigmaParsingError> { Ok((tpe, res?)) })
            .collect::<Result<HashMap<STypeVar, SType>, _>>()?;
        // sigmastate applies explicit type args before specializing from the arguments.
        // Until that order is implemented here, reject explicit type args that the
        // arguments contradict (e.g. Global.some[Long](1: Int)) instead of typing the
        // call from the arguments.
        if !explicit_type_args.is_empty() {
            let explicit_first = SMethod::from_ids(type_id, method_id)?
                .with_concrete_types(&explicit_type_args)
                .specialize_for(obj.tpe(), arg_types);
            let args_first = method.clone().with_concrete_types(&explicit_type_args);
            if !matches!(&explicit_first, Ok(m) if m.tpe() == args_first.tpe()) {
                return Err(SigmaParsingError::Misc(format!(
                    "MethodCall: explicit type args {:?} contradict the argument types of {}",
                    explicit_type_args,
                    method.name()
                )));
            }
        }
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
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod global_some_type_arg_tests {
    use crate::ergo_tree::ErgoTreeVersion;
    use crate::mir::expr::Expr;
    use crate::serialization::sigma_byte_reader::{from_bytes, SigmaByteRead};
    use crate::serialization::{SigmaParsingError, SigmaSerializable};
    use crate::types::stype::SType;

    fn parse_v3(bytes: &[u8]) -> Result<Expr, SigmaParsingError> {
        from_bytes(bytes).with_tree_version(ErgoTreeVersion::V3, Expr::sigma_parse)
    }

    // sigmastate 6.0.7 SGlobalMethods.someMethod declares explicit type arg T and
    // MethodCallSerializer writes it after the args: some[Int](1) = dc6a09dd01040204
    #[test]
    fn some_reads_and_writes_explicit_type_arg() {
        let scala = [0xdc, 0x6a, 0x09, 0xdd, 0x01, 0x04, 0x02, 0x04];
        let expr = parse_v3(&scala).unwrap();
        assert_eq!(expr.tpe(), SType::SOption(SType::SInt.into()));
        assert_eq!(expr.sigma_serialize_bytes().unwrap(), scala);
    }

    // without the type arg the bytes are truncated for sigmastate (BufferUnderflowException)
    #[test]
    fn some_without_type_arg_is_rejected() {
        let short = [0xdc, 0x6a, 0x09, 0xdd, 0x01, 0x04, 0x02];
        assert!(parse_v3(&short).is_err());
    }

    // some[Long](1: Int): sigmastate applies the explicit type first and types the call
    // Option[Long]; sigma-rust would type it from the argument as Option[Int]. Until the
    // explicit-type-first order is implemented, such calls are rejected.
    #[test]
    fn some_with_type_arg_contradicting_arg_is_rejected() {
        let mismatched = [0xdc, 0x6a, 0x09, 0xdd, 0x01, 0x04, 0x02, 0x05];
        assert!(parse_v3(&mismatched).is_err());
    }

    // Trees from the sigmastate 6.0.7 JVM runs on #1006 (all contain some[Long](1: Int)).
    // sigmastate rejects the first at parse and fails the next two at evaluation; without
    // the guard sigma-rust reduced them to true, false and true. None may parse here.
    #[test]
    fn some_mismatch_in_tree_does_not_parse() {
        let trees: [&[u8]; 3] = [
            // sigmaProp(Global.some[Long](1: Int).get == 1)
            &[
                0x0b, 0x0d, 0xd1, 0x93, 0xe4, 0xdc, 0x6a, 0x09, 0xdd, 0x01, 0x04, 0x02, 0x05, 0x04,
                0x02,
            ],
            // sigmaProp(Global.some[Long](1: Int).get == 1L)
            &[
                0x0b, 0x0d, 0xd1, 0x93, 0xe4, 0xdc, 0x6a, 0x09, 0xdd, 0x01, 0x04, 0x02, 0x05, 0x05,
                0x02,
            ],
            // sigmaProp(!(Global.some[Long](1: Int).get == 1L))
            &[
                0x0b, 0x0e, 0xd1, 0xef, 0x93, 0xe4, 0xdc, 0x6a, 0x09, 0xdd, 0x01, 0x04, 0x02, 0x05,
                0x05, 0x02,
            ],
        ];
        for bytes in trees {
            let tree = crate::ergo_tree::ErgoTree::sigma_parse_bytes(bytes);
            assert!(tree.map_or(true, |t| t.proposition().is_err()));
        }
    }

    // sigmastate reduces some[Long](1: Int).isDefined to true. The guard rejects it until
    // the explicit-type-first order is implemented (fail-safe under-acceptance).
    #[test]
    fn some_mismatch_is_defined_is_rejected_for_now() {
        let tree = crate::ergo_tree::ErgoTree::sigma_parse_bytes(&[
            0x0b, 0x0a, 0xd1, 0xe6, 0xdc, 0x6a, 0x09, 0xdd, 0x01, 0x04, 0x02, 0x05,
        ]);
        assert!(tree.map_or(true, |t| t.proposition().is_err()));
    }

    // The other explicit-type mismatches that sigmastate 6.0.7 reduces to true with
    // .isDefined (cafebedouin's review on #1006). Rejected for now, like the one above.
    #[test]
    fn other_some_mismatches_is_defined_are_rejected_for_now() {
        let trees: [&[u8]; 3] = [
            // sigmaProp(Global.some[Int](1L).isDefined)
            &[
                0x0b, 0x0a, 0xd1, 0xe6, 0xdc, 0x6a, 0x09, 0xdd, 0x01, 0x05, 0x02, 0x04,
            ],
            // sigmaProp(Global.some[Coll[Byte]](1).isDefined)
            &[
                0x0b, 0x0a, 0xd1, 0xe6, 0xdc, 0x6a, 0x09, 0xdd, 0x01, 0x04, 0x02, 0x0e,
            ],
            // sigmaProp(Global.some[(Int, Long)]((1, 2): (Int, Int)).isDefined)
            &[
                0x0b, 0x0c, 0xd1, 0xe6, 0xdc, 0x6a, 0x09, 0xdd, 0x01, 0x58, 0x02, 0x04, 0x40, 0x05,
            ],
        ];
        for bytes in trees {
            let tree = crate::ergo_tree::ErgoTree::sigma_parse_bytes(bytes);
            assert!(tree.map_or(true, |t| t.proposition().is_err()));
        }
    }
}
