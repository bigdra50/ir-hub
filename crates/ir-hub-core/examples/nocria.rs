//! nocria の命令を、ハブへ送る `send` の行にする。
//! `cargo run -p ir-hub-core --example nocria -- heat 21.5 4 23:17`
use std::process::ExitCode;

use ir::nocria::Command;

fn main() -> ExitCode {
    let text = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let Ok(command) = text.parse::<Command>() else {
        eprintln!("命令として読めない: {text:?}（例: heat 21.5 4 23:17、cool 26.0 auto 23:17、auto +0.5 4 23:17、dry 26.0 23:17、dry-mild 26.0 23:17、fan 1 23:17、stop）");
        return ExitCode::FAILURE;
    };
    let durations: Vec<String> = command.frame().signal().durations_us().iter().map(u32::to_string).collect();
    println!("send {}", durations.join(" "));
    ExitCode::SUCCESS
}
