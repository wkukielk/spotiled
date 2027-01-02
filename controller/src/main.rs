#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use velopack::{sources::HttpSource, UpdateCheck, UpdateManager, VelopackApp};
use anyhow::Context;
use anyhow::Result;
use controller::config;
use controller::gui;
use controller::led_socket::{LogSocket, WsLedSocket};
use controller::mdns_service::MdnsService;
use controller::status;
use controller::status::ControllerStatus;
use controller::tls_identity::load_or_generate_identity;

use log::LevelFilter;

use controller::spotify::ISpotify;
use controller::spotify::Spotify;
use socket2::{Domain, Socket, Type};
use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

use controller::pairing::{Pairing, SasListener, SasPairing};
use controller::song_pipeline::create_pipeline;
use controller::tls_identity::IsNew;

struct StatusSasListener;

impl SasListener for StatusSasListener {
    fn on_sas_computed(&self, sas: &str) {
        log::info!("Pairing requested. Verification code: {sas}");
        status::set(ControllerStatus::Pairing {
            sas: sas.to_string(),
        });
    }

    fn on_pairing_success(&self) {
        log::info!("Pairing confirmed.");
        status::set(ControllerStatus::Running);
    }

    fn on_pairing_fail(&self, reason: &str) {
        log::warn!("Pairing failed: {reason}");
        status::set(ControllerStatus::Running);
    }
}

fn create_tokio_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to build Tokio runtime")
}

fn bind_dual_stack(addr: &str) -> io::Result<std::net::TcpListener> {
    let addr: SocketAddr = addr
        .parse()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let socket = Socket::new(Domain::IPV6, Type::STREAM, None)?;
    socket.set_only_v6(false)?;
    socket.set_reuse_address(true)?;
    socket.bind(&addr.into())?;
    socket.listen(128)?;
    socket.set_nonblocking(true)?;
    Ok(socket.into())
}

fn get_hostname() -> String {
    let instance_name_local = hostname::get()
        .map(|h| h.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "spotiled".to_string());
    instance_name_local.split(".").next().unwrap().to_string()
}

fn app_support_dir() -> Result<PathBuf> {
    let dir = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("spotiled_controller");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn load_config() -> Result<config::Config> {
    let base = app_support_dir()?;
    config::load(&base.join("config.toml"))
}

fn main() -> eframe::Result {
    env_logger::builder()
        .filter_level(LevelFilter::Info)
        .filter_module("librespot", LevelFilter::Debug)
        .filter_module("libmdns::fsm", LevelFilter::Error)
        .init();

    VelopackApp::build().run();
    std::thread::spawn(|| {
        if let Err(e) = download_update() {
            log::error!("update skipped: {e}");
        }
    });

    if std::env::var_os("SPOTILED_HEADLESS").is_some() {
        if let Err(err) = run_controller() {
            log::error!("controller failed: {err:#}");
            std::process::exit(1);
        }
        return Ok(());
    }

    std::thread::spawn(|| {
        if let Err(err) = run_controller() {
            log::error!("controller failed: {err:?}");
            status::set(ControllerStatus::Error(format!("{err:#}")));
        }
    });

    gui::run()
}

fn download_update() -> Result<()> {
    let url = load_config()?.update_url;
    log::info!("checking update at {}", url);
    let manager = UpdateManager::new(HttpSource::new(url), None, None)?;
    if let UpdateCheck::UpdateAvailable(info) = manager.check_for_updates()? {
        manager.download_updates(&info, None)?;
    }
    Ok(())
}

fn run_controller() -> Result<()> {
    let base = app_support_dir()?;
    let cfgpath = &base.join("config.toml");
    let cfg = match config::load(cfgpath) {
        Ok(cfg) => cfg,
        Err(_) => config::create_default(cfgpath)?
    };

    let rt = create_tokio_runtime();
    let spotify = Spotify::new(&base);
    let spotify: Arc<dyn ISpotify> = Arc::new(spotify);

    let instance_name = get_hostname();
    log::info!("{}", instance_name);

    let (identity, is_new) = load_or_generate_identity(&base.join("data"), &instance_name)
        .context("failed to load tls identity")?;
    if let IsNew::YES = is_new {
        log::warn!("new identity generated, phone will ask for pairing");
    }

    rt.block_on(async {
        let listener = TcpListener::from_std(bind_dual_stack(&cfg.bind_address)?)?;
        let port = listener.local_addr()?.port();
        let pairing = SasPairing::new(identity.fingerprint, StatusSasListener);

        let _mdns = MdnsService::new("_s-led-controler._tcp", &instance_name, port)?;

        status::set(ControllerStatus::Running);
        serve_pipeline(listener, identity.acceptor, pairing, spotify).await;
        Ok(())
    })
}

async fn serve_pipeline(
    listener: TcpListener,
    acceptor: TlsAcceptor,
    pairing: impl Pairing,
    spotify: Arc<dyn ISpotify>,
) {
    if std::env::var_os("SPOTILED_DRY_RUN").is_some() {
        log::warn!("dry run: LED colors are only logged");
        create_pipeline::<LogSocket, _>(listener, acceptor, pairing, spotify)
            .serve()
            .await;
    } else {
        create_pipeline::<WsLedSocket, _>(listener, acceptor, pairing, spotify)
            .serve()
            .await;
    }
}
