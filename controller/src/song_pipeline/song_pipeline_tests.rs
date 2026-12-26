use std::net::SocketAddr;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use mockall::predicate::eq;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore, ServerConfig};
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream as ClientTlsStream;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::{WebSocketStream, client_async};

use super::command_processor::MockCommandProcessor;
use super::*;
use crate::message_stream::DynMessageStream;
use crate::pairing::MockPairing;
use crate::tls_identity;

type ClientWs = WebSocketStream<ClientTlsStream<TcpStream>>;

/// Stands in for the real pairing: greets the client and returns, so a test can tell the
/// connection reached it.
struct GreetingPairing;

#[async_trait]
impl Pairing for GreetingPairing {
    async fn run<'a>(&self, ws: &'a mut DynMessageStream<'a>) {
        ws.send("pairing").await.unwrap();
    }
}

struct TestServer {
    addr: SocketAddr,
    connector: TlsConnector,
}

impl TestServer {
    /// Starts a server that hands every text frame to `processor`. Pairing is never expected.
    async fn spawn(processor: MockCommandProcessor) -> Self {
        Self::spawn_with_pairing(processor, MockPairing::new()).await
    }

    async fn spawn_with_pairing<P: Pairing + 'static>(
        processor: MockCommandProcessor,
        pairing: P,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (certpair, _) = tls_identity::load_or_generate_cert(dir.path(), "localhost").unwrap();
        let (certs, key) = tls_identity::parse_certpair(&certpair).unwrap();

        let mut roots = RootCertStore::empty();
        roots.add_parsable_certificates(certs.iter().cloned());
        let server_config = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(certs, key)
            .unwrap();
        let acceptor = TlsAcceptor::from(Arc::new(server_config));

        let client_config = ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let connector = TlsConnector::from(Arc::new(client_config));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mut server = WsServer::new(processor, listener, acceptor, pairing);
        tokio::spawn(async move { server.serve().await });

        Self { addr, connector }
    }

    async fn connect(&self) -> ClientWs {
        self.connect_to("/").await
    }

    async fn connect_to(&self, path: &str) -> ClientWs {
        let tcp = TcpStream::connect(self.addr).await.unwrap();
        let domain = ServerName::try_from("localhost").unwrap();
        let tls = self.connector.connect(domain, tcp).await.unwrap();
        let (ws, _) = client_async(format!("wss://localhost{path}"), tls)
            .await
            .unwrap();
        ws
    }
}

async fn send_text(ws: &mut ClientWs, text: &str) {
    ws.send(WsMessage::Text(text.into())).await.unwrap();
}

async fn expect_text(ws: &mut ClientWs, expected: &str) {
    let msg = timeout(Duration::from_secs(1), ws.next())
        .await
        .expect("timed out waiting for a reply")
        .expect("connection closed unexpectedly")
        .expect("websocket error");

    assert_eq!(msg, WsMessage::Text(expected.into()));
}

async fn expect_connection_closed(ws: &mut ClientWs) {
    let msg = timeout(Duration::from_secs(1), ws.next())
        .await
        .expect("timed out waiting for the connection to close");

    assert!(
        matches!(msg, None | Some(Err(_)) | Some(Ok(WsMessage::Close(_)))),
        "expected connection to close, got {msg:?}"
    );
}

fn expect_command(
    processor: &mut MockCommandProcessor,
    command: &'static str,
    reply: Result<&'static str, &'static str>,
) {
    processor
        .expect_process()
        .with(eq(command))
        .times(1)
        .return_once(move |_| reply.map(str::to_string).map_err(str::to_string));
}

#[tokio::test]
async fn ok_reply_is_sent_and_connection_stays_open() {
    let mut processor = MockCommandProcessor::new();
    expect_command(&mut processor, "first", Ok("reply-1"));
    expect_command(&mut processor, "second", Ok("reply-2"));

    let server = TestServer::spawn(processor).await;
    let mut ws = server.connect().await;

    send_text(&mut ws, "first").await;
    expect_text(&mut ws, "reply-1").await;

    send_text(&mut ws, "second").await;
    expect_text(&mut ws, "reply-2").await;
}

#[tokio::test]
async fn err_reply_is_sent_and_connection_closes() {
    let mut processor = MockCommandProcessor::new();
    expect_command(&mut processor, "bad", Err("error-reply"));

    let server = TestServer::spawn(processor).await;
    let mut ws = server.connect().await;

    send_text(&mut ws, "bad").await;
    expect_text(&mut ws, "error-reply").await;
    expect_connection_closed(&mut ws).await;
}

#[tokio::test]
async fn new_connection_preempts_a_stale_client_without_closing_it_cleanly() {
    let mut processor = MockCommandProcessor::new();
    expect_command(&mut processor, "hello", Ok("hi"));

    let server = TestServer::spawn(processor).await;
    let mut stale = server.connect().await;

    let mut newer = server.connect().await;
    send_text(&mut newer, "hello").await;
    expect_text(&mut newer, "hi").await;

    expect_connection_closed(&mut stale).await;
}

#[tokio::test]
async fn server_keeps_serving_after_a_client_disconnects() {
    let mut processor = MockCommandProcessor::new();
    expect_command(&mut processor, "hello", Ok("hi"));

    let server = TestServer::spawn(processor).await;
    drop(server.connect().await);

    let mut ws = server.connect().await;
    send_text(&mut ws, "hello").await;
    expect_text(&mut ws, "hi").await;
}

#[tokio::test]
async fn pair_path_is_handed_to_pairing_and_closed_afterwards() {
    let mut processor = MockCommandProcessor::new();
    expect_command(&mut processor, "hello", Ok("hi"));

    let server = TestServer::spawn_with_pairing(processor, GreetingPairing).await;
    let mut pair = server.connect_to("/pair").await;

    expect_text(&mut pair, "pairing").await;
    // Once pairing returns, the server drops the connection instead of keeping it for commands.
    expect_connection_closed(&mut pair).await;

    // A normal connection still reaches the processor afterwards.
    let mut ws = server.connect().await;
    send_text(&mut ws, "hello").await;
    expect_text(&mut ws, "hi").await;
}
