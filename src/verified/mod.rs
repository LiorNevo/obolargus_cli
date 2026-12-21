//! Verus-verified slices of the CLI.
//!
//! The first slice covers the process exit codes fixed by
//! `specs/001-boilerplate-submodules/contracts/cli-contract.md` §8.
//! Spec 045's `bx-wealth import --scan-only` test wiring exercises the
//! database environment without changing these documented exit codes.

use vstd::prelude::*;

verus! {

/// The documented CLI failure categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitKind {
    /// Infrastructure or unexpected failure.
    Infrastructure,
    /// Usage error.
    Usage,
    /// No value at the requested instant.
    NotFound,
    /// Verification failed.
    VerificationFailed,
}

/// The process exit code for `kind`.
pub fn exit_code(kind: ExitKind) -> (code: i32)
    ensures
        kind == ExitKind::Infrastructure ==> code == 1,
        kind == ExitKind::Usage ==> code == 2,
        kind == ExitKind::NotFound ==> code == 3,
        kind == ExitKind::VerificationFailed ==> code == 5,
{
    match kind {
        ExitKind::Infrastructure => 1,
        ExitKind::Usage => 2,
        ExitKind::NotFound => 3,
        ExitKind::VerificationFailed => 5,
    }
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_match_the_cli_contract() {
        assert_eq!(exit_code(ExitKind::Infrastructure), 1);
        assert_eq!(exit_code(ExitKind::Usage), 2);
        assert_eq!(exit_code(ExitKind::NotFound), 3);
        assert_eq!(exit_code(ExitKind::VerificationFailed), 5);
    }
}
