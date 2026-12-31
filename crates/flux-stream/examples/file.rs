//! Serves a file as the app would: `cargo run -p flux-stream --example file -- film.mkv [sound's stream]`.

use std::sync::Arc;

use flux_net::NetworkRouter;
use flux_stream::{StreamProxy, probe};

#[tokio::main]
async fn main() -> flux_core::FluxResult<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let file = std::path::PathBuf::from(&args[0]);
    let found = probe::probe(&file).await?;
    let proxy = StreamProxy::start(Arc::new(NetworkRouter::new(None)?)).await?;
    let stream = proxy.register_file(&file, &found, args.get(1).and_then(|a| a.parse().ok())).await?;
    println!("{}", stream.local_url);
    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
    Ok(())
}
