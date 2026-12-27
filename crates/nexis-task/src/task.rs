//! Task domain models.

use crate::workflow::{DefaultTaskWorkflow, TaskWorkflow, TransitionError, TransitionResult};
use nexis_protocol::timestamp::UtcTimestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Task lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Created,
    Assigned,
    InProgress,
    Blocked,
    Completed,
    Cancelled,
}

/// Task priority level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskPriority {
    Low,
    Medium,
    High,
    Urgent,
}

/// Origin of task creation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskSource {
    Manual,
    MeetingActionItem,
    DocComment,
    AiGenerated,
}

/// Task entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    /// Task identifier.
    pub id: Uuid,
    /// Owning tenant identifier.
    pub tenant_id: Uuid,
    /// Human-readable short task summary.
    pub title: String,
    /// Optional task details.
    pub description: Option<String>,
    /// Current lifecycle status.
    pub status: TaskStatus,
    /// Assigned member when available.
    pub assigned_to: Option<Uuid>,
    /// Reason explaining why task is currently blocked.
    pub block_reason: Option<String>,
    /// Relative importance of the task.
    pub priority: TaskPriority,
    /// Origin channel that created this task.
    pub source: TaskSource,
    /// Optional due date.
    pub due_at: Option<UtcTimestamp>,
    /// Creation timestamp.
    pub created_at: UtcTimestamp,
    /// Last mutation timestamp.
    pub updated_at: UtcTimestamp,
}

impl Task {
    /// Assign the task to a user and move it to `assigned`.
    pub fn assign_to(&mut self, user_id: Uuid) -> Result<TransitionResult, TransitionError> {
        let result = self.transition_to(TaskStatus::Assigned)?;
        self.assigned_to = Some(user_id);
        self.block_reason = None;
        Ok(result)
    }

    /// Start work by moving task to `in_progress`.
    pub fn start(&mut self) -> Result<TransitionResult, TransitionError> {
        let result = self.transition_to(TaskStatus::InProgress)?;
        self.block_reason = None;
        Ok(result)
    }

    /// Mark the task as completed.
    pub fn complete(&mut self) -> Result<TransitionResult, TransitionError> {
        let result = self.transition_to(TaskStatus::Completed)?;
        self.block_reason = None;
        Ok(result)
    }

    /// Move the task to `blocked` and record a non-empty reason.
    pub fn block(
        &mut self,
        reason: impl Into<String>,
    ) -> Result<TransitionResult, TransitionError> {
        let reason = reason.into();
        if reason.trim().is_empty() {
            return Err(TransitionError::InvalidBlockReason);
        }

        let result = self.transition_to(TaskStatus::Blocked)?;
        self.block_reason = Some(reason);
        Ok(result)
    }

    /// Cancel the task.
    pub fn cancel(&mut self) -> Result<TransitionResult, TransitionError> {
        let result = self.transition_to(TaskStatus::Cancelled)?;
        self.block_reason = None;
        Ok(result)
    }

    fn transition_to(&mut self, to: TaskStatus) -> Result<TransitionResult, TransitionError> {
        let workflow = DefaultTaskWorkflow;
        let result = workflow.transition(self.status, to)?;
        self.status = to;
        self.updated_at = UtcTimestamp::now_utc();
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::{Task, TaskPriority, TaskSource, TaskStatus};
    use crate::workflow::TransitionError;
    use nexis_protocol::timestamp::UtcTimestamp;
    use uuid::Uuid;

    fn make_task(status: TaskStatus) -> Task {
        let now = UtcTimestamp::now_utc();
        Task {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            title: "Task".to_string(),
            description: None,
            status,
            assigned_to: None,
            block_reason: None,
            priority: TaskPriority::Medium,
            source: TaskSource::Manual,
            due_at: None,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn assign_start_complete_happy_path() {
        let mut task = make_task(TaskStatus::Created);
        let user_id = Uuid::new_v4();

        task.assign_to(user_id).expect("assign should succeed");
        assert_eq!(task.status, TaskStatus::Assigned);
        assert_eq!(task.assigned_to, Some(user_id));

        task.start().expect("start should succeed");
        assert_eq!(task.status, TaskStatus::InProgress);

        task.complete().expect("complete should succeed");
        assert_eq!(task.status, TaskStatus::Completed);
        assert_eq!(task.assigned_to, Some(user_id));
        assert_eq!(task.block_reason, None);
    }

    #[test]
    fn resuming_blocked_task_clears_reason_without_side_effects() {
        let mut task = make_task(TaskStatus::Created);
        task.assign_to(Uuid::new_v4()).unwrap();
        task.start().unwrap();
        task.block("Waiting on review").unwrap();
        assert_eq!(task.status, TaskStatus::Blocked);
        assert_eq!(task.block_reason.as_deref(), Some("Waiting on review"));

        let resumed = task.start().unwrap();
        assert_eq!(resumed.from, TaskStatus::Blocked);
        assert_eq!(resumed.to, TaskStatus::InProgress);
        assert!(resumed.side_effects.is_empty());
        assert_eq!(task.status, TaskStatus::InProgress);
        assert_eq!(task.block_reason, None);
    }

    #[test]
    fn blank_block_reason_leaves_task_unchanged() {
        let mut task = make_task(TaskStatus::InProgress);
        let before = task.clone();
        let err = task.block(" \t\n").expect_err("blank reason should fail");
        assert_eq!(err, TransitionError::InvalidBlockReason);
        assert_eq!(task, before);
    }

    #[test]
    fn cancel_is_allowed_from_assigned() {
        let mut task = make_task(TaskStatus::Assigned);
        task.cancel().expect("cancel should succeed");
        assert_eq!(task.status, TaskStatus::Cancelled);
    }
}
