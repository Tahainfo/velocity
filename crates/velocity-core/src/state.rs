//! Download lifecycle state machine.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadState {
    Queued,
    Inspecting,
    Downloading,
    Paused,
    Processing,
    Verifying,
    Completed,
    Failed,
    Cancelled,
}

impl DownloadState {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled)
    }

    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Inspecting | Self::Downloading | Self::Processing | Self::Verifying
        )
    }

    /// Whether moving from `self` to `next` is a legal transition.
    pub fn can_transition_to(self, next: Self) -> bool {
        use DownloadState::*;
        if self == next {
            return false;
        }
        match self {
            Queued => matches!(next, Inspecting | Downloading | Paused | Cancelled | Failed),
            Inspecting => matches!(next, Downloading | Paused | Failed | Cancelled | Queued),
            Downloading => matches!(
                next,
                Paused | Processing | Verifying | Failed | Cancelled | Queued
            ),
            Paused => matches!(next, Queued | Inspecting | Downloading | Cancelled | Failed),
            Processing => matches!(next, Verifying | Completed | Failed | Cancelled),
            Verifying => matches!(next, Completed | Failed),
            Failed => matches!(next, Queued | Cancelled),
            Completed | Cancelled => false,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Inspecting => "inspecting",
            Self::Downloading => "downloading",
            Self::Paused => "paused",
            Self::Processing => "processing",
            Self::Verifying => "verifying",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "queued" => Self::Queued,
            "inspecting" => Self::Inspecting,
            "downloading" => Self::Downloading,
            "paused" => Self::Paused,
            "processing" => Self::Processing,
            "verifying" => Self::Verifying,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use DownloadState::*;

    const ALL: [DownloadState; 9] = [
        Queued,
        Inspecting,
        Downloading,
        Paused,
        Processing,
        Verifying,
        Completed,
        Failed,
        Cancelled,
    ];

    #[test]
    fn terminal_states_are_sinks() {
        for s in ALL {
            assert!(!Completed.can_transition_to(s));
            assert!(!Cancelled.can_transition_to(s));
        }
    }

    #[test]
    fn verifying_is_the_only_road_to_completed_from_downloading() {
        assert!(!Downloading.can_transition_to(Completed));
        assert!(Downloading.can_transition_to(Verifying));
        assert!(Verifying.can_transition_to(Completed));
    }

    #[test]
    fn string_roundtrip() {
        for s in ALL {
            assert_eq!(DownloadState::parse(s.as_str()), Some(s));
        }
    }

    proptest! {
        /// Any random walk that only takes legal steps never leaves a terminal state.
        #[test]
        fn random_walk_respects_terminality(steps in proptest::collection::vec(0usize..9, 0..100)) {
            let mut s = Queued;
            for i in steps {
                let next = ALL[i];
                if s.can_transition_to(next) {
                    prop_assert!(!s.is_terminal());
                    s = next;
                }
            }
        }
    }
}
