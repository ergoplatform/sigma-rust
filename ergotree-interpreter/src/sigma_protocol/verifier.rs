//! Verifier

use super::dht_protocol;
use super::dht_protocol::FirstDhTupleProverMessage;
use super::fiat_shamir::FiatShamirTreeSerializationError;
use super::prover::ProofBytes;
use super::sig_serializer::SigParsingError;
use super::unchecked_tree::UncheckedDhTuple;
use super::{
    dlog_protocol,
    fiat_shamir::{fiat_shamir_hash_fn, fiat_shamir_tree_to_bytes},
    sig_serializer::parse_sig_compute_challenges,
    unchecked_tree::{UncheckedLeaf, UncheckedSchnorr},
    SigmaBoolean, UncheckedTree,
};
use crate::eval::env::Env;
use crate::eval::EvalError;
use crate::eval::{reduce_to_crypto, ReductionDiagnosticInfo};
use crate::sigma_protocol::check_soft_fork_condition;
use dlog_protocol::FirstDlogProverMessage;
use ergotree_ir::chain::context::Context;
use ergotree_ir::ergo_tree::ErgoTree;
use ergotree_ir::ergo_tree::ErgoTreeError;

use derive_more::From;
use thiserror::Error;

/// Errors on proof verification
#[derive(Error, Debug, From)]
pub enum VerifierError {
    /// Failed to parse ErgoTree from bytes
    #[error("ErgoTreeError: {0}")]
    ErgoTreeError(#[source] ErgoTreeError),
    /// Failed to evaluate ErgoTree
    #[error("EvalError: {0}")]
    EvalError(#[source] EvalError),
    /// Signature parsing error
    #[error("SigParsingError: {0}")]
    SigParsingError(SigParsingError),
    /// Error while tree serialization for Fiat-Shamir hash
    #[error("Fiat-Shamir tree serialization error: {0}")]
    FiatShamirTreeSerializationError(FiatShamirTreeSerializationError),
}

/// Result of Box.ergoTree verification procedure (see `verify` method).
#[derive(Debug, Clone)]
pub struct VerificationResult {
    /// result of SigmaProp condition verification via sigma protocol
    pub result: bool,
    /// estimated cost of contract execution
    pub cost: u64,
    /// Diagnostic information about the reduction (pretty printed expr and/or env)
    pub diag: ReductionDiagnosticInfo,
}

/// Verifier for the proofs generater by [`super::prover::Prover`]
pub trait Verifier {
    /// Executes the script in a given context.
    /// Step 1: Deserialize context variables
    /// Step 2: Evaluate expression and produce SigmaProp value, which is zero-knowledge statement (see also `SigmaBoolean`).
    /// Step 3: Verify that the proof is presented to satisfy SigmaProp conditions.
    fn verify<'ctx>(
        &self,
        tree: &ErgoTree,
        ctx: &Context<'ctx>,
        proof: ProofBytes,
        message: &[u8],
    ) -> Result<VerificationResult, VerifierError> {
        if check_soft_fork_condition(tree, ctx)? {
            return Ok(VerificationResult {
                result: true,
                cost: 0,
                diag: ReductionDiagnosticInfo {
                    env: Env::empty(),
                    pretty_printed_expr: None,
                },
            });
        }
        let reduction_result = reduce_to_crypto(tree, ctx)?;
        let res: bool = match reduction_result.sigma_prop {
            SigmaBoolean::TrivialProp(b) => b,
            sb => {
                match proof {
                    ProofBytes::Empty => false,
                    ProofBytes::Some(proof_bytes) => {
                        // Perform Verifier Steps 1-3
                        let unchecked_tree = parse_sig_compute_challenges(&sb, proof_bytes)?;
                        // Perform Verifier Steps 4-6
                        check_commitments(unchecked_tree, message)?
                    }
                }
            }
        };
        Ok(VerificationResult {
            result: res,
            cost: 0,
            diag: reduction_result.diag,
        })
    }
}

/// Verify that the signature is presented to satisfy SigmaProp conditions.
pub fn verify_signature(
    sigma_tree: SigmaBoolean,
    message: &[u8],
    signature: &[u8],
) -> Result<bool, VerifierError> {
    let res: bool = match sigma_tree {
        SigmaBoolean::TrivialProp(b) => b,
        sb => {
            match signature {
                [] => false,
                _ => {
                    // Perform Verifier Steps 1-3
                    let unchecked_tree = parse_sig_compute_challenges(&sb, signature.to_vec())?;
                    // Perform Verifier Steps 4-6
                    check_commitments(unchecked_tree, message)?
                }
            }
        }
    };
    Ok(res)
}

/// Perform Verifier Steps 4-6
fn check_commitments(sp: UncheckedTree, message: &[u8]) -> Result<bool, VerifierError> {
    // Perform Verifier Step 4
    let new_root = compute_commitments(sp);
    let mut s = fiat_shamir_tree_to_bytes(&new_root.clone().into())?;
    s.extend_from_slice(message);
    // Verifier Steps 5-6: Convert the tree to a string `s` for input to the Fiat-Shamir hash function,
    // using the same conversion as the prover in 7
    // Accept the proof if the challenge at the root of the tree is equal to the Fiat-Shamir hash of `s`
    // (and, if applicable,  the associated data). Reject otherwise.
    let expected_challenge = fiat_shamir_hash_fn(s.as_slice());
    Ok(new_root.challenge() == expected_challenge.into())
}

/// Verifier Step 4: For every leaf node, compute the commitment a from the challenge e and response $z$,
/// per the verifier algorithm of the leaf's Sigma-protocol.
/// If the verifier algorithm of the Sigma-protocol for any of the leaves rejects, then reject the entire proof.
pub fn compute_commitments(sp: UncheckedTree) -> UncheckedTree {
    match sp {
        UncheckedTree::UncheckedLeaf(leaf) => match leaf {
            UncheckedLeaf::UncheckedSchnorr(sn) => {
                let a = dlog_protocol::interactive_prover::compute_commitment(
                    &sn.proposition,
                    &sn.challenge,
                    &sn.second_message,
                );
                UncheckedSchnorr {
                    commitment_opt: Some(FirstDlogProverMessage { a: a.into() }),
                    ..sn
                }
                .into()
            }
            UncheckedLeaf::UncheckedDhTuple(dh) => {
                let (a, b) = dht_protocol::interactive_prover::compute_commitment(
                    &dh.proposition,
                    &dh.challenge,
                    &dh.second_message,
                );
                UncheckedDhTuple {
                    commitment_opt: Some(FirstDhTupleProverMessage::new(a, b)),
                    ..dh
                }
                .into()
            }
        },
        UncheckedTree::UncheckedConjecture(conj) => conj
            .clone()
            .with_children(conj.children_ust().mapped(compute_commitments))
            .into(),
    }
}

/// Test Verifier implementation
pub struct TestVerifier;

impl Verifier for TestVerifier {}

#[allow(clippy::unwrap_used)]
#[allow(clippy::panic)]
#[cfg(test)]
#[cfg(feature = "arbitrary")]
mod tests {
    use core::convert::TryFrom;

