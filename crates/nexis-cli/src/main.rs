use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use colored::Colorize;
use futures::StreamExt;
use nexis_ai::{AIProvider, AnthropicProvider, GenerateRequest, OpenAIProvider, StreamChunk};
use nexis_cli::{CliClient, CliError, RoomInfoResponse};
use rustyline::completion::Completer;
use rustyline::highlight::Highlighter;
use rustyline::hint::Hinter;
use rustyline::validate::Validator;
use rustyline::{Context, Editor, Helper};

const REPL_COMMANDS: &[&str] = &[
    "@ai",
    "create-room",
    "exit",
    "help",
    "invite-member",
    "join-room",
    "list-members",
    "list-rooms",
    "login",
    "logout",
    "quit",
    "reply",
    "search",
    "send",
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum ReplCommand {
    Login(String),
    Logout,
    CreateRoom(String),
    JoinRoom(String),
    Send(String, Option<String>),
    InviteMember(String, String),
    ListRooms,
    ListMembers,
    Search(String),
    Help,
    Ai(String),
    Exit,
    Empty,
    Unknown(String),
}

#[derive(Default)]
struct ReplHelper;

impl Helper for ReplHelper {}
impl Hinter for ReplHelper {
    type Hint = String;
}
impl Highlighter for ReplHelper {}
impl Validator for ReplHelper {}

impl Completer for ReplHelper {
    type Candidate = &'static str;

    fn complete(
        &self,
        line: &str,
        pos: usize,
        _ctx: &Context<'_>,
    ) -> rustyline::Result<(usize, Vec<Self::Candidate>)> {
        let pos = line.floor_char_boundary(pos);
        let input = &line[..pos];
        let prefix = input.rsplit(char::is_whitespace).next().unwrap_or_default();
        let start = pos - prefix.len();

        let candidates = REPL_COMMANDS
            .iter()
            .copied()
            .filter(|command| command.starts_with(prefix))
            .collect();
        Ok((start, candidates))
    }
}

fn parse_command(line: &str) -> ReplCommand {
    let line = line.trim();
    match line {
        "" => return ReplCommand::Empty,
        "exit" | "quit" => return ReplCommand::Exit,
        "help" | "?" => return ReplCommand::Help,
        "logout" => return ReplCommand::Logout,
        "list-rooms" => return ReplCommand::ListRooms,
        "list-members" => return ReplCommand::ListMembers,
        "@ai" => return ReplCommand::Unknown("usage: @ai <message>".to_string()),
        _ => {}
    }

    let (command, tail) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let tail = tail.trim();

    match command {
        "@ai" if line.starts_with("@ai ") => ReplCommand::Ai(tail.to_string()),
        "login" => ReplCommand::Login(tail.to_string()),
        "create-room" => ReplCommand::CreateRoom(tail.to_string()),
        "join-room" => ReplCommand::JoinRoom(tail.to_string()),
        "send" if !tail.is_empty() => ReplCommand::Send(tail.to_string(), None),
        "send" => ReplCommand::Unknown("usage: send <message>".to_string()),
        "search" if !tail.is_empty() => ReplCommand::Search(tail.to_string()),
        "search" => ReplCommand::Unknown("usage: search <query>".to_string()),
        "reply" | "invite-member" => match (command, tail.split_once(char::is_whitespace)) {
            ("reply", Some((message_id, message))) => {
                ReplCommand::Send(message.trim().to_string(), Some(message_id.to_string()))
            }
            (_, Some((room_id, member_id))) => {
                ReplCommand::InviteMember(room_id.to_string(), member_id.trim().to_string())
            }
            ("reply", None) => {
                ReplCommand::Unknown("usage: reply <message_id> <message>".to_string())
            }
            (_, None) => {
                ReplCommand::Unknown("usage: invite-member <room_id> <member_id>".to_string())
            }
        },
        _ => ReplCommand::Unknown(format!("unknown command: {line}")),
    }
}

fn help_text() -> String {
    [
        "Commands:",
        "  login <member_id>      Login as a member",
        "  logout                 Logout current member",
        "  create-room <name>     Create a room",
        "  join-room <room_id>    Join existing room",
        "  send <message>         Send message to current room",
        "  reply <message_id> <message>  Reply to a message",
        "  invite-member <room_id> <member_id>  Invite member to room",
        "  list-rooms             List known rooms",
        "  list-members           List members in current room",
        "  search <query>         Semantic search for messages",
        "  @ai <message>          Ask AI and stream response",
        "  help                   Show this help",
        "  exit | quit            Exit REPL",
    ]
    .join("\n")
}

#[derive(Debug)]
struct ReplState {
    member_id: Option<String>,
    current_room: Option<String>,
    known_rooms: BTreeMap<String, String>,
    client: CliClient,
}

impl ReplState {
    fn server() -> String {
        std::env::var("NEXIS_SERVER").unwrap_or_else(|_| "http://127.0.0.1:8080".to_string())
    }

    fn new() -> Self {
        Self {
            member_id: None,
            current_room: None,
            known_rooms: BTreeMap::new(),
            client: CliClient::new(Self::server()),
        }
    }
}

#[tokio::main]
async fn main() {
    if std::env::args().count() > 1 {
        let cli = nexis_cli::Cli::parse();
        match nexis_cli::run(cli).await {
            Ok(output) => {
                println!("{output}");
            }
            Err(err) => {
                eprintln!("error: {err}");
                std::process::exit(1);
            }
        }
        return;
    }

    let mut editor = match Editor::<ReplHelper, rustyline::history::DefaultHistory>::new() {
        Ok(editor) => editor,
        Err(err) => {
            eprintln!("error: failed to start REPL: {err}");
            std::process::exit(1);
        }
    };
    editor.set_helper(Some(ReplHelper));
    let history = history_file();
    let _ = editor.load_history(&history);

    let mut state = ReplState::new();
    println!(
        "{}",
        "Wisdoverse Nexus CLI interactive mode. Type `help`.".bright_green()
    );
    loop {
        match editor.readline("nexis> ") {
            Ok(line) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let _ = editor.add_history_entry(trimmed);
                match run_repl_command(&mut state, parse_command(trimmed)).await {
                    Ok(should_exit) => {
                        if should_exit {
                            break;
                        }
                    }
                    Err(err) => eprintln!("{} {}", "error:".red(), err),
                }
            }
            Err(rustyline::error::ReadlineError::Interrupted)
            | Err(rustyline::error::ReadlineError::Eof) => {
                println!();
                break;
            }
            Err(err) => {
                eprintln!("{} {err}", "error:".red());
                break;
            }
        }
    }

    if let Err(err) = editor.save_history(&history) {
        eprintln!("{} failed to save history: {err}", "warning:".yellow());
    }
}

