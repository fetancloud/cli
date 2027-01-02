use std::io::{self, IsTerminal};
use std::net::{Ipv4Addr, SocketAddr};
use std::pin::pin;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use clap::{Args, value_parser};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Command;
use tokio::task::JoinSet;
use tokio::time::sleep;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{AUTHORIZATION, USER_AGENT};
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode};
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{Error, Message};
use url::Url;

use crate::api::{self, ApiClient};
use crate::commands::db::{Credentials, Database, find_database};
use crate::context::Context;
use crate::error::{self, ApiError, CliError, SilentExit};
use crate::output::print_error;
use crate::signal::stop_requested;

#[derive(Debug, Args)]
pub struct TunnelArgs {
    /// Database id or name
    database: String,
    /// Local port to listen on (default: the database's usual port, if it's free)
    #[arg(long, value_parser = value_parser!(u16).range(1..))]
    port: Option<u16>,
    /// Print only the local port
    #[arg(long, conflicts_with_all = ["url", "command"])]
    port_only: bool,
    /// Print the full local URL, including credentials
    #[arg(long, conflicts_with = "command")]
    url: bool,
    /// Run a command with DATABASE_URL pointing at the tunnel
    #[arg(last = true, value_name = "COMMAND")]
    command: Vec<String>,
}

#[derive(Deserialize)]
struct Target {
    url: String,
    token: String,
}

async fn prepare(
    api: &ApiClient,
    args: &TunnelArgs,
) -> Result<(TcpListener, Database, Option<Credentials>)> {
    let database = find_database(api, &args.database).await?;
    let default_port = if database.managed_database.engine == "mysql" {
        3306
    } else {
        5432
    };
    let listener = listen(args.port, default_port).await?;
    let address = listener.local_addr()?;
    let credentials = if args.url || !args.command.is_empty() {
        let mut credentials: Credentials = api
            .get(&["databases", &database.id, "credentials"], ())
            .await?;
        credentials.host = address.ip().to_string();
        credentials.port = address.port();
        credentials.url = local_url(&credentials)?;
        Some(credentials)
    } else {
        None
    };
    Ok((listener, database, credentials))
}

pub async fn tunnel(ctx: &Context, api: &ApiClient, args: TunnelArgs) -> Result<()> {
    let (listener, database, credentials) = prepare(api, &args).await?;
    let address = listener.local_addr()?;
    if let (Some(credentials), Some((program, command_args))) =
        (&credentials, args.command.split_first())
    {
        let mut child = Command::new(program)
            .args(command_args)
            .env("DATABASE_URL", &credentials.url)
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("Couldn't run {program}"))?;
        return tokio::select! {
            result = serve(ctx, listener, api, database.id) => {
                child.kill().await?;
                result?;
                Err(SilentExit(130).into())
            }
            status = child.wait() => {
                let status = status?;
                if status.success() { Ok(()) }
                // No code means a signal ended it, usually the same Ctrl+C.
                else { Err(SilentExit(status.code().unwrap_or(130)).into()) }
            }
        };
    }
    match credentials {
        Some(credentials) => ctx.report(&credentials, &credentials.url)?,
        None if args.port_only => ctx.report(json!({"port": address.port()}), address.port())?,
        None => ctx.report(endpoint(address), address)?,
    }
    if io::stdout().is_terminal() && !args.port_only {
        ctx.note("Press Ctrl+C to close the tunnel.");
    }
    serve(ctx, listener, api, database.id).await
}

fn endpoint(address: SocketAddr) -> serde_json::Value {
    json!({
        "host": address.ip().to_string(),
        "port": address.port(),
    })
}

async fn serve(
    ctx: &Context,
    listener: TcpListener,
    api: &ApiClient,
    database_id: String,
) -> Result<()> {
    let mut connections = JoinSet::<Result<()>>::new();
    let mut stop = pin!(stop_requested());
    loop {
        tokio::select! {
            () = &mut stop => return Ok(()),
            Some(closed) = connections.join_next() => {
                if let Err(err) = closed? {
                    if matches!(err.downcast_ref::<CliError>(), Some(CliError::SessionExpired))
                        || matches!(err.downcast_ref::<ApiError>().map(|e| e.status), Some(StatusCode::FORBIDDEN | StatusCode::NOT_FOUND)) {
                        return Err(err);
                    }
                    let err = err.context("Database connection lost. Reconnect your client to the same local port");
                    if ctx.globals.json {
                        eprintln!("{}", error::to_json(&err));
                    } else {
                        print_error(&err);
                    }
                }
            }
            accepted = listener.accept() => match accepted {
                Ok((socket, _)) => {
                    connections.spawn(forward(socket, api.clone(), database_id.clone()));
                }
                // Too many open files, for example. Open connections keep working.
                Err(err) => {
                    print_error(&err.into());
                    sleep(Duration::from_millis(500)).await;
                }
            },
        }
    }
}