    use crate::sigma_protocol::private_input::{DhTupleProverInput, DlogProverInput, PrivateInput};
    use crate::sigma_protocol::prover::hint::HintsBag;
    use crate::sigma_protocol::prover::{Prover, TestProver};

    use super::*;
    use ergotree_ir::ergo_tree::{ErgoTreeHeader, ErgoTreeVersion};
    use ergotree_ir::mir::atleast::Atleast;
    use ergotree_ir::mir::constant::{Constant, Literal};
    use ergotree_ir::mir::expr::Expr;
    use ergotree_ir::mir::sigma_and::SigmaAnd;
    use ergotree_ir::mir::sigma_or::SigmaOr;
    use ergotree_ir::mir::value::CollKind;
    use ergotree_ir::sigma_protocol::sigma_boolean::SigmaProp;
    use ergotree_ir::types::stype::SType;
    use proptest::collection::vec;
    use proptest::prelude::*;
    use sigma_test_util::force_any_val;

    fn proof_append_some_byte(proof: &ProofBytes) -> ProofBytes {
        match proof {
            ProofBytes::Empty => panic!(),
            ProofBytes::Some(bytes) => {
                let mut new_bytes = bytes.clone();
                new_bytes.push(1u8);
                ProofBytes::Some(new_bytes)
            }
        }
    }

