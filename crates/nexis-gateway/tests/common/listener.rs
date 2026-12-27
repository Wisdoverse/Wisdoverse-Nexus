use std::net::{Ipv4Addr, SocketAddrV4};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::ChildStdout,
    task::JoinHandle,
};

pub async fn address_and_logs(stdout: ChildStdout) -> (SocketAddrV4, JoinHandle<String>) {
    let mut stdout = BufReader::new(stdout);
    let mut logs = String::new();
    let address = loop {
        let start = logs.len();
        assert_ne!(
            stdout.read_line(&mut logs).await.unwrap(),
            0,
            "gateway exited before reporting its address: {logs}"
        );
        let Ok(log) = serde_json::from_str::<serde_json::Value>(&logs[start..]) else {
            continue;
        };
        if let Some(address) = log["fields"]["message"]
            .as_str()
            .and_then(|message| message.strip_prefix("Listening on "))
        {
            break address
                .parse::<SocketAddrV4>()
                .expect("invalid gateway address");
        }
    };
    assert_eq!(*address.ip(), Ipv4Addr::LOCALHOST);
    assert_ne!(address.port(), 0);

    let logs = tokio::spawn(async move {
        stdout.read_to_string(&mut logs).await.unwrap();
        logs
    });
    (address, logs)
}

#[cfg(unix)]
pub async fn signal_and_wait(
    child: &mut tokio::process::Child,
    signal: &str,
) -> std::process::ExitStatus {
    let sent = tokio::process::Command::new("kill")
        .args([signal, &child.id().unwrap().to_string()])
        .status()
        .await
        .unwrap();
    assert!(sent.success());
    child.wait().await.unwrap()
}
