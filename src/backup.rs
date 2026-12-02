use crate::store::App;
use anyhow::{Context, Result, ensure};
use ring::{aead, pbkdf2, rand::{SecureRandom, SystemRandom}};
use rusqlite::{Connection, DatabaseName, backup::Backup, serialize::OwnedData};
use std::{fs::{self, OpenOptions}, io::Write, path::Path, ptr::NonNull, time::Duration};

const MAGIC: &[u8; 8] = b"BAGUETT1";
const HEADER: usize = MAGIC.len() + 16 + 12;
pub const LIMIT: usize = 512 * 1024 * 1024;
const PENDING: &str = "restore-pending.sqlite3";

fn key(password: &[u8], salt: &[u8]) -> Result<aead::LessSafeKey> {
    ensure!((12..=1024).contains(&password.len()), "Le mot de passe doit compter au moins 12 octets");
    let mut bytes = [0; 32];
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, 600_000.try_into().unwrap(), salt, password, &mut bytes);
    let key = aead::UnboundKey::new(&aead::AES_256_GCM, &bytes);
    bytes.fill(0);
    Ok(aead::LessSafeKey::new(key.map_err(|_| anyhow::anyhow!("Clé de sauvegarde invalide"))?))
}

fn encrypt(mut data: Vec<u8>, password: &[u8]) -> Result<Vec<u8>> {
    let mut header = [0; HEADER];
    header[..MAGIC.len()].copy_from_slice(MAGIC);
    SystemRandom::new().fill(&mut header[MAGIC.len()..])
        .map_err(|_| anyhow::anyhow!("Impossible de générer le sel de sauvegarde"))?;
    let nonce = aead::Nonce::assume_unique_for_key(header[24..].try_into()?);
    let tag = key(password, &header[8..24])?
        .seal_in_place_separate_tag(nonce, aead::Aad::from(&header), &mut data)
        .map_err(|_| anyhow::anyhow!("Échec du chiffrement"))?;
    data.extend_from_slice(tag.as_ref());
    data.splice(..0, header);
    Ok(data)
}

fn decrypt<'a>(data: &'a mut [u8], password: &[u8]) -> Result<&'a mut [u8]> {
    ensure!((HEADER + 16..=LIMIT).contains(&data.len()), "Taille de sauvegarde invalide");
    let (header, encrypted) = data.split_at_mut(HEADER);
    ensure!(&header[..8] == MAGIC, "Format de sauvegarde Baguette inconnu");
    let nonce = aead::Nonce::assume_unique_for_key(header[24..].try_into()?);
    key(password, &header[8..24])?
        .open_in_place(nonce, aead::Aad::from(header), encrypted)
        .map_err(|_| anyhow::anyhow!("Mot de passe incorrect ou sauvegarde endommagée"))
}

fn copy(source: &Connection, target: &mut Connection) -> Result<()> {
    Backup::new(source, target)?.run_to_completion(128, Duration::from_millis(5), None)?;
    Ok(())
}

fn snapshot(source: &Connection) -> Result<Connection> {
    let size: i64 = source.query_row("SELECT page_size*page_count FROM pragma_page_size(), pragma_page_count()", [], |r|r.get(0))?;
    ensure!(size <= (LIMIT - HEADER - 16) as i64, "Sauvegarde trop volumineuse (maximum 512 Mio)");
    let mut target=Connection::open_in_memory()?;
    copy(source,&mut target)?;
    Ok(target)
}

fn open_snapshot(bytes:&[u8]) -> Result<Connection> {
    ensure!(bytes.starts_with(b"SQLite format 3\0"), "Base SQLite invalide");
    let mut db=Connection::open_in_memory()?;
    // SQLite owns this buffer after deserialize and releases it with sqlite3_free.
    let ptr=NonNull::new(unsafe {rusqlite::ffi::sqlite3_malloc64(bytes.len() as u64)}.cast::<u8>())
        .context("Mémoire insuffisante pour restaurer la sauvegarde")?;
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(),ptr.as_ptr(),bytes.len());
        db.deserialize(DatabaseName::Main,OwnedData::from_raw_nonnull(ptr,bytes.len()),true)?;
    }
    db.execute_batch("PRAGMA trusted_schema=OFF")?;
    ensure!(db.query_row("PRAGMA integrity_check(1)",[],|r|r.get::<_,String>(0))? == "ok", "Base de sauvegarde endommagée");
    ensure!(!db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type IN ('trigger','view') OR sql LIKE 'CREATE VIRTUAL TABLE%')",[],|r|r.get::<_,bool>(0))?, "Schéma de sauvegarde incompatible");
    let tables:i64=db.query_row("SELECT count(*) FROM sqlite_schema WHERE type='table' AND name IN ('secrets','configs','members','visual_files','jobs')",[],|r|r.get(0))?;
    ensure!(tables==5,"Cette sauvegarde ne contient pas une base Baguette");
    Ok(db)
}

