//! Wi-Fi につなぎ、サーバーと行をやり取りする。切れたら、つながるまで繰り返す

use core::pin::pin;

use embassy_executor::Spawner;
use embassy_futures::select::select;
use embassy_net::{
    dns::DnsQueryType,
    tcp::{TcpReader, TcpSocket, TcpWriter},
    IpEndpoint, Runner, Stack, StackResources,
};
use embassy_time::{with_timeout, Duration, Timer};
use esp_hal::{peripherals::WIFI, rng::Rng};
use esp_radio::wifi::{
    sta::StationConfig, AuthenticationMethodConfig, Config, ConnectionError, ControllerConfig, DisconnectReason, Interface, WifiController,
};
use ir_hub_core::{Line, Link, LinkError, NetworkConfig, SendReader, Server};
use static_cell::StaticCell;

use crate::{
    output::{self, broadcast},
    transmitter::{serve, SharedTransmitter},
    MAX_DURATIONS,
};

const RETRY_INTERVAL: Duration = Duration::from_secs(5);
const ASSOCIATE_TIMEOUT: Duration = Duration::from_secs(30);
const DHCP_TIMEOUT: Duration = Duration::from_secs(15);
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(5);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RSSI_INTERVAL: Duration = Duration::from_secs(60);

/// 応答の無いサーバーを見つける。KEEP_ALIVE の間隔で問い合わせ、SILENCE_TIMEOUT の間に返事が無ければ切る
const KEEP_ALIVE: Duration = Duration::from_secs(10);
const SILENCE_TIMEOUT: Duration = Duration::from_secs(30);

/// DHCP、DNS、TCP で 1 つずつ
const SOCKETS: usize = 3;

/// NetworkConfig の範囲は、SSID とパスワードの型の範囲に収まる
pub fn start(spawner: Spawner, wifi: WIFI<'static>, config: NetworkConfig<'static>, transmitter: &'static SharedTransmitter) {
    static RESOURCES: StaticCell<StackResources<SOCKETS>> = StaticCell::new();

    let password = AuthenticationMethodConfig::Wpa2Personal(config.password.try_into().unwrap());
    let station = StationConfig::default().with_ssid(config.ssid.try_into().unwrap()).with_authentication(password);
    let controller = WifiController::new(wifi, ControllerConfig::default().with_initial_config(Config::Station(station))).unwrap();
    let interface = Interface::station();
    let mac = interface.mac_address();
    let rng = Rng::new();
    let seed = u64::from(rng.random()) << 32 | u64::from(rng.random());
    let (stack, runner) = embassy_net::new(interface, embassy_net::Config::dhcpv4(Default::default()), RESOURCES.init(StackResources::new()), seed);

    spawner.spawn(run_stack(runner).unwrap());
    spawner.spawn(keep_associated(controller).unwrap());
    spawner.spawn(keep_connected(stack, config.server, mac, transmitter).unwrap());
}

#[embassy_executor::task]
async fn run_stack(mut runner: Runner<'static, Interface>) {
    runner.run().await
}

#[embassy_executor::task]
async fn keep_associated(mut controller: WifiController<'static>) {
    loop {
        match with_timeout(ASSOCIATE_TIMEOUT, controller.connect_async()).await {
            Ok(Ok(_)) => report_rssi_until_disconnected(&controller).await,
            Ok(Err(ConnectionError::Failed(info))) => broadcast(&Line::LinkError(link_error(info.reason))),
            Ok(Err(_)) | Err(_) => broadcast(&Line::LinkError(LinkError::Wifi)),
        }
        Timer::after(RETRY_INTERVAL).await;
    }
}

async fn report_rssi_until_disconnected(controller: &WifiController<'_>) {
    let mut disconnected = pin!(controller.wait_for_disconnect_async());
    loop {
        if let Ok(dbm) = controller.rssi() {
            broadcast(&Line::Rssi { dbm: dbm.clamp(i8::MIN.into(), i8::MAX.into()) as i8 });
        }
        if with_timeout(RSSI_INTERVAL, &mut disconnected).await.is_ok() {
            return;
        }
    }
}

