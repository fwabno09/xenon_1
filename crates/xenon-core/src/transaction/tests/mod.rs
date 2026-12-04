//! The transaction parser's tests, grouped by what they pin.

mod envelope;
mod op_set;
mod style_structure;
mod tables;

use super::*;

/// A real 32-hex ObjectId rendering to build targets out of. Its value
/// is irrelevant to this module (nothing here resolves it); its
/// *shape* is the whole point.
const HEX: &str = "0123456789abcdef0123456789abcdef";

fn one_op(json: &str) -> TxnOp {
    let mut ops = parse_transaction(json).expect("must parse");
    assert_eq!(ops.len(), 1, "expected exactly one op");
    ops.remove(0)
}
