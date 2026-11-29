use crate::ai::stream_chat;
use crate::config::LensConfig;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DaemonRequest {
    Ping,
    Ask { prompt: String, cwd: Option<String> },
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DaemonResponse {
    pub ok: bool,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub answer: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

async fn handle_client(stream: UnixStream, cfg: LensConfig) {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();

    while let Ok(Some(line)) = lines.next_line().await {
        let resp = match serde_json::from_str::<DaemonRequest>(&line) {
            Ok(DaemonRequest::Ping) => DaemonResponse {
                ok: true,
                version: Some(env!("CARGO_PKG_VERSION").to_string()),
                answer: None,
                error: None,
            },
            Ok(DaemonRequest::Ask { prompt, cwd }) => {
                let sys = format!(
                    "You are Lens daemon, a concise terminal assistant. OS: {}. CWD: {}.",
                    std::env::consts::OS,
                    cwd.as_deref().unwrap_or(".")
                );
                match stream_chat(&cfg, &sys, &prompt, |_| {}).await {
                    Ok(ans) => DaemonResponse {
                        ok: true,
                        version: None,
                        answer: Some(ans),
                        error: None,
                    },
                    Err(e) => DaemonResponse {
                        ok: false,
                        version: None,
                        answer: None,
                        error: Some(e),
                    },
                }
            }
            Err(e) => DaemonResponse {
                ok: false,
                version: None,
                answer: None,
                error: Some(format!("Invalid request: {}", e)),
            },
        };

        let mut payload = serde_json::to_string(&resp).unwrap_or_else(|_| {
            r#"{"ok":false,"error":"serialization error"}"#.to_string()
        });
        payload.push('\n');
        if writer.write_all(payload.as_bytes()).await.is_err() {
            break;
        }
    }
}

pub async fn run_daemon(sock_path: &Path, cfg: LensConfig) -> Result<(), String> {
    if let Some(parent) = sock_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create socket dir: {}", e))?;
    }
    if sock_path.exists() {
        let _ = fs::remove_file(sock_path);
    }
    let listener = UnixListener::bind(sock_path)
        .map_err(|e| format!("Failed to bind {}: {}", sock_path.display(), e))?;
    eprintln!("[lens-daemon] Listening on {}", sock_path.display());

    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let cfg_clone = cfg.clone();
                tokio::spawn(async move {
                    handle_client(stream, cfg_clone).await;
                });
            }
            Err(e) => {
                eprintln!("[lens-daemon] Accept error: {}", e);
            }
        }
    }
}

pub async fn send_request(sock_path: &Path, req: &DaemonRequest) -> Result<DaemonResponse, String> {
    let mut stream = UnixStream::connect(sock_path)
        .await
        .map_err(|e| format!("Failed to connect to {}: {}", sock_path.display(), e))?;
    let mut payload = serde_json::to_string(req).map_err(|e| e.to_string())?;
    payload.push('\n');
    stream
        .write_all(payload.as_bytes())
        .await
        .map_err(|e| format!("Write error: {}", e))?;

    let mut reader = BufReader::new(stream);
    let mut resp_line = String::new();
    reader
        .read_line(&mut resp_line)
        .await
        .map_err(|e| format!("Read error: {}", e))?;

    serde_json::from_str::<DaemonResponse>(resp_line.trim())
        .map_err(|e| format!("Invalid daemon response: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn daemon_serves_ping_over_unix_socket() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let sock_srv = sock.clone();
        let cfg = LensConfig::default();

        let srv = tokio::spawn(async move {
            let _ = run_daemon(&sock_srv, cfg).await;
        });

        for _ in 0..20 {
            if sock.exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }

        let resp = send_request(&sock, &DaemonRequest::Ping).await.unwrap();
        assert!(resp.ok);
        assert_eq!(resp.version.as_deref(), Some(env!("CARGO_PKG_VERSION")));
        srv.abort();
    }
}
