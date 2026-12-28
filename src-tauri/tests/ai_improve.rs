//! Text improvement against a stand-in AI server on this computer
use amiyo_flow_lib::ai::{self, router::AiRouterConfig};
use amiyo_flow_lib::db::Database;
use amiyo_flow_lib::security::network_audit::NetworkAuditor;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

type Seen = Arc<Mutex<Vec<String>>>;

/// Answers each request with the next (status, body)
async fn server(replies: Vec<(u16, String)>) -> (String, Seen) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1/chat/completions", listener.local_addr().unwrap());
    let seen: Seen = Default::default();
    let log = seen.clone();
    tokio::spawn(async move {
        for (status, body) in replies {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut data = Vec::new();
            loop {
                let mut part = [0u8; 4096];
                let n = socket.read(&mut part).await.unwrap();
                data.extend_from_slice(&part[..n]);
                let text = String::from_utf8_lossy(&data).to_string();
                if let Some((head, rest)) = text.split_once("\r\n\r\n") {
                    let length = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap()));
                    if rest.len() >= length.unwrap_or(0) {
                        log.lock().unwrap().push(text);
                        break;
                    }
                }
            }
            let reply = format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            socket.write_all(reply.as_bytes()).await.unwrap();
        }
    });
    (url, seen)
}

fn says(text: &str, finish: &str) -> (u16, String) {
    (200, serde_json::json!({"choices": [{"message": {"content": text}, "finish_reason": finish}]}).to_string())
}

async fn dictate(url: &str, improve: bool, text: &str) -> (String, String) {
    let db = Database::new_in_memory().unwrap();
    let config = AiRouterConfig {
        improve_text: improve,
        default_cloud_provider: "custom".into(),
        default_cloud_model: "test-model".into(),
        custom_endpoint: Some(url.into()),
        ..Default::default()
    };
    let auditor = NetworkAuditor::new();
    let typed = ai::clean_transcript_routed_full(
        &config, text, "Professional", "Secret Window Title", &db.get_dictionary().unwrap(), &db.get_snippets().unwrap(),
        &auditor, true, true, true, true, &[],
    )
    .await
    .unwrap();
    (typed, auditor.get_recent_events(1)[0].status.clone())
}

#[tokio::test]
async fn text_is_improved_and_only_the_text_is_sent() {
    let (url, seen) = server(vec![says("Please send me the report by Friday.", "stop")]).await;
    let (typed, status) = dictate(&url, true, "please send me report by the friday").await;
    assert_eq!(typed, "Please send me the report by Friday.");
    assert_eq!(status, "Success");
    let request = seen.lock().unwrap()[0].clone();
    assert!(request.contains("<dictation>") && request.contains("test-model"));
    assert!(!request.contains("Secret Window Title"));
}

#[tokio::test]
async fn nothing_is_sent_when_it_is_off() {
    let (url, seen) = server(vec![says("Changed", "stop")]).await;
    let (typed, _) = dictate(&url, false, "please send the report").await;
    assert_eq!(typed, "Please send the report.");
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn normal_text_is_typed_when_the_ai_fails() {
    let bad_key = (401, r#"{"error":{"message":"Wrong key"}}"#.to_string());
    for reply in [bad_key, says("Please send", "length"), says("", "stop"), (200, "not json".to_string())] {
        let (url, _) = server(vec![reply]).await;
        let (typed, status) = dictate(&url, true, "please send the report").await;
        assert_eq!(typed, "Please send the report.");
        assert!(status.starts_with("Error"), "{status}");
    }
    let (typed, _) = dictate("http://127.0.0.1:9/v1/chat/completions", true, "please send the report").await;
    assert_eq!(typed, "Please send the report.");
}

#[tokio::test]
async fn refused_settings_are_left_out_the_second_time() {
    let (url, seen) = server(vec![(400, "{}".into()), says("Please send the report today.", "stop")]).await;
    let (typed, _) = dictate(&url, true, "please send the report today").await;
    assert_eq!(typed, "Please send the report today.");
    let seen = seen.lock().unwrap();
    assert!(seen[0].contains("temperature") && !seen[1].contains("temperature"));
}

#[tokio::test]
async fn snippet_text_stays_on_this_computer() {
    let secret = Database::new_in_memory().unwrap().get_snippets().unwrap().into_iter().find(|s| s.trigger == ";sig").unwrap().expansion;
    for (said, marker_kept) in [("thank you for your help, insert snippet signature", true), ("thank you for your help ;sig", true), ("thank you for your help ;sig", false)] {
        // The stand-in must echo the marker, so find its number first
        let index = Database::new_in_memory().unwrap().get_snippets().unwrap().iter().position(|s| s.trigger == ";sig").unwrap();
        let reply = if marker_kept { format!("Thank you for your help. Snippetmarker{index}") } else { "Thank you for your help.".into() };
        let (url, seen) = server(vec![says(&reply, "stop")]).await;
        let (typed, _) = dictate(&url, true, said).await;
        assert!(typed.contains(secret.trim()), "{typed}");
        assert!(!typed.contains("Snippetmarker"), "{typed}");
        let request = seen.lock().unwrap()[0].clone();
        assert!(!request.contains(secret.lines().next().unwrap()), "{request}");
    }
}

#[tokio::test]
async fn models_come_from_the_provider() {
    let (url, seen) = server(vec![(200, r#"{"data":[{"id":"b"},{"id":"text-embed"},{"id":"a"}]}"#.into())]).await;
    let models = ai::providers::CloudAIClient::list_models("custom", "key", Some(&url)).await.unwrap();
    assert_eq!(models, ["a", "b"]);
    assert!(seen.lock().unwrap()[0].starts_with("GET /v1/models "));
}
