// SPDX-License-Identifier: MIT OR Apache-2.0
use std::io::{Read, Write};
use std::net::TcpStream;

fn main() {
    if let Err(error) = run() {
        eprintln!("fad: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first().map(String::as_str) else {
        usage();
        return Ok(());
    };
    let (method, path, body) = match command {
        "state" => ("GET", "/api/v1/state".to_owned(), None),
        "meters" => ("GET", "/api/v1/meters".to_owned(), None),
        "mute" if args.len() == 3 => (
            "POST",
            format!("/api/v1/ch/{}/mute", encode(&args[1])),
            Some(serde_json::json!({ "on": parse_bool(&args[2])? })),
        ),
        "fader" if args.len() == 3 => (
            "POST",
            format!("/api/v1/ch/{}/fader", encode(&args[1])),
            Some(serde_json::json!({ "db": parse_f32(&args[2])? })),
        ),
        "route" if args.len() == 4 => (
            "POST",
            format!("/api/v1/ch/{}/route", encode(&args[1])),
            Some(serde_json::json!({ "bus": parse_u8(&args[2])?, "on": parse_bool(&args[3])? })),
        ),
        "bus-delay" if args.len() == 3 => (
            "POST",
            format!("/api/v1/bus/{}/delay", parse_u8(&args[1])?),
            Some(serde_json::json!({ "ms": parse_f32(&args[2])? })),
        ),
        "bus-fader" if args.len() == 3 => (
            "POST",
            format!("/api/v1/bus/{}/fader", parse_u8(&args[1])?),
            Some(serde_json::json!({ "db": parse_f32(&args[2])? })),
        ),
        "save" => (
            "POST",
            "/api/v1/project/save".to_owned(),
            Some(serde_json::json!({ "path": args.get(1) })),
        ),
        "load" => (
            "POST",
            "/api/v1/project/load".to_owned(),
            Some(serde_json::json!({ "path": args.get(1) })),
        ),
        "help" | "--help" | "-h" => {
            usage();
            return Ok(());
        }
        _ => {
            usage();
            return Err("invalid command arguments".to_owned());
        }
    };
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut stream = TcpStream::connect("127.0.0.1:8737")
        .map_err(|error| format!("connect to Faderry at 127.0.0.1:8737: {error}"))?;
    write!(stream, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:8737\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{payload}", payload.len()).map_err(|error| error.to_string())?;
    stream
        .shutdown(std::net::Shutdown::Write)
        .map_err(|error| error.to_string())?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|error| error.to_string())?;
    let (headers, content) = response
        .split_once("\r\n\r\n")
        .ok_or_else(|| "invalid HTTP response".to_owned())?;
    let status = headers.lines().next().unwrap_or("HTTP/1.1 500");
    if !status.contains(" 200 ") {
        return Err(format!("{status}: {}", content.trim()));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(
            &serde_json::from_str::<serde_json::Value>(content)
                .unwrap_or_else(|_| serde_json::json!(content.trim()))
        )
        .map_err(|error| error.to_string())?
    );
    Ok(())
}

fn parse_bool(value: &str) -> Result<bool, String> {
    match value.to_ascii_lowercase().as_str() {
        "on" | "true" | "1" => Ok(true),
        "off" | "false" | "0" => Ok(false),
        _ => Err(format!("expected on/off, got {value}")),
    }
}
fn parse_f32(value: &str) -> Result<f32, String> {
    value
        .parse()
        .map_err(|_| format!("invalid number: {value}"))
}
fn parse_u8(value: &str) -> Result<u8, String> {
    value.parse().map_err(|_| format!("invalid index: {value}"))
}
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}
fn usage() {
    println!(
        "fad state | meters | mute <channel> <on|off> | fader <channel> <db> | route <channel> <bus 1-8> <on|off> | bus-delay <bus 1-8> <ms> | bus-fader <bus 1-8> <db> | save [path] | load [path]"
    );
}