    // Test that Verifier accepts an ErgoTree without evaluating it if its version is greater than what our interpreter can understand
    #[test]
    fn test_soft_fork() {
        let verifier = TestVerifier;
        let tree = ErgoTree::new(
            ErgoTreeHeader::new((u8::from(ErgoTreeVersion::MAX_SCRIPT_VERSION) + 1) | 0x08)
                .unwrap(),
            &Constant::from(SigmaProp::new(SigmaBoolean::TrivialProp(false))).into(),
        )
        .unwrap();
        let mut ctx = force_any_val::<Context>();
        ctx.pre_header.version = u8::from(ErgoTreeVersion::MAX_SCRIPT_VERSION) + 2;
        assert!(
            verifier
                .verify(&tree, &ctx, ProofBytes::Empty, &[])
                .unwrap()
                .result,
        );

        // If the ErgoTree version is higher than the activated version, the script is rejected
        ctx.pre_header.version = u8::from(ErgoTreeVersion::MAX_SCRIPT_VERSION) + 1;
        assert!(verifier
            .verify(&tree, &ctx, ProofBytes::Empty, &[])
            .is_err());

        // Even if the interpreter supports the tree version, reject if higher than activated version
        let supported_tree = ErgoTree::new(
            ErgoTreeHeader::v1(false),
            &Constant::from(SigmaProp::new(SigmaBoolean::TrivialProp(true))).into(),
        )
        .unwrap();
        ctx.pre_header.version = 1; // activated_script_version = V0
        assert!(verifier
            .verify(&supported_tree, &ctx, ProofBytes::Empty, &[])
            .is_err());
    }

    #[test]
    fn soft_fork_real_unparsed_tree_respects_chain_settings_in_shared_reduction() {
        use ergotree_ir::serialization::SigmaSerializable;
        use ergotree_ir::soft_fork::{RuleStatus, SigmaValidationSettings};
        let tree = ErgoTree::sigma_parse_bytes(&[0x0c, 0x01, 0xfb]).unwrap();
        assert!(matches!(tree, ErgoTree::Unparsed { .. }));
        let mut ctx = force_any_val::<Context>();
        ctx.pre_header.version = 5;
        assert!(reduce_to_crypto(&tree, &ctx).is_err());
        ctx.validation_settings =
            SigmaValidationSettings::default().updated(1002, RuleStatus::Changed(vec![0xfb]));
        assert_eq!(
            reduce_to_crypto(&tree, &ctx).unwrap().sigma_prop,
            SigmaBoolean::TrivialProp(true)
        );
        assert!(
            TestVerifier
                .verify(&tree, &ctx, ProofBytes::Empty, &[])
                .unwrap()
                .result
        );
        let prover = TestProver { secrets: vec![] };
        assert!(prover.prove(&tree, &ctx, &[], &HintsBag::empty()).is_ok());
        ctx.validation_settings =
            SigmaValidationSettings::default().updated(1002, RuleStatus::Changed(vec![0xfc]));
        assert!(TestVerifier
            .verify(&tree, &ctx, ProofBytes::Empty, &[])
            .is_err());
    }

    #[test]
    fn soft_fork_unsized_v0_tree_is_never_accepted() {
        use ergotree_ir::serialization::SigmaSerializable;
        use ergotree_ir::soft_fork::{RuleStatus, SigmaValidationSettings};
        let mut ctx = force_any_val::<Context>();
        ctx.pre_header.version = 5;
        let prover = TestProver { secrets: vec![] };
        for status in [RuleStatus::Changed(vec![0xfb]), RuleStatus::Replaced(1102)] {
            ctx.validation_settings = SigmaValidationSettings::default().updated(1002, status);
            // Byte preservation is required for box IDs even though execution must fail.
            let tree = ErgoTree::sigma_parse_bytes(&[0x00, 0xfb]).unwrap();
            assert!(matches!(tree, ErgoTree::Unparsed { .. }));
            assert_eq!(tree.sigma_serialize_bytes().unwrap(), vec![0x00, 0xfb]);
            assert!(reduce_to_crypto(&tree, &ctx).is_err());
            assert!(TestVerifier
                .verify(&tree, &ctx, ProofBytes::Empty, &[])
                .is_err());
            assert!(prover.prove(&tree, &ctx, &[], &HintsBag::empty()).is_err());
            // A sized V0 tree with the same opcode still follows voted settings.
            let sized = ErgoTree::sigma_parse_bytes(&[0x08, 0x01, 0xfb]).unwrap();
            assert_eq!(
                reduce_to_crypto(&sized, &ctx).unwrap().sigma_prop,
                SigmaBoolean::TrivialProp(true)
            );
            assert!(
                TestVerifier
                    .verify(&sized, &ctx, ProofBytes::Empty, &[])
                    .unwrap()
                    .result
            );
        }
    }