async fn listen(port: Option<u16>, default: u16) -> Result<TcpListener> {
    let wanted = port.unwrap_or(default);
    match TcpListener::bind((Ipv4Addr::LOCALHOST, wanted)).await {
        Err(err) if port.is_none() && err.kind() == io::ErrorKind::AddrInUse => {
            Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?)
        }
        result => result.with_context(|| format!("Couldn't listen on port {wanted}")),
    }
}

/// Points the database's URL at the tunnel, which already encrypts the connection.
fn local_url(credentials: &Credentials) -> Result<String> {
    let mut url: Url = credentials.url.parse()?;
    url.set_host(Some(&credentials.host))?;
    url.set_port(Some(credentials.port))
        .map_err(|()| anyhow!("The database has an unexpected URL."))?;
    url.set_query(None);
    Ok(url.into())
}

async fn forward(socket: TcpStream, api: ApiClient, database_id: String) -> Result<()> {
    let target = api.post(&["databases", &database_id, "tunnel"], ()).await?;
    bridge(socket, target).await
}

/// Copies bytes between a local connection and the region's agent until either side closes.
async fn bridge(mut socket: TcpStream, target: Target) -> Result<()> {
    let mut request = target.url.into_client_request()?;
    let headers = request.headers_mut();
    headers.insert(AUTHORIZATION, format!("Bearer {}", target.token).parse()?);
    headers.insert(USER_AGENT, HeaderValue::from_static(api::USER_AGENT));
    let (mut agent, _) = connect_async(request).await.map_err(connection_error)?;

    let mut buffer = vec![0; 16 * 1024];
    loop {
        tokio::select! {
            read = socket.read(&mut buffer) => match read? {
                0 => {
                    agent.close(None).await?;
                    return Ok(());
                }
                length => agent.send(Message::binary(buffer[..length].to_vec())).await?,
            },
            message = agent.next() => match message.transpose()? {
                Some(Message::Binary(data)) => socket.write_all(&data).await?,
                Some(Message::Close(Some(frame))) if frame.code != CloseCode::Normal => {
                    bail!("The region closed the tunnel (WebSocket {})", u16::from(frame.code));
                }
                None => bail!("The region stopped responding without a close frame"),
                Some(Message::Close(_)) => {
                    socket.shutdown().await?;
                    return Ok(());
                }
                Some(_) => {}
            },
        }
    }
}

fn connection_error(err: Error) -> anyhow::Error {
    let Error::Http(response) = err else {
        return anyhow::Error::new(err).context("Couldn't open the tunnel");
    };
    match response.status() {
        StatusCode::SERVICE_UNAVAILABLE => anyhow!("The database's region isn't reachable."),
        status => ApiError::new(status, response.body().as_deref().unwrap_or_default()).into(),
    }
}

#[cfg(test)]
mod tests {
    use tokio_tungstenite::accept_hdr_async;
    use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

    use super::*;
    #[cfg(unix)]
    use crate::config::Store;
    #[cfg(unix)]
    use crate::context::GlobalOptions;
    use crate::test_server::{Reply, TestServer};

