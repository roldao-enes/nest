// SPDX-License-Identifier: GPL-3.0-or-later
//! The sync hub binary: parse the command line, open the key and store, and serve forever.

use std::net::TcpListener;
use std::process::ExitCode;
use std::time::Duration;

use nest_core::Store;
use nest_hub::{Command, encode_key, generate_key, parse_args, read_key_file, serve_forever};

/// How long one connection has to finish its exchange after being accepted.
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(5);

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("nest-hub: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    match parse_args(std::env::args().skip(1))? {
        Command::NewKey => {
            let key = generate_key().map_err(|error| {
                format!("cannot generate a pairing key from the operating system: {error}")
            })?;
            println!("{}", encode_key(&key));
            Ok(())
        }
        Command::Serve {
            listen,
            data_dir,
            key_file,
            web: _,
        } => {
            let key = read_key_file(&key_file)?;
            let store = Store::open(&data_dir).map_err(|error| {
                format!("cannot open data directory {}: {error}", data_dir.display())
            })?;
            let listener = TcpListener::bind(&listen)
                .map_err(|error| format!("cannot listen on {listen}: {error}"))?;
            let bound = listener
                .local_addr()
                .map_err(|error| format!("cannot read the listening address: {error}"))?;
            eprintln!("nest-hub: listening on {bound}");
            serve_forever(&listener, &key, &store, CONNECTION_TIMEOUT)
        }
    }
}
