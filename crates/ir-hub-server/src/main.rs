//! 使い方: ir-hub-server --hub-listen <IP:ポート> --api-listen <IP:ポート> --remotes <remotes.json>
//! 環境変数 IR_HUB_API_TOKEN に、HTTP API のトークンを入れておく
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use ir::nocria::Clock;
use ir_hub_server::{api, serve_hub, Hubs, Store};
use tokio::net::TcpListener;

const USAGE: &str = "使い方: ir-hub-server --hub-listen <IP:ポート> --api-listen <IP:ポート> --remotes <remotes.json>";

struct Args {
    hub_listen: SocketAddr,
    api_listen: SocketAddr,
    remotes: PathBuf,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let (mut hub_listen, mut api_listen, mut remotes) = (None, None, None);
    while let Some(key) = args.next() {
        let value = args.next().ok_or_else(|| format!("{key} に値が無い"))?;
        let address = || value.parse().map_err(|_| format!("{key} は IP:ポート で書く（{value}）"));
        match key.as_str() {
            "--hub-listen" => hub_listen = Some(address()?),
            "--api-listen" => api_listen = Some(address()?),
            "--remotes" => remotes = Some(value.into()),
            _ => return Err(format!("知らない引数: {key}")),
        }
    }
    let (Some(hub_listen), Some(api_listen), Some(remotes)) = (hub_listen, api_listen, remotes) else { return Err(USAGE.into()) };
    Ok(Args { hub_listen, api_listen, remotes })
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let Err(e) = run().await;
    eprintln!("{e}");
    ExitCode::FAILURE
}

enum Never {}

async fn run() -> Result<Never, String> {
    let Args { hub_listen, api_listen, remotes } = parse_args(std::env::args().skip(1))?;
    let token = std::env::var("IR_HUB_API_TOKEN").ok().filter(|token| !token.is_empty()).ok_or("環境変数 IR_HUB_API_TOKEN が無い")?;
    let store = Store::open(&remotes).map_err(|e| format!("{} を読めない（{e}）", remotes.display()))?;
    let hubs = Arc::new(Hubs::default());
    let hub_listener = bind(hub_listen).await?;
    let api_listener = bind(api_listen).await?;
    eprintln!("ハブを {hub_listen}、HTTP を {api_listen} で待つ");
    let api = api::router(api::App::new(Arc::clone(&hubs), store, token, local_clock));
    tokio::select! {
        result = axum::serve(api_listener, api) => Err(format!("HTTP が止まった（{result:?}）")),
        never = accept_hubs(hub_listener, hubs) => Ok(never),
    }
}

async fn bind(address: SocketAddr) -> Result<TcpListener, String> {
    TcpListener::bind(address).await.map_err(|e| format!("{address} で待ち受けられない（{e}）"))
}

async fn accept_hubs(listener: TcpListener, hubs: Arc<Hubs>) -> Never {
    loop {
        let (stream, address) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(e) => {
                eprintln!("ハブの接続を受けられない（{e}）");
                // 開けるファイルの数の上限のような、すぐには直らない誤りで回り続けない
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        // 短い行をためずに送る
        let _ = stream.set_nodelay(true);
        let hubs = Arc::clone(&hubs);
        tokio::spawn(async move {
            eprintln!("{address} がつないだ");
            let reason = serve_hub(stream, &hubs).await;
            eprintln!("{address} との接続が終わった（{reason}）");
        });
    }
}

fn local_clock() -> Clock {
    let now = jiff::Zoned::now();
    Clock::new(now.hour() as u8, now.minute() as u8).expect("jiff の時と分は 0〜23 と 0〜59")
}
