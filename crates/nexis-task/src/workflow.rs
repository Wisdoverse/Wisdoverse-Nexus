//! Task workflow state machine and transitions.

use crate::task::TaskStatus;
use thiserror::Error;

/// Side effects emitted by workflow transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionSideEffect {
    /// Notify assignee and watchers that task ownership changed.
    NotifyAssignment,
    /// Notify stakeholders that work is blocked.
    NotifyBlocked,
    /// Notify stakeholders that work has completed.
    NotifyCompleted,
    /// Notify stakeholders that work was cancelled.
    NotifyCancelled,
}

/// Result of applying a state transition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionResult {
    /// Previous task status.
    pub from: TaskStatus,
    /// New task status.
    pub to: TaskStatus,
    /// Notification or integration side effects emitted by this transition.
    pub side_effects: Vec<TransitionSideEffect>,
}

/// Error returned for invalid transitions.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum TransitionError {
    /// Transition is not permitted by the workflow state machine.
    #[error("invalid task transition: {from:?} -> {to:?}")]
    InvalidTransition { from: TaskStatus, to: TaskStatus },
    /// Block transition was requested without a meaningful reason.
    #[error("block reason cannot be empty")]
    InvalidBlockReason,
}

/// Task workflow contract.
pub trait TaskWorkflow {
    /// Validate and apply a transition from `from` to `to`.
    fn transition(
        &self,
        from: TaskStatus,
        to: TaskStatus,
    ) -> Result<TransitionResult, TransitionError>;
}

/// Default workflow implementation for task lifecycle transitions.
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultTaskWorkflow;

impl TaskWorkflow for DefaultTaskWorkflow {
    fn transition(
        &self,
        from: TaskStatus,
        to: TaskStatus,
    ) -> Result<TransitionResult, TransitionError> {
        if !is_allowed_transition(from, to) {
            return Err(TransitionError::InvalidTransition { from, to });
        }

        let mut side_effects = Vec::new();
        match to {
            TaskStatus::Assigned => side_effects.push(TransitionSideEffect::NotifyAssignment),
            TaskStatus::Blocked => side_effects.push(TransitionSideEffect::NotifyBlocked),
            TaskStatus::Completed => side_effects.push(TransitionSideEffect::NotifyCompleted),
            TaskStatus::Cancelled => side_effects.push(TransitionSideEffect::NotifyCancelled),
            TaskStatus::Created | TaskStatus::InProgress => {}
        }

        Ok(TransitionResult {
            from,
            to,
            side_effects,
        })
    }
}

fn is_allowed_transition(from: TaskStatus, to: TaskStatus) -> bool {
    matches!(
        (from, to),
        (TaskStatus::Created, TaskStatus::Assigned)
            | (TaskStatus::Created, TaskStatus::Cancelled)
            | (TaskStatus::Assigned, TaskStatus::InProgress)
            | (TaskStatus::Assigned, TaskStatus::Cancelled)
            | (TaskStatus::InProgress, TaskStatus::Completed)
            | (TaskStatus::InProgress, TaskStatus::Blocked)
            | (TaskStatus::InProgress, TaskStatus::Cancelled)
            | (TaskStatus::Blocked, TaskStatus::InProgress)
            | (TaskStatus::Blocked, TaskStatus::Cancelled)
    )
}

#[cfg(test)]
mod tests {
    use super::{DefaultTaskWorkflow, TaskWorkflow, TransitionError, TransitionResult};
    use crate::task::TaskStatus::{Assigned, Blocked, Cancelled, Completed, Created, InProgress};

    #[test]
    fn state_machine_matches_every_status_pair_and_notification() {
        use super::TransitionSideEffect::{
            NotifyAssignment, NotifyBlocked, NotifyCancelled, NotifyCompleted,
        };

        let statuses = [Created, Assigned, InProgress, Blocked, Completed, Cancelled];
        let quiet = Some(&[][..]);
        let assigned = Some(&[NotifyAssignment][..]);
        let blocked = Some(&[NotifyBlocked][..]);
        let completed = Some(&[NotifyCompleted][..]);
        let cancelled = Some(&[NotifyCancelled][..]);
        let expected = [
            [None, assigned, None, None, None, cancelled],
            [None, None, quiet, None, None, cancelled],
            [None, None, None, blocked, completed, cancelled],
            [None, None, quiet, None, None, cancelled],
            [None; 6],
            [None; 6],
        ];

        for (from, row) in statuses.into_iter().zip(expected) {
            for (to, effects) in statuses.into_iter().zip(row) {
                let expected_result = effects
                    .map(|side_effects| TransitionResult {
                        from,
                        to,
                        side_effects: side_effects.to_vec(),
                    })
                    .ok_or(TransitionError::InvalidTransition { from, to });
                assert_eq!(
                    DefaultTaskWorkflow.transition(from, to),
                    expected_result,
                    "{from:?} -> {to:?}"
                );
            }
        }
    }
}
