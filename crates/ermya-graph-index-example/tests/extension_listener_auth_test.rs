#![cfg(all(feature = "plain-tcp", unix))]

use std::sync::{Arc, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine;
use ermya_graph::{Graph, GraphConfig};
use ermya_graph_protocol::bolt_frame::{BoltChunkedReader, BoltChunkedWriter};
use ermya_graph_protocol::bolt_message::{BoltRequest, BoltResponse};
use ermya_graph_protocol::{BOLT_MAGIC, PackStreamValue, decode_response, encode_request};
use ermya_graph_server::auth::{SecretString, SystemGraphAuthStore, UserStore};
use ermya_graph_server::config::ServerConfig;
use ermya_graph_server::migration::{CURRENT_DISK_LAYOUT, write};
use ermya_graph_server::registry::{
    DbHandle, EngineLimits, GraphRegistry, RegistryError, SingleDatabaseManager,
};
use ermya_graph_server::startup::{
    ExtensionListener, PaidStartupHooks, RegistryBundle, RegistryFactory,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const ACTIVE_ACK: &[u8] = b"HTTP/1.1 100 Continue\r\n\r\n";

// Test-only edition: both databases use the production single-database manager.
// The access rule is deliberately small so this test isolates the public hook.
struct TwoDatabaseRegistry {
    alpha: SingleDatabaseManager,
    beta: SingleDatabaseManager,
}

#[async_trait]
impl GraphRegistry for TwoDatabaseRegistry {
    async fn acquire(&self, db: &str, user: &str) -> Result<DbHandle, RegistryError> {
        match (db, user) {
            ("alpha", "alice") => self.alpha.acquire(db, user).await,
            ("beta", "bob") => self.beta.acquire(db, user).await,
            ("alpha" | "beta", _) => Err(RegistryError::Unauthorized),
            _ => Err(RegistryError::DatabaseNotFound(db.to_owned())),
        }
    }

    async fn close_all(&self, timeout: Duration) {
        self.alpha.close_all(timeout).await;
        self.beta.close_all(timeout).await;
    }

    async fn close_all_checked(&self, timeout: Duration) -> Result<(), RegistryError> {
        self.alpha.close_all_checked(timeout).await?;
        self.beta.close_all_checked(timeout).await
    }
}

fn credentials(request: &str) -> Option<(String, String)> {
    let value = request.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("authorization")
            .then_some(value.trim())
    })?;
    let encoded = value.strip_prefix("Basic ")?;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let decoded = String::from_utf8(decoded).ok()?;
    let (user, secret) = decoded.split_once(':')?;
    Some((user.to_owned(), secret.to_owned()))
}