fn link_error(reason: DisconnectReason) -> LinkError {
    match reason {
        DisconnectReason::NoAccessPointFound
        | DisconnectReason::NoAccessPointFoundWithCompatibleSecurity
        | DisconnectReason::NoAccessPointFoundInAuthmodeThreshold
        | DisconnectReason::NoAccessPointFoundInRssiThreshold => LinkError::AccessPointNotFound,
        DisconnectReason::AuthenticationExpired
        | DisconnectReason::AuthenticationFailed
        | DisconnectReason::FourWayHandshakeTimeout
        | DisconnectReason::HandshakeTimeout
        | DisconnectReason::MicFailure => LinkError::Auth,
        _ => LinkError::Wifi,
    }
}

#[embassy_executor::task]
async fn keep_connected(stack: Stack<'static>, server: Server<'static>, mac: [u8; 6], transmitter: &'static SharedTransmitter) {
    loop {
        stack.wait_link_up().await;
        // Wi-Fi が切れて IP アドレスを得られなかったときは、keep_associated が理由を出す
        if with_timeout(DHCP_TIMEOUT, stack.wait_config_up()).await.is_err() {
            if stack.is_link_up() {
                broadcast(&Line::LinkError(LinkError::Dhcp));
            }
            continue;
        }
        broadcast(&Line::Link(Link::Wifi));
        select(stack.wait_config_down(), keep_session(stack, server, mac, transmitter)).await;
        broadcast(&Line::Link(Link::Down));
    }
}

async fn keep_session(stack: Stack<'_>, server: Server<'_>, mac: [u8; 6], transmitter: &SharedTransmitter) {
    let mut rx_buffer = [0; 4096];
    let mut tx_buffer = [0; 4096];
    loop {
        let mut socket = TcpSocket::new(stack, &mut rx_buffer, &mut tx_buffer);
        socket.set_keep_alive(Some(KEEP_ALIVE));
        socket.set_timeout(Some(SILENCE_TIMEOUT));
        // 短い行をためずに送る
        socket.set_nagle_enabled(false);
        match connect(stack, &mut socket, server).await {
            Ok(()) => {
                // つながる前にたまった行は古い
                output::SERVER.clear();
                let _ = output::SERVER.push(&Line::Hub(mac));
                broadcast(&Line::Link(Link::Server));
                talk(&mut socket, transmitter).await;
                broadcast(&Line::Link(Link::Wifi));
            }
            Err(e) => broadcast(&Line::LinkError(e)),
        }
        // 切ったことをサーバーに知らせる。届かなくても、待つのは RETRY_INTERVAL まで
        socket.abort();
        let _ = with_timeout(RETRY_INTERVAL, socket.flush()).await;
        drop(socket);
        Timer::after(RETRY_INTERVAL).await;
    }
}

/// サーバーの IP アドレスは変わりうるので、つなぐたびに調べる
async fn connect(stack: Stack<'_>, socket: &mut TcpSocket<'_>, server: Server<'_>) -> Result<(), LinkError> {
    let Ok(Ok(addresses)) = with_timeout(RESOLVE_TIMEOUT, stack.dns_query(server.host, DnsQueryType::A)).await else {
        return Err(LinkError::ServerNotFound);
    };
    let address = addresses.first().ok_or(LinkError::ServerNotFound)?;
    match with_timeout(CONNECT_TIMEOUT, socket.connect(IpEndpoint::new(*address, server.port))).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_)) | Err(_) => Err(LinkError::Server),
    }
}

/// 切れるまで続ける
async fn talk(socket: &mut TcpSocket<'_>, transmitter: &SharedTransmitter) {
    let (reader, writer) = socket.split();
    select(receive(reader, transmitter), deliver(writer)).await;
}

async fn receive(mut socket: TcpReader<'_>, transmitter: &SharedTransmitter) {
    let mut reader = SendReader::<MAX_DURATIONS>::new();
    let mut buf = [0; 256];
    while let Ok(len @ 1..) = socket.read(&mut buf).await {
        serve(&buf[..len], &mut reader, transmitter, &output::SERVER).await;
    }
}

async fn deliver(mut socket: TcpWriter<'_>) {
    let mut buf = [0; 256];
    loop {
        let len = output::SERVER.read(&mut buf).await;
        let mut rest = &buf[..len];
        while !rest.is_empty() {
            let Ok(written @ 1..) = socket.write(rest).await else { return };
            rest = &rest[written..];
        }
    }
}
