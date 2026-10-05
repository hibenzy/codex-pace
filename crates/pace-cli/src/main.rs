use std::error::Error;

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("pace-probe: {error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn Error>> {
    let result = codex_app_server::probe().await?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
