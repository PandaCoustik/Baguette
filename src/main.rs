mod anniversary;
mod backup;
mod cards;
mod discord;
mod commands;
mod gateway;
mod membership;
mod moderation;
mod purge;
mod planner;
mod restart;
mod store;
#[cfg(test)]
mod tests;
mod twitch;
mod updates;
#[cfg(windows)]
mod tray;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::path::PathBuf;
use store::App;
fn host() -> &'static str {
    static ADDR: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ADDR.get_or_init(|| {
        let port = std::env::var("PANDORA_DISCORD_PORT")
            .ok()
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(47931);
        format!("127.0.0.1:{port}")
    })
}
fn local_ui(headers:&HeaderMap) -> bool {
    let value=|key|headers.get(key).and_then(|v|v.to_str().ok()).unwrap_or("");
    value("host")==host() && value("x-pandora-admin")=="local" && value("origin")==format!("http://{}",host())
}

fn api_error(error:anyhow::Error) -> Response {
    let message=error.to_string();
    (StatusCode::BAD_REQUEST, Json(json!({"error":message.split("https://").next().unwrap_or("Erreur réseau")}))).into_response()
}

async fn backup_file(State(app):State<App>,headers:HeaderMap,Json(args):Json<Value>) -> Response {
    if !local_ui(&headers){return StatusCode::FORBIDDEN.into_response();}
    let password=discord::s(&args,"password").to_owned();
    match tokio::task::spawn_blocking(move||{
        let _guard=app.maintenance.try_acquire().map_err(|_|anyhow::anyhow!("Une maintenance est en cours"))?;
        backup::export(&app,password.as_bytes())
    }).await {
        Ok(Ok(bytes))=>([("Content-Type","application/octet-stream"),("Content-Disposition","attachment; filename=baguette.baguette"),("Cache-Control","no-store")],bytes).into_response(),
        Ok(Err(error))=>api_error(error),
        Err(error)=>api_error(error.into()),
    }
}

async fn restore_file(State(app):State<App>,request:Request) -> Response {
    use base64::Engine;
    if !local_ui(request.headers()){return StatusCode::FORBIDDEN.into_response();}
    let encoded=request.headers().get("x-baguette-backup-password").map(|v|v.as_bytes()).unwrap_or_default();
    let Ok(password)=base64::engine::general_purpose::STANDARD.decode(encoded) else{return StatusCode::BAD_REQUEST.into_response();};
    let Ok(guard)=app.maintenance.clone().try_acquire_owned() else {
        return api_error(anyhow::anyhow!("Une maintenance est en cours"));
    };
    let Ok(body)=axum::body::to_bytes(request.into_body(),backup::LIMIT).await else {
        return api_error(anyhow::anyhow!("Sauvegarde illisible ou trop volumineuse"));
    };
    match tokio::task::spawn_blocking(move||{
        let _guard=guard;
        backup::stage_restore(&app,body.into(),&password)
    }).await {
        Ok(Ok(status))=>Json(status).into_response(),
        Ok(Err(error))=>api_error(error),
        Err(error)=>api_error(error.into()),
    }
}
async fn api(State(app): State<App>, headers: HeaderMap, Json(args): Json<Value>) -> Response {
    let header = |k: &str| headers.get(k).and_then(|v| v.to_str().ok()).unwrap_or("");
    if header("host") != host() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ui = local_ui(&headers);
    let connector = header("authorization") == format!("Bearer {}", app.key("bridge"));
    if !ui && !connector {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match app.action(&args, ui).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => {
            let message = e.to_string();
            (
                StatusCode::BAD_REQUEST,
                Json(json!({"error":message.split("https://").next().unwrap_or("Erreur réseau")})),
            )
                .into_response()
        }
    }
}
fn data_dir() -> PathBuf {
    std::env::var_os("PANDORA_DISCORD_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(
                std::env::var_os("LOCALAPPDATA")
                    .or_else(|| std::env::var_os("HOME"))
                    .unwrap_or_else(|| ".".into()),
            )
            .join("PandoraDiscord")
        })
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> anyhow::Result<()> {
    let mode=std::env::args_os().nth(1);
    if mode.as_deref() == Some(std::ffi::OsStr::new("--restart-helper")) {
        return restart::handoff();
    }
    let dir=data_dir();
    std::fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let listener = tokio::net::TcpListener::bind(host()).await?;
    let app = backup::startup(&dir.join("bot.sqlite3"))?;
    if app.key("bridge").is_empty() {
        app.put("bridge", &uuid::Uuid::new_v4().to_string())?;
    }
    std::fs::write(dir.join("connector.key"), app.key("bridge"))?;
    tokio::spawn(gateway::run(app.clone()));
    tokio::spawn(twitch::monitor(app.clone()));
    tokio::spawn(membership::monitor(app.clone()));
    tokio::spawn(updates::monitor(app.clone()));
    let mut restart = app.restart.subscribe();
    #[cfg(windows)]
    let _tray = tray::start(app.clone());
    let router=Router::new().route("/",get(||async{([("Content-Security-Policy","default-src 'self'; img-src 'self' data: https://cdn.discordapp.com https://media.discordapp.net; style-src 'self' 'unsafe-inline'; frame-ancestors 'self' http://127.0.0.1:* http://localhost:*; object-src 'none'; base-uri 'none'"),("Referrer-Policy","no-referrer")],Html(include_str!("../web/index.html")))})).route("/baguette.png",get(||async{([("Content-Type","image/png")],include_bytes!("../assets/baguette-256.png").as_slice())})).route("/app.js",get(||async{([("Content-Type","text/javascript; charset=utf-8")],concat!("const commandActions = ",include_str!("../web/command-actions.json"),";\n",include_str!("../web/console.js"), "\n", include_str!("../web/app.js")))})).route("/thumbnails/{guild}/{group}/{index}",get(cards::visual::custom_thumbnail)).route("/previews/{version}/{group}/{index}",get(cards::visual::serve_thumbnail)).route("/visuals/{guild}/{group}/{index}",get(cards::visual::serve)).route("/style.css",get(||async{([("Content-Type","text/css")],include_str!("../web/style.css"))})).route("/api",post(api).layer(DefaultBodyLimit::max(3<<20))).route("/backup",post(backup_file).layer(DefaultBodyLimit::max(4096))).route("/restore",post(restore_file).layer(DefaultBodyLimit::max(backup::LIMIT))).with_state(app);
    println!("Administration : http://{}", host());
    if mode.as_deref()==Some(std::ffi::OsStr::new("--update-readiness")) {println!("BAGUETTE_READY");}
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            let _ = restart.wait_for(|requested| *requested).await;
        })
        .await?;
    Ok(())
}