async fn run_repl_command(state: &mut ReplState, command: ReplCommand) -> Result<bool, CliError> {
    match command {
        ReplCommand::Login(member_id) => {
            if member_id.is_empty()
                || state.member_id.is_some()
                || std::env::var_os("NEXIS_CLI_TOKEN").is_some()
            {
                *state = ReplState::new();
            }
            if member_id.is_empty() {
                return Err(CliError::InvalidArgument("usage: login <member_id>".into()));
            }
            state.client = CliClient::from_env(ReplState::server(), Some(&member_id)).await?;
            state.member_id = Some(member_id.clone());
            println!("{} {}", "logged in as".green(), member_id.cyan());
        }
        ReplCommand::Logout => {
            *state = ReplState::new();
            println!("{}", "logged out".green());
        }
        ReplCommand::CreateRoom(name) => {
            state.current_room = None;
            let created = state.client.create_room(name, None).await?;
            state
                .known_rooms
                .insert(created.id.clone(), created.name.clone());
            state.current_room = Some(created.id.clone());
            println!(
                "{} {} ({})",
                "room created:".green(),
                created.id.cyan(),
                created.name
            );
        }
        ReplCommand::JoinRoom(room_id) => {
            state.current_room = None;
            let room = state.client.get_room(&room_id).await?;
            state.known_rooms.insert(room.id.clone(), room.name.clone());
            state.current_room = Some(room.id.clone());
            println!("{} {}", "joined room".green(), room.id.cyan());
        }
        ReplCommand::Send(message, reply_to) => {
            let command = if reply_to.is_some() { "reply" } else { "send" };
            let member_id = state.member_id.as_ref().ok_or_else(|| {
                CliError::InvalidArgument(format!("login required before `{command}`"))
            })?;
            let room_id = state.current_room.as_ref().ok_or_else(|| {
                CliError::InvalidArgument(format!("join-room required before `{command}`"))
            })?;
            let sent = state
                .client
                .send_message_with_reply(
                    room_id.clone(),
                    member_id.clone(),
                    message,
                    reply_to.clone(),
                )
                .await?;
            let suffix = reply_to
                .map(|id| format!(" (reply to {id})"))
                .unwrap_or_default();
            println!("{} {}{suffix}", "message sent:".green(), sent.id.cyan());
        }
        ReplCommand::InviteMember(room_id, member_id) => {
            let _ = state.member_id.as_deref().ok_or_else(|| {
                CliError::InvalidArgument("login required before `invite-member`".to_string())
            })?;
            let _result = state.client.invite_member(&room_id, &member_id).await?;
            println!(
                "{} {} to room {}",
                "invited".green(),
                member_id.cyan(),
                room_id.cyan()
            );
        }
        ReplCommand::ListRooms => {
            if state.known_rooms.is_empty() {
                println!("{}", "no known rooms yet".yellow());
            } else {
                for (room_id, room_name) in &state.known_rooms {
                    let marker = if state.current_room.as_deref() == Some(room_id.as_str()) {
                        "*"
                    } else {
                        " "
                    };
                    println!("{marker} {room_id} ({room_name})");
                }
            }
        }
        ReplCommand::ListMembers => {
            let room_id = state.current_room.as_deref().ok_or_else(|| {
                CliError::InvalidArgument("join-room required before `list-members`".to_string())
            })?;
            let room = state.client.get_room(room_id).await?;
            print_members(&room, state.member_id.as_deref());
        }
        ReplCommand::Search(query) => {
            let room_id = nexis_cli::parse_room_filter(state.current_room.as_deref())?;
            let response = state.client.search(&query, 10, room_id, None).await?;
            println!(
                "{}",
                format!("Search results for: {}", response.query).bright_blue()
            );
            if response.results.is_empty() {
                println!("{}", "No results found.".yellow());
            } else {
                for (i, result) in response.results.iter().enumerate() {
                    println!(
                        "{}. {} [score: {:.3}]",
                        (i + 1).to_string().cyan(),
                        result.content.chars().take(80).collect::<String>(),
                        result.score
                    );
                    if let Some(room_id) = result.room_id {
                        println!("   {}", format!("Room: {}", room_id).dimmed());
                    }
                }
                println!("{}", format!("Total: {} results", response.total).green());
            }
        }
        ReplCommand::Help => {
            println!("{}", help_text().bright_blue());
        }
        ReplCommand::Ai(prompt) => {
            let room_id = state.current_room.as_deref().ok_or_else(|| {
                CliError::InvalidArgument("join-room required before `@ai`".to_string())
            })?;
            let reply = stream_ai_response(&prompt).await?;
            if std::env::var_os("NEXIS_CLI_TOKEN").is_some() {
                // A gateway token would publish the model's answer as the human member.
                println!("Local preview only. Use `send` to share a reviewed response.");
                return Ok(false);
            }
            let ai_sender = std::env::var("NEXIS_AI_MEMBER")
                .unwrap_or_else(|_| "nexis:ai:assistant".to_string());
            let _ = state
                .client
                .send_message(room_id.to_string(), ai_sender, reply)
                .await?;
        }
        ReplCommand::Exit => {
            println!("{}", "bye".bright_green());
            return Ok(true);
        }
        ReplCommand::Empty => {}
        ReplCommand::Unknown(message) => {
            println!("{} {message}", "warning:".yellow());
            println!("{}", "Type `help` for available commands.".yellow());
        }
    }

    Ok(false)
}

