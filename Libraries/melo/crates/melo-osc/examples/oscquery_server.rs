// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};
use std::net::TcpListener;

use melo_osc::{native_oscquery_host_info, native_oscquery_tree};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::args()
        .nth(1)
        .map(|value| value.parse::<u16>())
        .transpose()?
        .unwrap_or(5678);
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    println!("oscquery_http=http://127.0.0.1:{port}");
    for stream in listener.incoming() {
        let mut stream = stream?;
        let mut request = [0_u8; 8192];
        let size = stream.read(&mut request)?;
        let request = String::from_utf8_lossy(&request[..size]);
        let body = if request
            .lines()
            .next()
            .is_some_and(|line| line.contains("HOST_INFO") || line.contains("host_info"))
        {
            native_oscquery_host_info("127.0.0.1", 9000, false)
                .map_err(|error| std::io::Error::other(format!("{error:?}")))?
        } else {
            native_oscquery_tree()
        };
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n\r\n{}",
            body.len(),
            body
        )?;
    }
    Ok(())
}
