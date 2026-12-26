use std::time::Duration;
use std::{env, path::PathBuf};

use clap::{Args, Parser, Subcommand};
use futures::{SinkExt, StreamExt};
use nexis_protocol::websocket::{ClientMessage, ServerMessage};
use reqwest::{header, StatusCode};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::time::timeout;
use tokio_tungstenite::{connect_async, tungstenite::protocol::Message};

pub fn crate_name() -> &'static str {
    "nexis-cli"
}

#[derive(Debug, Clone, Parser)]
#[command(
    name = "nexis-cli",
    version,
    about = "Wisdoverse Nexus command line client",
    long_about = "Wisdoverse Nexus command line client for creating rooms, sending messages, and connecting over WebSocket"
)]
pub struct Cli {
    #[arg(
        long,
        global = true,
        env = "NEXIS_SERVER",
        hide_env_values = true,
        default_value = "http://127.0.0.1:8080",
        help = "Gateway HTTP URL. Set NEXIS_CLI_TOKEN for authenticated HTTP commands"
    )]
    pub server: String,
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Clone, Subcommand)]
pub enum Commands {
    #[command(about = "Create a room")]
    CreateRoom {
        #[arg(help = "Room name")]
        name: String,
        #[arg(long, help = "Optional room topic")]
        topic: Option<String>,
    },
    #[command(about = "Send a text message to a room")]
    SendMessage {
        #[arg(help = "Room ID")]
        room_id: String,
        #[arg(help = "Sender member ID, e.g. nexis:human:alice@example.com")]
        sender: String,
        #[arg(help = "Message body")]
        text: String,
    },
    #[command(about = "Connect to WebSocket endpoint")]
    Connect {
        #[arg(long, default_value = "ws://127.0.0.1:8080/ws", help = "WebSocket URL")]
        url: String,
        #[arg(long, help = "Optional text frame to send immediately after connect")]
        message: Option<String>,
        #[arg(
            long,
            default_value_t = 5_000,
            help = "Receive timeout in milliseconds"
        )]
        timeout_ms: u64,
    },
    #[command(about = "Interactive WebSocket client with JWT auth")]
    Ws {
        #[arg(long, default_value = "ws://localhost:3000/ws", help = "WebSocket URL")]
        url: String,
        #[arg(long, help = "JWT token for authentication")]
        token: String,
        #[arg(long, default_value = "general", help = "Default room ID")]
        room: String,
    },
    #[command(about = "Test AI provider connection")]
    TestProvider {
        #[arg(short, long, help = "Provider to test (openai or anthropic)")]
        provider: String,
        #[arg(long, help = "Prompt to send")]
        prompt: String,
        #[arg(short, long, help = "Use streaming")]
        stream: bool,
    },
    #[command(about = "Semantic search for messages")]
    Search {
        #[arg(help = "Search query")]
        query: String,
        #[arg(long, default_value_t = 10, help = "Maximum number of results")]
        limit: usize,
        #[arg(long, help = "Filter by room ID")]
        room: Option<String>,
        #[arg(long, help = "Minimum similarity score (0.0-1.0)")]
        min_score: Option<f32>,
    },
    #[command(about = "Manage Agent role configurations")]
    Agent {
        #[command(subcommand)]
        command: AgentCommands,
    },
}

#[derive(Debug, Clone, Subcommand)]
pub enum AgentCommands {
    #[command(about = "List available agents")]
    List(AgentListArgs),
    #[command(about = "Run prompt with a configured agent identity")]
    Run(AgentRunArgs),
}

#[derive(Debug, Clone, Args)]
pub struct AgentListArgs {
    #[arg(long, help = "Agent directory path (defaults to .nexis/agents)")]
    pub dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Args)]
pub struct AgentRunArgs {
    #[arg(help = "Agent id or name")]
    pub agent: String,
    #[arg(long, short, help = "Prompt to send")]
    pub prompt: String,
    #[arg(
        long,
        default_value = "openai",
        help = "Provider to use (openai or anthropic)"
    )]
    pub provider: String,
    #[arg(long, short, help = "Use streaming")]
    pub stream: bool,
    #[arg(long, help = "Agent directory path (defaults to .nexis/agents)")]
    pub dir: Option<PathBuf>,
}

#[derive(Debug, Error)]
pub enum CliError {
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    #[error("http transport error: {0}")]
    HttpTransport(String),
    #[error("http status {status}: {body}")]
    HttpStatus { status: u16, body: String },
    #[error("json decode error: {0}")]
    Decode(String),
    #[error("websocket error: {0}")]
    WebSocket(String),
    #[error("timeout waiting for websocket frame after {timeout_ms}ms")]
    WebSocketTimeout { timeout_ms: u64 },
    #[error("connection closed before receiving a websocket frame")]
    WebSocketClosed,
}

