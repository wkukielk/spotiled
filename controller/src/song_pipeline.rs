mod command_processor;
mod pipeline_controller;
mod song_handler;

pub use self::command_processor::{CommandProcessor, ControllerCommandProcessor};
pub use self::pipeline_controller::PipelineController;

use crate::led_socket::LedSocket;
use crate::message_stream::{MessageStream, WsMessageStream};
use crate::pairing::Pairing;
use crate::spotify::{ISpotify, SpotifyError};

use anyhow::Result;
use async_trait::async_trait;
use std::fmt::Debug;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::timeout;

use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

#[derive(thiserror::Error, Debug)]
pub enum SongPipelineError {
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
pub trait Controller: Send + Sync {
    async fn connect(&mut self, hostname: &str) -> Result<(), SongPipelineError>;
    async fn authorize(
        &mut self,
        auth_code: &str,
        code_verifier: &str,
    ) -> Result<(), SongPipelineError>;
    fn disconnect(&mut self) -> Result<(), SongPipelineError>;
    async fn display_name(&self) -> Result<Option<String>, SongPipelineError>;
}

type ClientStream = WsMessageStream<TlsStream<TcpStream>>;

pub struct WsServer<C: CommandProcessor, P: Pairing> {
    processor: C,
    listener: TcpListener,
    acceptor: TlsAcceptor,
    pairing: P,
    current: Option<ClientStream>,
}

enum Event {
    Command(String),
    Disconnected,
    NewConnection(TcpStream),
    Error,
}

impl<C, P> WsServer<C, P>
where
    C: CommandProcessor,
    P: Pairing,
{
    pub fn new(processor: C, listener: TcpListener, acceptor: TlsAcceptor, pairing: P) -> Self {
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
                Event::Command(command) => {
                    if let ShouldCloseConnection::YES = self.handle_command(&command).await {
                        self.close_current().await;
                    }
                }
                Event::Disconnected => {
                    self.close_current().await;
                    self.current = None;
                }
                Event::NewConnection(stream) => {
                    if let Some(client) = self.handle_new_connection(stream).await {
                        self.current = Some(client);
                    };
                }
                Event::Error => {
                    stop = true;
                }
            }
        }
    }

    async fn handle_new_connection(&mut self, stream: TcpStream) -> Option<ClientStream> {
        let tls_stream = self.do_handshake(stream).await?;
        let (mut client, path) = Self::do_upgrade(tls_stream).await?;
        if path == "/pair" {
            self.pairing.run(&mut client).await;
            None
        } else {
            Some(client)
        }
    }

    async fn do_upgrade(tls_stream: TlsStream<TcpStream>) -> Option<(ClientStream, String)> {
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
        Some((WsMessageStream::new(ws), path))
    }

    async fn next_event(&mut self) -> Event {
        let next_command = async {
            match self.current.as_mut() {
                Some(client) => client.next().await,
                None => std::future::pending().await,
            }
        };

        tokio::select! {
            command = next_command => command.map_or(Event::Disconnected, Event::Command),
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

    async fn handle_command(&mut self, command: &str) -> ShouldCloseConnection {
        let (reply, status) = match self.processor.process(command).await {
            Ok(reply) => (reply, ShouldCloseConnection::NO),
            Err(reply) => (reply, ShouldCloseConnection::YES),
        };
        if let Err(e) = Self::current(&mut self.current).send(&reply).await {
            log::debug!("{e:#}");
            return ShouldCloseConnection::YES;
        };
        status
    }

    async fn close_current(&mut self) {
        if let Err(e) = Self::current(&mut self.current).close().await {
            log::debug!("socket not closed properly: {e:#}");
        }
    }

    fn current(client: &mut Option<ClientStream>) -> &mut ClientStream {
        client.as_mut().expect("current socket expected")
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