fn print_members(room: &RoomInfoResponse, current_member: Option<&str>) {
    let mut members = BTreeSet::new();
    if let Some(member) = current_member {
        members.insert(member.to_string());
    }
    for msg in &room.messages {
        members.insert(msg.sender.clone());
    }

    if members.is_empty() {
        println!("{}", "no members in room".yellow());
        return;
    }

    for member in members {
        println!("- {member}");
    }
}

async fn stream_ai_response(prompt: &str) -> Result<String, CliError> {
    let provider_name = std::env::var("NEXIS_AI_PROVIDER").unwrap_or_else(|_| "openai".to_string());
    let provider: Arc<dyn AIProvider> = match provider_name.as_str() {
        "openai" => Arc::new(OpenAIProvider::from_env()),
        "anthropic" => Arc::new(AnthropicProvider::from_env()),
        other => {
            return Err(CliError::InvalidArgument(format!(
                "unsupported AI provider `{other}`"
            )));
        }
    };

    let request = GenerateRequest {
        prompt: prompt.to_string(),
        model: std::env::var("NEXIS_AI_MODEL").ok(),
        max_tokens: Some(300),
        temperature: Some(0.7),
        metadata: None,
    };

    let mut stream = provider
        .generate_stream(request)
        .await
        .map_err(|err| CliError::HttpTransport(err.to_string()))?;

    println!("{}", "AI:".bright_magenta());
    let mut response = String::new();
    while let Some(chunk) = stream.next().await {
        match chunk.map_err(|err| CliError::HttpTransport(err.to_string()))? {
            StreamChunk::Delta { text } => {
                response.push_str(&text);
                print!("{text}");
                let _ = io::stdout().flush();
            }
            StreamChunk::Done => {}
        }
    }
    println!();
    Ok(response)
}