#[derive(Debug, Clone)]
pub struct CliClient {
    base_url: String,
    http: reqwest::Client,
}

#[derive(Debug, Clone, Serialize)]
struct CreateRoomRequest {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    topic: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateRoomResponse {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
struct SendMessageRequest {
    #[serde(rename = "roomId")]
    room_id: String,
    sender: String,
    text: String,
    #[serde(rename = "replyTo", skip_serializing_if = "Option::is_none")]
    reply_to: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SendMessageResponse {
    pub id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StoredMessage {
    pub id: String,
    pub sender: String,
    pub text: String,
    pub reply_to: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RoomInfoResponse {
    pub id: String,
    pub name: String,
    pub topic: Option<String>,
    #[serde(default)]
    pub messages: Vec<StoredMessage>,
}

#[derive(Debug, Clone, Serialize)]
struct InviteMemberRequest {
    #[serde(rename = "memberId")]
    member_id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InviteMemberResponse {
    #[serde(rename = "roomId", alias = "room_id")]
    pub room_id: String,
    #[serde(rename = "memberId", alias = "member_id")]
    pub member_id: String,
}

#[derive(Debug, Clone, Serialize)]
struct SearchRequest {
    query: String,
    limit: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_score: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    room_id: Option<uuid::Uuid>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SearchResponse {
    pub query: String,
    pub results: Vec<SearchResultItem>,
    pub total: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SearchResultItem {
    pub id: uuid::Uuid,
    pub score: f32,
    pub content: String,
    pub room_id: Option<uuid::Uuid>,
}

impl CliClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self::build(base_url.into(), reqwest::Client::builder())
            .expect("reqwest client should build")
    }

    fn build(base_url: String, builder: reqwest::ClientBuilder) -> Result<Self, CliError> {
        let http = builder
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|error| CliError::HttpTransport(error.to_string()))?;
        Ok(Self { base_url, http })
    }

    /// Use the CLI process token, if configured. Check any claimed sender before writing.
    pub async fn from_env(base_url: String, member: Option<&str>) -> Result<Self, CliError> {
        let token = match env::var("NEXIS_CLI_TOKEN") {
            Ok(token) => token,
            Err(env::VarError::NotPresent) => return Ok(Self::new(base_url)),
            Err(_) => return Err(CliError::InvalidArgument("invalid NEXIS_CLI_TOKEN".into())),
        };
        let client = Self::with_token(base_url, &token)?;
        if let Some(expected) = member {
            #[derive(Deserialize)]
            struct Session {
                #[serde(rename = "memberId")]
                member_id: String,
            }
            let session: Session = client.get_json("/v1/auth/session").await?;
            if session.member_id != expected {
                return Err(CliError::InvalidArgument(
                    "member ID does not match the gateway session".into(),
                ));
            }
        }
        Ok(client)
    }

    fn with_token(base_url: String, token: &str) -> Result<Self, CliError> {
        let url = reqwest::Url::parse(&base_url)
            .map_err(|_| CliError::InvalidArgument("invalid gateway URL".into()))?;
        let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if !(url.scheme() == "https" || (local && url.scheme() == "http"))
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(CliError::InvalidArgument(
                "use gateway HTTPS or local HTTP without credentials, query or fragment".into(),
            ));
        }
        if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(CliError::InvalidArgument("invalid NEXIS_CLI_TOKEN".into()));
        }
        let mut value = header::HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|_| CliError::InvalidArgument("invalid NEXIS_CLI_TOKEN".into()))?;
        value.set_sensitive(true);
        let mut headers = header::HeaderMap::new();
        headers.insert(header::AUTHORIZATION, value);
        let builder = reqwest::Client::builder()
            .default_headers(headers)
            .redirect(reqwest::redirect::Policy::none());
        Self::build(base_url, if local { builder.no_proxy() } else { builder })
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}{}", self.base_url.trim_end_matches('/'), path)
    }

    fn require_nonblank(value: &str, field: &str) -> Result<(), CliError> {
        if value.trim().is_empty() {
            return Err(CliError::InvalidArgument(format!(
                "{field} cannot be empty"
            )));
        }
        Ok(())
    }

    pub async fn create_room(
        &self,
        name: String,
        topic: Option<String>,
    ) -> Result<CreateRoomResponse, CliError> {
        Self::require_nonblank(&name, "room name")?;

        let payload = CreateRoomRequest { name, topic };
        self.post_json("/v1/rooms", &payload).await
    }

    pub async fn send_message(
        &self,
        room_id: String,
        sender: String,
        text: String,
    ) -> Result<SendMessageResponse, CliError> {
        self.send_message_with_reply(room_id, sender, text, None)
            .await
    }

