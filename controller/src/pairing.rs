use std::time::Duration;

use anyhow::{Context, Result, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::timeout;
use async_trait::async_trait;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use x25519_dalek::{EphemeralSecret, PublicKey};

use crate::status::{self, ControllerStatus};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(60);

pub fn compute_sas(
    client_pub: &[u8; 32],
    server_pub: &[u8; 32],
    shared: &[u8; 32],
    cert_fp: &[u8; 32],
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(client_pub);
    hasher.update(server_pub);
    hasher.update(shared);
    hasher.update(cert_fp);
    let digest = hasher.finalize();
    let code = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 1_000_000;
    format!("{:03} {:03}", code / 1000, code % 1000)
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum PairingMessage {
    Commit {
        hash: String,
    },
    Reveal {
        #[serde(rename = "pub")]
        public: String,
    },
    Confirm,
    Reject,
}

#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub(crate) trait MessageStream: Send + Sync {
    async fn next(&mut self) -> Option<String>;
    async fn close(&mut self) -> Result<()>;
    async fn send(&mut self, msg: &str) -> Result<()>;
}

pub(crate) type DynMessageStream<'a> = dyn MessageStream + 'a;

#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub(crate) trait Pairing: Send + Sync {
    async fn run<'a>(&self, ws: &'a mut DynMessageStream<'a>);
}

pub(crate) struct WsMessageStream<'a, S> {
    ws: &'a mut WebSocketStream<S>
}

impl <'a, S> WsMessageStream<'a, S> {
    pub fn new(ws: &'a mut WebSocketStream<S>) -> Self {
        Self{ws}
    }
}

#[async_trait]
impl<'a, S> MessageStream for WsMessageStream<'a, S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + Sync,
{
    async fn next(&mut self) -> Option<String> {
        loop {
            match self.ws.next().await {
                Some(Ok(WsMessage::Text(text))) => return Some(text.to_string()),
                Some(Ok(WsMessage::Close(_))) | None => return None,
                Some(Ok(_)) => continue,
                Some(Err(_)) => return None,
            }
        }
    }
    async fn close(&mut self) -> Result<()> {
        self.ws.close(None).await.context("failed ws close")
    }
    async fn send(&mut self, msg: &str) -> Result<()> {
        self.ws.send(WsMessage::text(msg)).await.context("failed ws send")
    }
}

pub struct SasPairing {
    cert_fp: [u8; 32]
}

impl SasPairing {
    pub fn new(cert_fp: [u8; 32]) -> Self {
        Self{cert_fp: cert_fp}
    }
}

#[async_trait]
impl Pairing for SasPairing {
    async fn run<'a>(&self, ws: &'a mut DynMessageStream<'a>) {
        if let Err(err) = run_pairing_inner(ws, self.cert_fp).await {
            log::warn!("pairing attempt failed: {err:#}");
        }
        status::set(ControllerStatus::Running);
        if let Err(err) = ws.close().await {
            log::warn!("ws wasn't closed: {err:#}");
        }
    }
}

async fn run_pairing_inner<'a>(ws: &mut dyn MessageStream, cert_fp: [u8; 32]) -> Result<()> {
    let client_commit = timeout(HANDSHAKE_TIMEOUT, recv_commit(ws))
        .await
        .context("timed out waiting for client commit")??;

    let secret = EphemeralSecret::random();
    let server_pub = PublicKey::from(&secret);
    send_json(
        ws,
        &serde_json::json!({ "type": "reveal", "pub": BASE64.encode(server_pub.as_bytes()) }),
    )
    .await?;

    let client_pub_bytes = timeout(HANDSHAKE_TIMEOUT, recv_reveal(ws))
        .await
        .context("timed out waiting for client reveal")??;
    let actual_client_commit: [u8; 32] = Sha256::digest(client_pub_bytes).into();
    if actual_client_commit != client_commit {
        bail!("client's revealed key does not match its earlier commitment");
    }

    let client_pub = PublicKey::from(client_pub_bytes);
    let shared = secret.diffie_hellman(&client_pub);

    let sas = compute_sas(
        &client_pub_bytes,
        server_pub.as_bytes(),
        shared.as_bytes(),
        &cert_fp,
    );
    log::info!("Pairing requested. Verification code: {sas}");
    status::set(ControllerStatus::Pairing { sas });

    let confirmed = timeout(CONFIRM_TIMEOUT, recv_confirm(ws))
        .await
        .context("timed out waiting for pairing confirmation")??;

    if confirmed {
        send_json(ws, &serde_json::json!({ "type": "paired" })).await?;
        log::info!("Pairing confirmed.");
    } else {
        send_json(ws, &serde_json::json!({ "type": "rejected" })).await?;
        log::info!("Pairing rejected by client.");
    }
    Ok(())
}

async fn recv_commit(ws: &mut dyn MessageStream) -> Result<[u8; 32]> {
    let text = ws.next().await.context("expected commitment")?;
    match serde_json::from_str(&text).context("malformed pairing message")? {
        PairingMessage::Commit { hash } => {
            let bytes = BASE64
                .decode(hash)
                .context("commit hash is not valid base64")?;
            bytes
                .try_into()
                .map_err(|_| anyhow::anyhow!("commit hash is not 32 bytes"))
        }
        _ => bail!("expected commit, got a different pairing message"),
    }
}

async fn recv_reveal(ws: &mut dyn MessageStream) -> Result<[u8; 32]> {
    let text = ws.next().await.context("expected reveal")?;
    match serde_json::from_str(&text).context("malformed pairing message")? {
        PairingMessage::Reveal { public } => {
            let bytes = BASE64
                .decode(public)
                .context("revealed public key is not valid base64")?;
            bytes
                .try_into()
                .map_err(|_| anyhow::anyhow!("revealed public key is not 32 bytes"))
        }
        _ => bail!("expected reveal, got a different pairing message"),
    }
}

async fn recv_confirm(ws: &mut dyn MessageStream) -> Result<bool> {
    let text = ws.next().await.context("expected confirm")?;
    match serde_json::from_str(&text).context("malformed pairing message")? {
        PairingMessage::Confirm => Ok(true),
        PairingMessage::Reject => Ok(false),
        _ => bail!("expected confirm/reject, got a different pairing message"),
    }
}

async fn send_json(ws: &mut dyn MessageStream, value: &serde_json::Value) -> Result<()> {
    ws.send(&value.to_string())
        .await
        .context("failed to send pairing message")
}

#[cfg(test)]
mod pairing_tests;
