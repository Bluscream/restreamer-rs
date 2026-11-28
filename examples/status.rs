//! Prints every channel with its egresses. Read-only.
//!
//! ```sh
//! RESTREAMER_URL=http://restreamer.example:8080 RESTREAMER_USER=admin \
//!   RESTREAMER_PASSWORD=… cargo run --example status
//! ```

use std::time::Duration;

use restreamer::{Client, Credentials, channels};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let var = |name: &str| std::env::var(name).map_err(|_| format!("{name} is not set"));
    let credentials = Credentials {
        username: var("RESTREAMER_USER")?,
        password: var("RESTREAMER_PASSWORD")?,
    };
    let mut client = Client::new(&var("RESTREAMER_URL")?, credentials, Duration::from_secs(5))?;
    let about = client.about()?;
    println!("{} {}", about.app, about.version.number);
    for channel in channels(&client.processes()?) {
        let ingest = &channel.ingest;
        println!(
            "{} [{}] {}: {} ({:.0} kbit/s, {:.1} fps, {} dropped)",
            channel.name,
            channel.id,
            ingest.id,
            ingest.exec,
            ingest.bitrate_kbit,
            ingest.fps,
            ingest.dropped_frames
        );
        for egress in &channel.egresses {
            println!(
                "    {} ({}): {}",
                egress.name, egress.service, egress.status.exec
            );
        }
    }
    Ok(())
}
