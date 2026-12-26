use super::*;
use tokio::io::DuplexStream;
use tokio_tungstenite::tungstenite::protocol::Role;

async fn connected() -> (WebSocketStream<DuplexStream>, WsMessageStream<DuplexStream>) {
    let (client_io, server_io) = tokio::io::duplex(8192);
    let client = WebSocketStream::from_raw_socket(client_io, Role::Client, None).await;
    let server = WebSocketStream::from_raw_socket(server_io, Role::Server, None).await;
    (client, WsMessageStream::new(server))
}

#[tokio::test]
async fn next_skips_non_text_messages() {
    let (mut client, mut stream) = connected().await;
    client
        .send(WsMessage::Binary(vec![1, 2, 3].into()))
        .await
        .unwrap();
    client.send(WsMessage::text("hello")).await.unwrap();

    assert_eq!(stream.next().await.as_deref(), Some("hello"));
}

#[tokio::test]
async fn next_returns_none_when_peer_closes() {
    let (mut client, mut stream) = connected().await;
    client.close(None).await.unwrap();

    assert_eq!(stream.next().await, None);
}

#[tokio::test]
async fn next_returns_none_when_connection_breaks() {
    let (client, mut stream) = connected().await;
    drop(client);

    assert_eq!(stream.next().await, None);
}

#[tokio::test]
async fn send_delivers_a_text_message() {
    let (mut client, mut stream) = connected().await;

    stream.send("hello").await.unwrap();

    let received = client.next().await.unwrap().unwrap();
    assert_eq!(received, WsMessage::text("hello"));
}
