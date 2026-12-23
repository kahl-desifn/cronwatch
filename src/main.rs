//! Command line entry point.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use cronwatch::server::{self, AppState};
use cronwatch::store::Store;

#[derive(Parser)]
#[command(
    name = "cronwatch",
    version,
    about = "Dead-man's-switch for cron jobs: ping in, alert out, state on disk"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the server, the dashboard and the alert loop
    Serve {
        /// Address to listen on
        #[arg(long, default_value = "127.0.0.1:8081")]
        listen: SocketAddr,
        /// SQLite file holding the checks
        #[arg(long, default_value = "cronwatch.db")]
        db: PathBuf,
        /// How often to look for late jobs, in seconds
        #[arg(long, default_value_t = 5)]
        interval: u64,
    },
    /// Run one check pass and exit, for a cron job that only needs the alerting
    Tick {
        /// SQLite file holding the checks
        #[arg(long, default_value = "cronwatch.db")]
        db: PathBuf,
    },
    /// Print the checks and their state
    Status {
        /// SQLite file holding the checks
        #[arg(long, default_value = "cronwatch.db")]
        db: PathBuf,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("cronwatch: {err:#}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Serve {
            listen,
            db,
            interval,
        } => {
            let store = Store::open(&db)?;
            let state = Arc::new(AppState {
                store: Mutex::new(store),
            });
            let router = server::router(Arc::clone(&state));
            let runtime = tokio::runtime::Runtime::new().context("starting the runtime")?;
            runtime.block_on(async move {
                let listener = tokio::net::TcpListener::bind(listen)
                    .await
                    .with_context(|| format!("binding {listen}"))?;
                println!(
                    "cronwatch listening on http://{listen}, database {}",
                    db.display()
                );
                let ticker = {
                    let state = Arc::clone(&state);
                    tokio::spawn(async move {
                        let mut ticker =
                            tokio::time::interval(Duration::from_secs(interval.max(1)));
                        loop {
                            ticker.tick().await;
                            // The webhook call blocks; keep it off the runtime
                            // worker so pings and the dashboard stay instant
                            // while an alert is being delivered.
                            let state = Arc::clone(&state);
                            let result = tokio::task::spawn_blocking(move || {
                                server::tick(&state, server::now())
                            })
                            .await;
                            match result {
                                Ok(alerted) => {
                                    for id in alerted {
                                        println!("alerted for {id}");
                                    }
                                }
                                Err(err) => eprintln!("the alert tick failed: {err}"),
                            }
                        }
                    })
                };
                axum::serve(listener, router).await.context("serving")?;
                ticker.abort();
                Ok::<(), anyhow::Error>(())
            })?;
            Ok(())
        }
        Command::Tick { db } => {
            let store = Store::open(&db)?;
            let state = AppState {
                store: Mutex::new(store),
            };
            let alerted = server::tick(&state, server::now());
            println!("{} alert(s) sent", alerted.len());
            Ok(())
        }
        Command::Status { db } => {
            let store = Store::open(&db)?;
            let now = server::now();
            for check in store.all()? {
                let silence = check
                    .silence_seconds(now)
                    .map_or_else(|| "never".to_string(), |seconds| format!("{seconds}s"));
                println!(
                    "{:<16} {:<24} silence {:<8} deadline {}s  {}",
                    check.id,
                    check.name,
                    silence,
                    check.deadline(),
                    if check.is_late(now) { "LATE" } else { "ok" }
                );
            }
            Ok(())
        }
    }
}