    async fn local_connection() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap());
        let (client, server) = tokio::join!(client, listener.accept());
        (client.unwrap(), server.unwrap().0)
    }

    fn database() -> serde_json::Value {
        json!({
            "id": "db_1",
            "name": "main",
            "status": "ready",
            "host": "db.internal",
            "port": 5432,
            "region": { "code": "fra", "name": "Frankfurt" },
            "managedDatabase": {
                "engine": "postgres",
                "username": "app",
                "database_name": "app",
                "deletion_protection": false,
            },
        })
    }

    fn credentials() -> serde_json::Value {
        json!({
            "host": "db.internal",
            "port": 5432,
            "username": "app",
            "password": "secret",
            "database": "app",
            "url": "postgres://app:secret@db.internal:5432/app?sslmode=require",
        })
    }

    #[cfg(unix)]
    fn context() -> Context {
        Context {
            globals: GlobalOptions::default(),
            store: Store {
                config_dir: "/tmp".into(),
                cwd: "/tmp".into(),
                env_token: None,
            },
            api: ApiClient::new("http://127.0.0.1:1/v1").unwrap(),
        }
    }

    #[tokio::test]
    async fn reports_a_restart_without_replaying_the_connection() {
        use tokio_tungstenite::tungstenite::protocol::CloseFrame;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = Target {
            url: format!("ws://{}", listener.local_addr().unwrap()),
            token: "test".into(),
        };
        let agent = async {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            socket
                .close(Some(CloseFrame {
                    code: CloseCode::Restart,
                    reason: "restart".into(),
                }))
                .await
                .unwrap();
        };
        let (mut client, socket) = local_connection().await;
        let (bridged, ()) = tokio::join!(bridge(socket, target), agent);
        assert!(bridged.unwrap_err().to_string().contains("1012"));
        assert_eq!(client.read(&mut [0; 1]).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn carries_bytes_both_ways() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = Target {
            url: format!("ws://{}", listener.local_addr().unwrap()),
            token: "secret".into(),
        };
        let agent = async {
            let (stream, _) = listener.accept().await.unwrap();
            let check = |request: &Request, response: Response| {
                assert_eq!(request.headers()[AUTHORIZATION], "Bearer secret");
                Ok(response)
            };
            let mut socket = accept_hdr_async(stream, check).await.unwrap();
            let message = socket.next().await.unwrap().unwrap();
            assert_eq!(message, Message::binary("hello"));
            socket.send(Message::binary("hi there")).await.unwrap();
            socket.close(None).await.unwrap();
        };

        let (mut client, socket) = local_connection().await;
        client.write_all(b"hello").await.unwrap();
        let (bridged, ()) = tokio::join!(bridge(socket, target), agent);
        bridged.unwrap();
        let mut received = String::new();
        client.read_to_string(&mut received).await.unwrap();
        assert_eq!(received, "hi there");
    }

    #[tokio::test]
    async fn only_url_and_child_modes_fetch_credentials() {
        let server = TestServer::start(|request| match &*request.target {
            "/v1/databases?limit=100" => Reply::json(200, json!({ "items": [database()] })),
            "/v1/databases/db_1/credentials" => Reply::json(200, credentials()),
            other => panic!("Unexpected request {other}"),
        })
        .await;
        let api = ApiClient::new(&server.url("/v1")).unwrap();
        for (port_only, url, command) in [
            (false, false, vec![]),
            (true, false, vec![]),
            (false, true, vec![]),
            (false, false, vec!["migrate".into()]),
        ] {
            let args = TunnelArgs {
                database: "main".into(),
                port: Some(0),
                port_only,
                url,
                command,
            };
            let before = server.requests().len();
            let (listener, _, credentials) = prepare(&api, &args).await.unwrap();
            let address = listener.local_addr().unwrap();
            assert_eq!(
                endpoint(address),
                json!({"host":"127.0.0.1","port":address.port()})
            );
            if url || !args.command.is_empty() {
                let local: Url = credentials.unwrap().url.parse().unwrap();
                assert_eq!(local.host_str(), Some("127.0.0.1"));
                assert_eq!(local.port(), Some(address.port()));
                assert_eq!(local.query(), None);
            } else {
                assert!(credentials.is_none());
                assert_eq!(server.requests().len(), before + 1);
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn command_gets_a_local_database_url_and_propagates_its_exit_code() {
        let server = TestServer::start(|request| match &*request.target {
            "/v1/databases?limit=100" => Reply::json(200, json!({ "items": [database()] })),
            "/v1/databases/db_1/credentials" => Reply::json(200, credentials()),
            other => panic!("Unexpected request {other}"),
        })
        .await;
        let api = ApiClient::new(&server.url("/v1")).unwrap();
        let dir = tempfile::tempdir().unwrap();
        for (code, suffix) in [(0, "ok"), (7, "failed")] {
            let file = dir.path().join(suffix);
            let script = r#"case "$DATABASE_URL" in
                postgres://app:secret@127.0.0.1:*/app) port=${DATABASE_URL%/app}; printf '%s' "${port##*:}" > "$1" ;;
                *) exit 99 ;;
            esac
            exit "$2""#;
            let args = TunnelArgs {
                database: "main".into(),
                port: Some(0),
                port_only: false,
                url: false,
                command: vec![
                    "sh".into(),
                    "-c".into(),
                    script.into(),
                    "sh".into(),
                    file.to_string_lossy().into_owned(),
                    code.to_string(),
                ],
            };
            let result = tunnel(&context(), &api, args).await;
            match code {
                0 => result.unwrap(),
                code => {
                    let err = result.unwrap_err();
                    assert_eq!(err.downcast_ref::<SilentExit>().unwrap().0, code);
                }
            }
            let port: u16 = std::fs::read_to_string(&file).unwrap().parse().unwrap();
            let listener = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
            drop(listener);
        }
        let requests = server.requests();
        assert_eq!(requests.len(), 4);
        assert_eq!(requests[1].target, "/v1/databases/db_1/credentials");
    }
}
