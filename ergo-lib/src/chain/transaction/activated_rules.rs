//! Consensus rules that the reference node applies from a fixed block height
use ergotree_ir::mir::constant::{Constant, Literal};
use ergotree_ir::serialization::SigmaSerializable;

use super::ergo_transaction::TxValidationError;
use super::storage_rent::STORAGE_EXTENSION_INDEX;
use super::Transaction;

/// First height of the checks in [`verify_data_inputs_and_rent_outputs`]: ergo
/// `ErgoTransaction.DataInputsUniquenessHeight` and
/// `ValidationRules.StorageRentDistinctOutputsActivationHeight`, the same on every network
pub(crate) const RULES_110_125_ACTIVATION_HEIGHT: u32 = 1_885_000;

/// Rule 110 (`txDataInputsUnique`): at most one data input repeats another. Rule 125
/// (`txRentDistinctOutputs`): the values of context variable 127 differ from input to input,
/// whether or not the input claims storage rent.
pub(crate) fn verify_data_inputs_and_rent_outputs(
    tx: &Transaction,
) -> Result<(), TxValidationError> {
    let data_inputs = || tx.data_inputs.iter().flatten();
    let count = data_inputs().count();
    let distinct = data_inputs()
        .map(|d| d.box_id)
        .collect::<hashbrown::HashSet<_>>()
        .len();
    if distinct + 1 < count {
        return Err(TxValidationError::RepeatedDataInputs(distinct, count));
    }
    let mut seen = hashbrown::HashSet::new();
    for (idx, input) in tx.inputs.iter().enumerate() {
        let extension = &input.spending_proof.extension;
        if let Some(value) = extension.values.get(&STORAGE_EXTENSION_INDEX) {
            // By number, whatever the integer type, as the reference does. No rent claim can use
            // another value; those repeat only as the same bytes, and the reference refuses more
            let key = match output_index(value) {
                Some(index) => Ok(index),
                None => Err(value.sigma_serialize_bytes()?),
            };
            if !seen.insert(key) {
                return Err(TxValidationError::RepeatedRentOutput(idx));
            }
        }
    }
    Ok(())
}

/// The number, if the value is a non-negative `Byte`, `Short`, `Int` or `Long` constant
#[allow(clippy::wildcard_enum_match_arm)]
fn output_index(value: &Constant) -> Option<i64> {
    let number = match value.v {
        Literal::Byte(n) => n.into(),
        Literal::Short(n) => n.into(),
        Literal::Int(n) => n.into(),
        Literal::Long(n) => n,
        _ => return None,
    };
    (number >= 0).then_some(number)
}

#[cfg(test)]
#[cfg(feature = "arbitrary")]
#[allow(clippy::unwrap_used)]
mod tests {
    use crate::chain::ergo_state_context::ErgoStateContext;
    use crate::chain::parameters::Parameters;
    use crate::chain::transaction::ergo_transaction::TxValidationError;
    use crate::chain::transaction::Transaction;
    use crate::wallet::tx_context::TransactionContext;
    use ergotree_ir::chain::ergo_box::ErgoBox;
    use ergotree_ir::serialization::SigmaSerializable;
    use sigma_test_util::force_any_val;

