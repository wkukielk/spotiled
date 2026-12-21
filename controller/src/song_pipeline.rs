mod command_processor;
mod pipeline_controller;
mod song_handler;

use crate::pairing::{Pairing, WsMessageStream};

use self::command_processor::{CommandProcessor, ControllerCommandProcessor};
use self::pipeline_controller::PipelineController;
use anyhow::Result;
use async_trait::async_trait;
use std::fmt::Debug;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::timeout;
use tokio_rustls::TlsAcceptor;

use futures_util::{SinkExt, StreamExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::server::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

use super::led_socket::LedSocket;
use super::spotify::{ISpotify, SpotifyError};

#[derive(thiserror::Error, Debug)]
pub(crate) enum SongPipelineError {
    #[error("Track has no cover")]
    NoCover,
    #[error("Failed to connect to LED")]
    LEDConnectionError,
    #[error("Failed to send to LED")]
    LEDSendError,
    #[error("Failed to fetch url")]
    HTTPClientError(#[from] reqwest::Error),
    #[error("Unexpected dealer message")]
    UnexpectedDealerMessage,
    #[error("Spotify error")]
    SpotifyError(#[from] SpotifyError),
    #[error("Failed to decode jpg")]
    JPGError(#[from] image::ImageError),
    #[error("Unknown command")]
    UnknownCommand,
    #[error("Command is ill-formed")]
    IllFormedCommand,
    #[error("Other")]
    Other,
}

enum ShouldCloseConnection {
    YES,
    NO,
}

#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub(crate) trait Controller: Send + Sync {
    async fn connect(&mut self, hostname: &str) -> Result<(), SongPipelineError>;
    async fn authorize(
        &mut self,
        auth_code: &str,
        code_verifier: &str,
    ) -> Result<(), SongPipelineError>;
    fn disconnect(&mut self) -> Result<(), SongPipelineError>;
    async fn display_name(&self) -> Result<Option<String>, SongPipelineError>;
}

pub type WSStream = WebSocketStream<TlsStream<TcpStream>>;

pub struct WsServer<C: CommandProcessor, P: Pairing> {
    processor: C,
    listener: TcpListener,
    acceptor: TlsAcceptor,
    pairing: P,
    current: Option<WSStream>,
}

enum Event {
    Message(Option<Result<WsMessage, tokio_tungstenite::tungstenite::Error>>),
    NewConnection(TcpStream),
    Error,
}

impl<C, P> WsServer<C, P>
where
    C: CommandProcessor,
    P: Pairing,
{
    pub fn new(
        processor: C,
        listener: TcpListener,
        acceptor: TlsAcceptor,
        pairing: P,
    ) -> Self {
        Self {
            processor: processor,
            listener: listener,
            acceptor: acceptor,
            pairing: pairing,
            current: None,
        }
    }

    pub async fn serve(&mut self) {
        let mut stop: bool = false;
        while !stop {
            match self.next_event().await {
                Event::Message(Some(Ok(message))) => {
                    if let ShouldCloseConnection::YES = self.handle_message(message).await {
                        let ws = Self::current(&mut self.current);
                        if let Err(e) = ws.close(None).await {
                            log::warn!("socket not closed properly: {e:?}");
                        }
                    }
                }
                Event::Message(m) => {
                    log::warn!("weird msg: {m:?}");
                    self.current = None;
                }
                Event::NewConnection(stream) => {
                    if let Some(ws) = self.handle_new_connection(stream).await {
                        self.current = Some(ws);
                    };
                }
                Event::Error => {
                    stop = true;
                }
            }
        }
    }

    async fn handle_new_connection(&mut self, stream: TcpStream) -> Option<WSStream> {
        let tls_stream = self.do_handshake(stream).await?;
        let (mut ws, path) = Self::do_upgrade(tls_stream).await?;
        if path == "/pair" {
            let mut stream = WsMessageStream::new(&mut ws);
            self.pairing.run(&mut stream).await;
            None
        } else {
            Some(ws)
        }
    }

    async fn do_upgrade(tls_stream: TlsStream<TcpStream>) -> Option<(WSStream, String)> {
        let mut path = String::new();
        let callback = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
            path = req.uri().path().to_string();
            Ok(resp)
        };
        let upgrade = tokio_tungstenite::accept_hdr_async(tls_stream, callback);
        let ws = timeout(Duration::from_secs(3), upgrade)
            .await
            .inspect_err(|_| log::warn!("websocket upgrade timed out"))
            .ok()?
            .ok()?;
        Some((ws, path))
    }

    async fn next_event(&mut self) -> Event {
        let next_message = async {
            match self.current.as_mut() {
                Some(ws) => ws.next().await,
                None => std::future::pending().await,
            }
        };

        tokio::select! {
            message = next_message => Event::Message(message),
            connection = Self::accept(&self.listener) =>
                connection.map_or(Event::Error, Event::NewConnection),
        }
    }

    async fn do_handshake(&mut self, stream: TcpStream) -> Option<TlsStream<TcpStream>> {
        let acceptor = self.acceptor.clone();
        timeout(Duration::from_secs(3), acceptor.accept(stream))
            .await
            .ok()
            .and_then(|r| r.ok())
    }

    async fn accept(listener: &TcpListener) -> Option<TcpStream> {
        let conn = listener.accept().await;
        conn.inspect_err(|e| log::error!("accept err: {e}"))
            .ok()
            .map(|(stream, _addr)| stream)
    }

    async fn handle_message(&mut self, msg: WsMessage) -> ShouldCloseConnection {
        let ws = Self::current(&mut self.current);
        match msg {
            WsMessage::Text(command) => {
                let (reply, status) = match self.processor.process(&command).await {
                    Ok(reply) => (reply, ShouldCloseConnection::NO),
                    Err(reply) => (reply, ShouldCloseConnection::YES),
                };
                if let Err(e) = ws.send(WsMessage::Text(reply.into())).await {
                    log::debug!("{e}");
                    return ShouldCloseConnection::YES;
                };
                status
            }
            WsMessage::Close(_) => ShouldCloseConnection::YES,
            _ => ShouldCloseConnection::NO,
        }
    }

    fn current(ws: &mut Option<WSStream>) -> &mut WSStream {
        ws.as_mut().expect("current socket expected")
    }
}

pub fn create_pipeline<S, P>(
    listener: TcpListener,
    acceptor: TlsAcceptor,
    pairing: P,
    spotify: Arc<dyn ISpotify>,
) -> WsServer<ControllerCommandProcessor<PipelineController<S>>, P>
where
    S: LedSocket + 'static,
    P: Pairing,
{
    let processor = ControllerCommandProcessor::new(PipelineController::new(spotify));
    WsServer::new(processor, listener, acceptor, pairing)
}

#[cfg(test)]
mod song_pipeline_tests;