    pub async fn send_message_with_reply(
        &self,
        room_id: String,
        sender: String,
        text: String,
        reply_to: Option<String>,
    ) -> Result<SendMessageResponse, CliError> {
        Self::require_nonblank(&room_id, "room id")?;
        Self::require_nonblank(&sender, "sender")?;
        Self::require_nonblank(&text, "message text")?;

        let payload = SendMessageRequest {
            room_id,
            sender,
            text,
            reply_to,
        };
        self.post_json("/v1/messages", &payload).await
    }

    pub async fn reply_message(
        &self,
        room_id: String,
        sender: String,
        reply_to: String,
        text: String,
    ) -> Result<SendMessageResponse, CliError> {
        Self::require_nonblank(&reply_to, "reply_to message id")?;
        self.send_message_with_reply(room_id, sender, text, Some(reply_to))
            .await
    }

    pub async fn get_room(&self, room_id: &str) -> Result<RoomInfoResponse, CliError> {
        Self::require_nonblank(room_id, "room id")?;
        self.get_json(&format!("/v1/rooms/{room_id}")).await
    }

    pub async fn invite_member(
        &self,
        room_id: &str,
        member_id: &str,
    ) -> Result<InviteMemberResponse, CliError> {
        Self::require_nonblank(room_id, "room id")?;
        Self::require_nonblank(member_id, "member id")?;
        let payload = InviteMemberRequest {
            member_id: member_id.to_string(),
        };
        self.post_json(&format!("/v1/rooms/{room_id}/invite"), &payload)
            .await
    }

    pub async fn search(
        &self,
        query: &str,
        limit: usize,
        room_id: Option<uuid::Uuid>,
        min_score: Option<f32>,
    ) -> Result<SearchResponse, CliError> {
        Self::require_nonblank(query, "query")?;
        let payload = SearchRequest {
            query: query.to_string(),
            limit,
            min_score,
            room_id,
        };
        self.post_json("/v1/search", &payload).await
    }

    async fn post_json<TReq, TRes>(&self, path: &str, payload: &TReq) -> Result<TRes, CliError>
    where
        TReq: Serialize + Sync,
        TRes: for<'de> Deserialize<'de>,
    {
        let request = self.http.post(self.endpoint(path)).json(payload);
        Self::send_json(request, &[StatusCode::OK, StatusCode::CREATED]).await
    }

    async fn get_json<TRes>(&self, path: &str) -> Result<TRes, CliError>
    where
        TRes: for<'de> Deserialize<'de>,
    {
        let request = self.http.get(self.endpoint(path));
        Self::send_json(request, &[StatusCode::OK]).await
    }