    #[test]
    fn repeated_data_inputs_and_rent_outputs_are_refused_from_height_1885000() {
        // rules 110 and 125: (accepted from the gate on, boxes spent, data boxes, transaction at
        // the height below the gate, transaction at the gate); verdicts of the ergo v6.0.9 jar
        let boxes = |hex: &str| {
            hex.split(',')
                .filter(|b| !b.is_empty())
                .map(|b| ErgoBox::sigma_parse_bytes(&base16::decode(b).unwrap()).unwrap())
                .collect::<Vec<_>>()
        };
        let mut state_context: ErgoStateContext = force_any_val();
        state_context.parameters = Parameters::default();
        state_context.pre_header.version = 4;
        for (accepted, spent, data, below, at) in [
            (
                // one data box listed three times
                false,
                "8094ebdc030008d3000000050505050505050505050505050505050505050505050505050505050505050500",
                "8094ebdc030008d3000000090909090909090909090909090909090909090909090909090909090909090900,8094ebdc030008d3000000090909090909090909090909090909090909090909090909090909090909090900,8094ebdc030008d3000000090909090909090909090909090909090909090909090909090909090909090900",
                "0137f7c8e73cdf49b671fe5ae9b1a31ab8192ee3bdc62a4bde00cf8ccee7f24af00000030cd5da9db78ac15f6422b32314449094b148f404bceb9a0d25028b09687d09960cd5da9db78ac15f6422b32314449094b148f404bceb9a0d25028b09687d09960cd5da9db78ac15f6422b32314449094b148f404bceb9a0d25028b09687d099600018094ebdc030008d3000000",
                "0137f7c8e73cdf49b671fe5ae9b1a31ab8192ee3bdc62a4bde00cf8ccee7f24af00000030cd5da9db78ac15f6422b32314449094b148f404bceb9a0d25028b09687d09960cd5da9db78ac15f6422b32314449094b148f404bceb9a0d25028b09687d09960cd5da9db78ac15f6422b32314449094b148f404bceb9a0d25028b09687d099600018094ebdc030008d3000000",
            ),
            (
                // the same box listed twice
                true,
                "8094ebdc030008d3000000050505050505050505050505050505050505050505050505050505050505050500",
                "8094ebdc030008d3000000090909090909090909090909090909090909090909090909090909090909090900,8094ebdc030008d3000000090909090909090909090909090909090909090909090909090909090909090900",
                "0137f7c8e73cdf49b671fe5ae9b1a31ab8192ee3bdc62a4bde00cf8ccee7f24af00000020cd5da9db78ac15f6422b32314449094b148f404bceb9a0d25028b09687d09960cd5da9db78ac15f6422b32314449094b148f404bceb9a0d25028b09687d099600018094ebdc030008d3000000",
                "0137f7c8e73cdf49b671fe5ae9b1a31ab8192ee3bdc62a4bde00cf8ccee7f24af00000020cd5da9db78ac15f6422b32314449094b148f404bceb9a0d25028b09687d09960cd5da9db78ac15f6422b32314449094b148f404bceb9a0d25028b09687d099600018094ebdc030008d3000000",
            ),
            (
                // two rent claims on output 0
                false,
                "8094ebdc030008d2000000060606060606060606060606060606060606060606060606060606060606060600,8094ebdc030008d2000000070707070707070707070707070707070707070707070707070707070707070700",
                "",
                "02497d0e41112e5195685be13a3125fe4ec454cfd325e7b4adb8f7785683e6751000017f0300cada6134987b574f0cf58bc0eb238fe8e28bbc831a444ad55a467d84a90dc91900017f030000000280b3ffc4030008d2c78673000080f5d6f4030008d3c786730000",
                "02497d0e41112e5195685be13a3125fe4ec454cfd325e7b4adb8f7785683e6751000017f0300cada6134987b574f0cf58bc0eb238fe8e28bbc831a444ad55a467d84a90dc91900017f030000000280b3ffc4030008d2c88673000080f5d6f4030008d3c886730000",
            ),
            (
                // one claim on each of two outputs
                true,
                "8094ebdc030008d2000000060606060606060606060606060606060606060606060606060606060606060600,8094ebdc030008d2000000070707070707070707070707070707070707070707070707070707070707070700",
                "",
                "02497d0e41112e5195685be13a3125fe4ec454cfd325e7b4adb8f7785683e6751000017f0300cada6134987b574f0cf58bc0eb238fe8e28bbc831a444ad55a467d84a90dc91900017f030200000380b3ffc4030008d2c78673000080b3ffc4030008d2c78673000080c2d72f0008d3c786730000",
                "02497d0e41112e5195685be13a3125fe4ec454cfd325e7b4adb8f7785683e6751000017f0300cada6134987b574f0cf58bc0eb238fe8e28bbc831a444ad55a467d84a90dc91900017f030200000380b3ffc4030008d2c88673000080b3ffc4030008d2c88673000080c2d72f0008d3c886730000",
            ),
            (
                // `0: Short` and `0: Int`, in inputs that claim no rent
                false,
                "8094ebdc030008d3e0fe720000060606060606060606060606060606060606060606060606060606060606060600,8094ebdc030008d3e0fe720000070707070707070707070707070707070707070707070707070707070707070700",
                "",
                "0253df3e779ccce83bb41b868bb5962e1c8fe37cf446bd3328463ed6375115366400017f030075ca97b6f86ecdca185020508f7e6d5f44c9e4b25427a8858974228bbb1651c700017f040000000180a8d6b9070008d3e0fe720000",
                "0253df3e779ccce83bb41b868bb5962e1c8fe37cf446bd3328463ed6375115366400017f030075ca97b6f86ecdca185020508f7e6d5f44c9e4b25427a8858974228bbb1651c700017f040000000180a8d6b9070008d3e0fe720000",
            ),
            (
                // `0: Int` and `0: BigInt`
                true,
                "8094ebdc030008d3e0fe720000060606060606060606060606060606060606060606060606060606060606060600,8094ebdc030008d3e0fe720000070707070707070707070707070707070707070707070707070707070707070700",
                "",
                "0253df3e779ccce83bb41b868bb5962e1c8fe37cf446bd3328463ed6375115366400017f040075ca97b6f86ecdca185020508f7e6d5f44c9e4b25427a8858974228bbb1651c700017f06010000000180a8d6b9070008d3e0fe720000",
                "0253df3e779ccce83bb41b868bb5962e1c8fe37cf446bd3328463ed6375115366400017f040075ca97b6f86ecdca185020508f7e6d5f44c9e4b25427a8858974228bbb1651c700017f06010000000180a8d6b9070008d3e0fe720000",
            ),
        ] {
            let mut validate = |height: u32, tx: &str| {
                let tx = Transaction::sigma_parse_bytes(&base16::decode(tx).unwrap()).unwrap();
                state_context.pre_header.height = height;
                TransactionContext::new(tx, boxes(spent), boxes(data))
                    .unwrap()
                    .validate(&state_context)
            };
            validate(1_884_999, below).unwrap();
            match validate(1_885_000, at) {
                Ok(_) => assert!(accepted, "{at}"),
                Err(e) => {
                    assert!(!accepted, "{at}: {e}");
                    let expected = if data.is_empty() {
                        matches!(e, TxValidationError::RepeatedRentOutput(1))
                    } else {
                        matches!(e, TxValidationError::RepeatedDataInputs(1, 3))
                    };
                    assert!(expected, "{e}");
                }
            }
        }
    }
}
