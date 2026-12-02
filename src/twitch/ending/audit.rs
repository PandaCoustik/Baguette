use super::*;
use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use std::sync::{Arc, Mutex};
#[derive(Default)]
struct Service {
    stream: bool,
    replay: bool,
    messages: Vec<(Method, String, String)>,
}
async fn mock(
    State(shared): State<Arc<Mutex<Service>>>,
    method: Method,
    uri: Uri,
    bytes: Bytes,
) -> Response {
    let mut state = shared.lock().unwrap();
    let path = uri.path();
    let response = match path {
        "/device" => {
            json!({"device_code":"fixture","user_code":"TEST","expires_in":60,"interval":5,"verification_uri":"http://localhost"})
        }
        "/token" => json!({"access_token":"fixture","refresh_token":"fixture-refresh"}),
        "/validate" => json!({}),
        "/users" => json!({"data":[{"id":"100"}]}),
        "/eventsub/subscriptions" => {
            state.messages.push((
                method,
                path.into(),
                String::from_utf8_lossy(&bytes).into_owned(),
            ));
            json!({"data":[]})
        }

        "/streams" if state.stream => {
            json!({"data":[{"id":"987","title":"Une fusée 🐼","game_name":"Science","started_at":"2025-01-01T13:00:00Z"}]})
        }
        "/videos" if state.replay => {
            json!({"data":[{"id":"654","stream_id":"987","type":"archive"}]})
        }
        "/streams" | "/videos" => json!({"data":[]}),
        x if x.starts_with("/channels/") && x.contains("/messages") => {
            state.messages.push((
                method,
                path.to_string(),
                String::from_utf8_lossy(&bytes).into_owned(),
            ));
            json!({"id":"321"})
        }
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    Json(response).into_response()
}

#[tokio::test]
async fn retries_multichannel_and_delayed_replay() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut app = App::init(std::path::Path::new(":memory:")).unwrap();
    app.fixture_url = Some(format!("http://{}", listener.local_addr().unwrap()));
    let shared = Arc::new(Mutex::new(Service::default()));
    let router = Router::new().fallback(mock).with_state(shared.clone());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let target =
        json!({"channel":"20","channels":["20","21","20"],"roles":["71","72"],"login":"test"});
    shared.lock().unwrap().stream = true;
    assert!(
        announce(&app, "1", &target, &Value::Null, "100", Some("888"))
            .await
            .is_err()
    );
    assert!(shared.lock().unwrap().messages.is_empty());
    for _ in 0..2 {
        announce(&app, "1", &target, &Value::Null, "100", Some("987"))
            .await
            .unwrap();
    }
    assert_eq!(shared.lock().unwrap().messages.len(), 2);
    assert!(
        shared
            .lock()
            .unwrap()
            .messages
            .iter()
            .all(|(m, _, body)| *m == Method::POST && body.contains("<@&71> <@&72>"))
    );
    shared.lock().unwrap().stream = false;
    announce(&app, "1", &target, &Value::Null, "100", None)
        .await
        .unwrap();
    let mut p = next(&app).unwrap().unwrap();
    assert!(!update(&app, &p).await.unwrap());
    {
        let state = shared.lock().unwrap();
        let edit = state.messages.last().unwrap();
        assert_eq!(edit.0, Method::PATCH);
        assert!(!edit.2.contains("twitch.tv/videos/654"));
    }
    p.painted = true;
    shared.lock().unwrap().replay = true;
    assert!(update(&app, &p).await.unwrap());
    assert!(
        shared
            .lock()
            .unwrap()
            .messages
            .last()
            .unwrap()
            .2
            .contains("twitch.tv/videos/654")
    );
    let roles = vec![
        "123456789012345678".to_string(),
        "123456789012345679".to_string(),
    ];
    let suffix = role_suffix(&roles).unwrap();
    let text = live_text(&"🐼".repeat(990), &suffix);
    assert!(text.encode_utf16().count() <= 2000 && text.ends_with(&suffix));
    assert!(role_suffix(&vec!["1".to_string(); 101]).is_err());
    server.abort();
}

#[tokio::test]
async fn device_authorization_and_eventsub_session() {
    let mut app = App::init(std::path::Path::new(":memory:")).unwrap();
    let http = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    app.fixture_url = Some(format!("http://{}", http.local_addr().unwrap()));
    let shared = Arc::new(Mutex::new(Service::default()));
    let router = Router::new().fallback(mock).with_state(shared.clone());
    let server = tokio::spawn(async move { axum::serve(http, router).await.unwrap() });
    let connected = action(
        &app,
        "1",
        &json!({"action":"twitch_connect","client":"fixture"}),
    )
    .await
    .unwrap();
    assert_eq!(connected["code"], "TEST");
    tokio::time::timeout(Duration::from_secs(12), async {
        while read(&app, "1", "auth").is_null() {
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
    })
    .await
    .unwrap();
    save(&app, "1", "target", json!({"channel":"20","login":"test"})).unwrap();
    let ws = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", ws.local_addr().unwrap());
    let sender = tokio::spawn(async move {
        let (tcp, _) = ws.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(tcp).await.unwrap();
        for frame in [
            json!({"metadata":{"message_type":"session_welcome"},"payload":{"session":{"id":"test","keepalive_timeout_seconds":10}}}),
            json!({"metadata":{"message_type":"session_keepalive"}}),
            json!({"metadata":{"message_type":"notification","subscription_type":"stream.offline","message_timestamp":"2026-01-01T19:00:00Z"}}),
            json!({"metadata":{"message_type":"session_reconnect"}}),
        ] {
            socket.send(Message::Text(frame.to_string())).await.unwrap();
        }
    });
    session(&app, "1", &url).await.unwrap();
    sender.await.unwrap();
    assert_eq!(app.key(&key("1", "state")), "En écoute sur Twitch");
    let calls = shared.lock().unwrap();
    assert_eq!(calls.messages.len(), 2);
    for (i, kind) in ["stream.online", "stream.offline"].iter().enumerate() {
        let request: Value = serde_json::from_str(&calls.messages[i].2).unwrap();
        assert_eq!(request["type"], *kind);
        assert_eq!(request["transport"]["session_id"], "test");
    }
    server.abort();
}