    async fn send_json<TRes>(
        request: reqwest::RequestBuilder,
        success: &[StatusCode],
    ) -> Result<TRes, CliError>
    where
        TRes: for<'de> Deserialize<'de>,
    {
        let response = request
            .send()
            .await
            .map_err(|err| CliError::HttpTransport(err.to_string()))?;

        if !success.contains(&response.status()) {
            let status = response.status().as_u16();
            let body = response
                .text()
                .await
                .unwrap_or_else(|_| "<unable to read body>".to_string());
            return Err(CliError::HttpStatus { status, body });
        }

        response
            .json::<TRes>()
            .await
            .map_err(|err| CliError::Decode(err.to_string()))
    }
}

pub async fn connect_websocket_once(
    url: &str,
    message: Option<String>,
    timeout_ms: u64,
) -> Result<Option<String>, CliError> {
    let (mut ws, _) = connect_async(url)
        .await
        .map_err(|err| CliError::WebSocket(err.to_string()))?;

    if let Some(text) = message {
        ws.send(Message::Text(text.into()))
            .await
            .map_err(|err| CliError::WebSocket(err.to_string()))?;

        let maybe_msg = timeout(Duration::from_millis(timeout_ms), ws.next())
            .await
            .map_err(|_| CliError::WebSocketTimeout { timeout_ms })?;

        match maybe_msg {
            None => Err(CliError::WebSocketClosed),
            Some(Ok(Message::Text(text))) => Ok(Some(text.to_string())),
            Some(Ok(Message::Binary(_))) => Ok(Some("<binary frame>".to_string())),
            Some(Ok(Message::Close(_))) => Err(CliError::WebSocketClosed),
            Some(Ok(_)) => Ok(None),
            Some(Err(err)) => Err(CliError::WebSocket(err.to_string())),
        }
    } else {
        Ok(None)
    }
}

const WS_TIMEOUT: Duration = Duration::from_secs(10);

/// Run the interactive WebSocket client with JWT authentication.
pub async fn run_ws_client(url: &str, token: &str, default_room: &str) -> Result<String, CliError> {
    use std::io::Write;
    use tokio::io::{AsyncBufReadExt, BufReader};

    println!("Connecting to {}...", url);
    let (mut ws, _) = timeout(WS_TIMEOUT, connect_async(url))
        .await
        .map_err(|_| CliError::WebSocket("Connection timed out".to_string()))?
        .map_err(|err| CliError::WebSocket(err.to_string()))?;
    println!("Connected!");

    let mut current_room = None;
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut command = ClientMessage::Auth {
        token: format!("Bearer {token}"),
    };
    loop {
        match ws_request(&mut ws, command).await? {
            ServerMessage::AuthSuccess { .. } => {
                println!("Commands: /join <room>, /leave <room>, /quit");
                command = ClientMessage::JoinRoom {
                    room_id: default_room.to_owned(),
                };
                continue;
            }
            ServerMessage::RoomJoined { room_id } => {
                println!("Joined room: {room_id}");
                current_room = Some(room_id);
            }
            ServerMessage::RoomLeft { room_id } => {
                println!("Left room: {room_id}");
                if current_room.as_ref() == Some(&room_id) {
                    current_room = None;
                }
            }
            ServerMessage::Error { message, .. } => eprintln!("Server error: {message}"),
            _ => {}
        }

        command = loop {
            print!("> ");
            let _ = std::io::stdout().flush();
            let line = tokio::select! {
                frame = ws.next() => {
                    if let Some(ServerMessage::Error { message, .. }) = ws_event(frame)? {
                        eprintln!("Server error: {message}");
                    }
                    continue;
                }
                line = lines.next_line() => line,
            };
            let Some(line) =
                line.map_err(|err| CliError::WebSocket(format!("Error reading stdin: {err}")))?
            else {
                return Ok("Session ended".to_string());
            };
            let text = line.trim();
            let mut parts = text.split_whitespace();
            match (parts.next(), parts.next()) {
                (None, _) => continue,
                (Some("/quit"), _) => return Ok("Disconnected".to_string()),
                (Some("/join"), id) => {
                    // A rejected switch must not send subsequent input to the previous room.
                    current_room = None;
                    let Some(id) = id else {
                        println!("Usage: /join <room>");
                        continue;
                    };
                    break ClientMessage::JoinRoom {
                        room_id: id.to_owned(),
                    };
                }
                (Some("/leave"), Some(id)) => {
                    break ClientMessage::LeaveRoom {
                        room_id: id.to_owned(),
                    }
                }
                (Some("/leave"), None) => println!("Usage: /leave <room>"),
                (Some(cmd), _) if cmd.starts_with('/') => println!("Unknown command: {cmd}"),
                _ => match &current_room {
                    None => eprintln!("Join a room before sending messages."),
                    Some(room_id) => {
                        break ClientMessage::SendMessage {
                            room_id: room_id.clone(),
                            content: text.to_owned(),
                            reply_to: None,
                            client_message_id: None,
                        }
                    }
                },
            }
        };
    }
}

async fn ws_request(
    ws: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    request: ClientMessage,
) -> Result<ServerMessage, CliError> {
    timeout(WS_TIMEOUT, async {
        let payload = serde_json::to_string(&request)
            .map_err(|_| CliError::WebSocket("Could not encode WebSocket request".to_owned()))?;
        ws.send(Message::Text(payload.into()))
            .await
            .map_err(|err| CliError::WebSocket(err.to_string()))?;

        loop {
            let Some(reply) = ws_event(ws.next().await)? else {
                continue;
            };
            let matches_request = match (&request, &reply) {
                (ClientMessage::Auth { .. }, ServerMessage::Error { message, .. }) => {
                    return Err(CliError::WebSocket(message.clone()))
                }
                (_, ServerMessage::Error { .. })
                | (ClientMessage::Auth { .. }, ServerMessage::AuthSuccess { .. }) => true,
                (
                    ClientMessage::JoinRoom { room_id: requested },
                    ServerMessage::RoomJoined { room_id },
                )
                | (
                    ClientMessage::LeaveRoom { room_id: requested },
                    ServerMessage::RoomLeft { room_id },
                )
                | (
                    ClientMessage::SendMessage {
                        room_id: requested, ..
                    },
                    ServerMessage::MessageAccepted {
                        room_id,
                        client_message_id: None,
                        ..
                    },
                ) => requested == room_id,
                _ => false,
            };
            if matches_request {
                return Ok(reply);
            }
        }
    })
    .await
    .map_err(|_| CliError::WebSocketTimeout {
        timeout_ms: WS_TIMEOUT.as_millis() as u64,
    })?
}

fn ws_event(
    frame: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
) -> Result<Option<ServerMessage>, CliError> {
    let frame = frame
        .ok_or(CliError::WebSocketClosed)?
        .map_err(|err| CliError::WebSocket(err.to_string()))?;
    match frame {
        Message::Text(text) => match serde_json::from_str(&text) {
            Ok(ServerMessage::NewMessage { .. }) => {
                println!("\r< {text}");
                Ok(None)
            }
            Ok(reply @ ServerMessage::MessageAccepted { .. }) => {
                println!("\r< {text}");
                Ok(Some(reply))
            }
            Ok(
                ServerMessage::AuthError { message, .. } | ServerMessage::AuthRequired { message },
            ) => Err(CliError::WebSocket(message)),
            Ok(ServerMessage::Error {
                message,
                code: Some(code),
            }) if matches!(code.as_str(), "SYNC_REQUIRED" | "RATE_LIMITED") => {
                Err(CliError::WebSocket(message))
            }
            Ok(message) => Ok(Some(message)),
            Err(_) => {
                eprintln!("Invalid WebSocket response");
                Ok(None)
            }
        },
        Message::Close(_) => Err(CliError::WebSocketClosed),
        _ => Ok(None),
    }
}

pub fn parse_room_filter(room: Option<&str>) -> Result<Option<uuid::Uuid>, CliError> {
    room.map(str::parse)
        .transpose()
        .map_err(|_| CliError::InvalidArgument("room id must be a UUID".into()))
}

pub async fn run(cli: Cli) -> Result<String, CliError> {
    match cli.command {
        Commands::CreateRoom { name, topic } => {
            let client = CliClient::from_env(cli.server, None).await?;
            let created = client.create_room(name, topic).await?;
            Ok(format!("room created: {} ({})", created.id, created.name))
        }
        Commands::SendMessage {
            room_id,
            sender,
            text,
        } => {
            let client = CliClient::from_env(cli.server, Some(&sender)).await?;
            let sent = client.send_message(room_id, sender, text).await?;
            Ok(format!("message sent: {}", sent.id))
        }
        Commands::Connect {
            url,
            message,
            timeout_ms,
        } => {
            let reply = connect_websocket_once(&url, message, timeout_ms).await?;
            match reply {
                Some(text) => Ok(format!("ws reply: {text}")),
                None => Ok("ws connected".to_string()),
            }
        }
        Commands::Ws { url, token, room } => run_ws_client(&url, &token, &room).await,
        Commands::TestProvider {
            provider,
            prompt,
            stream,
        } => test_provider(&provider, &prompt, stream).await,
        Commands::Search {
            query,
            limit,
            room,
            min_score,
        } => {
            let room_id = parse_room_filter(room.as_deref())?;
            let client = CliClient::from_env(cli.server, None).await?;
            let response = client.search(&query, limit, room_id, min_score).await?;
            let mut output = format!("Search results for: {}\n\n", response.query);
            if response.results.is_empty() {
                output.push_str("No results found.\n");
            } else {
                for (i, result) in response.results.iter().enumerate() {
                    output.push_str(&format!(
                        "{}. [score: {:.3}] {}\n",
                        i + 1,
                        result.score,
                        result.content.chars().take(100).collect::<String>()
                    ));
                    if let Some(room_id) = result.room_id {
                        output.push_str(&format!("   Room: {}\n", room_id));
                    }
                    output.push('\n');
                }
                output.push_str(&format!("Total: {} results\n", response.total));
            }
            Ok(output)
        }
        Commands::Agent { command } => run_agent_command(command).await,
    }
}

fn resolve_agent_dir(dir: Option<PathBuf>) -> Result<PathBuf, CliError> {
    match dir {
        Some(path) => Ok(path),
        None => env::current_dir()
            .map(|path| path.join(".nexis").join("agents"))
            .map_err(|err| CliError::InvalidArgument(format!("failed to resolve cwd: {err}"))),
    }
}

async fn run_agent_command(command: AgentCommands) -> Result<String, CliError> {
    use nexis_ai::{
        compose_agent_prompt, AIProvider, AgentRegistry, AnthropicProvider, GenerateRequest,
        OpenAIProvider, StreamChunk,
    };
    use std::sync::Arc;

    match command {
        AgentCommands::List(args) => {
            let dir = resolve_agent_dir(args.dir)?;
            let registry = AgentRegistry::from_dir(&dir).map_err(|err| {
                CliError::InvalidArgument(format!(
                    "failed to load agents from {}: {err}",
                    dir.display()
                ))
            })?;

            let ids = registry.list();
            if ids.is_empty() {
                return Ok(format!("No agents found in {}", dir.display()));
            }

            let mut output = format!("Agents in {}:\n", registry.dir().display());
            for id in ids {
                if let Some(config) = registry.get(&id) {
                    output.push_str(&format!("- {}: {} ({})\n", id, config.name, config.role));
                }
            }
            Ok(output)
        }
        AgentCommands::Run(args) => {
            let dir = resolve_agent_dir(args.dir)?;
            let registry = AgentRegistry::from_dir(&dir).map_err(|err| {
                CliError::InvalidArgument(format!(
                    "failed to load agents from {}: {err}",
                    dir.display()
                ))
            })?;
            let agent = registry.get(&args.agent).ok_or_else(|| {
                CliError::InvalidArgument(format!(
                    "agent `{}` not found in {}",
                    args.agent,
                    dir.display()
                ))
            })?;

            let provider: Arc<dyn AIProvider> = match args.provider.as_str() {
                "openai" => Arc::new(OpenAIProvider::from_env()),
                "anthropic" => Arc::new(AnthropicProvider::from_env()),
                other => {
                    return Err(CliError::InvalidArgument(format!(
                        "Unknown provider: {}",
                        other
                    )))
                }
            };

            let req = GenerateRequest {
                prompt: compose_agent_prompt(agent, &args.prompt),
                model: None,
                max_tokens: Some(300),
                temperature: Some(0.7),
                metadata: Some(serde_json::json!({
                    "agent_id": args.agent,
                    "agent_name": agent.name,
                    "agent_role": agent.role
                })),
            };

            if args.stream {
                let mut stream = provider
                    .generate_stream(req)
                    .await
                    .map_err(|e| CliError::HttpTransport(e.to_string()))?;
                let mut output = String::new();
                while let Some(chunk) = stream.next().await {
                    match chunk.map_err(|e| CliError::HttpTransport(e.to_string()))? {
                        StreamChunk::Delta { text } => output.push_str(&text),
                        StreamChunk::Done => {}
                    }
                }
                Ok(output)
            } else {
                let resp = provider
                    .generate(req)
                    .await
                    .map_err(|e| CliError::HttpTransport(e.to_string()))?;
                Ok(resp.content)
            }
        }
    }
}

async fn test_provider(provider: &str, prompt: &str, stream: bool) -> Result<String, CliError> {
    use nexis_ai::{AIProvider, AnthropicProvider, GenerateRequest, OpenAIProvider};
    use std::sync::Arc;

    println!("Testing {} provider...", provider);

    let provider: Arc<dyn AIProvider> = match provider {
        "openai" => Arc::new(OpenAIProvider::from_env()),
        "anthropic" => Arc::new(AnthropicProvider::from_env()),
        _ => {
            return Err(CliError::InvalidArgument(format!(
                "Unknown provider: {}",
                provider
            )))
        }
    };

    let req = GenerateRequest {
        prompt: prompt.to_string(),
        model: None,
        max_tokens: Some(100),
        temperature: Some(0.7),
        metadata: None,
    };

    if stream {
        println!("Streaming response:\n");
        use futures::StreamExt;
        let mut stream = provider
            .generate_stream(req)
            .await
            .map_err(|e| CliError::HttpTransport(e.to_string()))?;

        while let Some(chunk) = stream.next().await {
            match chunk.map_err(|e| CliError::HttpTransport(e.to_string()))? {
                nexis_ai::StreamChunk::Delta { text } => print!("{}", text),
                nexis_ai::StreamChunk::Done => println!(),
            }
        }
        Ok("Stream completed".to_string())
    } else {
        println!("Sending request...\n");
        let resp = provider
            .generate(req)
            .await
            .map_err(|e| CliError::HttpTransport(e.to_string()))?;
        println!("Response: {}", resp.content);
        println!("Model: {:?}", resp.model);
        println!("Finish reason: {:?}", resp.finish_reason);
        Ok(format!("Response: {}", resp.content))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        connect_websocket_once, parse_room_filter, run, AgentCommands, AgentListArgs, AgentRunArgs,
        Cli, CliClient, CliError, Commands, InviteMemberResponse,
    };
    use clap::{CommandFactory, Parser};
    use futures::{SinkExt, StreamExt};
    use httpmock::{
        Method::{GET, POST},
        MockServer,
    };
    use serde_json::json;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};
    use tokio::net::TcpListener;
    use tokio_tungstenite::{accept_async, tungstenite::Message};

