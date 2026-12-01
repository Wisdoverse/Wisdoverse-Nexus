//! Hello World example plugin for Wisdoverse Nexus.

use async_trait::async_trait;
use nexis_plugin::{
    Command, Member, Message, MessageType, Plugin, PluginError, PluginManager, Response,
};

pub struct HelloWorldPlugin;

impl HelloWorldPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Default for HelloWorldPlugin {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Plugin for HelloWorldPlugin {
    fn name(&self) -> &str {
        "hello-world"
    }
    fn version(&self) -> &str {
        "0.1.0"
    }

    fn on_message(&self, message: &mut Message) -> Result<(), PluginError> {
        if matches!(message.msg_type, MessageType::Text)
            && message.content.to_lowercase().contains("hello")
        {
            message.content.push_str(" 👋");
        }
        Ok(())
    }

    fn on_member_join(&self, member: &Member, room_id: &str) -> Result<(), PluginError> {
        println!(
            "[hello-world] Welcome {} to room {room_id}!",
            member.display_name
        );
        Ok(())
    }

    fn on_member_leave(&self, member: &Member, room_id: &str) -> Result<(), PluginError> {
        println!(
            "[hello-world] Goodbye {} from room {room_id}!",
            member.display_name
        );
        Ok(())
    }

    fn on_command(&self, cmd: &Command) -> Result<Option<Response>, PluginError> {
        match cmd.name.as_str() {
            "hello" => Ok(Some(Response {
                content: format!("Hello, {}! 🎉", cmd.sender_id),
                is_private: false,
            })),
            _ => Ok(None),
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manager = PluginManager::new();
    manager.register(HelloWorldPlugin::new()).await?;
    println!("Plugins: {:?}", manager.list_plugins().await);

    let mut message = Message {
        id: "msg-1".into(),
        room_id: "room-1".into(),
        sender_id: "user-1".into(),
        content: "hello world".into(),
        msg_type: MessageType::Text,
    };
    manager.dispatch_message(&mut message).await;
    println!("Filtered: {:?}", message.content);

    let cmd = Command {
        name: "hello".into(),
        args: vec![],
        sender_id: "user-1".into(),
        room_id: "room-1".into(),
    };
    if let Some(r) = manager.dispatch_command(&cmd).await? {
        println!("Response: {}", r.content);
    }

    manager.unregister("hello-world").await?;
    Ok(())
}
