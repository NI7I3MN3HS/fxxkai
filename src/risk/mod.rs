use crate::candidate::RiskLevel;
use std::collections::BTreeSet;

mod lexer;
mod rules;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum RiskReason {
    FileRedirection,
    UnclassifiedShellSyntax,
    PrivilegeElevation,
    FilesystemDeletion,
    DiskMutation,
    RawDataWrite,
    PermissionMutation,
    FilesystemMutation,
    RemoteMutation,
    SystemStateMutation,
    DynamicShellEvaluation,
    DynamicCommandString,
    DynamicInterpreterString,
    ProcessTermination,
    RemoteFileDownload,
    PossibleRemoteFileDownload,
    InPlaceEdit,
    DirectDeviceAccess,
    DestructiveForceOption,
    RemotePipeToInterpreter,
    RepositoryClean,
    RepositoryDiscard,
    RemoteRepositoryForceUpdate,
    RepositoryStateDeletion,
    PackageStateMutation,
    ContainerStateMutation,
    UnterminatedSingleQuote,
    DanglingEscape,
    DynamicExpansion,
    UnterminatedDoubleQuote,
    ForbiddenControlCharacter,
    EmptyCommand,
    SourceHighRiskHint,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RiskAssessment {
    pub level: RiskLevel,
    pub reasons: Vec<RiskReason>,
}

impl RiskAssessment {
    fn normal() -> Self {
        Self {
            level: RiskLevel::Normal,
            reasons: Vec::new(),
        }
    }

    fn high(reasons: BTreeSet<RiskReason>) -> Self {
        Self {
            level: RiskLevel::High,
            reasons: reasons.into_iter().collect(),
        }
    }
}

pub fn classify(command: &str) -> RiskAssessment {
    let tokens = match lexer::lex(command) {
        Ok(tokens) => tokens,
        Err(reason) => {
            let mut reasons = BTreeSet::new();
            reasons.insert(reason);
            return RiskAssessment::high(reasons);
        }
    };
    let reasons = rules::classify(&tokens);
    if reasons.is_empty() {
        RiskAssessment::normal()
    } else {
        RiskAssessment::high(reasons)
    }
}

#[cfg(test)]
mod tests;
