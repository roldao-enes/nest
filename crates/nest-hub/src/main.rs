// SPDX-License-Identifier: GPL-3.0-or-later
//! The HTTP hub binary: parse the command line, open the key and store, and serve the PWA.

use std::net::TcpListener;
use std::process::ExitCode;

use nest_core::Store;
use nest_hub::web::{WebAssets, serve_web};
use nest_hub::{Command, encode_key, generate_key, parse_args, read_key_file};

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
            web_root,
        } => {
            let key = read_key_file(&key_file)?;
            let store = Store::open(&data_dir).map_err(|error| {
                format!("cannot open data directory {}: {error}", data_dir.display())
            })?;
            let assets = WebAssets::open(&web_root)?;
            let listener = TcpListener::bind(&listen)
                .map_err(|error| format!("cannot serve web on {listen}: {error}"))?;
            let bound = listener
                .local_addr()
                .map_err(|error| format!("cannot read web listening address: {error}"))?;
            eprintln!("nest-hub: serving PWA and API on {bound}");
            serve_web(listener, key, store, assets)
        }
    }
}