    #[test]
    fn soft_fork_direct_reduction_preserves_the_future_version_body() {
        let tree = ErgoTree::new(
            ErgoTreeHeader::new(0x0c).unwrap(),
            &Constant::from(SigmaProp::new(SigmaBoolean::TrivialProp(false))).into(),
        )
        .unwrap();
        let mut ctx = force_any_val::<Context>();
        ctx.pre_header.version = 4;
        assert!(reduce_to_crypto(&tree, &ctx).is_err());
        ctx.pre_header.version = 5;
        assert_eq!(
            reduce_to_crypto(&tree, &ctx).unwrap().sigma_prop,
            SigmaBoolean::TrivialProp(false)
        );
        // Acceptance is a verifier policy, not the raw reduction result.
        assert!(
            TestVerifier
                .verify(&tree, &ctx, ProofBytes::Empty, &[])
                .unwrap()
                .result
        );
        assert!(TestProver { secrets: vec![] }
            .prove(&tree, &ctx, &[], &HintsBag::empty())
            .is_err());
    }

    #[test]
    fn soft_fork_nonzero_unsized_headers_are_rejected() {
        use ergotree_ir::serialization::SigmaSerializable;
        for version in 1..=7 {
            assert!(ErgoTreeHeader::new(version).is_err());
            assert!(ErgoTree::sigma_parse_bytes(&[version, 0x08, 0xce]).is_err());
        }
    }

    #[test]
    fn soft_fork_unknown_method_type_requires_rule_1010() {
        use ergotree_ir::serialization::SigmaSerializable;
        use ergotree_ir::soft_fork::{RuleStatus, SigmaValidationSettings};
        let bytes = [0x08, 0x06, 0xdc, 0x6c, 0x01, 0xa7, 0x01, 0xa7];
        let tree = ErgoTree::sigma_parse_bytes(&bytes).unwrap();
        assert_eq!(tree.sigma_serialize_bytes().unwrap(), bytes);
        let mut ctx = force_any_val::<Context>();
        let prover = TestProver { secrets: vec![] };
        for activated in 1..=4 {
            ctx.pre_header.version = activated + 1;
            for (rule, status, accepted) in [
                (1010, RuleStatus::Changed(vec![108]), true),
                (1010, RuleStatus::Changed(vec![109]), false),
                (1008, RuleStatus::Replaced(1108), false),
                (1018, RuleStatus::Replaced(1118), false),
            ] {
                ctx.validation_settings = SigmaValidationSettings::default().updated(rule, status);
                assert_eq!(reduce_to_crypto(&tree, &ctx).is_ok(), accepted);
                assert_eq!(
                    TestVerifier
                        .verify(&tree, &ctx, ProofBytes::Empty, &[])
                        .map(|r| r.result)
                        .unwrap_or(false),
                    accepted
                );
                assert_eq!(
                    prover.prove(&tree, &ctx, &[], &HintsBag::empty()).is_ok(),
                    accepted
                );
            }
        }
    }

