// cargo run -p relay-core --example tlscheck [--features bundled-roots] -- https://example.com
#[tokio::main]
async fn main() {
    let url = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "https://api.github.com".into());
    let core = relay_core::RelayCore::new(std::env::temp_dir().join("relay-tlscheck")).unwrap();
    match core.server_summary(&url).await {
        Ok(s) => println!("OK {s:?}"),
        Err(e) => println!("ERR {e:?}"),
    }
}
