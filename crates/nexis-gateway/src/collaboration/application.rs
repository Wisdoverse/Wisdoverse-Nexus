//! Application use cases for collaboration gateway routes.

use nexis_protocol::timestamp::UtcTimestamp;
use uuid::Uuid;

use super::domain::{
    validate_identifier, validate_required_text, validate_time_window,
    CollaborationValidationError, MAX_CONTENT_LEN, MAX_IDENTIFIER_LEN, MAX_NAME_LEN, MAX_TITLE_LEN,
};

pub(super) fn create_meeting_room(
    name: &str,
) -> Result<CreateMeetingRoomResult, CollaborationValidationError> {
    let name = validate_required_text("name", name, MAX_NAME_LEN)?;

    Ok(CreateMeetingRoomResult {
        room_id: format!("meeting_{}", Uuid::new_v4().simple()),
        name: name.to_owned(),
    })
}

pub(super) fn meeting_participant(
    room_id: &str,
    user_id: &str,
) -> Result<MeetingParticipantResult, CollaborationValidationError> {
    let room_id = validate_identifier("room_id", room_id, MAX_IDENTIFIER_LEN)?;
    let user_id = validate_identifier("user_id", user_id, MAX_IDENTIFIER_LEN)?;

    Ok(MeetingParticipantResult { room_id, user_id })
}

pub(super) fn create_document(
    title: &str,
) -> Result<CreateDocumentResult, CollaborationValidationError> {
    let title = validate_required_text("title", title, MAX_TITLE_LEN)?;

    Ok(CreateDocumentResult {
        document_id: format!("doc_{}", Uuid::new_v4().simple()),
        title: title.to_owned(),
    })
}

pub(super) fn sync_document(
    document_id: &str,
    content: &str,
) -> Result<DocumentContentResult, CollaborationValidationError> {
    let document_id = validate_identifier("document_id", document_id, MAX_IDENTIFIER_LEN)?;
    let content = validate_required_text("content", content, MAX_CONTENT_LEN)?;

    Ok(DocumentContentResult {
        document_id,
        content: content.to_owned(),
    })
}

pub(super) fn get_document_content(
    document_id: &str,
) -> Result<DocumentContentResult, CollaborationValidationError> {
    let document_id = validate_identifier("document_id", document_id, MAX_IDENTIFIER_LEN)?;

    Ok(DocumentContentResult {
        document_id,
        content: String::new(),
    })
}

pub(super) fn create_task(title: &str) -> Result<CreateTaskResult, CollaborationValidationError> {
    let title = validate_required_text("title", title, MAX_TITLE_LEN)?;

    Ok(CreateTaskResult {
        task_id: format!("task_{}", Uuid::new_v4().simple()),
        title: title.to_owned(),
    })
}

pub(super) fn assign_task(
    task_id: &str,
    assignee_id: &str,
) -> Result<TaskAssignmentResult, CollaborationValidationError> {
    let task_id = validate_identifier("task_id", task_id, MAX_IDENTIFIER_LEN)?;
    let assignee_id = validate_identifier("assignee_id", assignee_id, MAX_IDENTIFIER_LEN)?;

    Ok(TaskAssignmentResult {
        task_id,
        assignee_id,
    })
}

pub(super) fn complete_task(
    task_id: &str,
) -> Result<CompleteTaskResult, CollaborationValidationError> {
    let task_id = validate_identifier("task_id", task_id, MAX_IDENTIFIER_LEN)?;

    Ok(CompleteTaskResult {
        task_id,
        status: "completed".to_string(),
    })
}

pub(super) fn create_calendar_event(
    title: &str,
    starts_at: UtcTimestamp,
    ends_at: UtcTimestamp,
) -> Result<CreateCalendarEventResult, CollaborationValidationError> {
    let title = validate_required_text("title", title, MAX_TITLE_LEN)?;
    validate_time_window(starts_at, ends_at)?;

    Ok(CreateCalendarEventResult {
        event_id: format!("event_{}", Uuid::new_v4().simple()),
        title: title.to_owned(),
    })
}

pub(super) fn check_calendar_conflicts(
    starts_at: UtcTimestamp,
    ends_at: UtcTimestamp,
) -> Result<ConflictCheckResult, CollaborationValidationError> {
    validate_time_window(starts_at, ends_at)?;

    Ok(ConflictCheckResult {
        has_conflicts: false,
    })
}

#[derive(Debug, Clone)]
pub struct CreateMeetingRoomResult {
    pub room_id: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct MeetingParticipantResult {
    pub room_id: String,
    pub user_id: String,
}

#[derive(Debug, Clone)]
pub struct CreateDocumentResult {
    pub document_id: String,
    pub title: String,
}

#[derive(Debug, Clone)]
pub struct DocumentContentResult {
    pub document_id: String,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct CreateTaskResult {
    pub task_id: String,
    pub title: String,
}

#[derive(Debug, Clone)]
pub struct TaskAssignmentResult {
    pub task_id: String,
    pub assignee_id: String,
}

#[derive(Debug, Clone)]
pub struct CompleteTaskResult {
    pub task_id: String,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct CreateCalendarEventResult {
    pub event_id: String,
    pub title: String,
}

#[derive(Debug, Clone, Copy)]
pub struct ConflictCheckResult {
    pub has_conflicts: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_meeting_room_trims_valid_name() {
        let result = create_meeting_room(" daily ").expect("meeting room should be created");

        assert!(result.room_id.starts_with("meeting_"));
        assert_eq!(result.name, "daily");
    }

    #[test]
    fn create_calendar_event_rejects_invalid_time_window() {
        let starts_at = "2026-03-04T11:00:00Z".parse().unwrap();
        let ends_at = "2026-03-04T10:00:00Z".parse().unwrap();

        let error = create_calendar_event("Design review", starts_at, ends_at).unwrap_err();

        assert_eq!(
            error.into_message(),
            "starts_at must be earlier than ends_at"
        );
    }
}
