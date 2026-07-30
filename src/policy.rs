use crate::candidate::{CandidateSource, RiskLevel};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Confirmation {
    NormalAi,
    HighRisk,
    FinalHighRiskAi,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionPolicy {
    pub confirmations: &'static [Confirmation],
    pub may_auto_execute: bool,
}

const NONE: &[Confirmation] = &[];
const AI_NORMAL: &[Confirmation] = &[Confirmation::NormalAi];
const LOCAL_HIGH: &[Confirmation] = &[Confirmation::HighRisk];
const AI_HIGH: &[Confirmation] = &[Confirmation::NormalAi, Confirmation::FinalHighRiskAi];

pub fn policy_for(source: &CandidateSource, risk: RiskLevel) -> ExecutionPolicy {
    match (source.is_local(), risk) {
        (true, RiskLevel::Normal) => ExecutionPolicy {
            confirmations: NONE,
            may_auto_execute: true,
        },
        (true, RiskLevel::High) => ExecutionPolicy {
            confirmations: LOCAL_HIGH,
            may_auto_execute: false,
        },
        (false, RiskLevel::Normal) => ExecutionPolicy {
            confirmations: AI_NORMAL,
            may_auto_execute: false,
        },
        (false, RiskLevel::High) => ExecutionPolicy {
            confirmations: AI_HIGH,
            may_auto_execute: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_confirmation_matrix_is_centralized() {
        let local = CandidateSource::Local(crate::candidate::LocalSource::BundledRule(
            "test".to_owned(),
        ));
        let ai = CandidateSource::Ai("test".to_owned());
        let adaptive = CandidateSource::Local(crate::candidate::LocalSource::Adaptive {
            provider: "usage".to_owned(),
            operator: "option-typo".to_owned(),
            executable: "example".to_owned(),
        });
        assert_eq!(policy_for(&local, RiskLevel::Normal).confirmations.len(), 0);
        assert_eq!(policy_for(&local, RiskLevel::High).confirmations.len(), 1);
        assert_eq!(policy_for(&ai, RiskLevel::Normal).confirmations.len(), 1);
        assert_eq!(policy_for(&ai, RiskLevel::High).confirmations.len(), 2);
        assert!(policy_for(&local, RiskLevel::Normal).may_auto_execute);
        assert_eq!(
            policy_for(&adaptive, RiskLevel::Normal).confirmations.len(),
            0
        );
        assert_eq!(
            policy_for(&adaptive, RiskLevel::High).confirmations.len(),
            1
        );
        assert!(!policy_for(&ai, RiskLevel::Normal).may_auto_execute);
    }
}