    fn network_tests_enabled() -> bool {
        matches!(std::env::var("NEXIS_RUN_NETWORK_TESTS"), Ok(value) if value == "1")
    }

    #[test]
    fn cli_parses_create_room_command() {
        let cli = Cli::parse_from(["nexis-cli", "create-room", "general", "--topic", "team"]);
        match cli.command {
            Commands::CreateRoom { name, topic } => {
                assert_eq!(name, "general");
                assert_eq!(topic.as_deref(), Some("team"));
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn cli_parses_send_message_command() {
        let cli = Cli::parse_from([
            "nexis-cli",
            "send-message",
            "room_1",
            "nexis:human:alice@example.com",
            "hello",
        ]);

        match cli.command {
            Commands::SendMessage {
                room_id,
                sender,
                text,
            } => {
                assert_eq!(room_id, "room_1");
                assert_eq!(sender, "nexis:human:alice@example.com");
                assert_eq!(text, "hello");
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn test_provider_arguments_parse_without_short_flag_collision() {
        Cli::command().debug_assert();

        for provider_flag in ["-p", "--provider"] {
            for stream_flag in [None, Some("-s"), Some("--stream")] {
                for provider_first in [true, false] {
                    let mut args = vec!["nexis-cli", "test-provider"];
                    if provider_first {
                        args.extend([provider_flag, "openai", "--prompt", "hello"]);
                    } else {
                        args.extend(["--prompt", "hello", provider_flag, "openai"]);
                    }
                    if let Some(flag) = stream_flag {
                        args.push(flag);
                    }

                    match Cli::parse_from(args).command {
                        Commands::TestProvider {
                            provider,
                            prompt,
                            stream,
                        } => {
                            assert_eq!(provider, "openai");
                            assert_eq!(prompt, "hello");
                            assert_eq!(stream, stream_flag.is_some());
                        }
                        other => panic!("unexpected command: {other:?}"),
                    }
                }
            }
        }
    }

    #[test]
    fn cli_parses_agent_list_command() {
        let cli = Cli::parse_from(["nexis-cli", "agent", "list"]);
        match cli.command {
            Commands::Agent {
                command: AgentCommands::List(_),
            } => {}
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn cli_parses_agent_run_command() {
        let cli = Cli::parse_from([
            "nexis-cli",
            "agent",
            "run",
            "workspace-coder",
            "--prompt",
            "build a plan",
            "--provider",
            "openai",
        ]);
        match cli.command {
            Commands::Agent {
                command: AgentCommands::Run(args),
            } => {
                assert_eq!(args.agent, "workspace-coder");
                assert_eq!(args.prompt, "build a plan");
                assert_eq!(args.provider, "openai");
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    fn temp_dir(suffix: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should be monotonic")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("nexis-cli-agent-test-{suffix}-{nanos}"));
        fs::create_dir_all(&path).expect("should create temp dir");
        path
    }

    #[tokio::test]
    async fn agent_list_prints_configs_from_dir() {
        let dir = temp_dir("list");
        fs::write(
            dir.join("workspace-coder.yaml"),
            r#"
name: Workspace Coder
role: Product Engineer
skills: []
vibe: Fast
constraints: []
"#,
        )
        .expect("should write file");

        let output = run(Cli {
            server: "http://127.0.0.1:8080".to_string(),
            command: Commands::Agent {
                command: AgentCommands::List(AgentListArgs {
                    dir: Some(dir.clone()),
                }),
            },
        })
        .await
        .expect("list should succeed");

        assert!(output.contains("workspace-coder"));
        assert!(output.contains("Workspace Coder"));
    }

    #[tokio::test]
    async fn agent_run_rejects_unknown_agent() {
        let dir = temp_dir("run");
        let err = run(Cli {
            server: "http://127.0.0.1:8080".to_string(),
            command: Commands::Agent {
                command: AgentCommands::Run(AgentRunArgs {
                    agent: "missing".to_string(),
                    prompt: "hello".to_string(),
                    provider: "openai".to_string(),
                    stream: false,
                    dir: Some(dir),
                }),
            },
        })
        .await
        .unwrap_err();

        match err {
            CliError::InvalidArgument(msg) => assert!(msg.contains("not found")),
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn cli_token_is_scoped_to_https_or_local_http_and_excluded_from_debug() {
        let marker = "synthetic-token";
        for url in [
            "https://service.example",
            "http://127.0.0.1:8080",
            "http://localhost",
            "http://[::1]",
        ] {
            let client = CliClient::with_token(url.into(), marker).unwrap();
            assert!(!format!("{client:?}").contains(marker));
        }
        for url in [
            "http://service.example",
            "https://user@service.example",
            "http://localhost.example",
            "https://service.example/?key",
        ] {
            assert!(CliClient::with_token(url.into(), marker).is_err());
        }
        for token in ["", " ", "two words", "a\nb"] {
            assert!(CliClient::with_token("https://service.example".into(), token).is_err());
        }
    }

    #[tokio::test]
    async fn rejects_blank_fields_in_validation_order() {
        fn check<T: std::fmt::Debug>(result: Result<T, CliError>, field: &str) {
            let CliError::InvalidArgument(message) = result.unwrap_err() else {
                panic!("unexpected error for {field}");
            };
            assert_eq!(message, format!("{field} cannot be empty"));
        }

        let client = CliClient::new("invalid-server");
        for blank in ["", " \t\n", "\u{00a0}\u{2003}"] {
            let empty = || blank.to_string();
            check(client.create_room(empty(), None).await, "room name");
            check(
                client.send_message(empty(), empty(), empty()).await,
                "room id",
            );
            check(
                client.send_message("r".into(), empty(), empty()).await,
                "sender",
            );
            check(
                client.send_message("r".into(), "s".into(), empty()).await,
                "message text",
            );
            check(
                client
                    .reply_message(empty(), empty(), empty(), empty())
                    .await,
                "reply_to message id",
            );
            check(client.get_room(blank).await, "room id");
            check(client.invite_member(blank, blank).await, "room id");
            check(client.invite_member("r", blank).await, "member id");
            check(client.search(blank, 10, None, None).await, "query");
        }
    }

    #[tokio::test]
    async fn search_rejects_invalid_room_id_locally() {
        assert_eq!(parse_room_filter(None).unwrap(), None);
        let id = uuid::Uuid::new_v4();
        assert_eq!(parse_room_filter(Some(&id.to_string())).unwrap(), Some(id));
        for room in ["", "not-a-uuid", "room_123", "\u{2003}"] {
            let cli = Cli::parse_from([
                "nexis-cli",
                "--server",
                "invalid-server",
                "search",
                "hello",
                "--room",
                room,
            ]);
            match run(cli).await.unwrap_err() {
                CliError::InvalidArgument(message) => assert_eq!(message, "room id must be a UUID"),
                other => panic!("unexpected error for {room:?}: {other:?}"),
            }
        }
    }

    #[test]
    fn invite_response_accepts_gateway_and_legacy_json() {
        for body in [
            json!({"room_id": "room_1", "member_id": "member_1"}),
            json!({"roomId": "room_1", "memberId": "member_1"}),
        ] {
            let invite: InviteMemberResponse = serde_json::from_value(body).unwrap();
            assert_eq!(invite.room_id, "room_1");
            assert_eq!(invite.member_id, "member_1");
        }
    }

    #[tokio::test]
    async fn http_methods_accept_only_expected_success_statuses() {
        if !network_tests_enabled() {
            eprintln!("skipping network test: set NEXIS_RUN_NETWORK_TESTS=1 to enable");
            return;
        }

        let room_json = r#"{"id":"room_general","name":"general"}"#;
        for (status, body, get_ok, post_ok) in [
            (200, room_json, true, true),
            (200, "invalid JSON", true, true),
            (201, room_json, false, true),
            (202, room_json, false, false),
            (204, "", false, false),
        ] {
            let server = MockServer::start_async().await;
            server
                .mock_async(|when, then| {
                    when.method(GET).path("/v1/rooms/room_general");
                    then.status(status).body(body);
                })
                .await;
            server
                .mock_async(|when, then| {
                    when.method(POST)
                        .path("/v1/rooms")
                        .json_body(json!({"name": " general ", "topic": " team "}));
                    then.status(status).body(body);
                })
                .await;

            let client = CliClient::new(server.base_url());
            let get = client
                .get_room("room_general")
                .await
                .map(|room| (room.id, room.name));
            let post = client
                .create_room(" general ".into(), Some(" team ".into()))
                .await
                .map(|room| (room.id, room.name));

            for (method, result, accepted) in [(GET, get, get_ok), (POST, post, post_ok)] {
                match (accepted, result) {
                    (true, Ok((id, name))) if body == room_json => {
                        assert_eq!((id.as_str(), name.as_str()), ("room_general", "general"));
                    }
                    (true, Err(CliError::Decode(_))) if body != room_json => {}
                    (
                        false,
                        Err(CliError::HttpStatus {
                            status: actual_status,
                            body: actual_body,
                        }),
                    ) => {
                        assert_eq!((actual_status, actual_body.as_str()), (status, body));
                    }
                    (_, other) => {
                        panic!("unexpected result for {method:?} HTTP {status}: {other:?}")
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn send_message_surfaces_http_status_error() {
        if !network_tests_enabled() {
            eprintln!("skipping network test: set NEXIS_RUN_NETWORK_TESTS=1 to enable");
            return;
        }

        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(POST).path("/v1/messages");
                then.status(400).body("invalid sender");
            })
            .await;

        let client = CliClient::new(server.base_url());
        let error = client
            .send_message(
                "room_1".to_string(),
                "bad-sender".to_string(),
                "hello".to_string(),
            )
            .await
            .unwrap_err();

        match error {
            CliError::HttpStatus { status, body } => {
                assert_eq!(status, 400);
                assert!(body.contains("invalid sender"));
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[tokio::test]
    async fn connect_command_receives_echo_text() {
        if !network_tests_enabled() {
            eprintln!("skipping network test: set NEXIS_RUN_NETWORK_TESTS=1 to enable");
            return;
        }

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = accept_async(stream).await.unwrap();
            if let Some(Ok(Message::Text(text))) = ws.next().await {
                ws.send(Message::Text(text)).await.unwrap();
            }
        });

        let response =
            connect_websocket_once(&format!("ws://{}/", addr), Some("ping".to_string()), 2_000)
                .await
                .unwrap();

        assert_eq!(response.as_deref(), Some("ping"));
    }
}
