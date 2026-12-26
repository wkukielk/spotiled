use anyhow::{Context, Result};
use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as WsMessage;

#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait MessageStream: Send + Sync {
    async fn next(&mut self) -> Option<String>;
    async fn close(&mut self) -> Result<()>;
    async fn send(&mut self, msg: &str) -> Result<()>;
}

pub type DynMessageStream<'a> = dyn MessageStream + 'a;

pub struct WsMessageStream<S> {
    ws: WebSocketStream<S>,
}

impl<S> WsMessageStream<S> {
    pub fn new(ws: WebSocketStream<S>) -> Self {
        Self { ws }
    }
}

#[async_trait]
impl<S> MessageStream for WsMessageStream<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + Sync,
{
    async fn next(&mut self) -> Option<String> {
        loop {
            match self.ws.next().await {
                Some(Ok(WsMessage::Text(text))) => return Some(text.to_string()),
                Some(Ok(WsMessage::Close(_))) | None => return None,
                Some(Ok(_)) => continue,
                Some(Err(err)) => {
                    log::warn!("websocket read failed: {err}");
                    return None;
                }
            }
        }
    }

    async fn close(&mut self) -> Result<()> {
        self.ws.close(None).await.context("failed ws close")
    }

    async fn send(&mut self, msg: &str) -> Result<()> {
        self.ws
            .send(WsMessage::text(msg))
            .await
            .context("failed ws send")
    }
}

#[cfg(test)]
mod message_stream_tests;
