use crate::store::App;
use anyhow::{Context, Result, ensure};
use ring::digest::{Context as Digest, SHA256};
use serde::Deserialize;
use serde_json::{Value,json};
use std::{path::Path, time::Duration};
use tokio::io::AsyncWriteExt;

const REPOSITORY: &str = match option_env!("BAGUETTE_UPDATE_REPOSITORY") {
    Some(value) => value,
    None => "PandaCoustik/Baguette",
};
const VERSION: &str = env!("CARGO_PKG_VERSION");
const NAME: &str = "Baguette-Windows-x64.exe";
const MAX_EXE: u64 = 160 * 1024 * 1024;
const CHECK_INTERVAL: Duration = Duration::from_secs(86_400);

#[derive(Clone,Deserialize)]
struct Asset { name:String, browser_download_url:String, digest:Option<String>, size:u64 }
#[derive(Deserialize)]
struct Release { tag_name:String, draft:bool, prerelease:bool, assets:Vec<Asset> }
#[derive(Default)]
pub struct UpdateStatus {
    check_at:Option<std::time::Instant>,
    available:Option<String>,
    error:Option<String>,
}

fn version(tag:&str) -> Option<(u32,u32,u32)> {
    let mut parts=tag.strip_prefix('v').unwrap_or(tag).split('.');
    let version=(parts.next()?.parse().ok()?,parts.next()?.parse().ok()?,parts.next()?.parse().ok()?);
    if parts.next().is_some() {None} else {Some(version)}
}

fn candidate(release:Release) -> Result<Option<(String,Asset)>> {
    if release.draft || release.prerelease || version(&release.tag_name)<=version(VERSION) {return Ok(None);}
    let asset=release.assets.into_iter().find(|asset|asset.name==NAME)
        .context("Exécutable Windows x64 absent de la version GitHub")?;
    let url=format!("https://github.com/{REPOSITORY}/releases/download/{}/{NAME}",release.tag_name);
    ensure!(asset.browser_download_url==url && (1..=MAX_EXE).contains(&asset.size), "Fichier de mise à jour inattendu");
    ensure!(asset.digest.as_deref().and_then(|d|d.strip_prefix("sha256:"))
        .is_some_and(|d|d.len()==64 && d.bytes().all(|c|c.is_ascii_hexdigit())), "SHA-256 GitHub indisponible");
    Ok(Some((release.tag_name,asset)))
}

fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder().user_agent(concat!("Baguette/",env!("CARGO_PKG_VERSION")))
        .https_only(true).timeout(Duration::from_secs(120))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 4 || attempt.url().scheme() != "https"
                || !matches!(attempt.url().host_str(),Some("github.com"|"release-assets.githubusercontent.com"|"objects.githubusercontent.com"|"github-releases.githubusercontent.com")) {
                attempt.error("Redirection GitHub inattendue")
            } else {attempt.follow()}
        })).build()?)
}

async fn latest(http:&reqwest::Client) -> Result<Option<(String,Asset)>> {
    ensure!(cfg!(all(windows,target_arch="x86_64")), "Mise à jour intégrée réservée à Windows x64");
    let response=http.get(format!("https://api.github.com/repos/{REPOSITORY}/releases/latest"))
        .header("Accept","application/vnd.github+json").send().await?;
    if response.status()==reqwest::StatusCode::NOT_FOUND {
        anyhow::bail!("Aucune version publique n’est disponible sur le dépôt GitHub configuré");
    }
    candidate(response.error_for_status()?.json().await?)
}

pub async fn status(app:&App, refresh:bool) -> Value {
    let mut status=app.update.lock().await;
    if refresh || status.check_at.is_none_or(|t|t.elapsed()>=CHECK_INTERVAL) {
        let result=async {latest(&client()?).await}.await;
        status.check_at=Some(std::time::Instant::now());
        match result {
            Ok(release)=>{status.available=release.map(|(tag,_)|tag);status.error=None;}
            Err(error)=>{
                status.available=None;
                status.error=Some(if error.is::<reqwest::Error>() {"GitHub est temporairement inaccessible".into()} else {error.to_string()});
            }
        }
    }
    json!({"version":VERSION,"available":status.available,"error":status.error,"releases":format!("https://github.com/{REPOSITORY}/releases")})
}

pub async fn monitor(app:App) {
    let mut interval=tokio::time::interval(CHECK_INTERVAL);
    loop {
        interval.tick().await;
        status(&app,false).await;
    }
}

async fn download(http:&reqwest::Client, asset:&Asset, temp:&Path) -> Result<()> {
    let mut response=http.get(&asset.browser_download_url).send().await?.error_for_status()?;
    let mut file=tokio::fs::OpenOptions::new().create_new(true).write(true).open(temp).await?;
    let mut size=0;
    let mut hash=Digest::new(&SHA256);
    while let Some(bytes)=response.chunk().await? {
        size+=bytes.len() as u64;
        ensure!(size<=asset.size,"Téléchargement plus volumineux que prévu");
        hash.update(&bytes);
        file.write_all(&bytes).await?;
    }
    let actual=hash.finish().as_ref().iter().map(|b|format!("{b:02x}")).collect::<String>();
    let expected=asset.digest.as_deref().unwrap().trim_start_matches("sha256:");
    ensure!(size==asset.size && expected.eq_ignore_ascii_case(&actual),"Intégrité de la mise à jour non confirmée");
    file.sync_all().await?;
    Ok(())
}

pub async fn install(app:&App, expected:&str) -> Result<Value> {
    let _guard=app.maintenance.try_acquire().context("Une opération de maintenance est déjà en cours")?;
    ensure!(!*app.restart.borrow(), "Un redémarrage est déjà prévu");
    let http=client()?;
    let (tag,asset)=latest(&http).await?.context("Aucune mise à jour disponible")?;
    ensure!(tag==expected,"Une autre version est disponible. Relance la vérification.");
    let exe=std::env::current_exe()?;
    let staged=exe.with_extension("next.exe");
    ensure!(!staged.exists(),"Une mise à jour est déjà en attente");
    let temp=exe.with_extension(format!("download-{}.tmp",uuid::Uuid::new_v4()));
    let outcome=async {
        download(&http,&asset,&temp).await?;
        crate::restart::request_change(app,||{
            ensure!(!staged.exists(),"Une mise à jour est déjà en attente");
            std::fs::rename(&temp,&staged)?;
            Ok(())
        },||{let _=std::fs::remove_file(&staged);})
    }.await;
    let _=tokio::fs::remove_file(&temp).await;
    outcome
}

#[test]
fn accepts_only_newer_stable_release_with_expected_asset() {
    let release=|tag:&str, prerelease:bool, digest:Option<String>| Release {
        tag_name:tag.into(), draft:false, prerelease,
        assets:vec![Asset{name:NAME.into(),browser_download_url:format!("https://github.com/{REPOSITORY}/releases/download/{tag}/{NAME}"),digest,size:123}],
    };
    assert!(candidate(release("v9.0.0-beta",false,None)).unwrap().is_none());
    assert!(candidate(release("v9.0.0",true,None)).unwrap().is_none());
    assert!(candidate(release(VERSION,false,None)).unwrap().is_none());
    assert!(candidate(release("v9.0.0",false,None)).is_err());
    let digest=Some(format!("sha256:{}","a".repeat(64)));
    assert!(candidate(release("v9.0.0",false,digest.clone())).unwrap().is_some());
    let mut foreign=release("v9.0.0",false,digest);
    foreign.assets[0].browser_download_url="https://example.org/Baguette-Windows-x64.exe".into();
    assert!(candidate(foreign).is_err());
}
