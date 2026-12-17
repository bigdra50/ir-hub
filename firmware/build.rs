//! config.env の設定を、src/main.rs が取り込む式にする
use std::{env, error::Error, fs, io::ErrorKind, path::Path};

use ir_hub_core::{NetworkConfig, Server};

const CONFIG: &str = "config.env";

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rustc-link-arg=-Tlinkall.x");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={CONFIG}");
    let expression = match fs::read_to_string(CONFIG) {
        Ok(text) => network(&NetworkConfig::parse(&text).map_err(|e| format!("{CONFIG}: {e}"))?),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            println!("cargo:warning={CONFIG} is not found. Building without Wi-Fi");
            "None".into()
        }
        Err(e) => return Err(format!("{CONFIG}: {e}").into()),
    };
    fs::write(Path::new(&env::var("OUT_DIR")?).join("network.rs"), expression)?;
    Ok(())
}

fn network(NetworkConfig { ssid, password, server }: &NetworkConfig<'_>) -> String {
    let Server { host, port } = server;
    format!(
        "Some(::ir_hub_core::NetworkConfig {{
            ssid: {ssid:?},
            password: {password:?},
            server: ::ir_hub_core::Server {{ host: {host:?}, port: {port} }},
        }})"
    )
}