async fn bolt_access(
    addr: std::net::SocketAddr,
    user: &str,
    secret: &str,
    db: &str,
) -> (bool, bool) {
    let mut socket = tokio::net::TcpStream::connect(addr).await.unwrap();
    let mut handshake = [0_u8; 20];
    handshake[..4].copy_from_slice(&BOLT_MAGIC);
    handshake[4..8].copy_from_slice(&0x0004_0404_u32.to_be_bytes());
    socket.write_all(&handshake).await.unwrap();
    let mut version = [0_u8; 4];
    socket.read_exact(&mut version).await.unwrap();
    assert_eq!(version, [0, 0, 4, 4]);
    let (read, write) = tokio::io::split(socket);
    let mut reader = BoltChunkedReader::new(read);
    let mut writer = BoltChunkedWriter::new(write);
    let hello = BoltRequest::Hello {
        extra: [("principal", user), ("credentials", secret)]
            .into_iter()
            .map(|(key, value)| (key.to_owned(), PackStreamValue::String(value.to_owned())))
            .collect(),
    };
    writer
        .write_message(&encode_request(&hello).unwrap())
        .await
        .unwrap();
    let response = reader.read_message().await.unwrap().unwrap();
    let authenticated = matches!(
        decode_response(&response).unwrap(),
        BoltResponse::Success { .. }
    );
    if !authenticated {
        return (false, false);
    }
    let run = BoltRequest::Run {
        query: "RETURN 1".to_owned(),
        params: vec![],
        extra: vec![("db".to_owned(), PackStreamValue::String(db.to_owned()))],
    };
    writer
        .write_message(&encode_request(&run).unwrap())
        .await
        .unwrap();
    let response = reader.read_message().await.unwrap().unwrap();
    let authorized = matches!(
        decode_response(&response).unwrap(),
        BoltResponse::Success { .. }
    );
    (true, authorized)
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one server instance verifies authentication, access and draining"
)]
async fn extension_http_uses_server_auth_and_database_access_and_drains() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let system_dir = dir.path().join("system");
    std::fs::create_dir(&system_dir).unwrap();
    std::fs::set_permissions(&system_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let alice_secret = format!("alice-{}", uuid::Uuid::now_v7());
    let bob_secret = format!("bob-{}", uuid::Uuid::now_v7());
    {
        let graph = Graph::open(&system_dir, &GraphConfig::default()).unwrap();
        let users = SystemGraphAuthStore::new(Arc::new(RwLock::new(graph))).unwrap();
        users
            .create_user("alice", &SecretString::new(alice_secret.clone()), false)
            .await
            .unwrap();
        users
            .create_user("bob", &SecretString::new(bob_secret.clone()), false)
            .await
            .unwrap();
    }
    write(dir.path(), CURRENT_DISK_LAYOUT).unwrap();

    let factory: RegistryFactory =
        Arc::new(|config: &ServerConfig, users: Arc<SystemGraphAuthStore>| {
            Box::pin(async move {
                let users: Arc<dyn UserStore> = users;
                let data_dir = config.data_dir.as_ref().unwrap();
                let alpha = SingleDatabaseManager::new(
                    Arc::clone(&users),
                    data_dir.join("databases/alpha"),
                    "alpha".to_owned(),
                    EngineLimits::default(),
                )
                .await
                .map_err(ermya_graph_server::error::ServerError::Registry)?;
                let beta = SingleDatabaseManager::new(
                    users,
                    data_dir.join("databases/beta"),
                    "beta".to_owned(),
                    EngineLimits::default(),
                )
                .await
                .map_err(ermya_graph_server::error::ServerError::Registry)?;
                Ok(RegistryBundle {
                    registry: Arc::new(TwoDatabaseRegistry { alpha, beta }),
                    multi_tenant: None,
                })
            })
        });
    let hooks = PaidStartupHooks {
        extension_listener: Some(Arc::new(|auth, registry, mut shutdown| {
            Box::pin(async move {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
                let addr = listener.local_addr()?;
                let task = tokio::spawn(async move {
                    loop {
                        tokio::select! {
                            changed = shutdown.changed() => {
                                changed.map_err(|error| std::io::Error::other(error.to_string()))?;
                                if *shutdown.borrow() { break; }
                            }
                            accepted = listener.accept() => {
                                let (mut socket, _) = accepted?;
                                let mut bytes = Vec::new();
                                let mut chunk = [0; 512];
                                let mut acknowledged = false;
                                while !bytes.ends_with(b"\r\n\r\n") {
                                    let count = socket.read(&mut chunk).await?;
                                    if count == 0 || bytes.len() + count > 4096 {
                                        return Err(std::io::Error::other("invalid test HTTP request").into());
                                    }
                                    bytes.extend_from_slice(&chunk[..count]);
                                    if !acknowledged && bytes.windows(b"X-Active: yes".len()).any(|part| part == b"X-Active: yes") {
                                        socket.write_all(ACTIVE_ACK).await?;
                                        acknowledged = true;
                                    }
                                }
                                let request = String::from_utf8_lossy(&bytes);
                                let database = request.split_whitespace().nth(1).unwrap_or("").trim_start_matches('/');
                                let status = match credentials(&request) {
                                    Some((user, secret)) if auth.authenticate(&user, &secret).await.is_ok() => {
                                        if registry.acquire(database, &user).await.is_ok() {
                                            "200 OK"
                                        } else {
                                            "403 Forbidden"
                                        }
                                    }
                                    _ => "401 Unauthorized",
                                };
                                socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await?;
                            }
                        }
                    }
                    Ok(())
                });
                Ok(ExtensionListener { addr, task })
            })
        })),
        ..Default::default()
    };
    let config = ServerConfig {
        bind_addr: "127.0.0.1:0".into(),
        data_dir: Some(dir.path().to_path_buf()),
        ..Default::default()
    };
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    let mut server = tokio::spawn(ermya_graph_server::start_server_with_registry(
        config,
        shutdown_rx,
        Some(ready_tx),
        factory,
        hooks,
    ));
    let ready = tokio::time::timeout(Duration::from_secs(10), ready_rx)
        .await
        .unwrap()
        .unwrap();
    let addr = ready.extension_addr.unwrap();
    let bolt_addr = ready.bolt_addr;
    let client = reqwest::Client::new();
    for (user, secret, database, expected) in [
        ("alice", alice_secret.as_str(), "alpha", 200),
        ("alice", alice_secret.as_str(), "beta", 403),
        ("bob", bob_secret.as_str(), "beta", 200),
        ("bob", bob_secret.as_str(), "alpha", 403),
        ("alice", bob_secret.as_str(), "alpha", 401),
    ] {
        let response = client
            .get(format!("http://{addr}/{database}"))
            .basic_auth(user, Some(secret))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status().as_u16(), expected, "{user}/{database}");
        let (authenticated, authorized) = bolt_access(bolt_addr, user, secret, database).await;
        assert_eq!(
            authenticated,
            expected != 401,
            "Bolt HELLO {user}/{database}"
        );
        assert_eq!(authorized, expected == 200, "Bolt RUN {user}/{database}");
    }

    let mut active = tokio::net::TcpStream::connect(addr).await.unwrap();
    let partial = format!(
        "GET /alpha HTTP/1.1\r\nHost: local\r\nAuthorization: Basic {}\r\nX-Active: yes\r\n",
        base64::engine::general_purpose::STANDARD.encode(format!("alice:{alice_secret}"))
    );
    active.write_all(partial.as_bytes()).await.unwrap();
    let mut acknowledgment = vec![0; ACTIVE_ACK.len()];
    active.read_exact(&mut acknowledgment).await.unwrap();
    assert_eq!(acknowledgment, ACTIVE_ACK);
    shutdown_tx.send(true).unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut server)
            .await
            .is_err()
    );
    active.write_all(b"\r\n").await.unwrap();
    let mut response = Vec::new();
    active.read_to_end(&mut response).await.unwrap();
    assert!(response.starts_with(b"HTTP/1.1 200 OK"));
    let _handle = tokio::time::timeout(Duration::from_secs(10), server)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}