pub fn export(app:&App, password:&[u8]) -> Result<Vec<u8>> {
    let db=snapshot(&app.db.lock().unwrap())?;
    let mut bytes=db.serialize(DatabaseName::Main)?.to_vec();
    // A snapshot opened in memory has no WAL sidecar.
    bytes[18..20].copy_from_slice(&[1,1]);
    encrypt(bytes,password)
}

fn write_new(path:&Path, data:&[u8]) -> Result<()> {
    let mut file=OpenOptions::new().write(true).create_new(true).open(path)?;
    if let Err(error)=file.write_all(data).and_then(|_|file.sync_all()) {
        drop(file);
        let _=fs::remove_file(path);
        return Err(error.into());
    }
    Ok(())
}

pub fn stage_restore(app:&App, mut data:Vec<u8>, password:&[u8]) -> Result<serde_json::Value> {
    let bytes=decrypt(&mut data,password)?;
    let source=open_snapshot(bytes)?;
    // Run migrations against a disposable copy before touching the local state.
    let mut validation=Connection::open_in_memory()?;
    copy(&source,&mut validation)?;
    App::from_connection(&app.db_path,validation).context("Sauvegarde incompatible avec cette version")?;
    let prior=export(app,password)?;
    let dir=app.db_path.parent().context("Dossier de données introuvable")?;
    let rollback=dir.join(format!("avant-restauration-{}.baguette",uuid::Uuid::new_v4()));
    let path=dir.join(PENDING);
    let temp=dir.join(format!("restore-{}.tmp",uuid::Uuid::new_v4()));
    let status=crate::restart::request_change(app, || {
        ensure!(!path.exists(),"Une restauration est déjà en attente");
        write_new(&rollback,&prior)?;
        write_new(&temp,bytes)?;
        if let Err(error)=fs::rename(&temp,&path) {
            let _=fs::remove_file(&temp);
            return Err(error.into());
        }
        Ok(())
    }, ||{ let _=fs::remove_file(&path); })?;
    Ok(serde_json::json!({"instance":status["instance"],"recovery":rollback.file_name().unwrap().to_string_lossy()}))
}

pub fn startup(path:&Path) -> Result<App> {
    let pending=path.with_file_name(PENDING);
    if !pending.exists() {return App::init(path);}
    let processing=path.with_file_name(format!("restore-{}.tmp",uuid::Uuid::new_v4()));
    fs::rename(&pending,&processing)?;
    let imported=fs::read(&processing);
    fs::remove_file(&processing)?;
    let source=open_snapshot(&imported?)?;
    let mut disk=Connection::open(path)?;
    let old=snapshot(&disk)?;
    copy(&source,&mut disk)?;
    drop(disk);
    match App::init(path) {
        Ok(app)=>Ok(app),
        Err(error)=>{
            copy(&old,&mut Connection::open(path)?)?;
            eprintln!("Restauration refusée : {error}");
            App::init(path)
        }
    }
}

pub fn recovery_database(path:&Path, destination:&Path) -> Result<()> {
    let mut out=Connection::open(destination)?;
    copy(&Connection::open(path)?,&mut out)?;
    Ok(())
}

#[test]
fn encrypted_snapshot_preserves_data_and_rejects_wrong_password_and_tampering() {
    let app=App::init(Path::new(":memory:")).unwrap();
    app.put("discord","token-fictif-discord").unwrap();
    app.put("image","cle-fictive-images").unwrap();
    {
        let db=app.db.lock().unwrap();
        db.execute("INSERT INTO members VALUES('1','2',75,0)",[]).unwrap();
        db.execute("INSERT INTO visual_files VALUES('1','anniversary:0',x'abc123')",[]).unwrap();
    }
    let password=b"phrase de test locale";
    let encrypted=export(&app,password).unwrap();
    assert!(!encrypted.windows(20).any(|window|window==b"token-fictif-discord"));
    let mut invalid=encrypted.clone();
    assert!(decrypt(&mut invalid,b"autre mot de passe").is_err());
    let mut invalid=encrypted.clone();
    *invalid.last_mut().unwrap()^=1;
    assert!(decrypt(&mut invalid,password).is_err());
    let mut encrypted=encrypted;
    let src=open_snapshot(decrypt(&mut encrypted,password).unwrap()).unwrap();
    let mut restored=Connection::open_in_memory().unwrap();
    copy(&src,&mut restored).unwrap();
    let restored=App::from_connection(Path::new(":memory:"),restored).unwrap();
    assert_eq!(restored.key("discord"),"token-fictif-discord");
    assert_eq!(restored.key("image"),"cle-fictive-images");
    assert_eq!(restored.points("1","2").unwrap(),75);
    let visual:Vec<u8>=restored.db.lock().unwrap().query_row("SELECT image FROM visual_files",[],|row|row.get(0)).unwrap();
    assert_eq!(visual,[0xAB,0xC1,0x23]);
}
