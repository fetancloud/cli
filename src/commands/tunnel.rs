use std::io;
use std::net::Ipv4Addr;
use std::pin::pin;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use clap::{Args, value_parser};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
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
use crate::commands::db::{Credentials, find_database};
use crate::context::Context;
use crate::error::{self, ApiError, CliError};
use crate::output::{print_error, print_json};
use crate::signal::stop_requested;

#[derive(Debug, Args)]
pub struct TunnelArgs {
    /// Database id or name
    database: String,
    /// Local port to listen on (default: the database's usual port, if it's free)
    #[arg(long, value_parser = value_parser!(u16).range(1..))]
    port: Option<u16>,
}

#[derive(Deserialize)]
struct Target {
    url: String,
    token: String,
}

pub async fn tunnel(ctx: &Context, api: &ApiClient, args: TunnelArgs) -> Result<()> {
    let database = find_database(api, &args.database).await?;
    let mut credentials: Credentials = api
        .get(&["databases", &database.id, "credentials"], ())
        .await?;
    let default_port = if database.managed_database.engine == "mysql" {
        3306
    } else {
        5432
    };
    let listener = listen(args.port, default_port).await?;
    let address = listener.local_addr()?;
    credentials.host = address.ip().to_string();
    credentials.port = address.port();
    credentials.url = local_url(&credentials)?;
    if ctx.globals.json {
        print_json(&credentials)?;
    } else {
        println!("{}", credentials.url);
        ctx.note("Press Ctrl+C to close the tunnel.");
    }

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
                    connections.spawn(forward(socket, api.clone(), database.id.clone()));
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

    async fn local_connection() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap());
        let (client, server) = tokio::join!(client, listener.accept());
        (client.unwrap(), server.unwrap().0)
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
}