    proptest! {

        #![proptest_config(ProptestConfig::with_cases(16))]

        #[test]
        fn test_prover_verifier_p2pk(secret in any::<DlogProverInput>(), message in vec(any::<u8>(), 100..200)) {
            let pk = secret.public_image();
            let tree = ErgoTree::try_from(Expr::Const(pk.into())).unwrap();

            let prover = TestProver {
                secrets: vec![PrivateInput::DlogProverInput(secret)],
            };
            let res = prover.prove(&tree,
                &force_any_val::<Context>(),
                message.as_slice(),
                &HintsBag::empty());
            let proof = res.unwrap().proof;
            let verifier = TestVerifier;
            prop_assert_eq!(verifier.verify(&tree,
                                            &force_any_val::<Context>(),
                                            proof.clone(),
                                            message.as_slice())
                            .unwrap().result,
                            true);

            // possible to append bytes
            prop_assert_eq!(verifier.verify(&tree,
                                            &force_any_val::<Context>(),
                                            proof_append_some_byte(&proof),
                                            message.as_slice())
                            .unwrap().result,
                            true);

            // wrong message
            prop_assert_eq!(verifier.verify(&tree,
                                            &force_any_val::<Context>(),
                                            proof,
                                            vec![1u8; 100].as_slice())
                            .unwrap().result,
                            false);
        }

        #[test]
        fn test_prover_verifier_dht(secret in any::<DhTupleProverInput>(), message in vec(any::<u8>(), 100..200)) {
            let pk = secret.public_image().clone();
            let tree = ErgoTree::try_from(Expr::Const(pk.into())).unwrap();

            let prover = TestProver {
                secrets: vec![PrivateInput::DhTupleProverInput(secret)],
            };
            let res = prover.prove(&tree,
                &force_any_val::<Context>(),
                message.as_slice(),
                &HintsBag::empty());
            let proof = res.unwrap().proof;
            let verifier = TestVerifier;
            prop_assert_eq!(verifier.verify(&tree,
                                            &force_any_val::<Context>(),
                                            proof.clone(),
                                            message.as_slice())
                            .unwrap().result,
                            true);

            // possible to append bytes
            prop_assert_eq!(verifier.verify(&tree,
                                            &force_any_val::<Context>(),
                                            proof_append_some_byte(&proof),
                                            message.as_slice())
                            .unwrap().result,
                            true);

            // wrong message
            prop_assert_eq!(verifier.verify(&tree,
                                            &force_any_val::<Context>(),
                                            proof,
                                            vec![1u8; 100].as_slice())
                            .unwrap().result,
                            false);
        }

        #[test]
        fn test_prover_verifier_conj_and(secret1 in any::<PrivateInput>(),
                                         secret2 in any::<PrivateInput>(),
                                         message in vec(any::<u8>(), 100..200)) {
            let pk1 = secret1.public_image();
            let pk2 = secret2.public_image();
            let expr: Expr = SigmaAnd::new(vec![Expr::Const(pk1.into()), Expr::Const(pk2.into())])
                .unwrap()
                .into();
            let tree = ErgoTree::try_from(expr).unwrap();
            let prover = TestProver {
                secrets: vec![secret1, secret2],
            };
            let res = prover.prove(&tree,
                &force_any_val::<Context>(),
                message.as_slice(),
                &HintsBag::empty());
            let proof = res.unwrap().proof;
            let verifier = TestVerifier;
            let ver_res = verifier.verify(&tree,
                                          &force_any_val::<Context>(),
                                          proof,
                                          message.as_slice());
            prop_assert_eq!(ver_res.unwrap().result, true);
        }

        #[test]
        fn test_prover_verifier_conj_and_and(secret1 in any::<PrivateInput>(),
                                             secret2 in any::<PrivateInput>(),
                                             secret3 in any::<PrivateInput>(),
                                             message in vec(any::<u8>(), 100..200)) {
            let pk1 = secret1.public_image();
            let pk2 = secret2.public_image();
            let pk3 = secret3.public_image();
            let expr: Expr = SigmaAnd::new(vec![
                Expr::Const(pk1.into()),
                SigmaAnd::new(vec![Expr::Const(pk2.into()), Expr::Const(pk3.into())])
                    .unwrap()
                    .into(),
            ]).unwrap().into();
            let tree = ErgoTree::try_from(expr).unwrap();
            let prover = TestProver { secrets: vec![secret1, secret2, secret3] };
            let res = prover.prove(&tree,
                &force_any_val::<Context>(),
                message.as_slice(),
                &HintsBag::empty());
            let proof = res.unwrap().proof;
            let verifier = TestVerifier;
            let ver_res = verifier.verify(&tree,
                                          &force_any_val::<Context>(),
                                          proof,
                                          message.as_slice());
            prop_assert_eq!(ver_res.unwrap().result, true);
        }

        #[test]
        fn test_prover_verifier_conj_or(secret1 in any::<PrivateInput>(),
                                         secret2 in any::<PrivateInput>(),
                                         message in vec(any::<u8>(), 100..200)) {
            let pk1 = secret1.public_image();
            let pk2 = secret2.public_image();
            let expr: Expr = SigmaOr::new(vec![Expr::Const(pk1.into()), Expr::Const(pk2.into())])
                .unwrap()
                .into();
            let tree = ErgoTree::try_from(expr).unwrap();
            let secrets = vec![secret1, secret2];
            // any secret (out of 2) known to prover should be enough
            for secret in secrets {
                let prover = TestProver {
                    secrets: vec![secret.clone()],
                };
                let res = prover.prove(&tree,
                    &force_any_val::<Context>(),
                    message.as_slice(),
                    &HintsBag::empty());
                let proof = res.unwrap_or_else(|_| panic!("proof failed for secret: {:?}", secret)).proof;
                let verifier = TestVerifier;
                let ver_res = verifier.verify(&tree,
                                              &force_any_val::<Context>(),
                                              proof,
                                              message.as_slice());
                prop_assert_eq!(ver_res.unwrap().result, true, "verify failed on secret: {:?}", &secret);
            }
        }

        #[test]
        fn test_prover_verifier_conj_or_or(secret1 in any::<PrivateInput>(),
                                             secret2 in any::<PrivateInput>(),
                                             secret3 in any::<PrivateInput>(),
                                             message in vec(any::<u8>(), 100..200)) {
            let pk1 = secret1.public_image();
            let pk2 = secret2.public_image();
            let pk3 = secret3.public_image();
            let expr: Expr = SigmaOr::new(vec![
                Expr::Const(pk1.into()),
                SigmaOr::new(vec![Expr::Const(pk2.into()), Expr::Const(pk3.into())])
                    .unwrap()
                    .into(),
            ]).unwrap().into();
            let tree = ErgoTree::try_from(expr).unwrap();
            let secrets = vec![secret1, secret2, secret3];
            // any secret (out of 3) known to prover should be enough
            for secret in secrets {
                let prover = TestProver {
                    secrets: vec![secret.clone()],
                };
                let res = prover.prove(&tree,
                    &force_any_val::<Context>(),
                    message.as_slice(),
                    &HintsBag::empty());
                let proof = res.unwrap_or_else(|_| panic!("proof failed for secret: {:?}", secret)).proof;
                let verifier = TestVerifier;
                let ver_res = verifier.verify(&tree,
                                              &force_any_val::<Context>(),
                                              proof,
                                              message.as_slice());
                prop_assert_eq!(ver_res.unwrap().result, true, "verify failed on secret: {:?}", &secret);
            }
        }

        #[test]
        fn test_prover_verifier_atleast(secret1 in any::<DlogProverInput>(),
                                            secret2 in any::<DlogProverInput>(),
                                             secret3 in any::<DlogProverInput>(),
                                             message in vec(any::<u8>(), 100..200)) {
            let bound = Expr::Const(2i32.into());
            let inputs = Literal::Coll(
                CollKind::from_collection(
                    SType::SSigmaProp,
                    [
                        SigmaProp::from(secret1.public_image()).into(),
                        SigmaProp::from(secret2.public_image()).into(),
                        SigmaProp::from(secret3.public_image()).into(),
                    ],
                )
                .unwrap(),
            );
            let input = Constant {
                tpe: SType::SColl(SType::SSigmaProp.into()),
                v: inputs,
            }
            .into();
            let expr: Expr = Atleast::new(bound, input).unwrap().into();
            let tree = ErgoTree::try_from(expr).unwrap();
            let prover = TestProver {
                secrets: vec![secret1.into(), secret3.into()],
            };

            let res = prover.prove(&tree,
                &force_any_val::<Context>(),
                message.as_slice(),
                &HintsBag::empty());
            let proof = res.unwrap().proof;
            let verifier = TestVerifier;
            let ver_res = verifier.verify(&tree,
                &force_any_val::<Context>(),
                proof,
                message.as_slice());
            prop_assert_eq!(ver_res.unwrap().result, true)
        }
    }
}