fn history_file() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".nexis-cli-history");
    }
    PathBuf::from(".nexis-cli-history")
}

#[cfg(test)]
mod tests {
    use rustyline::completion::{Candidate, Completer};
    use rustyline::history::DefaultHistory;
    use rustyline::Context;

    use super::{
        help_text, parse_command, run_repl_command, CliError, ReplCommand, ReplHelper, ReplState,
    };

    #[test]
    fn parse_send_uses_message_tail() {
        let command = parse_command("send hello world");
        assert_eq!(command, ReplCommand::Send("hello world".to_string(), None));
    }

    #[test]
    fn parse_ai_command() {
        let command = parse_command("@ai summarize this");
        assert_eq!(command, ReplCommand::Ai("summarize this".to_string()));
    }

    #[test]
    fn parse_ai_requires_a_literal_space_before_the_message() {
        assert_eq!(
            parse_command("@ai"),
            ReplCommand::Unknown("usage: @ai <message>".to_string())
        );
        for separator in ['\t', '\u{a0}', '\u{3000}'] {
            let line = format!("@ai{separator}summarize this");
            assert_eq!(
                parse_command(&line),
                ReplCommand::Unknown(format!("unknown command: {line}"))
            );
        }
    }

    #[test]
    fn parse_zero_argument_commands_reject_extra_text() {
        for command in "exit quit help ? logout list-rooms list-members".split_whitespace() {
            let line = format!("{command}\u{3000}extra");
            assert_eq!(
                parse_command(&line),
                ReplCommand::Unknown(format!("unknown command: {line}"))
            );
        }
    }

    #[tokio::test]
    async fn incomplete_transitions_clear_the_previous_destination() {
        for input in ["login", "create-room", "join-room", "logout"] {
            let mut state = ReplState::new();
            state.member_id = Some("old".into());
            state.current_room = Some("previous".into());
            state.known_rooms.insert("previous".into(), "room".into());
            let result = run_repl_command(&mut state, parse_command(input)).await;
            if input == "login" {
                assert!(
                    matches!(result, Err(CliError::InvalidArgument(ref msg)) if msg == "usage: login <member_id>")
                );
            }
            assert_eq!(result.is_err(), input != "logout");
            assert!(state.current_room.is_none());
            if matches!(input, "login" | "logout") {
                assert!(state.member_id.is_none());
                assert!(state.known_rooms.is_empty());
            }
        }
    }

    #[test]
    fn completion_replaces_only_the_prefix_after_unicode_whitespace() {
        let history = DefaultHistory::new();
        let context = Context::new(&history);
        let all = "@ai create-room exit help invite-member join-room list-members list-rooms login logout quit reply search send";
        for separator in (char::MIN..=char::MAX).filter(|c| c.is_whitespace()) {
            let preceding = format!("東京{separator}");
            let args = format!("id{separator}  example value  ");
            let id = String::from("id");
            let value = String::from("example value");
            assert_eq!(
                parse_command(&format!("reply {args}")),
                ReplCommand::Send(value.clone(), Some(id.clone()))
            );
            assert_eq!(
                parse_command(&format!("invite-member {args}")),
                ReplCommand::InviteMember(id, value)
            );
            for (prefix, expected) in [
                ("", all),
                ("lo", "login logout"),
                ("li", "list-members list-rooms"),
                ("@a", "@ai"),
                ("未知", ""),
            ] {
                let line = format!("{preceding}{prefix}猫 rest");
                let pos = preceding.len() + prefix.len();
                let (start, choices) = ReplHelper.complete(&line, pos, &context).unwrap();
                assert_eq!(start, preceding.len(), "{line:?} at byte {pos}");
                assert!(choices
                    .iter()
                    .map(Candidate::display)
                    .eq(expected.split_whitespace()));
                assert!(choices
                    .iter()
                    .map(Candidate::replacement)
                    .eq(expected.split_whitespace()));
            }
        }
    }

    #[test]
    fn completion_uses_the_previous_character_boundary_for_an_invalid_cursor() {
        let history = DefaultHistory::new();
        let context = Context::new(&history);
        let completion = ReplHelper.complete("@a猫", 3, &context).unwrap();
        assert_eq!(completion, (0, vec!["@ai"]));
    }

    #[test]
    fn help_text_lists_core_commands() {
        let help = help_text();
        for command in [
            "login <member_id>",
            "logout",
            "create-room <name>",
            "join-room <room_id>",
            "send <message>",
            "reply <message_id>",
            "invite-member <room_id>",
            "list-rooms",
            "list-members",
            "@ai <message>",
        ] {
            assert!(help.contains(command), "help text missing `{command}`");
        }
    }
}
