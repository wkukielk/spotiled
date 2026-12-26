use super::*;
use crate::dom_color::Rgb;
use crate::led_socket::MockLedSocket;
use crate::spotify::{AudioItem, MockISpotify, SpotifyError};

use librespot::core::mercury::MercuryResponse;
use librespot::metadata::audio::item::CoverImage;
use librespot::metadata::image::ImageSize;
use mockall::predicate::eq;
use std::sync::Arc;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

pub fn raw_message(uri: &str) -> Result<MercuryResponse, SpotifyError> {
    Ok(MercuryResponse {
        uri: String::new(),
        status_code: 200,
        payload: vec![format!("junk {} junk", uri).into_bytes()],
    })
}

pub fn cover(url: String) -> CoverImage {
    CoverImage {
        url,
        size: ImageSize::DEFAULT,
        width: 2,
        height: 2,
    }
}

#[test]
fn extract_track_uri_finds_uri_within_surrounding_bytes() {
    let bytes = b"garbage spotify:track:abc123XYZ trailing garbage";

    let uri = extract_track_uri(bytes);

    assert_eq!(uri.as_deref(), Some("spotify:track:abc123XYZ"));
}

#[test]
fn extract_track_uri_returns_none_without_a_track_uri() {
    let uri = extract_track_uri(b"no track uri here");

    assert!(uri.is_none());
}

#[test]
fn extract_track_uri_returns_none_when_input_is_empty() {
    assert!(extract_track_uri(b"").is_none());
}

#[test]
fn extract_track_uri_returns_none_when_input_is_shorter_than_prefix() {
    assert!(extract_track_uri(b"spotify:track").is_none());
}

#[test]
fn extract_cover_uri_returns_uri_from_raw_payload() {
    let message = raw_message("spotify:track:abc123").unwrap();

    let uri = extract_track_uri_from_msg(message).unwrap();

    assert_eq!(uri, "spotify:track:abc123");
}

#[test]
fn extract_cover_uri_errors_on_empty_payload() {
    let message = MercuryResponse {
        uri: String::new(),
        status_code: 200,
        payload: vec![],
    };

    let result = extract_track_uri_from_msg(message);

    assert!(matches!(
        result,
        Err(SongPipelineError::UnexpectedDealerMessage)
    ));
}

#[tokio::test]
async fn fetch_returns_cover_bytes_on_success() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/cover.jpg"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"jpeg-bytes".to_vec()))
        .mount(&server)
        .await;
    let cover_url = format!("{}/cover.jpg", server.uri());

    let mut spotify = MockISpotify::new();
    spotify
        .expect_get_audio_item()
        .withf(|uri| uri == "spotify:track:abc123")
        .times(1)
        .return_once(move |_| {
            Ok(AudioItem {
                covers: vec![cover(cover_url)],
            })
        });

    let fetcher = DftCoverFetcher::new(Arc::new(spotify));

    let bytes = fetcher.fetch("spotify:track:abc123").await.unwrap();

    assert_eq!(bytes.as_ref(), b"jpeg-bytes");
}

#[tokio::test]
async fn fetch_errors_when_track_has_no_cover() {
    let mut spotify = MockISpotify::new();
    spotify
        .expect_get_audio_item()
        .times(1)
        .return_once(|_| Ok(AudioItem { covers: vec![] }));

    let fetcher = DftCoverFetcher::new(Arc::new(spotify));

    let result = fetcher.fetch("spotify:track:abc123").await;

    assert!(matches!(result, Err(SongPipelineError::NoCover)));
}

#[tokio::test]
async fn fetch_errors_when_spotify_lookup_fails() {
    let mut spotify = MockISpotify::new();
    spotify
        .expect_get_audio_item()
        .times(1)
        .return_once(|_| Err(SpotifyError::NoCache));

    let fetcher = DftCoverFetcher::new(Arc::new(spotify));

    let result = fetcher.fetch("spotify:track:abc123").await;

    assert!(matches!(result, Err(SongPipelineError::SpotifyError(_))));
}

#[tokio::test]
async fn fetch_errors_when_cover_download_fails() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/missing.jpg"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    let cover_url = format!("{}/missing.jpg", server.uri());

    let mut spotify = MockISpotify::new();
    spotify
        .expect_get_audio_item()
        .times(1)
        .return_once(move |_| {
            Ok(AudioItem {
                covers: vec![cover(cover_url)],
            })
        });

    let fetcher = DftCoverFetcher::new(Arc::new(spotify));

    let result = fetcher.fetch("spotify:track:abc123").await;

    assert!(matches!(result, Err(SongPipelineError::HTTPClientError(_))));
}

fn tiny_jpeg() -> bytes::Bytes {
    // Mid-bucket RGB565 values, so JPEG rounding can't change the resulting color.
    let image = image::RgbImage::from_pixel(2, 2, image::Rgb([12, 22, 28]));
    let mut jpg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut jpg)
        .encode_image(&image)
        .unwrap();
    bytes::Bytes::from(jpg)
}

#[tokio::test]
async fn test_song_handler() {
    let mut cover_fetcher = MockCoverFetcher::new();
    cover_fetcher
        .expect_fetch()
        .withf(|uri| uri == "spotify:track:abc123")
        .times(1)
        .return_once(|_| Box::pin(async { Ok(tiny_jpeg()) }));
    let mut socket = MockLedSocket::new();
    socket
        .expect_send_rgb()
        .with(eq(Rgb { r: 8, g: 20, b: 24 }))
        .times(1)
        .returning(|_| Ok(()));
    let mut handler = SongHandler::new(cover_fetcher, socket);

    let result = handler
        .on_song_changed_impl(raw_message("spotify:track:abc123"))
        .await;
    assert!(matches!(result, Ok(())))
}

#[tokio::test]
async fn song_handler_does_not_fetch_on_malformed_dealer_message() {
    let mut handler = SongHandler::new(MockCoverFetcher::new(), MockLedSocket::new());

    let result = handler
        .on_song_changed_impl(raw_message("no track uri"))
        .await;

    assert!(matches!(
        result,
        Err(SongPipelineError::UnexpectedDealerMessage)
    ));
}

#[tokio::test]
async fn song_handler_propagates_dealer_error() {
    let mut handler = SongHandler::new(MockCoverFetcher::new(), MockLedSocket::new());

    let result = handler
        .on_song_changed_impl(Err(SpotifyError::NoCache))
        .await;

    assert!(matches!(result, Err(SongPipelineError::SpotifyError(_))));
}
